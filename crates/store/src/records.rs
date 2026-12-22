use redb::{ReadTransaction, ReadableTable, TableDefinition, WriteTransaction};
use serde::{Deserialize, Serialize};

use crate::StoreError;

const RECORDS: TableDefinition<(&str, &str), &[u8]> = TableDefinition::new("records");

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Devices,
    Credentials,
    Attempts,
    Consensus,
    Log,
    Requests,
    Approvals,
    Effects,
    Checkpoints,
    Blobs,
    Moves,
    Ledger,
    Engine,
}

impl Scope {
    pub(crate) const ALL: [Self; 13] = [
        Self::Devices,
        Self::Credentials,
        Self::Attempts,
        Self::Consensus,
        Self::Log,
        Self::Requests,
        Self::Approvals,
        Self::Effects,
        Self::Checkpoints,
        Self::Blobs,
        Self::Moves,
        Self::Ledger,
        Self::Engine,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Devices => "devices",
            Self::Credentials => "credentials",
            Self::Attempts => "attempts",
            Self::Consensus => "consensus",
            Self::Log => "log",
            Self::Requests => "requests",
            Self::Approvals => "approvals",
            Self::Effects => "effects",
            Self::Checkpoints => "checkpoints",
            Self::Blobs => "blobs",
            Self::Moves => "moves",
            Self::Ledger => "ledger",
            Self::Engine => "engine",
        }
    }

    fn includes(self, prefix: &str, entry_scope: &str, key: &str) -> bool {
        orbist_trace::skip!("Per-row range boundary for a private prefix lookup");
        self.name() == entry_scope && key.starts_with(prefix)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub scope: Scope,
    pub key: String,
    pub updated_at: u64,
    pub value: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change {
    Put(Record),
    Delete { scope: Scope, key: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Export {
    pub schema: u64,
    pub records: Vec<Record>,
}

const MISPLACED: &str = "record address mismatch";

fn damaged(error: &serde_json::Error) -> StoreError {
    StoreError::Damaged(error.to_string())
}

fn decode(scope: Scope, key: &str, bytes: &[u8]) -> Result<Record, StoreError> {
    orbist_trace::skip!("Checks private stored data against its table address");
    let record: Record = serde_json::from_slice(bytes).map_err(|error| damaged(&error))?;
    if !record.matches_address(scope, key) {
        return Err(StoreError::Damaged(MISPLACED.into()));
    }
    Ok(record)
}

impl Record {
    fn matches_address(&self, scope: Scope, key: &str) -> bool {
        orbist_trace::skip!("A record must belong to the selected scope and key");
        self.scope == scope && self.key == key
    }
}

pub(crate) fn apply(transaction: &WriteTransaction, changes: &[Change]) -> Result<(), StoreError> {
    orbist_trace::skip!("Stages private records for the caller's single transaction");
    let mut table = transaction
        .open_table(RECORDS)
        .map_err(StoreError::database)?;
    apply_changes(changes, |address, value| {
        if let Some(record) = value {
            let bytes = serde_json::to_vec(record).map_err(|error| damaged(&error))?;
            table
                .insert(address, bytes.as_slice())
                .map_err(StoreError::database)?;
        } else {
            table.remove(address).map_err(StoreError::database)?;
        }
        Ok(())
    })
}

fn apply_changes(
    changes: &[Change],
    mut write: impl FnMut((&str, &str), Option<&Record>) -> Result<(), StoreError>,
) -> Result<(), StoreError> {
    orbist_trace::skip!("Maps each change to a scoped key and stops on the first write error");
    for change in changes {
        match change {
            Change::Put(record) => write((record.scope.name(), &record.key), Some(record))?,
            Change::Delete { scope, key } => write((scope.name(), key), None)?,
        }
    }
    Ok(())
}

pub(crate) fn lookup(
    transaction: &ReadTransaction,
    scope: Scope,
    key: &str,
) -> Result<Option<Record>, StoreError> {
    orbist_trace::skip!(
        "lookup is a storage helper and its caller records the resulting transition"
    );
    let table = transaction
        .open_table(RECORDS)
        .map_err(StoreError::database)?;
    table
        .get((scope.name(), key))
        .map_err(StoreError::database)?
        .map(|value| decode(scope, key, value.value()))
        .transpose()
}

pub(crate) fn read(transaction: &ReadTransaction, scope: Scope) -> Result<Vec<Record>, StoreError> {
    orbist_trace::skip!("read is a storage helper and its caller records the resulting transition");
    read_prefix(transaction, scope, "")
}

pub(crate) fn read_prefix(
    transaction: &ReadTransaction,
    scope: Scope,
    prefix: &str,
) -> Result<Vec<Record>, StoreError> {
    orbist_trace::skip!(
        "read_prefix is a storage helper and its caller records the resulting transition"
    );
    let table = transaction
        .open_table(RECORDS)
        .map_err(StoreError::database)?;
    let mut records = Vec::new();
    for entry in table
        .range((scope.name(), prefix)..)
        .map_err(StoreError::database)?
    {
        let (key, value) = entry.map_err(StoreError::database)?;
        let (entry_scope, entry_key) = key.value();
        if !scope.includes(prefix, entry_scope, entry_key) {
            break;
        }
        match decode(scope, entry_key, value.value()) {
            Ok(record) => records.push(record),
            Err(StoreError::Damaged(reason)) if reason == MISPLACED => {
                orbist_trace::event!("store.misplaced_record_skipped", "scope": scope.name());
            }
            Err(error) => return Err(error),
        }
    }
    Ok(records)
}

pub(crate) fn read_lossy(
    transaction: &ReadTransaction,
    scope: Scope,
) -> Result<(Vec<Record>, usize), StoreError> {
    orbist_trace::skip!("Best-effort read-only scan of one scope for readable recovery export");
    let table = match transaction.open_table(RECORDS) {
        Ok(table) => table,
        Err(redb::TableError::TableDoesNotExist(_)) => return Ok((Vec::new(), 0)),
        Err(error) => return Err(StoreError::database(error)),
    };
    let mut records = Vec::new();
    let mut skipped = 0usize;
    let range = table
        .range((scope.name(), "")..)
        .map_err(StoreError::database)?;
    for entry in range {
        let Ok((key, value)) = entry else {
            skipped = skipped.saturating_add(1);
            break;
        };
        let (entry_scope, _) = key.value();
        if entry_scope != scope.name() {
            break;
        }
        match serde_json::from_slice::<Record>(value.value()) {
            Ok(record) => records.push(record),
            Err(_) => skipped = skipped.saturating_add(1),
        }
    }
    Ok((records, skipped))
}

#[cfg(test)]
#[test]
fn mismatched_records_cannot_escape_their_scope_or_redirect_deletion()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let store = crate::Store::open(&dir.path().join("test.redb"))?;
    let keeper = Record {
        scope: Scope::Engine,
        key: "keep".into(),
        updated_at: 10,
        value: serde_json::Value::Null,
    };
    store.apply(&[Change::Put(keeper.clone())])?;
    for (scope, key) in [(Scope::Devices, "bad"), (Scope::Engine, "keep")] {
        let row = Record {
            scope,
            key: key.into(),
            updated_at: 0,
            value: serde_json::Value::Null,
        };
        let transaction = store.database.begin_write()?;
        transaction
            .open_table(RECORDS)?
            .insert(("engine", "bad"), serde_json::to_vec(&row)?.as_slice())?;
        transaction.commit()?;
        assert!(matches!(
            store.lookup(Scope::Engine, "bad"),
            Err(StoreError::Damaged(_))
        ));
        assert_eq!(
            store.export(&[Scope::Engine])?.records,
            std::slice::from_ref(&keeper)
        );
        assert_eq!(store.export(&[Scope::Devices])?.records, []);
        assert_eq!(
            store.retain(
                Scope::Engine,
                20,
                crate::Confirmation::Retain(Scope::Engine, 20)
            )?,
            1
        );
        assert_eq!(store.lookup(Scope::Engine, "keep")?, None);
        assert!(matches!(
            store.lookup(Scope::Engine, "bad"),
            Err(StoreError::Damaged(_))
        ));
        store.apply(&[Change::Put(keeper.clone())])?;
        assert_eq!(store.lookup(Scope::Engine, "keep")?.as_ref(), Some(&keeper));
    }
    Ok(())
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;

    #[kani::proof]
    #[kani::unwind(14)]
    fn scope_name__all_scopes_are_migrated_and_unique() {
        let a: Scope = kani::any();
        let b: Scope = kani::any();
        assert!(!a.name().is_empty());
        assert_eq!(a.name() == b.name(), a == b);
        assert_eq!(Scope::ALL.iter().filter(|&&s| s == a).count(), 1);
    }

    #[kani::proof]
    #[kani::unwind(14)]
    fn scope_includes__prefix_never_crosses_scope() {
        let requested: Scope = kani::any();
        let stored: Scope = kani::any();
        let bytes = [kani::any::<u8>() & 127, kani::any::<u8>() & 127];
        let key = std::str::from_utf8(&bytes).unwrap();
        let accept = requested.includes("x", stored.name(), key);
        assert_eq!(accept, requested == stored && bytes[0] == b'x');
        assert_eq!(
            requested.includes("", stored.name(), key),
            requested == stored
        );
        assert!(requested.includes("é", requested.name(), "é/1"));
        assert!(!requested.includes("abc", stored.name(), key));
        kani::cover!(accept);
        kani::cover!(requested != stored && bytes[0] == b'x');
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn record_matches_address__same_key_and_same_scope_are_both_required() {
        let selected = kani::any();
        let key = kani::any::<u8>() & 127;
        let record = Record {
            scope: kani::any(),
            key: char::from(key).into(),
            updated_at: kani::any(),
            value: serde_json::Value::Null,
        };
        let accepted = record.matches_address(selected, "a");
        assert_eq!(accepted, selected == record.scope && key == b'a');
        kani::cover!(accepted);
        kani::cover!(key == b'a' && !accepted);
        std::mem::forget(record);
    }

    #[kani::proof]
    #[kani::unwind(13)]
    fn apply_changes__in_order_and_stop_at_the_first_failed_write() {
        let a: Scope = kani::any();
        let b: Scope = kani::any();
        let time = kani::any();
        let changes = [
            Change::Put(Record {
                scope: a,
                key: "a".into(),
                updated_at: time,
                value: serde_json::Value::Null,
            }),
            Change::Delete {
                scope: b,
                key: "b".into(),
            },
        ];
        let fail = kani::any::<u8>();
        let mut calls = 0;
        let result = super::apply_changes(&changes, |(scope, key), row| {
            calls += 1;
            if calls == 1 {
                assert_eq!(scope, a.name());
                assert_eq!(key, "a");
                assert_eq!(row.unwrap().updated_at, time);
            } else {
                assert_eq!(scope, b.name());
                assert_eq!(key, "b");
                assert!(row.is_none());
            }
            if fail == calls {
                Err(StoreError::Locked)
            } else {
                Ok(())
            }
        });
        assert_eq!(calls, if fail == 1 { 1 } else { 2 });
        assert_eq!(result.is_err(), matches!(fail, 1 | 2));
        kani::cover!(fail == 2 && a != b);
        kani::cover!(result.is_ok() && a == b);
        std::mem::forget((result, changes));
    }
}
