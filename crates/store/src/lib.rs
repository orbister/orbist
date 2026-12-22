mod corpus;
mod migration;
mod records;
pub mod recovery;

use std::{
    fs::{self, File, TryLockError},
    io,
    path::{Path, PathBuf},
};

pub use corpus::{Corpus, DiagnosticEvent, EventKind};
pub use records::{Change, Export, Record, Scope};
use redb::{Database, ReadableDatabase};

pub type Migration = migration::Step<Vec<Record>>;

pub const CURRENT_SCHEMA: u64 = 1;

pub const MIGRATIONS: &[Migration] = &[];

#[cfg(not(kani))]
type DatabaseFailure = redb::Error;
#[cfg(kani)]
type DatabaseFailure = dyn std::error::Error + Send + Sync;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the store is in use by another process")]
    Locked,
    #[error(
        "store schema {found} is newer than the supported schema {supported}. Open with a compatible Orbist version"
    )]
    Newer { found: u64, supported: u64 },
    #[error("migration from schema {from} to {to} failed and can be retried: {reason}")]
    Migration { from: u64, to: u64, reason: String },
    #[error("destructive action was not confirmed")]
    Unconfirmed,
    #[error("the store is damaged: {0}. Check a known-good backup")]
    Damaged(String),
    #[error("store I/O error: {0}. Check disk space, quotas and permissions before retrying")]
    Io(#[from] io::Error),
    #[error(
        "store database error: {0}. Check disk space and permissions or recover from a known-good backup"
    )]
    Database(#[source] Box<DatabaseFailure>),
}

impl StoreError {
    pub(crate) fn database(error: impl Into<redb::Error>) -> Self {
        Self::Database(Box::new(error.into()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirmation<'a> {
    Reset(&'a [Scope]),
    Retain(Scope, u64),
    Missing,
}

#[derive(Debug)]
pub struct Store {
    database: Database,
    migrations: &'static [Migration],
    _lease: Lease,
}

#[derive(Debug)]
struct Lease(File);

impl Drop for Lease {
    fn drop(&mut self) {
        orbist_trace::skip!("Cleanup during teardown cannot report an outcome");
        if let Err(error) = self.0.unlock() {
            orbist_trace::err!("cannot release the store: {error}");
        }
    }
}

impl Store {
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        Self::open_with(path, MIGRATIONS)
    }

    pub fn open_with(path: &Path, migrations: &'static [Migration]) -> Result<Self, StoreError> {
        orbist_trace::event!("store.open_requested");
        let lease = acquire(&sibling(path, "lock"))?;
        recovery::finish_restore(path)?;
        let staging = sibling(path, "migrating");
        migration::prepare(path, &staging, migrations)?;
        Ok(Self {
            database: Database::open(path).map_err(StoreError::database)?,
            migrations,
            _lease: lease,
        })
    }

    pub fn apply(&self, changes: &[Change]) -> Result<(), StoreError> {
        let transaction = self.database.begin_write().map_err(StoreError::database)?;
        records::apply(&transaction, changes)?;
        transaction.commit().map_err(StoreError::database)
    }

    pub fn lookup(&self, scope: Scope, key: &str) -> Result<Option<Record>, StoreError> {
        orbist_trace::skip!(
            "Store::lookup is a storage helper and its caller records the resulting transition"
        );
        let transaction = self.database.begin_read().map_err(StoreError::database)?;
        records::lookup(&transaction, scope, key)
    }

    pub fn records(&self, scope: Scope) -> Result<Vec<Record>, StoreError> {
        let transaction = self.database.begin_read().map_err(StoreError::database)?;
        records::read(&transaction, scope)
    }

    pub fn records_with_prefix(
        &self,
        scope: Scope,
        prefix: &str,
    ) -> Result<Vec<Record>, StoreError> {
        orbist_trace::skip!(
            "Store::records_with_prefix is a storage helper and its caller records the resulting transition"
        );
        let transaction = self.database.begin_read().map_err(StoreError::database)?;
        records::read_prefix(&transaction, scope, prefix)
    }

    pub fn export(&self, scopes: &[Scope]) -> Result<Export, StoreError> {
        orbist_trace::skip!("Reads private records from a single snapshot for the export caller");
        let transaction = self.database.begin_read().map_err(StoreError::database)?;
        export_scopes(scopes, self.migrations, |scope| {
            records::read(&transaction, scope)
        })
    }

    pub fn import(&self, export: Export) -> Result<(), StoreError> {
        orbist_trace::skip!("Applies a single private batch after schema validation");
        let changes = import_changes(export, self.migrations)?;
        self.apply(&changes)
    }

    pub fn retain(
        &self,
        scope: Scope,
        older_than: u64,
        confirmation: Confirmation<'_>,
    ) -> Result<usize, StoreError> {
        orbist_trace::skip!("The caller reports the committed retention count without record keys");
        let expired = deletions(Confirmation::Retain(scope, older_than), confirmation, |s| {
            self.keys_and_times(s)
        })?;
        self.apply(&expired)?;
        Ok(expired.len())
    }

    pub fn reset(
        &self,
        scopes: &[Scope],
        confirmation: Confirmation<'_>,
    ) -> Result<(), StoreError> {
        orbist_trace::skip!("The reset caller handles the outcome after the store commits");
        let changes = deletions(Confirmation::Reset(scopes), confirmation, |s| {
            self.keys_and_times(s)
        })?;
        self.apply(&changes)
    }

    fn keys_and_times(
        &self,
        scope: Scope,
    ) -> Result<impl Iterator<Item = (String, u64)>, StoreError> {
        orbist_trace::skip!("The deletion preview needs only the record key and timestamp");
        Ok(self
            .records(scope)?
            .into_iter()
            .map(|r| (r.key, r.updated_at)))
    }
}

fn export_scopes(
    scopes: &[Scope],
    migrations: &[Migration],
    mut read: impl FnMut(Scope) -> Result<Vec<Record>, StoreError>,
) -> Result<Export, StoreError> {
    orbist_trace::skip!("Collects scoped export contents without disclosing record data");
    let mut records = Vec::new();
    for &scope in scopes {
        records.extend(read(scope)?);
    }
    Ok(Export {
        schema: migration::supported(migrations),
        records,
    })
}

fn import_changes(export: Export, migrations: &[Migration]) -> Result<Vec<Change>, StoreError> {
    orbist_trace::skip!("Prepares a private import batch before any write");
    let records = migration::upgrade(export.records, export.schema, migrations)?;
    Ok(records.into_iter().map(Change::Put).collect())
}

fn deletions<R: IntoIterator<Item = (String, u64)>>(
    requested: Confirmation<'_>,
    confirmed: Confirmation<'_>,
    mut read: impl FnMut(Scope) -> Result<R, StoreError>,
) -> Result<Vec<Change>, StoreError> {
    orbist_trace::skip!("Validates the deletion preview before reading any record keys");
    if requested != confirmed {
        return Err(StoreError::Unconfirmed);
    }
    let (scopes, cutoff) = match &requested {
        Confirmation::Missing => return Err(StoreError::Unconfirmed),
        Confirmation::Reset(scopes) => (*scopes, None),
        Confirmation::Retain(scope, time) => (std::slice::from_ref(scope), Some(*time)),
    };
    let mut keys = Vec::with_capacity(scopes.len());
    for &scope in scopes {
        for (key, updated_at) in read(scope)? {
            if cutoff.is_none_or(|time| updated_at < time) {
                keys.push((scope, key));
            }
        }
    }
    Ok(keys
        .into_iter()
        .map(|(scope, key)| Change::Delete { scope, key })
        .collect())
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    orbist_trace::skip!("Derives a local staging or lock path without logging the database name");
    let mut name = std::ffi::OsString::with_capacity(path.as_os_str().len() + 1 + suffix.len());
    name.push(path);
    name.push(".");
    name.push(suffix);
    PathBuf::from(name)
}

fn acquire(path: &Path) -> Result<Lease, StoreError> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Lease(file)),
        Err(TryLockError::WouldBlock) => Err(StoreError::Locked),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

fn remove_if_present(path: &Path) -> Result<(), StoreError> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sibling_paths_preserve_existing_extensions() {
        for name in ["a.b", "a"] {
            for suffix in ["migrating", "lock"] {
                let path = sibling(Path::new(name), suffix);
                assert_eq!(
                    path.as_os_str().as_encoded_bytes(),
                    format!("{name}.{suffix}").as_bytes()
                );
            }
        }
    }

    #[test]
    fn a_closed_store_reopens_while_a_spawning_child_still_holds_its_descriptor() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("orbist.redb");
        let store = Store::open(&path).unwrap();
        let Store { _lease: held, .. } = &store;
        let inherited = held.0.try_clone().unwrap();
        drop(store);
        Store::open(&path).unwrap();
        drop(inherited);
    }

    #[test]
    fn records_with_prefix_filters_scope_and_preserves_unicode_order() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("orbist.redb");
        let store = Store::open(&path).unwrap();
        let keys = [
            (Scope::Devices, "turn/a/0"),
            (Scope::Log, "turn/a/1"),
            (Scope::Engine, "task/1"),
            (Scope::Engine, "turn/a/z"),
            (Scope::Engine, "turn/a/\u{00e9}"),
            (Scope::Engine, "turn/a/0"),
            (Scope::Engine, "turn/a/\u{1f600}"),
            (Scope::Engine, "turn/b/0"),
        ];
        let changes: Vec<Change> = keys
            .into_iter()
            .map(|(scope, key)| {
                Change::Put(Record {
                    scope,
                    key: key.to_owned(),
                    updated_at: 0,
                    value: serde_json::json!(key),
                })
            })
            .collect();
        store.apply(&changes).unwrap();

        let matched = store.records_with_prefix(Scope::Engine, "turn/a/").unwrap();
        let matched_keys: Vec<&str> = matched.iter().map(|record| record.key.as_str()).collect();
        assert_eq!(
            matched_keys,
            vec![
                "turn/a/0",
                "turn/a/z",
                "turn/a/\u{00e9}",
                "turn/a/\u{1f600}"
            ]
        );
        assert_eq!(store.records(Scope::Engine).unwrap().len(), 6);
        assert_eq!(store.records(Scope::Devices).unwrap().len(), 1);
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;

    fn row(scope: Scope, key: &str, updated_at: u64) -> Record {
        Record {
            scope,
            key: key.into(),
            updated_at,
            value: serde_json::Value::Null,
        }
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn deletions__only_confirmed_scope_and_cutoff_can_read() {
        let scopes: [Scope; 2] = kani::any();
        let preview: [Scope; 2] = kani::any();
        let cutoff = kani::any();
        let original = kani::any();
        let retain = kani::any();
        let requested = if retain {
            Confirmation::Retain(scopes[0], cutoff)
        } else {
            Confirmation::Reset(&scopes)
        };
        let (confirmed, expected) = match kani::any::<u8>() % 4 {
            0 => (Confirmation::Missing, false),
            1 => (
                Confirmation::Retain(preview[0], original),
                retain && preview[0] == scopes[0] && original == cutoff,
            ),
            2 => (Confirmation::Reset(&preview[..1]), false),
            _ => (
                Confirmation::Reset(&preview),
                !retain && scopes[0] == preview[0] && scopes[1] == preview[1],
            ),
        };
        let mut reads = 0;
        let result = super::deletions(requested, confirmed, |scope| {
            assert!(expected);
            assert_eq!(scope, scopes[reads]);
            reads += 1;
            Ok(Vec::new())
        });
        assert_eq!(result.is_ok(), expected);
        if expected {
            assert_eq!(reads, if retain { 1 } else { 2 });
        } else {
            assert_eq!(reads, 0);
            assert!(matches!(&result, Err(StoreError::Unconfirmed)));
        }
        kani::cover!(expected && retain);
        kani::cover!(expected && !retain);
        kani::cover!(retain && !expected && original != cutoff);
        kani::cover!(!retain && !expected && scopes[1] != preview[1]);
        std::mem::forget(result);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn deletions__retention_excludes_boundary_and_newer_records() {
        let scope: Scope = kani::any();
        let cutoff = kani::any();
        let timestamp = kani::any();
        let request = Confirmation::Retain(scope, cutoff);
        let changes = super::deletions(request, request, |s| {
            assert_eq!(s, scope);
            Ok([("a".into(), timestamp), ("b".into(), cutoff)])
        })
        .unwrap();
        if timestamp < cutoff {
            assert!(
                matches!(changes.as_slice(), [Change::Delete { scope: s, key }] if *s == scope && key == "a")
            );
        } else {
            assert!(changes.is_empty());
        }
        kani::cover!(cutoff == 0);
        kani::cover!(timestamp < cutoff);
        kani::cover!(timestamp == u64::MAX);
        std::mem::forget(changes);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn deletions__reset_is_scoped() {
        let scopes: [Scope; 2] = kani::any();
        let request = Confirmation::Reset(&scopes);
        let mut i = 0;
        let changes = super::deletions(request, request, |s| {
            assert_eq!(s, scopes[i]);
            i += 1;
            Ok([("k".into(), u64::MAX)])
        })
        .unwrap();
        assert_eq!(i, 2);
        assert_eq!(changes.len(), 2);
        for n in 0..2 {
            assert!(
                matches!(&changes[n], Change::Delete { scope, key } if *scope == scopes[n] && key == "k")
            );
        }
        kani::cover!(scopes[0] != scopes[1]);
        std::mem::forget(changes);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn deletions__a_failed_read_yields_no_batch() {
        let scopes = [Scope::Engine, Scope::Engine];
        let request = Confirmation::Reset(&scopes);
        let mut i = 0;
        let result = super::deletions(request, request, |_| {
            i += 1;
            if i == 2 {
                return Err(StoreError::Locked);
            }
            Ok([(String::new(), kani::any())])
        });
        assert_eq!(i, 2);
        assert!(matches!(&result, Err(StoreError::Locked)));
        std::mem::forget(result);
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn export_scopes__only_requested_rows_and_current_schema() {
        let scopes: [Scope; 2] = kani::any();
        let mut n = 0;
        let export = super::export_scopes(&scopes, MIGRATIONS, |s| {
            assert_eq!(s, scopes[n]);
            n += 1;
            Ok(vec![row(s, "k", n as u64)])
        })
        .unwrap();
        assert_eq!(n, scopes.len());
        assert_eq!(export.schema, CURRENT_SCHEMA);
        assert_eq!(export.records.len(), n);
        assert_eq!(export.records[0].scope, scopes[0]);
        assert_eq!(export.records[1].scope, scopes[1]);
        assert_eq!(export.records[0].updated_at, 1);
        assert_eq!(export.records[1].updated_at, 2);
        std::mem::forget(export);
    }

    #[kani::proof]
    #[kani::unwind(2)]
    fn import_changes__preserve_record_identity() {
        let scope = kani::any();
        let updated_at = kani::any();
        let export = Export {
            schema: CURRENT_SCHEMA,
            records: vec![row(scope, "a", updated_at)],
        };
        let result = super::import_changes(export, MIGRATIONS);
        let changes = result.as_ref().unwrap();
        assert!(
            matches!(changes.as_slice(), [Change::Put(record)] if record.key == "a" && record.scope == scope && record.updated_at == updated_at && record.value.is_null())
        );
        std::mem::forget(result);
    }

    #[kani::proof]
    #[kani::unwind(1)]
    fn import_changes__refuse_newer_before_building_a_batch() {
        let schema = kani::any::<u64>().max(CURRENT_SCHEMA + 1);
        let export = Export {
            schema,
            records: Vec::new(),
        };
        let result = super::import_changes(export, MIGRATIONS);
        assert!(
            matches!(&result,Err(StoreError::Newer { found,supported }) if *found == schema && *supported == CURRENT_SCHEMA)
        );
        kani::cover!(schema == u64::MAX);
        std::mem::forget(result);
    }

    fn assert_siblings(live: &Path, lock: &Path, staging: &Path) {
        let base = live.as_os_str().as_encoded_bytes();
        let work = staging.as_os_str().as_encoded_bytes();
        let lease = lock.as_os_str().as_encoded_bytes();
        assert_eq!(lease.len(), base.len() + 5);
        assert_eq!(work.len(), base.len() + 10);
        for (i, &byte) in base.iter().enumerate() {
            assert_eq!(work[i], byte);
            assert_eq!(lease[i], byte);
        }
        assert_eq!(lease[base.len()], b'.');
        assert_eq!(work[base.len()], b'.');
        assert_eq!(lease[base.len() + 1], b'l');
        assert_eq!(work[base.len() + 1], b'm');
        assert_ne!(live.as_os_str(), staging.as_os_str());
        assert_ne!(live.as_os_str(), lock.as_os_str());
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn sibling__staging_and_lock_preserve_an_existing_extension() {
        let live = Path::new("a.b");
        let lock = super::sibling(live, "lock");
        let staging = super::sibling(live, "migrating");
        assert_ne!(lock.as_os_str(), staging.as_os_str());
        assert_siblings(live, &lock, &staging);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn sibling__staging_and_lock_preserve_a_plain_name() {
        let live = Path::new("a");
        let lock = super::sibling(live, "lock");
        let staging = super::sibling(live, "migrating");
        assert_ne!(lock.as_os_str(), staging.as_os_str());
        assert_siblings(live, &lock, &staging);
    }
}
