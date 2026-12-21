use anyhow::{Context, Result, anyhow, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};

pub(crate) fn token() -> Result<String> {
    let mut bytes = [0; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| anyhow!("random source unavailable"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    Ask(String),
    Revoke(String),
    Wake(String),
    NotifyOnReturn(String),
    Schedule {
        id: String,
        revision: u64,
        value: String,
    },
    Decision {
        id: String,
        revision: u64,
        reply: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    Pending,
    Applied,
    Refused(Refusal),
}

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    id: String,
    action: Action,
    status: Status,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Cache {
    history: Vec<String>,
    epoch: u64,
    actions: Vec<Entry>,
}

pub struct Outbox {
    workspace: String,
    device: String,
    _lock: File,
    path: PathBuf,
    binding: Vec<u8>,
    key: LessSafeKey,
    data: Cache,
}

fn valid_id(id: &str) -> bool {
    orbist_trace::skip!("Validates a private identity before storage or replay");
    id.len() <= 128 && !id.trim().is_empty() && !id.contains(char::is_control)
}

impl Outbox {
    pub fn open(dir: &Path, workspace: &str, device: &str, key: &[u8; 32]) -> Result<Self> {
        ensure!(valid_id(workspace) && valid_id(device), "invalid identity");
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("outbox.lock"))?;
        lock.try_lock().context("outbox already open")?;
        let path = dir.join("outbox.bin");
        let binding = serde_json::to_vec(&("orbist-outbox-v1", workspace, device))?;
        let key = LessSafeKey::new(
            UnboundKey::new(&AES_256_GCM, key).map_err(|_| anyhow!("invalid key"))?,
        );
        let data = match path.symlink_metadata() {
            Ok(meta) => {
                ensure!(meta.is_file(), "invalid outbox path");
                let mut bytes = fs::read(&path)?;
                let (nonce, ciphertext) =
                    bytes.split_at_mut_checked(12).context("truncated outbox")?;
                let nonce = Nonce::try_assume_unique_for_key(nonce)
                    .map_err(|_| anyhow!("invalid nonce"))?;
                let plaintext = key
                    .open_in_place(nonce, Aad::from(&binding), ciphertext)
                    .map_err(|_| anyhow!("outbox authentication failed"))?;
                serde_json::from_slice(plaintext)?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Cache::default(),
            Err(e) => return Err(e.into()),
        };
        Ok(Self {
            workspace: workspace.into(),
            device: device.into(),
            _lock: lock,
            path,
            binding,
            key,
            data,
        })
    }

    fn commit(&mut self, next: Cache) -> Result<()> {
        let mut bytes = serde_json::to_vec(&next)?;
        let mut nonce = [0; 12];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| anyhow!("random source unavailable"))?;
        self.key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(&self.binding),
                &mut bytes,
            )
            .map_err(|_| anyhow!("outbox encryption failed"))?;
        let directory = self.path.parent().context("missing directory")?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        file.write_all(&nonce)?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        file.persist(&self.path)?;
        self.data = next;
        #[cfg(unix)]
        File::open(directory)?.sync_all()?;
        Ok(())
    }

    pub fn cache(&mut self, history: Vec<String>) -> Result<()> {
        self.commit(Cache {
            history,
            epoch: self.data.epoch,
            actions: self.data.actions.clone(),
        })
    }

    #[must_use]
    pub fn history(&self) -> &[String] {
        &self.data.history
    }

    pub fn queue(&mut self, id: &str, action: Action) -> Result<()> {
        ensure!(valid_id(id), "invalid request id");
        ensure!(action.valid(), "invalid action");
        if let Some(old) = self.data.actions.iter().find(|entry| entry.id == id) {
            ensure!(old.action == action, "changed submission");
            return Ok(());
        }
        let mut next = self.data.clone();
        next.actions.push(Entry {
            id: id.into(),
            action,
            status: Status::Pending,
        });
        self.commit(next)
    }

    #[must_use]
    pub fn status(&self, id: &str) -> Option<Status> {
        self.data
            .actions
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| entry.status)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refusal {
    Expired,
    Superseded,
    Unauthorized,
    Changed,
    WakeUnavailable,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Grants {
    pub read_only: bool,
    pub manage_devices: bool,
    pub approve_role: Option<String>,
    #[serde(default)]
    pub approve_any: bool,
}

impl Action {
    fn valid(&self) -> bool {
        orbist_trace::skip!("Checks private offline actions before queue and replay");
        let text = |s: &str| !s.trim().is_empty() && s.len() <= 16384;
        match self {
            Self::Revoke(id) | Self::Wake(id) | Self::NotifyOnReturn(id) => valid_id(id),
            Self::Ask(message) => !message.trim().is_empty() && crate::fits_composer(message),
            Self::Schedule { id, value, .. } => valid_id(id) && text(value),
            Self::Decision { id, reply, .. } => valid_id(id) && text(reply),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Authority {
    workspace: String,
    epoch: u64,
    members: BTreeMap<String, Grants>,
    revoked: BTreeSet<String>,
    wake: BTreeSet<String>,
    alerts: BTreeMap<String, BTreeSet<String>>,
    challenges: BTreeMap<String, Challenge>,
    decisions: BTreeMap<String, (u64, u64)>,
    schedules: BTreeMap<String, (u64, String)>,
    receipts: Vec<(String, Entry)>,
}

fn update_schedule(
    (current, text): &mut (u64, String),
    revision: u64,
    value: &str,
) -> Result<(), Refusal> {
    orbist_trace::skip!("Changes the revision and private schedule together before persistence");
    if *current != revision {
        return Err(Refusal::Superseded);
    }
    *current = current.checked_add(1).ok_or(Refusal::Superseded)?;
    value.clone_into(text);
    Ok(())
}

fn consume_decision(
    (current, expires): &mut (u64, u64),
    revision: u64,
    now: u64,
) -> Result<(), Refusal> {
    orbist_trace::skip!("Consumes an exact, current reply once before recording its receipt");
    if *current != revision || *expires == 0 {
        return Err(Refusal::Superseded);
    }
    if now >= *expires {
        return Err(Refusal::Expired);
    }
    *expires = 0;
    Ok(())
}

impl Entry {
    fn ready_for(&self, revoking: bool) -> bool {
        orbist_trace::skip!("Selects pending revocations before any other offline writes");
        self.status == Status::Pending && matches!(self.action, Action::Revoke(_)) == revoking
    }

    fn replay_status(
        &self,
        device: &str,
        grants: Option<&Grants>,
        receipts: &[(String, Self)],
    ) -> Option<Status> {
        orbist_trace::skip!("Checks live permissions before deduplicating offline submissions");
        if grants.is_none_or(|grant| grant.read_only) {
            return Some(Status::Refused(Refusal::Unauthorized));
        }
        let (_, old) = receipts
            .iter()
            .find(|(owner, e)| owner == device && e.id == self.id)?;
        Some(if old.action == self.action {
            old.status
        } else {
            Status::Refused(Refusal::Changed)
        })
    }
}

impl Authority {
    pub fn new(workspace: &str, epoch: u64) -> Result<Self> {
        ensure!(valid_id(workspace), "invalid workspace");
        Ok(Self {
            workspace: workspace.into(),
            epoch,
            members: BTreeMap::new(),
            revoked: BTreeSet::new(),
            wake: BTreeSet::new(),
            alerts: BTreeMap::new(),
            challenges: BTreeMap::new(),
            decisions: BTreeMap::new(),
            schedules: BTreeMap::new(),
            receipts: Vec::new(),
        })
    }

    #[must_use]
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn promote(&mut self, epoch: u64) -> Result<()> {
        ensure!(epoch > self.epoch, "stale authority");
        self.epoch = epoch;
        Ok(())
    }

    pub fn enroll(&mut self, device: &str, grants: Grants) -> Result<()> {
        ensure!(
            valid_id(device)
                && !self.members.contains_key(device)
                && !self.revoked.contains(device),
            "invalid enrollment"
        );
        self.members.insert(device.into(), grants);
        Ok(())
    }

    pub fn schedule(&mut self, id: &str, revision: u64, value: &str) -> Result<()> {
        ensure!(
            valid_id(id)
                && self
                    .schedules
                    .get(id)
                    .is_none_or(|(old, _)| revision > *old),
            "invalid schedule revision"
        );
        self.schedules.insert(id.into(), (revision, value.into()));
        Ok(())
    }

    #[must_use]
    pub fn schedule_value(&self, id: &str) -> Option<&str> {
        self.schedules.get(id).map(|(_, value)| value.as_str())
    }

    pub fn decision(&mut self, id: &str, revision: u64, expires: u64) -> Result<()> {
        ensure!(
            valid_id(id)
                && self
                    .decisions
                    .get(id)
                    .is_none_or(|(old, _)| revision > *old),
            "invalid decision revision"
        );
        self.decisions.insert(id.into(), (revision, expires));
        Ok(())
    }

    pub fn applied(&self) -> impl Iterator<Item = (&str, &Action)> {
        self.receipts
            .iter()
            .filter(|(_, e)| e.status == Status::Applied)
            .map(|(device, e)| (device.as_str(), &e.action))
    }

    pub fn replay(
        &mut self,
        phones: &mut [&mut Outbox],
        epoch: u64,
        now: u64,
        persist: impl FnOnce(&Self) -> Result<()>,
    ) -> Result<()> {
        orbist_trace::skip!("Commits all phone receipts to the authority before updating outboxes");
        ensure!(self.epoch == epoch, "stale authority");
        let mut next = self.clone();
        let mut updates = Vec::new();
        for phone in phones.iter() {
            ensure!(
                phone.workspace == self.workspace && phone.data.epoch <= epoch,
                "wrong workspace or stale authority"
            );
            let mut data = phone.data.clone();
            data.epoch = epoch;
            updates.push(data);
        }
        for revoking in [true, false] {
            for (phone, data) in phones.iter().zip(&mut updates) {
                for entry in &mut data.actions {
                    if entry.ready_for(revoking) {
                        next.receive(&phone.device, entry, now);
                    }
                }
            }
        }
        persist(&next)?;
        *self = next;
        for (phone, data) in phones.iter_mut().zip(updates) {
            phone.commit(data)?;
        }
        Ok(())
    }

    fn receive(&mut self, device: &str, entry: &mut Entry, now: u64) {
        orbist_trace::skip!("Replays privately and records the final receipt in the same batch");
        if let Some(status) = entry.replay_status(device, self.members.get(device), &self.receipts)
        {
            entry.status = status;
            return;
        }
        entry.status = match self.apply(device, &entry.action, now) {
            Ok(()) => Status::Applied,
            Err(reason) => Status::Refused(reason),
        };
        self.receipts.push((device.into(), entry.clone()));
    }

    fn apply(&mut self, device: &str, action: &Action, now: u64) -> Result<(), Refusal> {
        orbist_trace::skip!("Applies one authorized action without disclosing its content");
        match action {
            Action::Ask(_) => (),
            Action::Revoke(target) => {
                if !self.members[device].manage_devices || !self.members.contains_key(target) {
                    return Err(Refusal::Unauthorized);
                }
                self.revoke(target);
            }
            Action::Wake(host) => {
                if !self.members[device].manage_devices {
                    return Err(Refusal::Unauthorized);
                }
                if !self.wake.contains(host) {
                    return Err(Refusal::WakeUnavailable);
                }
            }
            Action::NotifyOnReturn(host) => {
                self.alerts
                    .entry(host.clone())
                    .or_default()
                    .insert(device.into());
            }
            Action::Schedule {
                id,
                revision,
                value,
            } => {
                let schedule = self.schedules.get_mut(id).ok_or(Refusal::Superseded)?;
                update_schedule(schedule, *revision, value)?;
            }
            Action::Decision { id, revision, .. } => {
                let decision = self.decisions.get_mut(id).ok_or(Refusal::Superseded)?;
                consume_decision(decision, *revision, now)?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Challenge {
    nonce: String,
    pub public_key: String,
    pub workspace: String,
    pub target: String,
    pub role: String,
    pub expires: u64,
}

impl Challenge {
    fn authorize(
        &self,
        grants: &Grants,
        issued: Option<&Self>,
        confirmed: bool,
        now: u64,
    ) -> Result<(), &'static str> {
        orbist_trace::skip!("Checks current grants and the exact pending private challenge");
        if !confirmed
            || grants.read_only
            || !(grants.approve_any || grants.approve_role.as_ref() == Some(&self.role))
        {
            return Err("device approval unavailable");
        }
        if issued != Some(self) {
            return Err("changed or spent challenge");
        }
        if now >= self.expires {
            return Err("expired challenge");
        }
        Ok(())
    }
}

impl Authority {
    pub fn revoke(&mut self, device: &str) {
        self.members.remove(device);
        self.revoked.insert(device.into());
        for subscribers in self.alerts.values_mut() {
            subscribers.remove(device);
        }
    }

    pub fn set_wake_supported(&mut self, host: &str, supported: bool) -> Result<()> {
        ensure!(valid_id(host), "invalid host");
        if supported {
            self.wake.insert(host.into());
        } else {
            self.wake.remove(host);
        }
        Ok(())
    }

    pub fn return_alerts(&mut self, host: &str) -> Vec<String> {
        self.alerts
            .remove(host)
            .unwrap_or_default()
            .into_iter()
            .collect()
    }

    pub fn challenge(
        &mut self,
        public_key: &str,
        role: &str,
        target: &str,
        expires: u64,
    ) -> Result<Challenge> {
        ensure!(
            valid_id(public_key) && valid_id(role) && valid_id(target),
            "invalid device challenge"
        );
        let request = Challenge {
            nonce: token()?,
            public_key: public_key.into(),
            workspace: self.workspace.clone(),
            target: target.into(),
            role: role.into(),
            expires,
        };
        self.challenges
            .insert(request.nonce.clone(), request.clone());
        Ok(request)
    }

    pub fn approve(
        &mut self,
        device: &str,
        request: &Challenge,
        confirmed: bool,
        now: u64,
    ) -> Result<()> {
        orbist_trace::skip!("Spends the approved nonce before returning to the key wrapper");
        let grants = self.members.get(device).context("unknown device")?;
        request
            .authorize(grants, self.challenges.get(&request.nonce), confirmed, now)
            .map_err(anyhow::Error::msg)?;
        self.challenges.remove(&request.nonce);
        Ok(())
    }
}

impl Authority {
    pub fn approve_with<T>(
        &mut self,
        device: &str,
        request: &Challenge,
        confirmed: bool,
        now: u64,
        wrap: impl FnOnce(&Challenge) -> Result<T>,
    ) -> Result<T> {
        let mut next = self.clone();
        next.approve(device, request, confirmed, now)?;
        let wrapped = wrap(request)?;
        *self = next;
        Ok(wrapped)
    }

    pub fn set_grants(&mut self, device: &str, grants: Grants) -> Result<()> {
        *self.members.get_mut(device).context("unknown device")? = grants;
        Ok(())
    }

    pub fn pending(&self) -> impl Iterator<Item = &Challenge> {
        self.challenges.values()
    }

    pub(crate) fn enrolled(&self, device: &str) -> bool {
        self.members.contains_key(device)
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;

    #[kani::proof]
    #[kani::unwind(4)]
    fn valid_id__ascii_controls_and_whitespace_never_identify_devices() {
        let byte = kani::any::<u8>() & 127;
        let bytes = [byte];
        let id = std::str::from_utf8(&bytes).unwrap();
        assert_eq!(super::valid_id(id), (33..=126).contains(&byte));
    }

    fn sample() -> &'static str {
        match kani::any::<u8>() {
            0 => "",
            1 => " ",
            2 => "\n",
            _ => "x",
        }
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn action_valid__asks_require_visible_content() {
        let text = sample();
        let action = Action::Ask(text.into());
        assert_eq!(action.valid(), text == "x");
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn action_valid__approval_requires_visible_content() {
        let text = sample();
        let action = Action::Decision {
            id: "i".into(),
            revision: kani::any(),
            reply: text.into(),
        };
        assert_eq!(action.valid(), text == "x");
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn action_valid__schedule_requires_visible_content() {
        let text = sample();
        let action = Action::Schedule {
            id: "i".into(),
            revision: kani::any(),
            value: text.into(),
        };
        assert_eq!(action.valid(), text == "x");
    }

    #[kani::proof]
    fn consume_decision__revision_expiry_and_single_use() {
        let initial: (u64, u64) = kani::any();
        let mut decision = initial;
        let revision = kani::any();
        let now = kani::any();
        let outcome = super::consume_decision(&mut decision, revision, now);
        if revision != initial.0 || initial.1 == 0 {
            assert_eq!(outcome, Err(Refusal::Superseded));
        } else if now >= initial.1 {
            assert_eq!(outcome, Err(Refusal::Expired));
        } else {
            assert_eq!(outcome, Ok(()));
            assert_eq!(decision, (initial.0, 0));
            assert_eq!(
                super::consume_decision(&mut decision, revision, now),
                Err(Refusal::Superseded)
            );
        }
        if outcome.is_err() {
            assert_eq!(decision, initial);
        }
        kani::cover!(outcome.is_ok() && revision == u64::MAX);
        kani::cover!(outcome == Err(Refusal::Expired) && now == initial.1);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn update_schedule__stale_and_exhausted_revisions_are_atomic() {
        let current: u64 = kani::any();
        let mut schedule = (current, "a".to_string());
        let revision = kani::any();
        let result = super::update_schedule(&mut schedule, revision, "b");
        if revision == current && current != u64::MAX {
            assert_eq!(result, Ok(()));
            assert_eq!(schedule.0, current + 1);
            assert_eq!(schedule.1, "b");
            assert_eq!(
                super::update_schedule(&mut schedule, revision, "c"),
                Err(Refusal::Superseded)
            );
            assert_eq!(schedule.1, "b");
        } else {
            assert_eq!(result, Err(Refusal::Superseded));
            assert_eq!(schedule.0, current);
            assert_eq!(schedule.1, "a");
        }
        kani::cover!(current == u64::MAX && current == revision);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn entry_ready_for__revocations_precede_writes_and_settled_entries_stay_terminal() {
        let revoke = kani::any();
        let status = match kani::any::<u8>() {
            0 => Status::Applied,
            1 => Status::Refused(Refusal::Expired),
            _ => Status::Pending,
        };
        let action = if revoke {
            Action::Revoke("d".into())
        } else {
            Action::Ask("q".into())
        };
        let entry = Entry {
            id: "i".into(),
            action,
            status,
        };
        assert_eq!(entry.ready_for(true), status == Status::Pending && revoke);
        assert_eq!(entry.ready_for(false), status == Status::Pending && !revoke);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn entry_replay_status__live_writer_exact_request_and_receipt_owner() {
        let enrolled = kani::any::<bool>();
        let read_only = kani::any();
        let grants = Grants {
            read_only,
            ..Grants::default()
        };
        let same_owner = kani::any();
        let same_request = kani::any();
        let unchanged = kani::any();
        let prior = if kani::any() {
            Status::Applied
        } else {
            Status::Refused(Refusal::Superseded)
        };
        let old = Entry {
            id: "i".into(),
            action: Action::Ask("a".into()),
            status: prior,
        };
        let entry = Entry {
            id: if same_request { "i" } else { "j" }.into(),
            action: Action::Ask(if unchanged { "a" } else { "b" }.into()),
            status: Status::Pending,
        };
        let receipts = [("d".into(), old)];
        let result = entry.replay_status(
            if same_owner { "d" } else { "e" },
            enrolled.then_some(&grants),
            &receipts,
        );
        if !enrolled || read_only {
            assert_eq!(result, Some(Status::Refused(Refusal::Unauthorized)));
        } else if !(same_request && same_owner) {
            assert_eq!(result, None);
        } else if unchanged {
            assert_eq!(result, Some(prior));
        } else {
            assert_eq!(result, Some(Status::Refused(Refusal::Changed)));
        }
        kani::cover!(same_request && same_owner && unchanged && !enrolled);
        kani::cover!(result == Some(Status::Applied));
    }

    fn challenge(expires: u64) -> Challenge {
        Challenge {
            nonce: "n".into(),
            public_key: "k".into(),
            workspace: "w".into(),
            target: "t".into(),
            role: "r".into(),
            expires,
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn challenge_authorize__requires_live_permission_confirmation_and_expiry() {
        let role = kani::any::<u8>();
        let grants = Grants {
            read_only: kani::any(),
            manage_devices: kani::any(),
            approve_any: kani::any(),
            approve_role: match role {
                0 => None,
                1 => Some("r".into()),
                _ => Some("s".into()),
            },
        };
        let request = challenge(kani::any());
        let confirmed = kani::any();
        let now = kani::any();
        let result = request.authorize(&grants, Some(&request), confirmed, now);
        assert_eq!(
            result.is_ok(),
            confirmed
                && !grants.read_only
                && (grants.approve_any || role == 1)
                && now < request.expires
        );
        kani::cover!(result.is_ok() && !grants.approve_any);
        kani::cover!(now == request.expires && result.is_err());
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn challenge_authorize__rejects_spent_or_changed_binding() {
        let grants = Grants {
            approve_any: true,
            ..Grants::default()
        };
        let request = challenge(2);
        let mut stored = challenge(2);
        let field = kani::any::<u8>();
        match field {
            0 => stored.nonce.clear(),
            1 => stored.public_key.clear(),
            2 => stored.workspace.clear(),
            3 => stored.target.clear(),
            4 => stored.role.clear(),
            5 => stored.expires = 3,
            _ => (),
        }
        let issued = (field < 6).then_some(&stored);
        assert!(request.authorize(&grants, issued, true, 1).is_err());
    }
}
