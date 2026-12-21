use crate::{Id, Reason, check};
use hmac::{Hmac, KeyInit, Mac};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use sha2::Sha256;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Resource {
    Workspaces,
    Computers,
    Phones,
    Storage,
    Webhooks,
}
impl Resource {
    pub const SLOTS: [Self; 3] = [Self::Workspaces, Self::Computers, Self::Phones];
    pub const ALL: [Self; 5] = [
        Self::Workspaces,
        Self::Computers,
        Self::Phones,
        Self::Storage,
        Self::Webhooks,
    ];
    #[must_use]
    pub fn limit(self) -> u64 {
        match self {
            Self::Workspaces => 3,
            Self::Computers => 10,
            Self::Phones => 2,
            Self::Storage => 100_000_000,
            Self::Webhooks => 1000,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Month(u32);
impl Month {
    #[must_use]
    pub fn raw(self) -> u32 {
        self.0
    }
    #[must_use]
    pub fn from_raw(raw: u32) -> Self {
        Self(raw)
    }
    pub fn new(year: u16, month: u8) -> Result<Self, Reason> {
        if !(1..=12).contains(&month) {
            return Err(Reason::Invalid);
        }
        Ok(Self(u32::from(year) * 12 + u32::from(month)))
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    List(Resource),
    Prune,
    Wait,
}
#[derive(Clone, Debug)]
pub struct Usage {
    pub resource: Resource,
    pub used: u64,
    pub limit: u64,
    pub reset: Option<Month>,
    pub action: Action,
}
impl Usage {
    fn check_month(&self, month: Month) -> Result<(), Reason> {
        orbist_trace::skip!("Checks the month after webhook deduplication");
        let next = month.0.checked_add(1).ok_or(Reason::Invalid)?;
        if let Some(reset) = self.reset {
            if next < reset.0 {
                return Err(Reason::Stale);
            }
            if month.0 < reset.0 && self.used >= self.limit {
                return Err(Reason::Full(Resource::Webhooks));
            }
        }
        Ok(())
    }
    fn check_slots(&self) -> Result<(), Reason> {
        orbist_trace::skip!("Checks distinct devices after membership insertion");
        if self.used > self.limit {
            return Err(Reason::Full(self.resource));
        }
        Ok(())
    }
    fn check_storage(&self, size: u64) -> Result<(), Reason> {
        orbist_trace::skip!("Checks new copy size before the ledger transaction commits");
        if self
            .used
            .checked_add(size)
            .is_none_or(|total| total > self.limit)
        {
            return Err(Reason::Full(self.resource));
        }
        Ok(())
    }

    pub(crate) fn empty(resource: Resource) -> Self {
        Self {
            resource,
            limit: resource.limit(),
            used: 0,
            reset: None,
            action: match resource {
                Resource::Storage => Action::Prune,
                Resource::Webhooks => Action::Wait,
                _ => Action::List(resource),
            },
        }
    }
}
pub struct Ledger(Connection);
pub type Message = (Id, Id, Vec<u8>);
impl Ledger {
    pub fn memory() -> Result<Self, Reason> {
        Self::init(Connection::open_in_memory()?)
    }
    pub fn open(path: &Path) -> Result<Self, Reason> {
        Self::init(Connection::open(path)?)
    }
    fn init(db: Connection) -> Result<Self, Reason> {
        let version: u32 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > 1 {
            return Err(Reason::Incompatible);
        }
        db.execute_batch("BEGIN IMMEDIATE;
 CREATE TABLE IF NOT EXISTS membership(resource INTEGER,device INTEGER,workspace INTEGER,PRIMARY KEY(resource,device,workspace));
 CREATE TABLE IF NOT EXISTS copies(id INTEGER PRIMARY KEY,size INTEGER);
 CREATE TABLE IF NOT EXISTS inbox(origin INTEGER,id INTEGER,month INTEGER,payload BLOB,outcome BLOB,PRIMARY KEY(origin,id));
 PRAGMA user_version=1; COMMIT;")?;
        Ok(Self(db))
    }
    fn lock(&self) -> Result<Transaction<'_>, Reason> {
        Ok(Transaction::new_unchecked(
            &self.0,
            TransactionBehavior::Immediate,
        )?)
    }
    pub fn usage(&self, resource: Resource) -> Result<Usage, Reason> {
        orbist_trace::skip!("Reads storage and slot counts without exposing membership");
        let mut usage = Usage::empty(resource);
        usage.used = match resource {
            Resource::Storage => {
                self.0
                    .query_row("SELECT coalesce(sum(size),0) FROM copies", [], |r| r.get(0))?
            }
            Resource::Webhooks => {
                let (month,count):(Option<u32>,u64)=self.0.query_row("SELECT max(month),count(*) FROM inbox WHERE month=(SELECT max(month) FROM inbox)",[],|r|Ok((r.get(0)?,r.get(1)?)))?;
                usage.reset = month
                    .map(|m| m.checked_add(1).map(Month).ok_or(Reason::Corrupt))
                    .transpose()?;
                count
            }
            _ => self.0.query_row(
                "SELECT count(DISTINCT device) FROM membership WHERE resource=?",
                [resource as u8],
                |r| r.get(0),
            )?,
        };
        Ok(usage)
    }
    pub fn reserve(&self, resource: Resource, device: Id, workspace: Id) -> Result<(), Reason> {
        orbist_trace::skip!("Applies quota within a single ledger transaction");
        if !Resource::SLOTS.contains(&resource) {
            return Err(Reason::Invalid);
        }
        let tx = self.lock()?;
        tx.execute(
            "INSERT OR IGNORE INTO membership VALUES(?,?,?)",
            params![resource as u8, device.0, workspace.0],
        )?;
        self.usage(resource)?.check_slots()?;
        Ok(tx.commit()?)
    }
    pub fn holds(&self, resource: Resource, device: Id, workspace: Id) -> Result<bool, Reason> {
        Ok(self.0.query_row(
            "SELECT count(*) FROM membership WHERE resource=? AND device=? AND workspace=?",
            params![resource as u8, device.0, workspace.0],
            |r| r.get::<_, u64>(0),
        )? > 0)
    }
    pub fn release(&self, resource: Resource, device: Id, workspace: Id) -> Result<(), Reason> {
        self.0.execute(
            "DELETE FROM membership WHERE resource=? AND device=? AND workspace=?",
            params![resource as u8, device.0, workspace.0],
        )?;
        Ok(())
    }
    pub fn stored(&self, id: Id) -> Result<Option<u64>, Reason> {
        Ok(self
            .0
            .query_row("SELECT size FROM copies WHERE id=?", [id.0], |r| r.get(0))
            .optional()?)
    }
    pub fn publish(&self, id: Id, bytes: u64, overhead: u64) -> Result<(), Reason> {
        orbist_trace::skip!("Applies quota within a single ledger transaction");
        let tx = self.lock()?;
        let full = Reason::Full(Resource::Storage);
        let size = bytes.checked_add(overhead).ok_or(full)?;
        if let Some(saved) = self.stored(id)? {
            return if size == saved {
                Ok(())
            } else {
                Err(Reason::Conflict)
            };
        }
        self.usage(Resource::Storage)?.check_storage(size)?;
        tx.execute("INSERT INTO copies VALUES(?,?)", [id.0, size])?;
        Ok(tx.commit()?)
    }
    pub fn retain(&self, keep: &[Id]) -> Result<(), Reason> {
        let tx = self.lock()?;
        let mut statement = tx.prepare("SELECT id FROM copies")?;
        let ids = statement
            .query_map([], |r| r.get::<_, u64>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(statement);
        for id in ids.into_iter().filter(|id| keep.iter().all(|k| k.0 != *id)) {
            tx.execute("DELETE FROM copies WHERE id=?", [id])?;
        }
        Ok(tx.commit()?)
    }
    pub fn prune(&self, id: Id) -> Result<(), Reason> {
        self.0.execute("DELETE FROM copies WHERE id=?", [id.0])?;
        Ok(())
    }
    pub fn accept(&self, origin: Id, id: Id, month: Month) -> Result<bool, Reason> {
        self.insert(origin, id, month, None)
    }
    fn insert(
        &self,
        origin: Id,
        id: Id,
        month: Month,
        payload: Option<&[u8]>,
    ) -> Result<bool, Reason> {
        orbist_trace::skip!("Applies quota within a single ledger transaction");
        let tx = self.lock()?;
        let usage = self.usage(Resource::Webhooks)?;
        if tx.execute(
            "INSERT OR IGNORE INTO inbox VALUES(?,?,?,?,NULL)",
            params![origin.0, id.0, month.0, payload],
        )? == 0
        {
            let same: bool = tx.query_row(
                "SELECT payload IS ? FROM inbox WHERE origin=? AND id=?",
                params![payload, origin.0, id.0],
                |r| r.get(0),
            )?;
            return if same {
                Ok(false)
            } else {
                Err(Reason::Conflict)
            };
        }
        usage.check_month(month)?;
        tx.commit()?;
        Ok(true)
    }
    pub fn receive(&self, d: &Delivery, key: &[u8; 32], month: Month) -> Result<bool, Reason> {
        Delivery::mac(d.origin, d.id, &d.sealed, key)
            .verify_slice(&d.tag)
            .map_err(|_| Reason::Denied)?;
        self.insert(d.origin, d.id, month, Some(&d.sealed))
    }
    pub fn pending(&self) -> Result<Vec<Message>, Reason> {
        let mut statement=self.0.prepare("SELECT origin,id,payload FROM inbox WHERE payload IS NOT NULL AND outcome IS NULL ORDER BY rowid")?;
        let rows = statement.query_map([], |r| Ok((Id(r.get(0)?), Id(r.get(1)?), r.get(2)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
    pub fn finish(&self, origin: Id, id: Id, outcome: &[u8]) -> Result<(), Reason> {
        check(outcome)?;
        if self.0.execute("UPDATE inbox SET outcome=?1 WHERE origin=?2 AND id=?3 AND (outcome IS NULL OR outcome=?1)",params![outcome,origin.0,id.0])?==0{return Err(Reason::Conflict)}
        Ok(())
    }
}

pub struct Delivery {
    origin: Id,
    id: Id,
    sealed: Vec<u8>,
    tag: [u8; 32],
}
impl Delivery {
    fn mac(origin: Id, id: Id, bytes: &[u8], key: &[u8; 32]) -> Hmac<Sha256> {
        let mut padded = [0; 64];
        padded[..32].copy_from_slice(key);
        let mut mac = Hmac::<Sha256>::new(&padded.into());
        mac.update(&origin.0.to_be_bytes());
        mac.update(&id.0.to_be_bytes());
        mac.update(bytes);
        mac
    }
    pub fn sign(origin: Id, id: Id, sealed: &[u8], key: [u8; 32]) -> Result<Self, Reason> {
        check(sealed)?;
        Ok(Self {
            origin,
            id,
            sealed: sealed.to_vec(),
            tag: Self::mac(origin, id, sealed, &key)
                .finalize()
                .into_bytes()
                .into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_quota_rows_cannot_admit_new_data() -> Result<(), Reason> {
        let ledger = Ledger::memory()?;
        let id = Id::new(2)?;
        ledger
            .0
            .execute("INSERT INTO copies VALUES(1, 100000001)", [])?;
        assert_eq!(
            ledger.publish(id, 0, 0),
            Err(Reason::Full(Resource::Storage))
        );
        assert_eq!(ledger.stored(id)?, None);
        assert_eq!(
            ledger.accept(id, id, Month::from_raw(u32::MAX)),
            Err(Reason::Invalid)
        );
        assert_eq!(ledger.usage(Resource::Webhooks)?.used, 0);
        ledger
            .0
            .execute("INSERT INTO inbox VALUES(1,1,?,NULL,NULL)", [u32::MAX])?;
        assert_eq!(
            ledger.usage(Resource::Webhooks).unwrap_err(),
            Reason::Corrupt
        );
        Ok(())
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;

    #[kani::proof]
    fn usage_check_slots__managed_slots_after_deduplication() {
        let (resource, seats) = match kani::any::<u8>() {
            0 => (Resource::Workspaces, 3),
            1 => (Resource::Computers, 10),
            _ => (Resource::Phones, 2),
        };
        let mut usage = Usage::empty(resource);
        usage.used = kani::any();
        let result = usage.check_slots();
        assert_eq!(result.is_ok(), usage.used <= seats);
        assert_eq!(usage.action, Action::List(resource));
        kani::cover!(result.is_ok() && usage.used == seats);
        kani::cover!(result == Err(Reason::Full(resource)) && usage.used == seats + 1);
    }

    #[kani::proof]
    fn usage_check_storage__storage_cannot_wrap() {
        let mut usage = Usage::empty(Resource::Storage);
        usage.used = kani::any();
        let size: u64 = kani::any();
        let total = u128::from(usage.used) + u128::from(size);
        let result = usage.check_storage(size);
        assert_eq!(result.is_ok(), total <= 100_000_000);
        assert_eq!(usage.action, Action::Prune);
        kani::cover!(result.is_ok() && total == 100_000_000);
        kani::cover!(
            result == Err(Reason::Full(Resource::Storage)) && total > u128::from(u64::MAX)
        );
    }

    #[kani::proof]
    fn usage_check_month__reject_unrepresentable_next_reset() {
        let mut usage = Usage::empty(Resource::Webhooks);
        usage.reset = kani::any::<Option<u32>>().map(Month::from_raw);
        usage.used = kani::any();
        assert_eq!(
            usage.check_month(Month::from_raw(u32::MAX)),
            Err(Reason::Invalid)
        );
    }

    #[kani::proof]
    fn usage_check_month__stale_current_and_reset() {
        let mut usage = Usage::empty(Resource::Webhooks);
        let last = Month::new(kani::any(), kani::any());
        let incoming = Month::new(kani::any(), kani::any());
        kani::assume(last.is_ok() && incoming.is_ok());
        let last = last.unwrap();
        let incoming = incoming.unwrap();
        usage.reset = Some(Month(last.raw() + 1));
        usage.used = kani::any();
        let result = usage.check_month(incoming);
        assert_eq!(usage.action, Action::Wait);
        if incoming.raw() < last.raw() {
            assert_eq!(result, Err(Reason::Stale));
        } else if incoming == last {
            assert_eq!(result.is_ok(), usage.used < 1000);
        } else {
            assert!(result.is_ok());
        }
        kani::cover!(result == Err(Reason::Full(Resource::Webhooks)) && usage.used == 1000);
        kani::cover!(result.is_ok() && usage.used == 1000 && incoming.raw() == last.raw() + 1);
    }
}
