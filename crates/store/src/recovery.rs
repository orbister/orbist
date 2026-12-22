use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use redb::{ReadOnlyDatabase, ReadableDatabase, ReadableTable, TableDefinition};
use serde::{Deserialize, Serialize};

use crate::{Scope, StoreError, acquire, records, remove_if_present, sibling};

const META: TableDefinition<&str, u64> = TableDefinition::new("meta");
const SCHEMA_KEY: &str = "schema";
const BACKUPS_DIR: &str = "backups";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryCause {
    NewerSchema { found: u64, supported: u64 },
    UnfinishedUpgrade { from: u64, to: u64, has_staging: bool },
    Damaged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryAction {
    CheckForUpdates,
    TryAgain,
    RestoreBackup,
    OpenDataFolder,
    ExportReadable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecoveryFacts {
    pub schema_found: Option<u64>,
    pub schema_supported: u64,
    pub migration_error: bool,
    pub has_staging: bool,
    pub staging_blocked: bool,
    pub damaged_error: bool,
    pub verified_backup_count: usize,
    pub readable_record_count: usize,
    pub folder_writable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecoveryPlan {
    pub cause: RecoveryCause,
    pub main_action: RecoveryAction,
    pub secondary_action: RecoveryAction,
    pub can_restore: bool,
    pub can_export_readable: bool,
    pub holds_starts: bool,
    pub preserves_original: bool,
}

pub fn decide_recovery(facts: RecoveryFacts) -> RecoveryPlan {
    orbist_trace::skip!("Pure decision mapping store facts to safe recovery actions");
    if let Some(found) = facts.schema_found
        && found > facts.schema_supported
    {
        return RecoveryPlan {
            cause: RecoveryCause::NewerSchema {
                found,
                supported: facts.schema_supported,
            },
            main_action: RecoveryAction::CheckForUpdates,
            secondary_action: RecoveryAction::OpenDataFolder,
            can_restore: false,
            can_export_readable: false,
            holds_starts: true,
            preserves_original: true,
        };
    }
    let can_restore = facts.verified_backup_count > 0 && facts.folder_writable;
    let can_export_readable = facts.readable_record_count > 0 && facts.folder_writable;
    if facts.migration_error || facts.staging_blocked || (facts.has_staging && !facts.damaged_error)
    {
        let from = facts
            .schema_found
            .unwrap_or(facts.schema_supported.saturating_sub(1));
        return RecoveryPlan {
            cause: RecoveryCause::UnfinishedUpgrade {
                from,
                to: facts.schema_supported,
                has_staging: facts.has_staging || facts.staging_blocked,
            },
            main_action: RecoveryAction::TryAgain,
            secondary_action: RecoveryAction::OpenDataFolder,
            can_restore,
            can_export_readable,
            holds_starts: true,
            preserves_original: true,
        };
    }
    let main_action = if can_restore {
        RecoveryAction::RestoreBackup
    } else {
        RecoveryAction::OpenDataFolder
    };
    RecoveryPlan {
        cause: RecoveryCause::Damaged,
        main_action,
        secondary_action: RecoveryAction::OpenDataFolder,
        can_restore,
        can_export_readable,
        holds_starts: true,
        preserves_original: true,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupInfo {
    pub path: PathBuf,
    pub name: String,
    pub schema: u64,
    pub record_count: usize,
    pub modified_unix_secs: u64,
    pub byte_len: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryReport {
    pub plan: RecoveryPlan,
    pub detail: String,
    pub schema_found: Option<u64>,
    pub schema_supported: u64,
    pub backups: Vec<BackupInfo>,
    pub readable_records: usize,
    pub folder_writable: bool,
    pub disk_full: bool,
    pub has_staging: bool,
    pub staging_blocked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreConfirmation<'a> {
    Confirmed { store: &'a Path, backup: &'a Path },
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreStep {
    VerifyBackup,
    EnsureDir,
    CopyOriginal,
    SyncOriginalCopy,
    PublishOriginalCopy,
    CopyBackupToStaging,
    VerifyStaging,
    SyncStaging,
    ReplaceOriginal,
    SyncDir,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreReceipt {
    pub restored_from: PathBuf,
    pub preserved_original: Option<PathBuf>,
    pub backup_schema: u64,
    pub restored_records: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum RestoreError {
    #[error("restore was not confirmed")]
    Unconfirmed,
    #[error("backup is not valid or compatible: {0}")]
    InvalidBackup(String),
    #[error("the store is in use by another process")]
    Locked,
    #[error("restore failed at {step:?}: {source}")]
    Io {
        step: RestoreStep,
        #[source]
        source: io::Error,
    },
    #[error("restore verification failed: {0}")]
    Store(#[from] StoreError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadableExportReceipt {
    pub path: PathBuf,
    pub exported: usize,
    pub skipped: usize,
}

#[derive(Debug, Serialize, Deserialize)]
struct ReadableExportFile {
    schema: Option<u64>,
    exported: usize,
    skipped: usize,
    records: Vec<crate::Record>,
}

pub fn is_disk_full_error(error: &io::Error) -> bool {
    orbist_trace::skip!("Pure classification of disk-full and quota I/O errors");
    if matches!(
        error.kind(),
        io::ErrorKind::StorageFull | io::ErrorKind::FileTooLarge
    ) {
        return true;
    }
    #[cfg(unix)]
    if matches!(error.raw_os_error(), Some(28 | 122)) {
        return true;
    }
    let text = error.to_string().to_lowercase();
    text.contains("no space left") || text.contains("disk quota") || text.contains("file too large")
}

pub fn is_disk_full_text(reason: &str) -> bool {
    orbist_trace::skip!("Pure check for disk-full error text in service logs");
    let text = reason.to_lowercase();
    text.contains("no space left")
        || text.contains("disk quota")
        || text.contains("file too large")
        || text.contains("storage full")
}

fn data_dir(store_path: &Path) -> &Path {
    orbist_trace::skip!("Returns the store parent directory");
    store_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

fn unix_ms() -> u128 {
    orbist_trace::skip!("Reads current Unix timestamp in milliseconds for backup naming");
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn modified_secs(metadata: &fs::Metadata) -> u64 {
    orbist_trace::skip!("Extracts backup modification time in Unix seconds");
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_secs())
}

fn store_stem(store_path: &Path) -> String {
    orbist_trace::skip!("Derives a stable filename prefix for store backups");
    store_path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("orbist")
        .to_owned()
}

fn sync_dir(dir: &Path) -> io::Result<()> {
    orbist_trace::skip!("Flushes directory metadata after an atomic rename");
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

fn is_regular_file(path: &Path) -> bool {
    orbist_trace::skip!("Checks that a candidate path is a regular file and not a symlink");
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_file())
}

fn check_folder_writable(dir: &Path) -> bool {
    orbist_trace::skip!("Probes whether the store folder permits creating recovery files");
    let stamp = unix_ms();
    for attempt in 0u32..16 {
        let probe = dir.join(format!(".orbist-write-probe-{stamp}-{attempt}"));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe)
        {
            Ok(file) => {
                drop(file);
                drop(fs::remove_file(&probe));
                return true;
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(_) => return false,
        }
    }
    false
}

fn unique_backup_path(dir: &Path, stem: &str, label: &str) -> io::Result<PathBuf> {
    orbist_trace::skip!("Generates a non-colliding backup path without overwriting prior copies");
    let stamp = unix_ms();
    for seq in 0u32..1000 {
        let name = if seq == 0 {
            format!("{stem}-{label}-{stamp}.redb")
        } else {
            format!("{stem}-{label}-{stamp}-{seq}.redb")
        };
        let path = dir.join(name);
        if !path.try_exists()? {
            return Ok(path);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate a unique backup filename",
    ))
}

fn read_schema_readonly(path: &Path) -> Result<u64, StoreError> {
    orbist_trace::skip!("Reads schema version from a store file without modifying it");
    let db = ReadOnlyDatabase::open(path).map_err(StoreError::database)?;
    db.begin_read()
        .map_err(StoreError::database)?
        .open_table(META)
        .map_err(StoreError::database)?
        .get(SCHEMA_KEY)
        .map_err(StoreError::database)?
        .map(|entry| entry.value())
        .ok_or_else(|| StoreError::Damaged("schema version is missing".to_owned()))
}

fn scan_readable(path: &Path) -> (Option<u64>, usize, usize, bool) {
    orbist_trace::skip!("Performs read-only inspection of schema and readable records");
    let Ok(db) = ReadOnlyDatabase::open(path) else {
        return (None, 0, 0, true);
    };
    let Ok(read) = db.begin_read() else {
        return (None, 0, 0, true);
    };
    let schema = read
        .open_table(META)
        .ok()
        .and_then(|table| table.get(SCHEMA_KEY).ok().flatten().map(|entry| entry.value()));
    let mut readable = 0usize;
    let mut skipped = 0usize;
    let mut failed = schema.is_none();
    for scope in Scope::ALL {
        match records::read_lossy(&read, scope) {
            Ok((rows, bad)) => {
                readable = readable.saturating_add(rows.len());
                skipped = skipped.saturating_add(bad);
                if bad > 0 {
                    failed = true;
                }
            }
            Err(_) => {
                failed = true;
            }
        }
    }
    (schema, readable, skipped, failed)
}

pub fn verify_backup(path: &Path, supported: u64) -> Result<BackupInfo, RestoreError> {
    if !is_regular_file(path) {
        return Err(RestoreError::InvalidBackup(
            "backup is missing or not a regular file".to_owned(),
        ));
    }
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| RestoreError::InvalidBackup(error.to_string()))?;
    let schema = read_schema_readonly(path)
        .map_err(|error| RestoreError::InvalidBackup(error.to_string()))?;
    if schema > supported {
        return Err(RestoreError::InvalidBackup(format!(
            "backup schema {schema} is newer than supported schema {supported}"
        )));
    }
    let db = ReadOnlyDatabase::open(path)
        .map_err(|error| RestoreError::InvalidBackup(error.to_string()))?;
    let read = db
        .begin_read()
        .map_err(|error| RestoreError::InvalidBackup(error.to_string()))?;
    let mut record_count = 0usize;
    for scope in Scope::ALL {
        let rows = records::read(&read, scope)
            .map_err(|error| RestoreError::InvalidBackup(error.to_string()))?;
        record_count = record_count.saturating_add(rows.len());
    }
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("backup.redb")
        .to_owned();
    let info = BackupInfo {
        path: path.to_path_buf(),
        name,
        schema,
        record_count,
        modified_unix_secs: modified_secs(&metadata),
        byte_len: metadata.len(),
    };
    orbist_trace::event!(
        "store.backup_verified",
        "schema": info.schema,
        "records": info.record_count
    );
    Ok(info)
}

pub fn discover_backups(store_path: &Path, supported: u64) -> Vec<BackupInfo> {
    orbist_trace::skip!("Discovers and verifies compatible backups without modifying saved data");
    let dir = data_dir(store_path);
    let stem = store_stem(store_path);
    let mut candidates = BTreeSet::new();
    if let Ok(entries) = fs::read_dir(dir.join(BACKUPS_DIR)) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) == Some("redb") {
                candidates.insert(path);
            }
        }
    }
    let prefix = format!("{stem}.backup-");
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(&prefix) && name.ends_with(".redb") {
                candidates.insert(path);
            }
        }
    }
    for suffix in ["migrating", "bak"] {
        let path = sibling(store_path, suffix);
        if is_regular_file(&path) {
            candidates.insert(path);
        }
    }
    let mut verified: Vec<BackupInfo> = candidates
        .into_iter()
        .filter_map(|path| verify_backup(&path, supported).ok())
        .collect();
    verified.sort_by(|a, b| {
        b.modified_unix_secs
            .cmp(&a.modified_unix_secs)
            .then_with(|| b.name.cmp(&a.name))
    });
    verified
}

pub fn create_backup(store_path: &Path, supported: u64) -> Result<BackupInfo, RestoreError> {
    if !is_regular_file(store_path) {
        return Err(RestoreError::InvalidBackup(
            "source store is missing or not a regular file".to_owned(),
        ));
    }
    let schema = read_schema_readonly(store_path)
        .map_err(|error| RestoreError::InvalidBackup(error.to_string()))?;
    let dir = data_dir(store_path).join(BACKUPS_DIR);
    fs::create_dir_all(&dir).map_err(|source| RestoreError::Io {
        step: RestoreStep::EnsureDir,
        source,
    })?;
    let stem = store_stem(store_path);
    let label = format!("v{schema}");
    let dest = unique_backup_path(&dir, &stem, &label).map_err(|source| RestoreError::Io {
        step: RestoreStep::CopyOriginal,
        source,
    })?;
    let tmp = sibling(&dest, "tmp");
    let copied = (|| -> Result<BackupInfo, RestoreError> {
        fs::copy(store_path, &tmp).map_err(|source| RestoreError::Io {
            step: RestoreStep::CopyOriginal,
            source,
        })?;
        File::options()
            .write(true)
            .open(&tmp)
            .and_then(|file| file.sync_all())
            .map_err(|source| RestoreError::Io {
                step: RestoreStep::SyncOriginalCopy,
                source,
            })?;
        fs::rename(&tmp, &dest).map_err(|source| RestoreError::Io {
            step: RestoreStep::PublishOriginalCopy,
            source,
        })?;
        sync_dir(&dir).map_err(|source| RestoreError::Io {
            step: RestoreStep::SyncDir,
            source,
        })?;
        verify_backup(&dest, supported.max(schema))
    })();
    if copied.is_err() {
        drop(fs::remove_file(&tmp));
    }
    if let Ok(ref info) = copied {
        orbist_trace::event!(
            "store.backup_created",
            "schema": info.schema,
            "records": info.record_count
        );
    }
    copied
}

pub fn restore_backup(
    store_path: &Path,
    backup_path: &Path,
    supported: u64,
    confirmation: RestoreConfirmation<'_>,
) -> Result<RestoreReceipt, RestoreError> {
    orbist_trace::skip!("Delegates to restore_backup_with_hook with no injected faults");
    restore_backup_with_hook(store_path, backup_path, supported, confirmation, |_| Ok(()))
}

pub fn restore_backup_with_hook(
    store_path: &Path,
    backup_path: &Path,
    supported: u64,
    confirmation: RestoreConfirmation<'_>,
    mut before_step: impl FnMut(RestoreStep) -> io::Result<()>,
) -> Result<RestoreReceipt, RestoreError> {
    if confirmation
        != (RestoreConfirmation::Confirmed {
            store: store_path,
            backup: backup_path,
        })
    {
        return Err(RestoreError::Unconfirmed);
    }
    let _lease = acquire(&sibling(store_path, "lock")).map_err(|error| match error {
        StoreError::Locked => RestoreError::Locked,
        other => RestoreError::Store(other),
    })?;
    let io_err = |step, source| RestoreError::Io { step, source };

    before_step(RestoreStep::VerifyBackup)
        .map_err(|source| io_err(RestoreStep::VerifyBackup, source))?;
    let backup = verify_backup(backup_path, supported)?;

    let parent = data_dir(store_path);
    let backups_dir = parent.join(BACKUPS_DIR);
    before_step(RestoreStep::EnsureDir).map_err(|source| io_err(RestoreStep::EnsureDir, source))?;
    fs::create_dir_all(&backups_dir).map_err(|source| io_err(RestoreStep::EnsureDir, source))?;

    let preserved_original = if store_path.try_exists().unwrap_or(false) {
        let stem = store_stem(store_path);
        let dest = unique_backup_path(&backups_dir, &stem, "before-restore")
            .map_err(|source| io_err(RestoreStep::CopyOriginal, source))?;
        let tmp = sibling(&dest, "tmp");
        let copy_result = (|| -> Result<PathBuf, RestoreError> {
            before_step(RestoreStep::CopyOriginal)
                .map_err(|source| io_err(RestoreStep::CopyOriginal, source))?;
            fs::copy(store_path, &tmp)
                .map_err(|source| io_err(RestoreStep::CopyOriginal, source))?;
            before_step(RestoreStep::SyncOriginalCopy)
                .map_err(|source| io_err(RestoreStep::SyncOriginalCopy, source))?;
            File::options()
                .write(true)
                .open(&tmp)
                .and_then(|file| file.sync_all())
                .map_err(|source| io_err(RestoreStep::SyncOriginalCopy, source))?;
            before_step(RestoreStep::PublishOriginalCopy)
                .map_err(|source| io_err(RestoreStep::PublishOriginalCopy, source))?;
            fs::rename(&tmp, &dest)
                .map_err(|source| io_err(RestoreStep::PublishOriginalCopy, source))?;
            sync_dir(&backups_dir)
                .map_err(|source| io_err(RestoreStep::PublishOriginalCopy, source))?;
            Ok(dest)
        })();
        match copy_result {
            Ok(path) => Some(path),
            Err(error) => {
                drop(fs::remove_file(&tmp));
                return Err(error);
            }
        }
    } else {
        None
    };

    let staging = sibling(store_path, "restoring");
    let stage_result = (|| -> Result<(), RestoreError> {
        remove_if_present(&staging).map_err(RestoreError::Store)?;
        before_step(RestoreStep::CopyBackupToStaging)
            .map_err(|source| io_err(RestoreStep::CopyBackupToStaging, source))?;
        fs::copy(backup_path, &staging)
            .map_err(|source| io_err(RestoreStep::CopyBackupToStaging, source))?;
        before_step(RestoreStep::VerifyStaging)
            .map_err(|source| io_err(RestoreStep::VerifyStaging, source))?;
        let staged = verify_backup(&staging, supported)?;
        if staged.schema != backup.schema || staged.record_count != backup.record_count {
            return Err(RestoreError::InvalidBackup(
                "staged copy did not match the selected backup".to_owned(),
            ));
        }
        before_step(RestoreStep::SyncStaging)
            .map_err(|source| io_err(RestoreStep::SyncStaging, source))?;
        File::options()
            .write(true)
            .open(&staging)
            .and_then(|file| file.sync_all())
            .map_err(|source| io_err(RestoreStep::SyncStaging, source))?;
        before_step(RestoreStep::ReplaceOriginal)
            .map_err(|source| io_err(RestoreStep::ReplaceOriginal, source))?;
        fs::rename(&staging, store_path)
            .map_err(|source| io_err(RestoreStep::ReplaceOriginal, source))?;
        before_step(RestoreStep::SyncDir).map_err(|source| io_err(RestoreStep::SyncDir, source))?;
        sync_dir(parent).map_err(|source| io_err(RestoreStep::SyncDir, source))?;
        Ok(())
    })();
    if let Err(error) = stage_result {
        drop(fs::remove_file(&staging));
        return Err(error);
    }

    let migrating = sibling(store_path, "migrating");
    if is_regular_file(&migrating) {
        drop(fs::remove_file(&migrating));
    }

    orbist_trace::event!(
        "store.backup_restored",
        "schema": backup.schema,
        "records": backup.record_count,
        "preserved": preserved_original.is_some()
    );
    Ok(RestoreReceipt {
        restored_from: backup.path,
        preserved_original,
        backup_schema: backup.schema,
        restored_records: backup.record_count,
    })
}

pub fn export_readable(
    store_path: &Path,
    destination: &Path,
) -> Result<ReadableExportReceipt, StoreError> {
    let db = ReadOnlyDatabase::open(store_path).map_err(StoreError::database)?;
    let read = db.begin_read().map_err(StoreError::database)?;
    let schema = read
        .open_table(META)
        .ok()
        .and_then(|table| table.get(SCHEMA_KEY).ok().flatten().map(|entry| entry.value()));
    let mut all_records = Vec::new();
    let mut skipped = 0usize;
    for scope in Scope::ALL {
        let (rows, bad) = records::read_lossy(&read, scope)?;
        all_records.extend(rows);
        skipped = skipped.saturating_add(bad);
    }
    let exported = all_records.len();
    let payload = ReadableExportFile {
        schema,
        exported,
        skipped,
        records: all_records,
    };
    let bytes = serde_json::to_vec_pretty(&payload)
        .map_err(|error| StoreError::Damaged(error.to_string()))?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)?;
    let write_result = file.write_all(&bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(error) = write_result {
        drop(fs::remove_file(destination));
        return Err(error.into());
    }
    sync_dir(data_dir(destination))?;
    orbist_trace::event!(
        "store.readable_exported",
        "exported": exported,
        "skipped": skipped
    );
    Ok(ReadableExportReceipt {
        path: destination.to_path_buf(),
        exported,
        skipped,
    })
}

pub fn default_export_path(store_path: &Path) -> io::Result<PathBuf> {
    orbist_trace::skip!("Allocates a non-colliding JSON export path in the store folder");
    let dir = data_dir(store_path);
    let stem = store_stem(store_path);
    let stamp = unix_ms();
    for seq in 0u32..1000 {
        let name = if seq == 0 {
            format!("{stem}-export-{stamp}.json")
        } else {
            format!("{stem}-export-{stamp}-{seq}.json")
        };
        let path = dir.join(name);
        if !path.try_exists()? {
            return Ok(path);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate a unique export filename",
    ))
}

pub fn inspect(store_path: &Path, supported: u64, error_hint: Option<&str>) -> RecoveryReport {
    let dir = data_dir(store_path);
    let staging = sibling(store_path, "migrating");
    let staging_meta = fs::symlink_metadata(&staging).ok();
    let has_staging = staging_meta.is_some();
    let staging_blocked = staging_meta.as_ref().is_some_and(|meta| !meta.is_file());
    let hint = error_hint.unwrap_or_default();
    let hint_newer = hint.contains("is newer than the supported schema");
    let hint_migration = hint.contains("migration from schema")
        || (hint.contains(".migrating") && !hint.contains("the store is damaged"));
    let hint_damaged = hint.contains("the store is damaged")
        || hint.contains("store database error")
        || hint.contains("manual recovery");
    let folder_writable = check_folder_writable(dir);
    let disk_full = is_disk_full_text(hint);
    let (schema_found_disk, readable_records, skipped_records, scan_failed) =
        scan_readable(store_path);
    let schema_found = schema_found_disk.or_else(|| parse_newer_schema(hint));
    let backups = discover_backups(store_path, supported);
    let damaged_error = hint_damaged
        || skipped_records > 0
        || (scan_failed && !hint_newer && !hint_migration && !staging_blocked);
    let facts = RecoveryFacts {
        schema_found,
        schema_supported: supported,
        migration_error: hint_migration,
        has_staging,
        staging_blocked,
        damaged_error,
        verified_backup_count: backups.len(),
        readable_record_count: readable_records,
        folder_writable,
    };
    let plan = decide_recovery(facts);
    let detail = if !hint.is_empty() {
        hint.to_owned()
    } else {
        match plan.cause {
            RecoveryCause::NewerSchema { found, supported } => format!(
                "store schema {found} is newer than the supported schema {supported}. Open with a compatible Orbist version"
            ),
            RecoveryCause::UnfinishedUpgrade { from, to, .. } => {
                format!("migration from schema {from} to {to} did not finish")
            }
            RecoveryCause::Damaged => {
                "the store is damaged. Check a known-good backup".to_owned()
            }
        }
    };
    let report = RecoveryReport {
        plan,
        detail,
        schema_found,
        schema_supported: supported,
        backups,
        readable_records,
        folder_writable,
        disk_full,
        has_staging,
        staging_blocked,
    };
    orbist_trace::event!(
        "store.recovery_inspected",
        "backups": report.backups.len(),
        "readable": report.readable_records,
        "writable": report.folder_writable,
        "disk_full": report.disk_full
    );
    report
}

fn parse_newer_schema(hint: &str) -> Option<u64> {
    orbist_trace::skip!("Extracts the schema version number from StoreError::Newer text");
    let rest = hint.split("store schema ").nth(1)?;
    rest.split_whitespace().next()?.parse::<u64>().ok()
}

#[cfg(kani)]
mod kani_proofs {
    use super::*;

    fn any_facts() -> RecoveryFacts {
        RecoveryFacts {
            schema_found: if kani::any() { Some(kani::any()) } else { None },
            schema_supported: kani::any(),
            migration_error: kani::any(),
            has_staging: kani::any(),
            staging_blocked: kani::any(),
            damaged_error: kani::any(),
            verified_backup_count: kani::any(),
            readable_record_count: kani::any(),
            folder_writable: kani::any(),
        }
    }

    #[kani::proof]
    fn decide_recovery_never_loses_data_or_starts() {
        let facts = any_facts();
        let plan = decide_recovery(facts);
        assert!(plan.holds_starts);
        assert!(plan.preserves_original);
        if facts.verified_backup_count == 0 || !facts.folder_writable {
            assert!(!plan.can_restore);
        }
        if facts.readable_record_count == 0 || !facts.folder_writable {
            assert!(!plan.can_export_readable);
        }
        if let Some(found) = facts.schema_found
            && found > facts.schema_supported
        {
            assert!(matches!(plan.cause, RecoveryCause::NewerSchema { .. }));
            assert!(!plan.can_restore);
            assert_eq!(plan.main_action, RecoveryAction::CheckForUpdates);
        }
    }

    #[kani::proof]
    fn decide_recovery_main_action_is_always_safe_and_consistent() {
        let facts = any_facts();
        let plan = decide_recovery(facts);
        match plan.cause {
            RecoveryCause::NewerSchema { .. } => {
                assert_eq!(plan.main_action, RecoveryAction::CheckForUpdates);
                assert!(!plan.can_restore);
            }
            RecoveryCause::UnfinishedUpgrade { .. } => {
                assert_eq!(plan.main_action, RecoveryAction::TryAgain);
            }
            RecoveryCause::Damaged => {
                if plan.can_restore {
                    assert_eq!(plan.main_action, RecoveryAction::RestoreBackup);
                } else {
                    assert_eq!(plan.main_action, RecoveryAction::OpenDataFolder);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Change, Record, Store};
    use serde_json::json;

    fn seed_store(path: &Path) -> Store {
        let store = Store::open(path).unwrap();
        store
            .apply(&[
                Change::Put(Record {
                    scope: Scope::Engine,
                    key: "task/1".to_owned(),
                    updated_at: 10,
                    value: json!({"title": "keep me"}),
                }),
                Change::Put(Record {
                    scope: Scope::Engine,
                    key: "settings".to_owned(),
                    updated_at: 11,
                    value: json!({"theme": "dark"}),
                }),
            ])
            .unwrap();
        store
    }

    #[test]
    fn decide_recovery_covers_all_causes_and_safety_bounds() {
        let newer = decide_recovery(RecoveryFacts {
            schema_found: Some(2),
            schema_supported: 1,
            migration_error: true,
            has_staging: true,
            staging_blocked: true,
            damaged_error: true,
            verified_backup_count: 3,
            readable_record_count: 10,
            folder_writable: true,
        });
        assert!(matches!(
            newer.cause,
            RecoveryCause::NewerSchema {
                found: 2,
                supported: 1
            }
        ));
        assert_eq!(newer.main_action, RecoveryAction::CheckForUpdates);
        assert_eq!(newer.secondary_action, RecoveryAction::OpenDataFolder);
        assert!(!newer.can_restore);
        assert!(newer.holds_starts && newer.preserves_original);

        let upgrade = decide_recovery(RecoveryFacts {
            schema_found: Some(1),
            schema_supported: 2,
            migration_error: true,
            has_staging: true,
            staging_blocked: false,
            damaged_error: false,
            verified_backup_count: 0,
            readable_record_count: 2,
            folder_writable: true,
        });
        assert!(matches!(
            upgrade.cause,
            RecoveryCause::UnfinishedUpgrade {
                from: 1,
                to: 2,
                has_staging: true
            }
        ));
        assert_eq!(upgrade.main_action, RecoveryAction::TryAgain);
        assert!(!upgrade.can_restore);
        assert!(upgrade.can_export_readable);

        let damaged_with_backup = decide_recovery(RecoveryFacts {
            schema_found: None,
            schema_supported: 1,
            migration_error: false,
            has_staging: false,
            staging_blocked: false,
            damaged_error: true,
            verified_backup_count: 1,
            readable_record_count: 0,
            folder_writable: true,
        });
        assert_eq!(damaged_with_backup.cause, RecoveryCause::Damaged);
        assert_eq!(
            damaged_with_backup.main_action,
            RecoveryAction::RestoreBackup
        );
        assert!(damaged_with_backup.can_restore);

        let damaged_without_backup = decide_recovery(RecoveryFacts {
            schema_found: None,
            schema_supported: 1,
            migration_error: false,
            has_staging: false,
            staging_blocked: false,
            damaged_error: true,
            verified_backup_count: 0,
            readable_record_count: 0,
            folder_writable: true,
        });
        assert_eq!(
            damaged_without_backup.main_action,
            RecoveryAction::OpenDataFolder
        );
        assert!(!damaged_without_backup.can_restore);

        let damaged_readonly = decide_recovery(RecoveryFacts {
            schema_found: None,
            schema_supported: 1,
            migration_error: false,
            has_staging: false,
            staging_blocked: false,
            damaged_error: true,
            verified_backup_count: 2,
            readable_record_count: 5,
            folder_writable: false,
        });
        assert_eq!(damaged_readonly.main_action, RecoveryAction::OpenDataFolder);
        assert!(!damaged_readonly.can_restore);
        assert!(!damaged_readonly.can_export_readable);
    }

    #[test]
    fn restore_refuses_unconfirmed_and_preserves_original_on_every_fault() {
        let dir = tempfile::tempdir().unwrap();
        let store_path = dir.path().join("orbist.redb");
        drop(seed_store(&store_path));
        let backup = create_backup(&store_path, 1).unwrap();
        let corrupt = b"corrupted bytes kept intact";
        fs::write(&store_path, corrupt).unwrap();

        let refused = restore_backup(&store_path, &backup.path, 1, RestoreConfirmation::Missing);
        assert!(matches!(refused, Err(RestoreError::Unconfirmed)));
        assert_eq!(fs::read(&store_path).unwrap(), corrupt);

        let steps = [
            RestoreStep::VerifyBackup,
            RestoreStep::EnsureDir,
            RestoreStep::CopyOriginal,
            RestoreStep::SyncOriginalCopy,
            RestoreStep::PublishOriginalCopy,
            RestoreStep::CopyBackupToStaging,
            RestoreStep::VerifyStaging,
            RestoreStep::SyncStaging,
            RestoreStep::ReplaceOriginal,
            RestoreStep::SyncDir,
        ];
        for fault_step in steps {
            fs::write(&store_path, corrupt).unwrap();
            let err = restore_backup_with_hook(
                &store_path,
                &backup.path,
                1,
                RestoreConfirmation::Confirmed {
                    store: &store_path,
                    backup: &backup.path,
                },
                |step| {
                    if step == fault_step {
                        Err(io::Error::new(
                            io::ErrorKind::StorageFull,
                            "no space left on device",
                        ))
                    } else {
                        Ok(())
                    }
                },
            );
            assert!(err.is_err(), "step {fault_step:?} should fail");
            if fault_step != RestoreStep::SyncDir {
                assert_eq!(
                    fs::read(&store_path).unwrap(),
                    corrupt,
                    "original bytes changed on fault at {fault_step:?}"
                );
            }
        }

        fs::write(&store_path, corrupt).unwrap();
        let receipt = restore_backup(
            &store_path,
            &backup.path,
            1,
            RestoreConfirmation::Confirmed {
                store: &store_path,
                backup: &backup.path,
            },
        )
        .unwrap();
        assert_eq!(receipt.restored_records, 2);
        let preserved = receipt.preserved_original.unwrap();
        assert_eq!(fs::read(preserved).unwrap(), corrupt);
        let reopened = Store::open(&store_path).unwrap();
        assert_eq!(reopened.records(Scope::Engine).unwrap().len(), 2);
    }

    #[test]
    fn corrupt_backup_and_truncated_staging_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let store_path = dir.path().join("orbist.redb");
        drop(seed_store(&store_path));
        let good = create_backup(&store_path, 1).unwrap();
        let bytes = fs::read(&good.path).unwrap();
        let half = sibling(&store_path, "migrating");
        fs::write(&half, &bytes[..bytes.len() / 2]).unwrap();
        let bad = dir.path().join("backups").join("bad.redb");
        fs::write(&bad, b"not a database").unwrap();

        let found = discover_backups(&store_path, 1);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, good.path);
    }

    #[test]
    fn export_readable_keeps_valid_rows_and_skips_corrupt_entries() {
        let dir = tempfile::tempdir().unwrap();
        let store_path = dir.path().join("orbist.redb");
        drop(seed_store(&store_path));
        let db = redb::Database::open(&store_path).unwrap();
        let tx = db.begin_write().unwrap();
        {
            let mut table = tx
                .open_table(TableDefinition::<(&str, &str), &[u8]>::new("records"))
                .unwrap();
            table
                .insert(("engine", "task/corrupt"), b"{not json".as_slice())
                .unwrap();
        }
        tx.commit().unwrap();
        drop(db);

        let dest = default_export_path(&store_path).unwrap();
        let receipt = export_readable(&store_path, &dest).unwrap();
        assert_eq!(receipt.exported, 2);
        assert_eq!(receipt.skipped, 1);
        let parsed: serde_json::Value =
            serde_json::from_slice(&fs::read(&dest).unwrap()).unwrap();
        assert_eq!(parsed["exported"], 2);
        assert_eq!(parsed["skipped"], 1);
        assert_eq!(parsed["records"].as_array().unwrap().len(), 2);

        assert!(export_readable(&store_path, &dest).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn readonly_folder_is_detected_and_never_modified() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().unwrap();
        let store_path = dir.path().join("orbist.redb");
        drop(seed_store(&store_path));
        let backup = create_backup(&store_path, 1).unwrap();
        let corrupt = b"corrupt bytes in readonly folder";
        fs::write(&store_path, corrupt).unwrap();
        let original_mode = fs::metadata(dir.path()).unwrap().permissions().mode();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).unwrap();

        let report = inspect(&store_path, 1, Some("the store is damaged: invalid header"));
        if !report.folder_writable {
            assert!(!report.plan.can_restore);
            assert!(!report.plan.can_export_readable);
            assert_eq!(report.plan.main_action, RecoveryAction::OpenDataFolder);
            let err = restore_backup(
                &store_path,
                &backup.path,
                1,
                RestoreConfirmation::Confirmed {
                    store: &store_path,
                    backup: &backup.path,
                },
            );
            assert!(err.is_err());
            assert_eq!(fs::read(&store_path).unwrap(), corrupt);
        }

        fs::set_permissions(dir.path(), fs::Permissions::from_mode(original_mode)).unwrap();
    }
}
