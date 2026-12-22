use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::Path,
    time::Duration,
};

use aws_lc_rs::hmac;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::{StreamExt as _, future::BoxFuture, stream};
use orbist_engine::desktop::fleet::pairing as desktop;
use orbist_fleet::Coordinator;
use orbist_net::{Connection, Direct, FramedConnection, KeyedTransport, Roster, Stream, Transport};
use orbist_protocol::{LocalRequest, NodeKey, PairingOffer, Role, Timestamp, fleet::PairingView};
use qrcodegen::{QrCode, QrCodeEcc};
use tokio::time::{Instant, timeout, timeout_at};

use super::{NodeArgs, NodeKind, OFFER_LIFETIME, RunError, now, remote, state};

const EXCHANGE: Duration = Duration::from_secs(10);
type Channel = FramedConnection<Stream>;

pub(super) struct Listener {
    tls: KeyedTransport<Direct>,
    roster: Roster,
}

pub(super) async fn listen(
    directory: &Path,
    address: SocketAddr,
    roster: Option<Roster>,
) -> Result<Option<Listener>, RunError> {
    orbist_trace::skip!("Only a LAN leader advertises codes in next");
    let Some(roster) = roster else {
        return Ok(None);
    };
    let key = remote::device_key(directory)?;
    let home = remote::keyed(&key.fingerprint()?, "home");
    let tls = KeyedTransport::bind(
        Direct,
        home,
        key,
        Roster::default(),
        SocketAddr::new(address.ip(), 0),
    )
    .await?;
    Ok(Some(Listener { tls, roster }))
}

const CONCURRENT: usize = 4;
const MAX_ATTEMPTS: usize = 32;

pub(super) struct Handle {
    pub(super) offer_id: String,
    waiting: BoxFuture<'static, Option<Request>>,
}

pub(super) async fn next_desktop(handle: &mut Option<Handle>) -> Option<Request> {
    orbist_trace::skip!("Only the coordinator can consume or cancel the active offer");
    match handle {
        Some(handle) => handle.waiting.as_mut().await,
        None => std::future::pending().await,
    }
}

async fn ensure_for_desktop(
    directory: &Path,
    address: SocketAddr,
    target: Option<&str>,
) -> Result<KeyedTransport<Direct>, RunError> {
    orbist_trace::skip!("Bind the pairing listener to one reachable interface");
    let ip = advertised_addr(address, target);
    let key = remote::device_key(directory)?;
    let own = remote::keyed(&key.fingerprint()?, "home");
    Ok(KeyedTransport::bind(Direct, own, key, Roster::default(), SocketAddr::new(ip, 0)).await?)
}

pub(super) async fn arm_desktop_offer(
    directory: &Path,
    home: &mut Coordinator,
    request: &LocalRequest,
) -> Result<(Handle, PairingView), String> {
    let LocalRequest::AuthorizeDevice {
        name,
        profile,
        address,
        fingerprint,
    } = request
    else {
        return Err("Expected pairing authorization".into());
    };
    let tls = ensure_for_desktop(directory, home.address(), address.as_deref())
        .await
        .map_err(|err| err.to_string())?;
    let mut secret = [0; 16];
    getrandom::fill(&mut secret).map_err(|err| err.to_string())?;
    let now_ms = now().0;
    let (mut view, offer) = desktop::authorize_with_transport(
        home,
        name,
        *profile,
        address.as_deref(),
        fingerprint.as_deref(),
        now_ms,
    )?;
    let pin = fingerprint.clone().map(NodeKey);
    let profile = *profile;
    let expires =
        Instant::now() + Duration::from_millis(offer.expires_at.0.saturating_sub(now().0));
    let local = tls.local_address();
    view.join_command = "orbist --headless worker --join -".into();
    view.join_code = Some(orbist_protocol::Credential(encode_join_code(local, secret)));
    let key = hmac::Key::new(hmac::HMAC_SHA256, &secret);
    let handle = Handle {
        offer_id: view.offer_id.clone(),
        waiting: desktop_wait(tls, key, expires, pin, offer, local.ip(), profile),
    };
    orbist_trace::event!("pairing.desktop_offer_armed", "pinned": fingerprint.is_some());
    Ok((handle, view))
}

fn desktop_wait(
    tls: KeyedTransport<Direct>,
    key: hmac::Key,
    expires: Instant,
    pin: Option<NodeKey>,
    offer: PairingOffer,
    ip: IpAddr,
    profile: orbist_protocol::cloud::Profile,
) -> BoxFuture<'static, Option<Request>> {
    orbist_trace::skip!("Owns the pairing listener so use, expiry, or drop closes it");
    Box::pin(async move {
        let channel = accept_proven(&tls, &key, expires, pin.as_ref()).await?;
        Some(Request {
            channel,
            desktop_offer: Some((offer, ip, profile)),
        })
    })
}

fn route_ip_for(target: IpAddr) -> Option<IpAddr> {
    orbist_trace::skip!("Best-effort POSIX route lookup without sending any packet");
    let bind = if target.is_ipv4() {
        SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)
    } else {
        SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0)
    };
    let sock = std::net::UdpSocket::bind(bind).ok()?;
    sock.connect(SocketAddr::new(target, 9)).ok()?;
    sock.local_addr()
        .ok()
        .map(|addr| addr.ip())
        .filter(|ip| !ip.is_unspecified())
}

#[must_use]
pub(super) fn advertised_addr(transport_addr: SocketAddr, target_address: Option<&str>) -> IpAddr {
    orbist_trace::skip!("Pure selection of reachable coordinator IP for pairing command");
    if let Some(target_ip) = target_address
        .and_then(|raw| {
            raw.parse::<SocketAddr>()
                .ok()
                .map(|a| a.ip())
                .or_else(|| raw.parse::<IpAddr>().ok())
        })
        .filter(|ip| !ip.is_unspecified())
        && let Some(local) = route_ip_for(target_ip)
    {
        return local;
    }
    if !transport_addr.ip().is_unspecified() && !transport_addr.ip().is_loopback() {
        return transport_addr.ip();
    }
    if let Some(local) = route_ip_for(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1))) {
        return local;
    }
    IpAddr::V4(Ipv4Addr::LOCALHOST)
}

#[must_use]
pub(super) fn encode_join_code(address: SocketAddr, secret: [u8; 16]) -> String {
    orbist_trace::skip!("The temporary LAN credential must stay out of diagnostic traces");
    let mut payload = secret.to_vec();
    payload.extend(address.port().to_be_bytes());
    match address.ip() {
        IpAddr::V4(ip) => payload.extend(ip.octets()),
        IpAddr::V6(ip) => payload.extend(ip.octets()),
    }
    format!("L.{}", URL_SAFE_NO_PAD.encode(payload))
}

fn advertise(address: SocketAddr, secret: [u8; 16]) -> io::Result<()> {
    orbist_trace::skip!("The terminal invitation must stay out of diagnostic logs");
    let command = format!(
        "orbist worker --join -\nPairing code: {}",
        encode_join_code(address, secret)
    );
    let qr = QrCode::encode_text(&command, QrCodeEcc::Medium).map_err(io::Error::other)?;
    let mut output = String::new();
    let range = -4..qr.size() + 4;
    for y in range.clone().step_by(2) {
        for x in range.clone() {
            output.push(match (qr.get_module(x, y), qr.get_module(x, y + 1)) {
                (true, true) => ' ',
                (false, true) => '▀',
                (true, false) => '▄',
                (false, false) => '█',
            });
        }
        output.push('\n');
    }
    orbist_trace::out!("{output}{command}");
    Ok(())
}

fn proof(key: &hmac::Key, side: &str, home: &str, worker: &str) -> hmac::Tag {
    orbist_trace::skip!("Authentication tags are never traced");
    hmac::sign(key, format!("{side}:{home}:{worker}").as_bytes())
}

fn verify(key: &hmac::Key, side: &str, home: &str, worker: &str, tag: &[u8]) -> io::Result<()> {
    orbist_trace::skip!("Authentication failures reveal neither fingerprints nor code");
    hmac::verify(key, format!("{side}:{home}:{worker}").as_bytes(), tag).map_err(|_| {
        io::Error::other("fingerprint mismatch or invalid, expired or used pairing code")
    })
}

fn authorize(
    key: &hmac::Key,
    home: &str,
    worker: &str,
    tag: &[u8],
    expires: Instant,
    at: Instant,
) -> bool {
    orbist_trace::skip!("Check freshness and the worker proof without recording the code");
    at < expires && verify(key, "worker", home, worker, tag).is_ok()
}

async fn exchange(
    tls: &KeyedTransport<Direct>,
    key: &hmac::Key,
    expires: Instant,
    pin: Option<&NodeKey>,
) -> Option<Channel> {
    orbist_trace::skip!("TLS identities and proof tags must stay out of diagnostics");
    let mut channel = tls.accept_unverified().await.ok()?;
    let home = &tls.local_identity().node_key.0;
    let worker = channel.peer().node_key.0.clone();
    if pin.is_some_and(|expected| expected.0 != worker) {
        return None;
    }
    let tag = timeout(EXCHANGE, async {
        channel
            .send(proof(key, "home", home, &worker).as_ref().to_vec())
            .await?;
        channel.receive().await
    })
    .await
    .ok()?
    .ok()?;
    authorize(key, home, &worker, &tag, expires, Instant::now()).then_some(channel)
}

async fn accept_proven(
    tls: &KeyedTransport<Direct>,
    key: &hmac::Key,
    expires: Instant,
    pin: Option<&NodeKey>,
) -> Option<Channel> {
    orbist_trace::skip!(
        "Only the first valid proof survives. Dropping the rest cancels all handshakes"
    );
    let mut attempts = stream::iter(0..MAX_ATTEMPTS)
        .map(|_| exchange(tls, key, expires, pin))
        .buffer_unordered(CONCURRENT)
        .filter_map(std::future::ready);
    timeout_at(expires, attempts.next()).await.ok().flatten()
}

pub(super) struct Request {
    channel: Channel,
    desktop_offer: Option<(PairingOffer, IpAddr, orbist_protocol::cloud::Profile)>,
}

pub(super) async fn next(listener: Option<&Listener>) -> Result<Request, RunError> {
    orbist_trace::skip!("Only the headless LAN coordinator continuously advertises codes");
    let Some(listener) = listener else {
        return std::future::pending().await;
    };
    loop {
        let mut secret = [0; 16];
        getrandom::fill(&mut secret).map_err(io::Error::other)?;
        let key = hmac::Key::new(hmac::HMAC_SHA256, &secret);
        let expires = Instant::now() + OFFER_LIFETIME;
        advertise(listener.tls.local_address(), secret)?;
        if let Some(channel) = accept_proven(&listener.tls, &key, expires, None).await {
            return Ok(Request {
                channel,
                desktop_offer: None,
            });
        }
    }
}

pub(super) type WorkerPort = KeyedTransport<Direct>;

pub(super) async fn worker_session(
    port: Option<&WorkerPort>,
) -> Result<Channel, orbist_net::NetError> {
    orbist_trace::skip!("Accepts only previously authenticated worker keys");
    match port {
        Some(port) => port.accept().await,
        None => std::future::pending().await,
    }
}

impl Request {
    pub(super) async fn issue(
        mut self,
        coordinator: &mut Coordinator,
        directory: &Path,
        listener: Option<&Listener>,
        workers: &mut Option<WorkerPort>,
    ) -> Result<(), RunError> {
        let pin = self.channel.peer().node_key.clone();
        if coordinator.member_name(&pin).is_some() || pin == coordinator.identity().node_key {
            return Ok(());
        }
        let (offer, roster) = if let Some((mut offer, ip, profile)) = self.desktop_offer {
            if now() >= offer.expires_at {
                return Ok(());
            }
            let roster =
                if let Some(listener) = listener.filter(|_| coordinator.address().ip() == ip) {
                    listener.roster.clone()
                } else {
                    if workers.is_none() {
                        let key = remote::device_key(directory)?;
                        let mut identity = coordinator.identity().clone();
                        identity.node_key = NodeKey(key.fingerprint()?);
                        *workers = Some(
                            KeyedTransport::bind(
                                Direct,
                                identity,
                                key,
                                Roster::default(),
                                SocketAddr::new(ip, 0),
                            )
                            .await?,
                        );
                    }
                    let port = workers
                        .as_ref()
                        .ok_or_else(|| io::Error::other("worker listener closed"))?;
                    offer.home.identity = port.local_identity().clone();
                    offer.home.address = port.local_address();
                    port.roster().clone()
                };
            orbist_engine::desktop::fleet::config::set_member_profile(coordinator, &pin, profile)
                .map_err(io::Error::other)?;
            (offer, roster)
        } else {
            let Some(listener) = listener else {
                return Ok(());
            };
            let name = format!("worker-{}", &pin.0[..10]);
            let expires = Timestamp(now().0.saturating_add(OFFER_LIFETIME.as_secs() * 1000));
            (
                coordinator.issue_offer_to(&name, Role::Worker, expires, Some(pin.clone()))?,
                listener.roster.clone(),
            )
        };
        let mut worker = remote::keyed(&pin.0, &offer.device_name);
        worker.tailnet_id = offer.home.identity.tailnet_id.clone();
        roster.trust(pin.0, worker);
        orbist_trace::event!("pairing.offer_issued", "device": offer.device_name.as_str());
        let bytes = serde_json::to_vec(&offer).map_err(io::Error::other)?;
        tokio::spawn(async move {
            if !matches!(
                timeout(EXCHANGE, self.channel.send(bytes)).await,
                Ok(Ok(()))
            ) {
                orbist_trace::err!("LAN pairing interrupted; use the latest code");
            }
        });
        Ok(())
    }
}

pub(super) async fn resolve(node: &mut NodeArgs, input: &str) -> Result<PairingOffer, RunError> {
    orbist_trace::skip!("Join input and returned credentials must never be traced");
    let Some(code) = input.strip_prefix("L.") else {
        return Ok(input.parse()?);
    };
    let invalid = || io::Error::other("invalid LAN pairing code");
    let payload = URL_SAFE_NO_PAD.decode(code).map_err(|_| invalid())?;
    let (secret, endpoint) = payload.split_at_checked(16).ok_or_else(invalid)?;
    let [hi, lo, octets @ ..] = endpoint else {
        return Err(invalid().into());
    };
    let ip = match octets.len() {
        4 => IpAddr::from(<[u8; 4]>::try_from(octets).map_err(|_| invalid())?),
        16 => IpAddr::from(<[u8; 16]>::try_from(octets).map_err(|_| invalid())?),
        _ => return Err(invalid().into()),
    };
    let address = SocketAddr::new(ip, u16::from_be_bytes([*hi, *lo]));
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret);
    let directory = state::directory(node.state.clone(), "worker")?;
    let device = remote::device_key(&directory)?;
    let worker = device.fingerprint()?;
    let bind_ip = match address.ip() {
        IpAddr::V4(ip) if ip.is_loopback() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V6(ip) if ip.is_loopback() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    };
    let tls = KeyedTransport::bind(
        Direct,
        remote::keyed(&worker, "worker"),
        device,
        Roster::default(),
        SocketAddr::new(bind_ip, 0),
    )
    .await?;
    let mut channel = tls.dial_for_pairing(address).await?;
    let home = channel.peer().node_key.0.clone();
    let exchange = async {
        let tag = channel.receive().await?;
        verify(&key, "home", &home, &worker, &tag)?;
        channel
            .send(proof(&key, "worker", &home, &worker).as_ref().to_vec())
            .await?;
        let bytes = channel.receive().await?;
        let offer: PairingOffer = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        if offer.home.identity.node_key.0 != home || offer.role != Role::Worker {
            return Err(io::Error::other("home fingerprint or worker role mismatch").into());
        }
        Ok::<_, RunError>(offer)
    };
    let offer = timeout(EXCHANGE, exchange)
        .await
        .map_err(|_| io::Error::other("LAN pairing timed out"))??;
    node.kind = NodeKind::Lan;
    node.name = Some(offer.device_name.clone());
    Ok(offer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expiry_and_both_tls_fingerprints_are_enforced() {
        let key = hmac::Key::new(hmac::HMAC_SHA256, &[7; 16]);
        let at = Instant::now();
        let expires = at + OFFER_LIFETIME;
        let tag = proof(&key, "worker", "desk", "box");
        assert!(authorize(&key, "desk", "box", tag.as_ref(), expires, at));
        assert!(!authorize(
            &key,
            "desk",
            "box",
            tag.as_ref(),
            expires,
            expires
        ));
        assert!(!authorize(&key, "desk", "other", tag.as_ref(), expires, at));
        let reply = proof(&key, "home", "desk", "box");
        assert!(verify(&key, "home", "other", "box", reply.as_ref()).is_err());
        assert!(!authorize(&key, "desk", "box", reply.as_ref(), expires, at));
    }

    #[tokio::test]
    async fn desktop_deadline_drops_pending_handshakes() -> Result<(), RunError> {
        let dir = tempfile::tempdir()?;
        let store = orbist_store::Store::open(&dir.path().join("home.redb"))?;
        let identity = orbist_protocol::PeerIdentity {
            node_key: NodeKey("A".repeat(43)),
            tailnet_id: orbist_protocol::TailnetId("local".into()),
            device_name: "home".into(),
        };
        let mut home = Coordinator::restore(identity, ([127, 0, 0, 1], 0).into(), store)?;
        let (_, offer) = desktop::authorize_with_transport(
            &mut home,
            "worker",
            orbist_protocol::cloud::Profile::Worker,
            Some("127.0.0.1"),
            None,
            1,
        )
        .map_err(io::Error::other)?;
        let tls =
            ensure_for_desktop(dir.path(), ([127, 0, 0, 1], 0).into(), Some("127.0.0.1")).await?;
        let address = tls.local_address();
        let _stalled = tokio::net::TcpStream::connect(address).await?;
        let key = hmac::Key::new(hmac::HMAC_SHA256, &[9; 16]);
        let expires = Instant::now() + Duration::from_millis(50);
        let mut waiting = desktop_wait(
            tls,
            key,
            expires,
            None,
            offer,
            address.ip(),
            orbist_protocol::cloud::Profile::Worker,
        );
        assert!(waiting.as_mut().await.is_none());
        assert!(tokio::net::TcpStream::connect(address).await.is_err());
        Ok(())
    }
}
