use std::{
    fs::{self, File},
    io,
    path::Path,
};

use redb::{Database, ReadOnlyDatabase, ReadableDatabase, ReadableTable, TableDefinition};

use crate::{Change, Migration, Record, Scope, StoreError, records, recovery};

const META: TableDefinition<&str, u64> = TableDefinition::new("meta");
const SCHEMA_KEY: &str = "schema";

pub(crate) fn supported(migrations: &[Migration]) -> u64 {
    migrations.iter().fold(1, |version, _| version + 1)
}

pub(crate) fn upgrade(
    mut records: Vec<Record>,
    from: u64,
    migrations: &[Migration],
) -> Result<Vec<Record>, StoreError> {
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
