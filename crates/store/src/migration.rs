use std::{
    fs::{self, File},
    io,
    path::Path,
};

use redb::{Database, ReadOnlyDatabase, ReadableDatabase, ReadableTable, TableDefinition};

use crate::{Change, Migration, Record, Scope, StoreError, records, recovery};

const META: TableDefinition<&str, u64> = TableDefinition::new("meta");
const SCHEMA_KEY: &str = "schema";

pub(crate) type Step<T> = fn(T) -> Result<T, String>;

pub(crate) fn supported<T>(migrations: &[Step<T>]) -> u64 {
    orbist_trace::skip!("The supported schema is determined only by the ordered migration count");
    migrations.iter().fold(1, |version, _| version + 1)
}

pub(crate) fn upgrade<T>(
    mut records: T,
    from: u64,
    migrations: &[Step<T>],
) -> Result<T, StoreError> {
    orbist_trace::skip!("Runs private migration steps before a caller publishes any data");
    let supported = supported(migrations);
    if from > supported {
        return Err(StoreError::Newer {
            found: from,
            supported,
        });
    }
    let applied = usize::try_from(from.saturating_sub(1)).unwrap_or(usize::MAX);
    for (version, migration) in (from..).zip(migrations.iter().skip(applied)) {
        records = migration(records).map_err(|reason| StoreError::Migration {
            from: version,
            to: version + 1,
            reason,
        })?;
    }
    Ok(records)
}

pub(crate) fn prepare(
    path: &Path,
    staging: &Path,
    migrations: &[Migration],
) -> Result<(), StoreError> {
    orbist_trace::event!("store.prepare");
    if !path.try_exists()? {
        crate::remove_if_present(staging)?;
        create(staging, supported(migrations))?;
        return publish(staging, path);
    }
    let found = version(path)?;
    let supported = supported(migrations);
    if found > supported {
        return Err(StoreError::Newer { found, supported });
    }
    if found < supported {
        crate::remove_if_present(staging)?;
        fs::copy(path, staging)?;
        if let Err(error) = recovery::create_backup(path, supported) {
            drop(fs::remove_file(staging));
            return Err(match error {
                recovery::RestoreError::Io { source, .. } => StoreError::Io(source),
                recovery::RestoreError::Store(err) => err,
                other => StoreError::Damaged(other.to_string()),
            });
        }
        if let Err(error) = migrate(staging, found, migrations) {
            drop(fs::remove_file(staging));
            return Err(error);
        }
        publish(staging, path)?;
    } else if fs::symlink_metadata(staging).is_ok() {
        crate::remove_if_present(staging).map_err(|error| match error {
            StoreError::Io(io_err) => StoreError::Io(io::Error::new(
                io_err.kind(),
                format!("{}: {io_err}", staging.display()),
            )),
            other => other,
        })?;
    }
    Ok(())
}

fn create(path: &Path, version: u64) -> Result<(), StoreError> {
    let database = Database::create(path).map_err(StoreError::database)?;
    let transaction = database.begin_write().map_err(StoreError::database)?;
    records::apply(&transaction, &[])?;
    transaction
        .open_table(META)
        .map_err(StoreError::database)?
        .insert(SCHEMA_KEY, version)
        .map_err(StoreError::database)?;
    transaction.commit().map_err(StoreError::database)
}

pub(crate) fn version(path: &Path) -> Result<u64, StoreError> {
    orbist_trace::skip!(
        "Probes a private copy when redb needs writable recovery to read the schema"
    );
    if let Ok(database) = ReadOnlyDatabase::open(path) {
        return read_version(&database);
    }
    let mut probe = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    io::copy(&mut File::open(path)?, &mut probe)?;
    let scratch = probe.into_temp_path();
    let database = Database::open(&scratch).map_err(StoreError::database)?;
    read_version(&database)
}

fn read_version(database: &impl ReadableDatabase) -> Result<u64, StoreError> {
    database
        .begin_read()
        .map_err(StoreError::database)?
        .open_table(META)
        .map_err(StoreError::database)?
        .get(SCHEMA_KEY)
        .map_err(StoreError::database)?
        .map(|version| version.value())
        .ok_or_else(|| StoreError::Damaged("schema version is missing".to_owned()))
}

fn migrate(path: &Path, from: u64, migrations: &[Migration]) -> Result<(), StoreError> {
    let database = Database::open(path).map_err(StoreError::database)?;
    let read = database.begin_read().map_err(StoreError::database)?;
    let mut before = Vec::new();
    for scope in Scope::ALL {
        before.extend(records::read(&read, scope)?);
    }
    drop(read);
    let mut changes: Vec<Change> = before
        .iter()
        .map(|record| Change::Delete {
            scope: record.scope,
            key: record.key.clone(),
        })
        .collect();
    changes.extend(
        upgrade(before, from, migrations)?
            .into_iter()
            .map(Change::Put),
    );
    let transaction = database.begin_write().map_err(StoreError::database)?;
    records::apply(&transaction, &changes)?;
    transaction
        .open_table(META)
        .map_err(StoreError::database)?
        .insert(SCHEMA_KEY, supported(migrations))
        .map_err(StoreError::database)?;
    transaction.commit().map_err(StoreError::database)
}

pub(crate) fn publish(staging: &Path, path: &Path) -> Result<(), StoreError> {
    File::options().write(true).open(staging)?.sync_all()?;
    fs::rename(staging, path)?;
    #[cfg(unix)]
    {
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty());
        File::open(parent.unwrap_or(Path::new(".")))?.sync_all()?;
    }
    Ok(())
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case, dead_code)]

    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::Relaxed};

    fn pass(records: Vec<crate::Record>) -> Result<Vec<crate::Record>, String> {
        Ok(records)
    }

    fn first(steps: u8) -> Result<u8, String> {
        assert_eq!(steps, 0);
        Ok(1)
    }

    fn second(steps: u8) -> Result<u8, String> {
        assert_eq!(steps, 1);
        Ok(2)
    }

    fn fail(_: u8) -> Result<u8, String> {
        Err(String::new())
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn supported__current_and_pending_schemas() {
        assert_eq!(super::supported(crate::MIGRATIONS), crate::CURRENT_SCHEMA);
        let migrations: [Migration; 3] = [pass; 3];
        let count = usize::from(kani::any::<u8>() % 4);
        assert_eq!(super::supported(&migrations[..count]), 1 + count as u64);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn upgrade__run_only_pending_steps_and_attribute_first_error() {
        let from = kani::any::<u64>();
        kani::assume(from >= 1);
        let fail_first = kani::any();
        let fail_second = kani::any();
        let steps: [Step<u8>; 2] = [
            if fail_first { fail } else { first },
            if fail_second { fail } else { second },
        ];
        let completed = (from - 1).min(2) as u8;
        let result = super::upgrade(completed, from, &steps);
        if from > 3 {
            assert!(
                matches!(&result, Err(StoreError::Newer { found, supported: 3 }) if *found == from)
            );
        } else if from == 1 && fail_first {
            assert!(matches!(
                &result,
                Err(StoreError::Migration { from: 1, to: 2, .. })
            ));
        } else if from <= 2 && fail_second {
            assert!(matches!(
                &result,
                Err(StoreError::Migration { from: 2, to: 3, .. })
            ));
        } else {
            assert!(matches!(&result, Ok(2)));
        }
        kani::cover!(from == u64::MAX);
        kani::cover!(from == 1 && fail_first && fail_second);
        kani::cover!(from == 1 && !fail_first && fail_second);
        kani::cover!(from == 2 && fail_first && result.is_ok());
        kani::cover!(from == 3 && result.is_ok());
        std::mem::forget(result);
    }

    static EXISTS: AtomicBool = AtomicBool::new(false);
    static VERSION: AtomicU64 = AtomicU64::new(0);
    static FAIL_AT: AtomicU8 = AtomicU8::new(0);
    static STEP: AtomicU8 = AtomicU8::new(0);

    const PROBE: u8 = 1;
    const CREATE: u8 = 2;
    const READ: u8 = 3;
    const COPY: u8 = 4;
    const MIGRATE: u8 = 5;
    const REMOVE: u8 = 6;
    const PUBLISH: u8 = 7;

    fn transition(before: u8, after: u8) -> std::io::Result<()> {
        assert_eq!(STEP.swap(after, Relaxed), before);
        if FAIL_AT.load(Relaxed) == after {
            Err(std::io::ErrorKind::Other.into())
        } else {
            Ok(())
        }
    }

    fn exists(path: &Path) -> std::io::Result<bool> {
        assert_eq!(path.as_os_str(), "d");
        transition(0, PROBE)?;
        Ok(EXISTS.load(Relaxed))
    }

    fn create_staged(path: &Path, schema: u64) -> Result<(), StoreError> {
        assert_eq!(path.as_os_str(), "s");
        assert_eq!(schema, 3);
        Ok(transition(PROBE, CREATE)?)
    }

    fn read(path: &Path, scratch: &Path) -> Result<u64, StoreError> {
        assert_eq!(path.as_os_str(), "d");
        assert_eq!(scratch.as_os_str(), "s");
        transition(PROBE, READ)?;
        Ok(VERSION.load(Relaxed))
    }

    fn copy<P: AsRef<Path>, Q: AsRef<Path>>(src: P, dst: Q) -> std::io::Result<u64> {
        assert_eq!(src.as_ref().as_os_str(), "d");
        assert_eq!(dst.as_ref().as_os_str(), "s");
        transition(READ, COPY)?;
        Ok(1)
    }

    fn migrate_staged(path: &Path, from: u64, steps: &[Migration]) -> Result<(), StoreError> {
        assert_eq!(path.as_os_str(), "s");
        assert_eq!(from, VERSION.load(Relaxed));
        assert_eq!(steps.len(), 2);
        Ok(transition(COPY, MIGRATE)?)
    }

    fn remove<P: AsRef<Path>>(path: P) -> std::io::Result<()> {
        assert_eq!(path.as_ref().as_os_str(), "s");
        assert_eq!(FAIL_AT.load(Relaxed), MIGRATE);
        transition(MIGRATE, REMOVE)
    }

    fn publish_staged(staging: &Path, path: &Path) -> Result<(), StoreError> {
        assert_eq!(staging.as_os_str(), "s");
        assert_eq!(path.as_os_str(), "d");
        let prior = if EXISTS.load(Relaxed) {
            MIGRATE
        } else {
            CREATE
        };
        assert_ne!(FAIL_AT.load(Relaxed), prior);
        Ok(transition(prior, PUBLISH)?)
    }

    #[kani::proof]
    #[kani::unwind(4)]
    #[kani::stub(std::path::Path::try_exists, exists)]
    #[kani::stub(super::create, create_staged)]
    #[kani::stub(super::version, read)]
    #[kani::stub(std::fs::copy, copy)]
    #[kani::stub(super::migrate, migrate_staged)]
    #[kani::stub(std::fs::remove_file, remove)]
    #[kani::stub(super::publish, publish_staged)]
    fn prepare__no_publication_before_success() {
        let present = kani::any();
        let version = kani::any();
        let failure: u8 = kani::any();
        EXISTS.store(present, Relaxed);
        VERSION.store(version, Relaxed);
        FAIL_AT.store(failure, Relaxed);
        let result = super::prepare(Path::new("d"), Path::new("s"), &[pass, pass]);
        let step = STEP.load(Relaxed);
        if failure == PROBE || present && failure == READ {
            assert_eq!(step, failure);
            assert!(result.is_err());
        } else if present && version > 3 {
            assert_eq!(step, READ);
            assert!(
                matches!(&result, Err(StoreError::Newer { found, supported: 3 }) if *found == version)
            );
        } else if present && version == 3 {
            assert_eq!(step, READ);
            assert!(result.is_ok());
        } else if (!present && failure == CREATE) || (present && failure == COPY) {
            assert_eq!(step, failure);
            assert!(result.is_err());
        } else if present && failure == MIGRATE {
            assert_eq!(step, REMOVE);
            assert!(result.is_err());
        } else {
            assert_eq!(step, PUBLISH);
            assert_eq!(result.is_ok(), failure != PUBLISH);
        }
        kani::cover!(step == REMOVE);
        kani::cover!(present && version == 1 && step == PUBLISH && result.is_ok());
        kani::cover!(!present && step == PUBLISH && result.is_ok());
        kani::cover!(present && version == u64::MAX && step == READ);
        kani::cover!(failure == PUBLISH && step == PUBLISH);
        std::mem::forget(result);
    }
}
