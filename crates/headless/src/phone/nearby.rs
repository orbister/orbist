use std::net::{IpAddr, SocketAddr};

use mdns_sd::{IfKind, ServiceDaemon, ServiceInfo};
use orbist_mobile::VERSION;

use super::Door;

pub(crate) const SERVICE: &str = "_orbist._tcp.local.";
pub(crate) const WORKER: &str = "_orbist-worker._tcp.local.";
pub(crate) const HOME: &str = "_orbist-home._tcp.local.";
pub(crate) const HINT: usize = 16;

pub(crate) struct Announcement {
    daemon: ServiceDaemon,
    name: String,
}

impl Announcement {
    pub(crate) fn new(door: &Door) -> mdns_sd::Result<Self> {
        orbist_trace::skip!("Phone discovery publishes only the phone identity hint");
        let hint = door.pin.get(..HINT).unwrap_or(&door.pin);
        let instance = format!("orbist-{hint}");
        let addresses: Vec<_> = door.advertised.iter().map(SocketAddr::ip).collect();
        let info = ServiceInfo::new(
            SERVICE,
            &instance,
            &format!("{instance}.local."),
            addresses.as_slice(),
            door.address.port(),
            &[("v", VERSION), ("id", hint)][..],
        )?;
        Self::register(info, &addresses)
    }

    pub(crate) fn worker(node: &str, addresses: &[IpAddr]) -> mdns_sd::Result<Self> {
        orbist_trace::skip!(
            "Announces only the public TLS fingerprint while the worker awaits stdin"
        );
        let hint = node.get(..HINT).unwrap_or(node);
        let instance = format!("worker-{hint}");
        let info = ServiceInfo::new(
            WORKER,
            &instance,
            &format!("{instance}.local."),
            addresses,
            0,
            &[("node", node)][..],
        )?;
        Self::register(info, addresses)
    }

    pub(crate) fn home(node: &str, address: SocketAddr) -> mdns_sd::Result<Self> {
        orbist_trace::skip!(
            "Announces only the coordinator public node key and worker port as an untrusted hint"
        );
        let hint = node.get(..HINT).unwrap_or(node);
        let instance = format!("home-{hint}");
        let addresses = [address.ip()];
        let info = ServiceInfo::new(
            HOME,
            &instance,
            &format!("{instance}.local."),
            addresses.as_slice(),
            address.port(),
            &[("node", node)][..],
        )?;
        Self::register(info, &addresses)
    }

    fn register(info: ServiceInfo, addresses: &[IpAddr]) -> mdns_sd::Result<Self> {
        orbist_trace::skip!("Local mDNS registration is scoped to the announcement lifetime");
        let daemon = ServiceDaemon::new()?;
        if addresses.iter().all(IpAddr::is_loopback) {
            daemon.enable_interface(IfKind::LoopbackV4)?;
        }
        let name = info.get_fullname().to_owned();
        daemon.register(info)?;
        Ok(Self { daemon, name })
    }
}

impl Drop for Announcement {
    fn drop(&mut self) {
        orbist_trace::skip!("Cleanup during teardown cannot report an outcome");
        let gone = self
            .daemon
            .unregister(&self.name)
            .and_then(|_| self.daemon.shutdown().map(drop));
        if let Err(error) = gone {
            orbist_trace::err!("phone: cannot stop the nearby announcement: {error}");
        }
    }
}

pub(crate) fn discover_home(
    expected_node: &str,
    allow_loopback: bool,
    wait: std::time::Duration,
) -> Vec<SocketAddr> {
    orbist_trace::skip!("Untrusted mDNS lookup for coordinator address; TLS key pin verifies it");
    if !orbist_policy::pairing::is_valid_node_key(expected_node) {
        return Vec::new();
    }
    let Ok(daemon) = ServiceDaemon::new() else {
        return Vec::new();
    };
    if allow_loopback || cfg!(test) {
        drop(daemon.enable_interface(IfKind::LoopbackV4));
    }
    let Ok(receiver) = daemon.browse(HOME) else {
        drop(daemon.shutdown());
        return Vec::new();
    };
    let mut found = Vec::new();
    let deadline = std::time::Instant::now() + wait;
    while let Some(remaining) = deadline.checked_duration_since(std::time::Instant::now()) {
        let Ok(event) = receiver.recv_timeout(remaining) else {
            break;
        };
        if let mdns_sd::ServiceEvent::ServiceResolved(info) = event {
            if info.get_property_val_str("node") != Some(expected_node) {
                continue;
            }
            let port = info.get_port();
            if port == 0 {
                continue;
            }
            for ip in info.get_addresses_v4() {
                let candidate = SocketAddr::new(IpAddr::V4(ip), port);
                if !found.contains(&candidate) {
                    found.push(candidate);
                }
            }
        }
    }
    drop(daemon.stop_browse(HOME));
    drop(daemon.shutdown());
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_broadcast_is_a_discovery_hint_only() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let (mut home, _service) = crate::service::tests::open(dir.path());
        let worker = crate::desktop_key(&dir.path().join("worker"))?;
        let _announcement = Announcement::worker(&worker, &["127.0.0.1".parse()?])?;
        crate::settings::probe_discovery(&mut home);
        let found = home
            .discovered()
            .iter()
            .find(|peer| peer.fingerprint == worker);
        assert!(found.is_some_and(|peer| peer.transport == "LAN" && peer.id == worker));
        assert!(
            home.member_name(&orbist_protocol::NodeKey(worker))
                .is_none()
        );
        Ok(())
    }
}
