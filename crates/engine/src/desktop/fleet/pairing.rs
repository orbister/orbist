use std::fmt::Write as _;

use orbist_fleet::{Coordinator, Liveness, ReplicaError};
use orbist_protocol::{
    NodeKey, Role, Timestamp,
    cloud::Profile,
    fleet::{PairingStatus, PairingView},
};
use serde::{Deserialize, Serialize};

use crate::journal;

const PAIRING_KEY: &str = "desktop/pairing";
const OFFER_TTL_MS: u64 = 5 * 60 * 1_000;
const WORDS: [&str; 16] = [
    "amber", "brisk", "cedar", "comet", "dune", "fern", "harbor", "lumen", "misty", "orbit",
    "otter", "pine", "quiet", "signal", "solar", "void",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PairingRecord {
    offer_id: [u8; 32],
    offer_hex: String,
    device_name: String,
    profile: Profile,
    expires_at_ms: u64,
    compare_phrase: String,
    revoked: bool,
    paired_node: Option<NodeKey>,
    #[serde(default)]
    token_file: Option<String>,
    #[serde(default)]
    target_address: Option<String>,
    #[serde(default)]
    too_many_attempts: bool,
    #[serde(default)]
    last_error: Option<String>,
}

#[must_use]
pub fn is_valid_node_key(raw: &str) -> bool {
    orbist_trace::skip!("Pure node key syntax validation without tracing key material");
    orbist_policy::pairing::is_valid_node_key(raw)
}

fn hex_of(bytes: &[u8]) -> String {
    orbist_trace::skip!("Pure hex encoder for offer identifiers");
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}").ok();
        out
    })
}

fn phrase_for(id: &[u8; 32]) -> String {
    orbist_trace::skip!("Pure deterministic pairing phrase derivation from public offer id");
    let first = WORDS[usize::from(id[0]) % WORDS.len()];
    let second = WORDS[usize::from(id[1]) % WORDS.len()];
    format!("{first} {second}")
}

fn role_for(profile: Profile) -> Role {
    orbist_trace::skip!("Pure profile to fleet role mapping");
    match profile {
        Profile::Personal | Profile::Worker | Profile::Restricted => Role::Worker,
    }
}

pub fn scrub_legacy_command(home: &mut Coordinator) -> Result<(), ReplicaError> {
    let Some(mut record) = journal::get::<serde_json::Value>(home, PAIRING_KEY)? else {
        return Ok(());
    };
    if record
        .as_object_mut()
        .and_then(|object| object.remove("join_command"))
        .is_some()
    {
        super::commit(home, journal::put(PAIRING_KEY.to_owned(), &record)?)?;
        orbist_trace::event!("pairing.legacy_command_removed");
    }
    Ok(())
}

fn remove_token_file(path: Option<&str>) {
    orbist_trace::skip!("Removes a temporary pairing offer file on cancel or revoke");
    if let Some(path) = path {
        drop(std::fs::remove_file(path));
    }
}

pub fn authorize_with_transport(
    home: &mut Coordinator,
    name: &str,
    profile: Profile,
    target_address: Option<&str>,
    fingerprint: Option<&str>,
    now_ms: u64,
) -> Result<(PairingView, orbist_protocol::PairingOffer), String> {
    let device_name = name.trim();
    if device_name.is_empty() {
        return Err("pairing_name_required".to_owned());
    }
    if fingerprint.is_some_and(|fp| !is_valid_node_key(fp)) {
        return Err("pairing_invalid_fingerprint".to_owned());
    }
    if let Some(existing) = journal::get::<PairingRecord>(home, PAIRING_KEY).map_err(super::text)? {
        if home.offer_used_by(&existing.offer_id).is_none() {
            home.revoke_offer(&existing.offer_id).ok();
        }
        remove_token_file(existing.token_file.as_deref());
    }
    let expires_at_ms = now_ms.saturating_add(OFFER_TTL_MS);
    let pin = fingerprint.map(|fp| NodeKey(fp.to_owned()));
    let offer = home
        .issue_offer_to(
            device_name,
            role_for(profile),
            Timestamp(expires_at_ms),
            pin,
        )
        .map_err(super::text)?;
    let offer_hex = hex_of(&offer.offer_id);
    let compare_phrase = phrase_for(&offer.offer_id);
    let record = PairingRecord {
        offer_id: offer.offer_id,
        offer_hex: offer_hex.clone(),
        device_name: device_name.to_owned(),
        profile,
        expires_at_ms,
        compare_phrase: compare_phrase.clone(),
        revoked: false,
        paired_node: None,
        token_file: None,
        target_address: target_address
            .map(str::trim)
            .filter(|addr| !addr.is_empty())
            .map(str::to_owned),
        too_many_attempts: false,
        last_error: None,
    };
    super::commit(
        home,
        journal::put(PAIRING_KEY.to_owned(), &record).map_err(super::text)?,
    )
    .map_err(super::text)?;
    orbist_trace::event!(
        "fleet.device_authorized",
        "pinned": fingerprint.is_some()
    );
    Ok((
        PairingView {
            offer_id: offer_hex,
            device_name: device_name.to_owned(),
            profile,
            status: PairingStatus::Waiting,
            expires_at_ms,
            join_command: String::new(),
            join_code: None,
            compare_phrase,
            progress: format!("Waiting for {device_name}"),
            last_error: None,
        },
        offer,
    ))
}

pub fn mark_too_many_attempts(home: &mut Coordinator, offer_id: &str) -> Result<(), ReplicaError> {
    let Some(mut record) = journal::get::<PairingRecord>(home, PAIRING_KEY)? else {
        return Ok(());
    };
    if record.offer_hex != offer_id {
        return Ok(());
    }
    let _ = home.revoke_offer(&record.offer_id).ok();
    remove_token_file(record.token_file.take().as_deref());
    record.too_many_attempts = true;
    record.last_error = Some("pairing_too_many_attempts".to_owned());
    super::commit(home, journal::put(PAIRING_KEY.to_owned(), &record)?)?;
    orbist_trace::event!("fleet.pairing_too_many_attempts");
    Ok(())
}

pub fn note_mismatch(home: &mut Coordinator, offer_id: &str) -> Result<(), ReplicaError> {
    let Some(mut record) = journal::get::<PairingRecord>(home, PAIRING_KEY)? else {
        return Ok(());
    };
    if record.offer_hex != offer_id || record.revoked || record.too_many_attempts {
        return Ok(());
    }
    record.last_error = Some("pairing_fingerprint_mismatch".to_owned());
    super::commit(home, journal::put(PAIRING_KEY.to_owned(), &record)?)?;
    orbist_trace::event!("fleet.pairing_fingerprint_mismatch");
    Ok(())
}

pub fn cancel(home: &mut Coordinator, offer_id: &str) -> Result<(), String> {
    let Some(mut record) = journal::get::<PairingRecord>(home, PAIRING_KEY).map_err(super::text)?
    else {
        return Ok(());
    };
    if offer_id.is_empty() {
        let still_open = !record.revoked
            && !record.too_many_attempts
            && record.paired_node.is_none()
            && home.offer_used_by(&record.offer_id).is_none();
        if !still_open {
            return Ok(());
        }
    } else if record.offer_hex != offer_id {
        return Err("pairing_offer_inactive".to_owned());
    }
    let _ = home.revoke_offer(&record.offer_id).ok();
    remove_token_file(record.token_file.take().as_deref());
    orbist_trace::event!("fleet.pairing_cancelled");
    super::commit(home, journal::delete(PAIRING_KEY.to_owned())).map_err(super::text)
}

pub fn revoke(home: &mut Coordinator, target: &str) -> Result<(), String> {
    let mut record = journal::get::<PairingRecord>(home, PAIRING_KEY).map_err(super::text)?;
    if let Some(node) = super::resolve_member(home, target).or_else(|| {
        record
            .as_ref()
            .and_then(|rec| home.offer_used_by(&rec.offer_id).cloned())
    }) {
        home.revoke(&node)
            .map_err(|refusal| format!("{refusal:?}"))?;
    } else if let Some(rec) = &record {
        let _ = home.revoke_offer(&rec.offer_id).ok();
    }
    if let Some(ref mut rec) = record {
        remove_token_file(rec.token_file.take().as_deref());
        rec.revoked = true;
        super::commit(
            home,
            journal::put(PAIRING_KEY.to_owned(), rec).map_err(super::text)?,
        )
        .map_err(super::text)?;
    }
    orbist_trace::event!("fleet.pairing_revoked");
    Ok(())
}

pub fn view(home: &Coordinator, now_ms: u64) -> Result<Option<PairingView>, ReplicaError> {
    orbist_trace::skip!("Read-only projection of active pairing offer state");
    let Some(record) = journal::get::<PairingRecord>(home, PAIRING_KEY)? else {
        return Ok(None);
    };
    let paired_node = record
        .paired_node
        .as_ref()
        .or_else(|| home.offer_used_by(&record.offer_id));
    let (status, progress) = if record.revoked
        || paired_node
            .and_then(|node| home.status(node, Timestamp(now_ms)))
            .is_some_and(|status| status.liveness == Liveness::Revoked)
    {
        (PairingStatus::Revoked, "Access revoked".to_owned())
    } else if record.too_many_attempts {
        (
            PairingStatus::TooManyAttempts,
            "pairing_too_many_attempts".to_owned(),
        )
    } else if paired_node.is_some() {
        (
            PairingStatus::Paired,
            format!("Paired and verified ({})", record.device_name),
        )
    } else if now_ms >= record.expires_at_ms {
        (PairingStatus::Expired, "Pairing code expired".to_owned())
    } else {
        (
            PairingStatus::Waiting,
            format!("Waiting for {}", record.device_name),
        )
    };
    Ok(Some(PairingView {
        offer_id: record.offer_hex,
        device_name: record.device_name,
        profile: record.profile,
        status,
        expires_at_ms: record.expires_at_ms,
        join_command: String::new(),
        join_code: None,
        compare_phrase: record.compare_phrase,
        progress,
        last_error: record.last_error,
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn saved_pairing_never_restores_a_command_or_code() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let store = orbist_store::Store::open(&dir.path().join("home.redb"))?;
        let identity = orbist_protocol::PeerIdentity {
            node_key: NodeKey("home".into()),
            tailnet_id: orbist_protocol::TailnetId("local".into()),
            device_name: "home".into(),
        };
        let mut home = Coordinator::restore(identity, ([127, 0, 0, 1], 4100).into(), store)?;
        let (view, _) = authorize_with_transport(
            &mut home,
            "worker",
            Profile::Worker,
            Some("127.0.0.1"),
            None,
            1,
        )?;
        assert!(
            authorize_with_transport(
                &mut home,
                "worker",
                Profile::Worker,
                Some("127.0.0.1"),
                Some("orbist-1234._orbist._tcp.local."),
                1,
            )
            .is_err()
        );
        let mut record = journal::get::<serde_json::Value>(&home, PAIRING_KEY)?.unwrap();
        assert!(record.get("join_command").is_none());
        record["join_command"] = "orbist worker --join L.legacy-secret".into();
        super::super::commit(&mut home, journal::put(PAIRING_KEY.into(), &record)?)?;
        scrub_legacy_command(&mut home)?;
        let clean = journal::get::<serde_json::Value>(&home, PAIRING_KEY)?.unwrap();
        assert!(!clean.to_string().contains("legacy-secret"));
        for now in [1, view.expires_at_ms] {
            let projected = super::view(&home, now)?.unwrap();
            assert!(projected.join_command.is_empty() && projected.join_code.is_none());
        }
        Ok(())
    }

    #[test]
    fn rejects_mdns_names_as_node_keys() {
        assert!(!is_valid_node_key("orbist-1234._orbist._tcp.local."));
        assert!(!is_valid_node_key("builder.local"));
        assert!(!is_valid_node_key("builder.local."));
        assert!(!is_valid_node_key("short"));
        assert!(!is_valid_node_key("key with spaces"));
        assert!(!is_valid_node_key("0123456789abcdef0123456789abcdef"));
        assert!(!is_valid_node_key("node-builder-linux"));
        assert!(!is_valid_node_key(&"B".repeat(43)));
        let key = "A".repeat(43);
        assert!(is_valid_node_key(&key));
        assert!(!is_valid_node_key(&format!(" {key}")));
        assert!(!is_valid_node_key(&format!("{key}=")));
    }

    #[test]
    fn too_many_attempts_mismatch_and_empty_cancel_preserve_safety()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let store = orbist_store::Store::open(&dir.path().join("home.redb"))?;
        let identity = orbist_protocol::PeerIdentity {
            node_key: NodeKey("home".into()),
            tailnet_id: orbist_protocol::TailnetId("local".into()),
            device_name: "home".into(),
        };
        let mut home = Coordinator::restore(identity, ([127, 0, 0, 1], 4100).into(), store)?;
        let (view, _) = authorize_with_transport(
            &mut home,
            "worker",
            Profile::Worker,
            Some("127.0.0.1"),
            Some(&"A".repeat(43)),
            10,
        )?;
        note_mismatch(&mut home, &view.offer_id)?;
        let noted = super::view(&home, 11)?.unwrap();
        assert_eq!(noted.status, PairingStatus::Waiting);
        assert_eq!(
            noted.last_error.as_deref(),
            Some("pairing_fingerprint_mismatch")
        );

        mark_too_many_attempts(&mut home, &view.offer_id)?;
        let ended = super::view(&home, 12)?.unwrap();
        assert_eq!(ended.status, PairingStatus::TooManyAttempts);
        assert_eq!(
            ended.last_error.as_deref(),
            Some("pairing_too_many_attempts")
        );

        cancel(&mut home, "")?;
        assert!(super::view(&home, 13)?.is_some());
        Ok(())
    }
}
