use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use aws_lc_rs::hmac;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use orbist_fleet::Coordinator;
use orbist_net::{Connection, Direct, FramedConnection, KeyedTransport, Roster, Stream, Transport};
use orbist_protocol::{NodeKey, PairingOffer, Role, Timestamp};
use qrcodegen::{QrCode, QrCodeEcc};
use tokio::time::{Instant, timeout, timeout_at};

use super::{NodeArgs, NodeKind, OFFER_LIFETIME, RunError, now, remote, state};

const EXCHANGE: Duration = Duration::from_secs(10);
type Channel = FramedConnection<Stream>;

struct DesktopOffer {
    secret: [u8; 16],
    pin: Option<NodeKey>,
    expires: Instant,
    used: bool,
    offer: PairingOffer,
}

impl Listener {
    fn local_address(&self) -> SocketAddr {
        orbist_trace::skip!("Read-only local socket address for pairing listener");
        self.tls.local_address()
    }

    pub(super) fn spawn(self) -> tokio::sync::mpsc::Receiver<Request> {
        orbist_trace::skip!("Spawns the background accept loop for LAN and desktop pairing offers");
        let (tx, rx) = tokio::sync::mpsc::channel(4);
        tokio::spawn(async move {
            loop {
                match accept_next(&self).await {
                    Ok(request) => {
                        if tx.send(request).await.is_err() {
                            break;
                        }
                    }
                    Err(error) => {
                        orbist_trace::err!("LAN pairing listener stopped: {error}");
                        break;
                    }
                }
            }
        });
        rx
    }
}

pub(super) struct Handle {
    local: SocketAddr,
    desktop: Arc<Mutex<Option<DesktopOffer>>>,
    requests: tokio::sync::mpsc::Receiver<Request>,
}

impl Handle {
    pub(super) fn local_address(&self) -> SocketAddr {
        orbist_trace::skip!("Read-only local socket address for pairing listener");
        self.local
    }

    pub(super) fn arm_desktop_offer(
        &self,
        secret: [u8; 16],
        pin: Option<NodeKey>,
        expires: Instant,
        offer: PairingOffer,
    ) {
        orbist_trace::event!(
            "pairing.desktop_offer_armed",
            "pinned": pin.is_some(),
            "device": offer.device_name.as_str()
        );
        if let Ok(mut slot) = self.desktop.lock() {
            *slot = Some(DesktopOffer {
                secret,
                pin,
                expires,
                used: false,
                offer,
            });
        }
    }

    pub(super) fn clear_desktop_offer(&self) {
        orbist_trace::event!("pairing.desktop_offer_cleared");
        if let Ok(mut slot) = self.desktop.lock() {
            *slot = None;
        }
    }
}

pub(super) async fn open(
    directory: &Path,
    address: SocketAddr,
    roster: Option<Roster>,
) -> Result<Option<Handle>, RunError> {
    orbist_trace::skip!("Only a LAN leader opens the pairing listener at startup");
    let Some(roster) = roster else {
        return Ok(None);
    };
    let listener = bind_listener(directory, address, roster, true).await?;
    let local = listener.local_address();
    let desktop = Arc::clone(&listener.desktop);
    let requests = listener.spawn();
    Ok(Some(Handle {
        local,
        desktop,
        requests,
    }))
}

pub(super) async fn next(handle: Option<&mut Handle>) -> Result<Request, RunError> {
    orbist_trace::skip!("Waits for the next authenticated pairing request");
    let Some(handle) = handle else {
        return std::future::pending().await;
    };
    handle
        .requests
        .recv()
        .await
        .ok_or_else(|| io::Error::other("pairing listener closed").into())
}

pub(super) async fn ensure_for_desktop(
    handle: &mut Option<Handle>,
    directory: &Path,
    transport_address: SocketAddr,
    roster: Option<Roster>,
    target_address: Option<&str>,
) -> Result<SocketAddr, RunError> {
    orbist_trace::skip!("Opens or reuses the LAN pairing TLS listener for desktop authorization");
    if handle.is_none() {
        let bind_ip = target_address
            .and_then(|raw| {
                raw.parse::<SocketAddr>()
                    .ok()
                    .map(|a| a.ip())
                    .or_else(|| raw.parse::<IpAddr>().ok())
            })
            .filter(|ip| !ip.is_unspecified())
            .map_or(transport_address.ip(), |target| {
                route_ip_for(target).unwrap_or(transport_address.ip())
            });
        let bind_addr = SocketAddr::new(
            if bind_ip.is_loopback() {
                bind_ip
            } else if bind_ip.is_ipv4() {
                IpAddr::V4(Ipv4Addr::UNSPECIFIED)
            } else {
                IpAddr::V6(Ipv6Addr::UNSPECIFIED)
            },
            0,
        );
        let listener =
            bind_listener(directory, bind_addr, roster.unwrap_or_default(), false).await?;
        let local = listener.local_address();
        let desktop = Arc::clone(&listener.desktop);
        let requests = listener.spawn();
        *handle = Some(Handle {
            local,
            desktop,
            requests,
        });
    }
    let local = handle.as_ref().expect("listener opened").local_address();
    let advertised = advertised_addr(local, transport_address, target_address);
    Ok(SocketAddr::new(advertised, local.port()))
}

pub(super) struct Listener {
    tls: KeyedTransport<Direct>,
    roster: Roster,
    desktop: Arc<Mutex<Option<DesktopOffer>>>,
    print_qr: bool,
}

async fn bind_listener(
    directory: &Path,
    address: SocketAddr,
    roster: Roster,
    print_qr: bool,
) -> Result<Listener, RunError> {
    orbist_trace::skip!("Binds the mutually authenticated TLS listener for pairing codes");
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
    Ok(Listener {
        tls,
        roster,
        desktop: Arc::new(Mutex::new(None)),
        print_qr,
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
pub(super) fn advertised_addr(
    listener_addr: SocketAddr,
    transport_addr: SocketAddr,
    target_address: Option<&str>,
) -> IpAddr {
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
    if !listener_addr.ip().is_unspecified() && !listener_addr.ip().is_loopback() {
        return listener_addr.ip();
    }
    if !transport_addr.ip().is_unspecified() && !transport_addr.ip().is_loopback() {
        return transport_addr.ip();
    }
    if let Some(local) = route_ip_for(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1))) {
        return local;
    }
    if !listener_addr.ip().is_unspecified() {
        return listener_addr.ip();
    }
    IpAddr::V4(Ipv4Addr::LOCALHOST)
}

#[must_use]
pub(super) fn encode_join_code(address: SocketAddr, secret: [u8; 16]) -> String {
    orbist_trace::skip!("Encodes an ephemeral LAN rendezvous code without secrets");
    let mut payload = secret.to_vec();
    payload.extend(address.port().to_be_bytes());
    match address.ip() {
        IpAddr::V4(ip) => payload.extend(ip.octets()),
        IpAddr::V6(ip) => payload.extend(ip.octets()),
    }
    format!("L.{}", URL_SAFE_NO_PAD.encode(payload))
}

#[must_use]
pub(super) fn encode_join_command(name: &str, address: SocketAddr, secret: [u8; 16]) -> String {
    orbist_trace::skip!("Builds the remote worker join command without a local coordinator path");
    format!(
        "orbist --headless worker --name {name} --join {}",
        encode_join_code(address, secret)
    )
}

fn advertise(address: SocketAddr, secret: [u8; 16]) -> io::Result<()> {
    orbist_trace::skip!("The terminal invitation must stay out of diagnostic logs");
    let command = format!("orbist worker --join {}", encode_join_code(address, secret));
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

struct DesktopAuth<'a> {
    key: &'a hmac::Key,
    home: &'a str,
    worker: &'a str,
    tag: &'a [u8],
    expected_pin: Option<&'a str>,
    expires: Instant,
    at: Instant,
    used: bool,
}

fn authorize_desktop(check: DesktopAuth<'_>) -> bool {
    orbist_trace::skip!("Checks single-use expiry, optional node key pin, and worker proof");
    if check.used || check.at >= check.expires {
        return false;
    }
    if let Some(pin) = check.expected_pin
        && check.worker != pin
    {
        return false;
    }
    verify(check.key, "worker", check.home, check.worker, check.tag).is_ok()
}

pub(super) struct Request {
    channel: Channel,
    roster: Roster,
    desktop_offer: Option<(PairingOffer, Option<NodeKey>)>,
}

async fn accept_next(listener: &Listener) -> Result<Request, RunError> {
    orbist_trace::skip!("The coordinator records the resulting pinned offer");
    let home = &listener.tls.local_identity().node_key.0;
    loop {
        let mut secret = [0; 16];
        getrandom::fill(&mut secret).map_err(io::Error::other)?;
        let key = hmac::Key::new(hmac::HMAC_SHA256, &secret);
        let expires = Instant::now() + OFFER_LIFETIME;
        if listener.print_qr {
            advertise(listener.tls.local_address(), secret)?;
        }
        while let Ok(accepted) = timeout_at(expires, listener.tls.accept_unverified()).await {
            let Ok(mut channel) = accepted else { continue };
            let worker = channel.peer().node_key.0.clone();
            let desktop_secret = listener.desktop.lock().ok().and_then(|slot| {
                slot.as_ref()
                    .filter(|offer| !offer.used && Instant::now() < offer.expires)
                    .map(|offer| offer.secret)
            });
            let chosen_key = desktop_secret
                .map_or_else(|| key.clone(), |s| hmac::Key::new(hmac::HMAC_SHA256, &s));
            let exchange = async {
                channel
                    .send(proof(&chosen_key, "home", home, &worker).as_ref().to_vec())
                    .await?;
                let tag = channel.receive().await?;
                Ok::<_, RunError>(tag)
            };
            if let Ok(Ok(tag)) = timeout(EXCHANGE, exchange).await {
                let now = Instant::now();
                let claimed = listener.desktop.lock().ok().and_then(|mut slot| {
                    let pending = slot.as_mut()?;
                    let dkey = hmac::Key::new(hmac::HMAC_SHA256, &pending.secret);
                    if authorize_desktop(DesktopAuth {
                        key: &dkey,
                        home,
                        worker: &worker,
                        tag: &tag,
                        expected_pin: pending.pin.as_ref().map(|p| p.0.as_str()),
                        expires: pending.expires,
                        at: now,
                        used: pending.used,
                    }) {
                        pending.used = true;
                        return Some((pending.offer.clone(), pending.pin.clone()));
                    }
                    None
                });
                if let Some(offer) = claimed {
                    return Ok(Request {
                        channel,
                        roster: listener.roster.clone(),
                        desktop_offer: Some(offer),
                    });
                }
                if listener.print_qr && authorize(&key, home, &worker, &tag, expires, now) {
                    return Ok(Request {
                        channel,
                        roster: listener.roster.clone(),
                        desktop_offer: None,
                    });
                }
            }
        }
    }
}

impl Request {
    pub(super) fn issue(mut self, coordinator: &mut Coordinator) -> Result<(), RunError> {
        let pin = self.channel.peer().node_key.clone();
        if coordinator.member_name(&pin).is_some() || pin == coordinator.identity().node_key {
            return Ok(());
        }
        let offer = if let Some((offer, expected)) = self.desktop_offer {
            if let Some(expected) = expected
                && expected != pin
            {
                orbist_trace::event!("pairing.pin_mismatch_refused");
                return Ok(());
            }
            offer
        } else {
            let name = format!("worker-{}", &pin.0[..10]);
            let expires = Timestamp(now().0.saturating_add(OFFER_LIFETIME.as_secs() * 1000));
            coordinator.issue_offer_to(&name, Role::Worker, expires, Some(pin.clone()))?
        };
        let name = offer.device_name.clone();
        self.roster
            .trust(pin.0.clone(), remote::keyed(&pin.0, &name));
        orbist_trace::event!("pairing.offer_issued", "device": name.as_str());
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

    #[test]
    fn desktop_offer_enforces_pin_single_use_and_expiry() {
        let key = hmac::Key::new(hmac::HMAC_SHA256, &[9; 16]);
        let at = Instant::now();
        let expires = at + OFFER_LIFETIME;
        let tag = proof(&key, "worker", "desk", "real-key");
        assert!(authorize_desktop(DesktopAuth {
            key: &key,
            home: "desk",
            worker: "real-key",
            tag: tag.as_ref(),
            expected_pin: Some("real-key"),
            expires,
            at,
            used: false,
        }));
        assert!(!authorize_desktop(DesktopAuth {
            key: &key,
            home: "desk",
            worker: "real-key",
            tag: tag.as_ref(),
            expected_pin: Some("real-key"),
            expires,
            at,
            used: true,
        }));
        assert!(!authorize_desktop(DesktopAuth {
            key: &key,
            home: "desk",
            worker: "real-key",
            tag: tag.as_ref(),
            expected_pin: Some("real-key"),
            expires,
            at: expires,
            used: false,
        }));
        let impostor = proof(&key, "worker", "desk", "other-key");
        assert!(!authorize_desktop(DesktopAuth {
            key: &key,
            home: "desk",
            worker: "other-key",
            tag: impostor.as_ref(),
            expected_pin: Some("real-key"),
            expires,
            at,
            used: false,
        }));
    }
}
