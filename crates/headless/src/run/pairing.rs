use std::{
    fs, io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use aws_lc_rs::hmac;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::{StreamExt as _, future::BoxFuture, stream};
use orbist_engine::desktop::fleet::pairing as desktop;
use orbist_fleet::{Coordinator, Device, Liveness};
use orbist_net::{Connection, Direct, FramedConnection, KeyedTransport, Roster, Stream, Transport};
use orbist_policy::pairing::{
    AuthorizeDecision, AuthorizeInput, MAX_PAIRING_FRAME_BYTES, MAX_PAIRING_TAG_BYTES,
    PAIRING_CONCURRENT, PAIRING_MAX_ATTEMPTS, decide_pairing_attempt, group_fingerprint,
    is_valid_lan_code_format, is_valid_node_key,
};
use orbist_protocol::{LocalRequest, NodeKey, PairingOffer, Role, Timestamp, fleet::PairingView};
use qrcodegen::{QrCode, QrCodeEcc};
use serde::{Deserialize, Serialize};
use tokio::{
    sync::mpsc,
    time::{Instant, timeout, timeout_at},
};

use super::{NodeArgs, NodeKind, OFFER_LIFETIME, RunError, now, remote, state};
use crate::phone;

const EXCHANGE: Duration = Duration::from_secs(10);
const WORKER_PORT_FILE: &str = "pairing-worker-port.json";
const MISMATCH_MSG: &str = "The fingerprint did not match, or this is an invalid, expired, or used pairing code; compare the fingerprints on both computers and create a new code.";
const HOME_MISMATCH_MSG: &str = "The coordinator's fingerprint did not match; stop pairing, check the fingerprint on the coordinator, and create a new code.";
const ALREADY_PAIRED_MSG: &str =
    "This computer is already paired; revoke it in Settings → Devices before pairing again.";
const SELF_PAIR_MSG: &str = "This computer is the coordinator and cannot pair with itself.";
const TOO_MANY_MSG: &str = "Pairing offer ended after too many attempts. Create a new code.";

type Channel = FramedConnection<Stream>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OfferEnd {
    Expired,
    TooManyAttempts,
}

#[derive(Debug, Serialize, Deserialize)]
struct SavedWorkerPort {
    address: SocketAddr,
}

#[derive(Debug, Serialize, Deserialize)]
struct PairingWireError {
    error: String,
}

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

pub(super) struct Handle {
    pub(super) offer_id: String,
    waiting: BoxFuture<'static, DesktopOutcome>,
}

pub(super) enum DesktopOutcome {
    Accepted(Request),
    Ended { offer_id: String, reason: OfferEnd },
}

pub(super) async fn next_desktop(handle: &mut Option<Handle>) -> DesktopOutcome {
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
    mismatch_tx: Option<mpsc::UnboundedSender<String>>,
) -> Result<(Handle, PairingView), String> {
    let LocalRequest::AuthorizeDevice {
        name,
        profile,
        address,
        fingerprint,
    } = request
    else {
        return Err("pairing_offer_inactive".into());
    };
    let Some(fp) = fingerprint.as_deref() else {
        return Err("pairing_fingerprint_required".into());
    };
    if !is_valid_node_key(fp) {
        return Err("pairing_invalid_fingerprint".into());
    }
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
        Some(fp),
        now_ms,
    )?;
    let pin = Some(NodeKey(fp.to_owned()));
    let profile = *profile;
    let expires =
        Instant::now() + Duration::from_millis(offer.expires_at.0.saturating_sub(now().0));
    let local = tls.local_address();
    view.join_command = "orbist --headless worker --join -".into();
    view.join_code = Some(orbist_protocol::Credential(encode_join_code(local, secret)));
    let key = hmac::Key::new(hmac::HMAC_SHA256, &secret);
    let offer_id = view.offer_id.clone();
    let handle = Handle {
        offer_id: offer_id.clone(),
        waiting: desktop_wait(
            tls,
            key,
            expires,
            pin,
            offer,
            offer_id,
            local.ip(),
            profile,
            mismatch_tx,
        ),
    };
    orbist_trace::event!("pairing.desktop_offer_armed", "pinned": true);
    Ok((handle, view))
}

#[allow(clippy::too_many_arguments)]
fn desktop_wait(
    tls: KeyedTransport<Direct>,
    key: hmac::Key,
    expires: Instant,
    pin: Option<NodeKey>,
    offer: PairingOffer,
    offer_id: String,
    ip: IpAddr,
    profile: orbist_protocol::cloud::Profile,
    mismatch_tx: Option<mpsc::UnboundedSender<String>>,
) -> BoxFuture<'static, DesktopOutcome> {
    orbist_trace::skip!("Owns the pairing listener so use, expiry, or drop closes it");
    Box::pin(async move {
        let on_mismatch = mismatch_tx.map(|tx| (tx, offer_id.clone()));
        match accept_proven(&tls, &key, expires, pin.as_ref(), on_mismatch.as_ref()).await {
            Ok(channel) => DesktopOutcome::Accepted(Request {
                channel,
                desktop_offer: Some((offer, ip, profile)),
            }),
            Err(reason) => DesktopOutcome::Ended { offer_id, reason },
        }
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
    hmac::verify(key, format!("{side}:{home}:{worker}").as_bytes(), tag)
        .map_err(|_| io::Error::other(MISMATCH_MSG))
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
    let proof_valid = verify(key, "worker", home, worker, tag).is_ok();
    let expired = at >= expires;
    let decision = decide_pairing_attempt(AuthorizeInput {
        now_ms: u64::from(expired),
        expires_at_ms: 1,
        attempts_used: 0,
        max_attempts: PAIRING_MAX_ATTEMPTS,
        used: false,
        pinned: false,
        pin_matches: true,
        proof_valid,
    });
    decision == AuthorizeDecision::Accept
}

async fn exchange(
    tls: &KeyedTransport<Direct>,
    key: &hmac::Key,
    expires: Instant,
    pin: Option<&NodeKey>,
    mismatch: Option<&(mpsc::UnboundedSender<String>, String)>,
) -> Option<Channel> {
    orbist_trace::skip!("TLS identities and proof tags must stay out of diagnostics");
    let mut channel = timeout(EXCHANGE, tls.accept_unverified())
        .await
        .ok()?
        .ok()?;
    let home = &tls.local_identity().node_key.0;
    let worker = channel.peer().node_key.0.clone();
    if pin.is_some_and(|expected| expected.0 != worker) {
        orbist_trace::err!(
            "The other computer's fingerprint ({}) did not match the one you confirmed; check both screens and start pairing again.",
            group_fingerprint(&worker, 12)
        );
        if let Some((tx, offer_id)) = mismatch {
            tx.send(offer_id.clone()).ok();
        }
        return None;
    }
    let tag = timeout(EXCHANGE, async {
        channel
            .send_frame_bounded(
                proof(key, "home", home, &worker).as_ref(),
                MAX_PAIRING_TAG_BYTES,
            )
            .await?;
        channel.receive_frame_bounded(MAX_PAIRING_TAG_BYTES).await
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
    mismatch: Option<&(mpsc::UnboundedSender<String>, String)>,
) -> Result<Channel, OfferEnd> {
    orbist_trace::skip!(
        "Only the first valid proof survives. Dropping the rest cancels all handshakes"
    );
    let mut attempts = stream::iter(0..PAIRING_MAX_ATTEMPTS)
        .map(|_| exchange(tls, key, expires, pin, mismatch))
        .buffer_unordered(PAIRING_CONCURRENT)
        .filter_map(std::future::ready);
    match timeout_at(expires, attempts.next()).await {
        Ok(Some(channel)) => Ok(channel),
        Ok(None) => Err(OfferEnd::TooManyAttempts),
        Err(_) => Err(OfferEnd::Expired),
    }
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
        match accept_proven(&listener.tls, &key, expires, None, None).await {
            Ok(channel) => {
                return Ok(Request {
                    channel,
                    desktop_offer: None,
                });
            }
            Err(OfferEnd::TooManyAttempts) => {
                orbist_trace::event!("pairing.offer_ended", "reason": "too_many_attempts");
                orbist_trace::err!("{TOO_MANY_MSG}");
                return std::future::pending().await;
            }
            Err(OfferEnd::Expired) => {
                orbist_trace::event!("pairing.offer_ended", "reason": "expired");
            }
        }
    }
}

fn worker_port_path(directory: &Path) -> PathBuf {
    orbist_trace::skip!("Pure path helper for saved desktop pairing worker port");
    directory.join(WORKER_PORT_FILE)
}

fn save_worker_port(directory: &Path, address: SocketAddr) -> io::Result<()> {
    orbist_trace::skip!("Saves the non-secret coordinator worker listener address");
    let path = worker_port_path(directory);
    let temp = directory.join(format!("{WORKER_PORT_FILE}.tmp"));
    let payload = serde_json::to_vec(&SavedWorkerPort { address }).map_err(io::Error::other)?;
    fs::write(&temp, payload)?;
    fs::rename(&temp, &path)?;
    Ok(())
}

fn load_worker_port(directory: &Path) -> Option<SocketAddr> {
    orbist_trace::skip!("Reads the saved coordinator worker listener address if present");
    let bytes = fs::read(worker_port_path(directory)).ok()?;
    serde_json::from_slice::<SavedWorkerPort>(&bytes)
        .ok()
        .map(|saved| saved.address)
}

fn announce_home(node_key: &str, address: SocketAddr) -> Option<phone::nearby::Announcement> {
    orbist_trace::skip!("Announces the public coordinator node key and port for rediscovery");
    phone::nearby::Announcement::home(node_key, address)
        .map_err(|error| {
            orbist_trace::event!("pairing.home_announce_failed", "error": error.to_string());
            orbist_trace::err!("Cannot announce coordinator address on the local network: {error}");
        })
        .ok()
}

fn next_accept(
    tls: Arc<KeyedTransport<Direct>>,
) -> BoxFuture<'static, Result<Channel, orbist_net::NetError>> {
    orbist_trace::skip!("Pins the worker accept future across coordinator select turns");
    Box::pin(async move { tls.accept().await })
}

pub(super) struct WorkerPort {
    tls: Arc<KeyedTransport<Direct>>,
    accepting: BoxFuture<'static, Result<Channel, orbist_net::NetError>>,
    _announced: Option<phone::nearby::Announcement>,
}

impl WorkerPort {
    fn from_transport(tls: KeyedTransport<Direct>) -> Self {
        let address = tls.local_address();
        let node_key = tls.local_identity().node_key.0.clone();
        let announced = announce_home(&node_key, address);
        let tls = Arc::new(tls);
        let accepting = next_accept(Arc::clone(&tls));
        Self {
            tls,
            accepting,
            _announced: announced,
        }
    }

    pub(super) fn local_address(&self) -> SocketAddr {
        self.tls.local_address()
    }

    pub(super) fn local_identity(&self) -> &orbist_protocol::PeerIdentity {
        self.tls.local_identity()
    }

    pub(super) fn roster(&self) -> &Roster {
        self.tls.roster()
    }
}

fn roster_from_coordinator(coordinator: &Coordinator) -> Roster {
    orbist_trace::skip!("Rebuilds worker roster strictly from non-revoked enrolled members");
    let roster = Roster::default();
    let now_ts = coordinator.now();
    let tailnet_id = coordinator.identity().tailnet_id.clone();
    for node in coordinator.member_nodes() {
        if !is_valid_node_key(&node.0) {
            continue;
        }
        let Some(status) = coordinator.status(node, now_ts) else {
            continue;
        };
        if status.liveness == Liveness::Revoked {
            continue;
        }
        let name = coordinator.member_name(node).unwrap_or("worker");
        let mut identity = remote::keyed(&node.0, name);
        identity.tailnet_id = tailnet_id.clone();
        roster.trust(node.0.clone(), identity);
    }
    roster
}

pub(super) async fn rebuild_worker_port(
    directory: &Path,
    coordinator: &Coordinator,
) -> Result<Option<WorkerPort>, RunError> {
    orbist_trace::skip!(
        "Rebuilds the saved worker endpoint when the coordinator starts or reopens"
    );
    let Some(saved) = load_worker_port(directory) else {
        return Ok(None);
    };
    let roster = roster_from_coordinator(coordinator);
    let key = remote::device_key(directory)?;
    let mut identity = coordinator.identity().clone();
    identity.node_key = NodeKey(key.fingerprint()?);
    let tls = match KeyedTransport::bind(
        Direct,
        identity.clone(),
        key.clone(),
        roster.clone(),
        saved,
    )
    .await
    {
        Ok(tls) => tls,
        Err(error)
            if matches!(
                &error,
                orbist_net::NetError::Bind { source, .. }
                    | orbist_net::NetError::Io(source)
                    if source.kind() == io::ErrorKind::AddrInUse
            ) =>
        {
            orbist_trace::event!("pairing.worker_port_in_use", "port": saved.port());
            orbist_trace::err!(
                "Saved worker port {saved} is already in use ({error}); binding a new port so paired workers can rediscover this coordinator."
            );
            let rebound = KeyedTransport::bind(
                Direct,
                identity,
                key,
                roster,
                SocketAddr::new(saved.ip(), 0),
            )
            .await?;
            save_worker_port(directory, rebound.local_address())?;
            rebound
        }
        Err(error) => return Err(error.into()),
    };
    orbist_trace::event!("pairing.worker_port_ready", "port": tls.local_address().port());
    Ok(Some(WorkerPort::from_transport(tls)))
}

pub(super) fn forget_worker_member(
    coordinator: &Coordinator,
    worker_port: Option<&WorkerPort>,
    target: &str,
) {
    orbist_trace::skip!("Removes a revoked member from the live worker roster");
    let Some(port) = worker_port else {
        return;
    };
    let roster = port.roster();
    if is_valid_node_key(target) {
        roster.forget(target);
        return;
    }
    let now_ts = coordinator.now();
    for node in coordinator.member_nodes() {
        let name = coordinator.member_name(node);
        let revoked = coordinator
            .status(node, now_ts)
            .is_some_and(|status| status.liveness == Liveness::Revoked);
        if revoked || name == Some(target) {
            roster.forget(&node.0);
        }
    }
}

pub(super) async fn worker_session(
    port: &mut Option<WorkerPort>,
) -> Result<Channel, orbist_net::NetError> {
    orbist_trace::skip!("Accepts only previously authenticated worker keys using a pinned future");
    match port.as_mut() {
        Some(port) => {
            let outcome = port.accepting.as_mut().await;
            port.accepting = next_accept(Arc::clone(&port.tls));
            outcome
        }
        None => std::future::pending().await,
    }
}

pub(super) async fn rediscover_home<T: Transport>(transport: &T, device: &mut Device) -> bool {
    orbist_trace::skip!(
        "Tries mDNS hints for the pinned home key and verifies TLS before updating"
    );
    let Some(home) = device.home().cloned() else {
        return false;
    };
    if !is_valid_node_key(&home.identity.node_key.0) {
        return false;
    }
    let expected = home.identity.node_key.0.clone();
    let allow_loopback = home.address.ip().is_loopback();
    let candidates = tokio::task::spawn_blocking(move || {
        phone::nearby::discover_home(&expected, allow_loopback, Duration::from_secs(2))
    })
    .await
    .unwrap_or_default();
    for candidate in candidates {
        if candidate == home.address {
            continue;
        }
        if transport.connect(candidate, &home.identity).await.is_ok() {
            orbist_trace::event!("worker.home_rediscovered");
            return device.update_home_address(&home.identity.node_key, candidate);
        }
    }
    false
}

fn send_error_and_close(mut channel: Channel, code: &'static str) {
    orbist_trace::skip!("Reports pairing refusal code without leaking secrets");
    let payload = serde_json::to_vec(&PairingWireError {
        error: code.to_owned(),
    })
    .unwrap_or_default();
    tokio::spawn(async move {
        drop(
            timeout(
                EXCHANGE,
                channel.send_frame_bounded(&payload, MAX_PAIRING_FRAME_BYTES),
            )
            .await,
        );
    });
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
        if pin == coordinator.identity().node_key {
            orbist_trace::event!("pairing.self_refused");
            orbist_trace::err!("{SELF_PAIR_MSG}");
            send_error_and_close(self.channel, "pairing_self");
            return Ok(());
        }
        if let Some(existing_name) = coordinator.member_name(&pin) {
            orbist_trace::event!("pairing.already_paired", "device": existing_name);
            orbist_trace::err!(
                "This computer ({existing_name}) is already paired; revoke it in Settings → Devices before pairing again."
            );
            send_error_and_close(self.channel, "pairing_already_paired");
            return Ok(());
        }
        let (offer, roster) = if let Some((mut offer, ip, profile)) = self.desktop_offer {
            if now() >= offer.expires_at {
                send_error_and_close(self.channel, "pairing_expired");
                return Ok(());
            }
            let roster = if let Some(listener) =
                listener.filter(|_| coordinator.address().ip() == ip)
            {
                listener.roster.clone()
            } else {
                if workers.is_none() {
                    *workers = rebuild_worker_port(directory, coordinator).await?;
                }
                if workers.is_none() {
                    let key = remote::device_key(directory)?;
                    let mut identity = coordinator.identity().clone();
                    identity.node_key = NodeKey(key.fingerprint()?);
                    let roster = roster_from_coordinator(coordinator);
                    let tls =
                        KeyedTransport::bind(Direct, identity, key, roster, SocketAddr::new(ip, 0))
                            .await?;
                    save_worker_port(directory, tls.local_address())?;
                    *workers = Some(WorkerPort::from_transport(tls));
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
                timeout(
                    EXCHANGE,
                    self.channel
                        .send_frame_bounded(&bytes, MAX_PAIRING_FRAME_BYTES)
                )
                .await,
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
    if !is_valid_lan_code_format(input) {
        return Err(invalid().into());
    }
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
        let tag = channel.receive_frame_bounded(MAX_PAIRING_TAG_BYTES).await?;
        verify(&key, "home", &home, &worker, &tag)?;
        channel
            .send_frame_bounded(
                proof(&key, "worker", &home, &worker).as_ref(),
                MAX_PAIRING_TAG_BYTES,
            )
            .await?;
        let bytes = channel
            .receive_frame_bounded(MAX_PAIRING_FRAME_BYTES)
            .await?;
        if let Ok(err) = serde_json::from_slice::<PairingWireError>(&bytes) {
            let message = match err.error.as_str() {
                "pairing_already_paired" => ALREADY_PAIRED_MSG,
                "pairing_self" => SELF_PAIR_MSG,
                _ => MISMATCH_MSG,
            };
            return Err(io::Error::other(message).into());
        }
        let offer: PairingOffer = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        if offer.home.identity.node_key.0 != home || offer.role != Role::Worker {
            return Err(io::Error::other(HOME_MISMATCH_MSG).into());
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
            Some(&"A".repeat(43)),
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
            "offer-1".to_owned(),
            address.ip(),
            orbist_protocol::cloud::Profile::Worker,
            None,
        );
        assert!(matches!(
            waiting.as_mut().await,
            DesktopOutcome::Ended {
                reason: OfferEnd::Expired,
                ..
            }
        ));
        assert!(tokio::net::TcpStream::connect(address).await.is_err());
        Ok(())
    }

    #[tokio::test]
    async fn four_slots_and_thirty_two_junk_attempts_end_offer() -> Result<(), RunError> {
        let dir = tempfile::tempdir()?;
        let tls =
            ensure_for_desktop(dir.path(), ([127, 0, 0, 1], 0).into(), Some("127.0.0.1")).await?;
        let address = tls.local_address();
        let key = hmac::Key::new(hmac::HMAC_SHA256, &[5; 16]);
        let expires = Instant::now() + Duration::from_secs(15);
        let server =
            tokio::spawn(async move { accept_proven(&tls, &key, expires, None, None).await });
        let worker_dir = dir.path().join("junk");
        let worker_key = remote::device_key(&worker_dir)?;
        let worker_fp = worker_key.fingerprint()?;
        let worker_tls = KeyedTransport::bind(
            Direct,
            remote::keyed(&worker_fp, "junk"),
            worker_key,
            Roster::default(),
            SocketAddr::from(([127, 0, 0, 1], 0)),
        )
        .await?;
        for batch in 0..(PAIRING_MAX_ATTEMPTS / PAIRING_CONCURRENT) {
            let mut conns = Vec::with_capacity(PAIRING_CONCURRENT);
            for _ in 0..PAIRING_CONCURRENT {
                let mut channel = worker_tls.dial_for_pairing(address).await?;
                drop(channel.receive_frame_bounded(MAX_PAIRING_TAG_BYTES).await);
                conns.push(channel);
            }
            assert_eq!(
                conns.len(),
                PAIRING_CONCURRENT,
                "batch {batch} filled all 4 slots"
            );
            for mut channel in conns {
                drop(
                    channel
                        .send_frame_bounded(&[0u8; 32], MAX_PAIRING_TAG_BYTES)
                        .await,
                );
            }
        }
        let outcome = server.await.map_err(io::Error::other)?;
        assert!(matches!(outcome, Err(OfferEnd::TooManyAttempts)));
        Ok(())
    }

    #[tokio::test]
    async fn large_and_partial_frames_are_rejected_on_pairing_exchange() -> Result<(), RunError> {
        let dir = tempfile::tempdir()?;
        let tls =
            ensure_for_desktop(dir.path(), ([127, 0, 0, 1], 0).into(), Some("127.0.0.1")).await?;
        let address = tls.local_address();
        let key = hmac::Key::new(hmac::HMAC_SHA256, &[3; 16]);
        let expires = Instant::now() + Duration::from_secs(5);
        let server = tokio::spawn(async move {
            let result = exchange(&tls, &key, expires, None, None).await;
            assert!(result.is_none());
            result
        });
        let worker_dir = dir.path().join("bad");
        let worker_key = remote::device_key(&worker_dir)?;
        let worker_fp = worker_key.fingerprint()?;
        let worker_tls = KeyedTransport::bind(
            Direct,
            remote::keyed(&worker_fp, "bad"),
            worker_key,
            Roster::default(),
            SocketAddr::from(([127, 0, 0, 1], 0)),
        )
        .await?;
        let mut channel = worker_tls.dial_for_pairing(address).await?;
        drop(channel.receive_frame_bounded(MAX_PAIRING_TAG_BYTES).await?);
        let oversize = vec![0u8; MAX_PAIRING_TAG_BYTES + 1];
        assert!(
            channel
                .send_frame_bounded(&oversize, MAX_PAIRING_TAG_BYTES)
                .await
                .is_err()
        );
        drop(
            channel
                .send_frame_bounded(&oversize, MAX_PAIRING_FRAME_BYTES)
                .await,
        );
        drop(channel);
        assert!(server.await.map_err(io::Error::other)?.is_none());
        Ok(())
    }
}
