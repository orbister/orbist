use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Read as _, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use redb::{ReadOnlyDatabase, ReadableDatabase, ReadableTable, TableDefinition};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{Scope, StoreError, acquire, records, sibling};

const META: TableDefinition<&str, u64> = TableDefinition::new("meta");
const SCHEMA_KEY: &str = "schema";
const BACKUPS_DIR: &str = "backups";

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[repr(u8)]
pub enum OpenFailure {
    #[error("The store is already in use")]
    Locked = 91,
    #[error("The data folder is missing")]
    MissingFolder,
    #[error("Cannot read or write saved data")]
    Permission,
    #[error("The disk is full")]
    Full,
    #[error("A newer version is required")]
    Newer,
    #[error("The upgrade did not finish")]
    Migration,
    #[error("The data could not be read")]
    Damaged,
    #[error("Try opening the data again")]
    Retry,
}

impl OpenFailure {
    pub const SERVICE_ENV: &'static str = "ORBIST_REPORT_STORE_FAILURE";

    #[must_use]
    pub fn from_exit(code: i32) -> Option<Self> {
        orbist_trace::skip!("Decodes only reserved service startup exit statuses");
        [
            Self::Locked,
            Self::MissingFolder,
            Self::Permission,
            Self::Full,
            Self::Newer,
            Self::Migration,
            Self::Damaged,
            Self::Retry,
        ]
        .into_iter()
        .find(|cause| *cause as i32 == code)
    }

    #[must_use]
    pub fn inspects_data(self) -> bool {
        orbist_trace::skip!("Pure split between causes outside the data and causes inside it");
        !matches!(
            self,
            Self::Locked | Self::MissingFolder | Self::Permission | Self::Full
        )
    }

    #[must_use]
    pub fn from_io(error: &io::Error) -> Self {
        orbist_trace::skip!("Classifies filesystem errors by kind, never by localized text");
        match error.kind() {
            io::ErrorKind::NotFound => Self::MissingFolder,
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => Self::Permission,
            io::ErrorKind::StorageFull
            | io::ErrorKind::QuotaExceeded
            | io::ErrorKind::FileTooLarge => Self::Full,
            io::ErrorKind::WouldBlock => Self::Locked,
            io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => Self::Damaged,
            _ => Self::Retry,
        }
    }
}

impl From<&StoreError> for OpenFailure {
    fn from(error: &StoreError) -> Self {
        orbist_trace::skip!("Preserves the typed store cause across the service boundary");
        match error {
            StoreError::Locked => Self::Locked,
            StoreError::Newer { .. } => Self::Newer,
            StoreError::Migration { .. } => Self::Migration,
            StoreError::Unconfirmed => Self::Retry,
            StoreError::Damaged(_) => Self::Damaged,
            StoreError::Io(source) => Self::from_io(source),
            StoreError::Database(error) => match error.as_ref() {
                redb::Error::DatabaseAlreadyOpen | redb::Error::LockProtocolMismatch => {
                    Self::Locked
                }
                redb::Error::Io(source) => Self::from_io(source),
                redb::Error::Corrupted(_)
                | redb::Error::TableDoesNotExist(_)
                | redb::Error::TableTypeMismatch(_) => Self::Damaged,
                _ => Self::Retry,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryCause {
    Blocked(OpenFailure),
    NewerSchema { found: u64, supported: u64 },
    UnfinishedUpgrade { from: u64, to: u64 },
    Damaged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryAction {
    CreateFolder,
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
    pub failure: OpenFailure,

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
}

#[must_use]
pub fn decide_recovery(facts: RecoveryFacts) -> RecoveryPlan {
    orbist_trace::skip!("Pure decision mapping store facts to safe recovery actions");
    if !matches!(
        facts.failure,
        OpenFailure::Newer | OpenFailure::Damaged | OpenFailure::Migration
    ) {
        let mut plan = RecoveryPlan {
            cause: RecoveryCause::Blocked(facts.failure),
            main_action: RecoveryAction::TryAgain,
            secondary_action: RecoveryAction::TryAgain,
            can_restore: false,
            can_export_readable: false,
        };
        if facts.failure == OpenFailure::MissingFolder {
            plan.main_action = RecoveryAction::CreateFolder;
            plan.secondary_action = RecoveryAction::CreateFolder;
        }
        return plan;
    }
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
        };
    }
    let can_restore = facts.failure == OpenFailure::Damaged
        && facts.verified_backup_count > 0
        && facts.folder_writable;
    let can_export_readable = facts.readable_record_count > 0 && facts.folder_writable;
    if facts.failure == OpenFailure::Migration {
        let from = facts
            .schema_found
            .unwrap_or(facts.schema_supported.saturating_sub(1));
        return RecoveryPlan {
            cause: RecoveryCause::UnfinishedUpgrade {
                from,
                to: facts.schema_supported,
            },
            main_action: RecoveryAction::TryAgain,
            secondary_action: RecoveryAction::OpenDataFolder,
            can_restore,
            can_export_readable,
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
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupInfo {
    replicated: bool,
    pub path: PathBuf,
    pub name: String,
    pub schema: u64,
    pub record_count: usize,
    pub modified_unix_secs: u64,
    pub byte_len: u64,
    pub digest: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryReport {
    pub plan: RecoveryPlan,
    pub kind: OpenFailure,
    pub schema_found: Option<u64>,
    pub schema_supported: u64,
    pub backups: Vec<BackupInfo>,
    pub readable_records: usize,
    pub folder_writable: bool,
    pub disk_full: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreConfirmation<'a> {
    Confirmed {
        store: &'a Path,
        backup: &'a Path,
        digest: [u8; 32],
    },
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreStep {
    AcquireLock,
    VerifyBackup,
    EnsureDir,
    SyncParent,
    CreateOriginalCopy,
    CopyOriginal,
    SyncOriginalCopy,
    PublishOriginalCopy,
    SyncBackupDir,
    CreateStaging,
    CopyBackupToStaging,
    VerifyStaging,
    ResetAccess,
    SyncAccess,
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
    #[error(
        "The backup replaced the store. The original is in {preserved}. Restart to check the restored data. {reason}"
    )]
    Published { preserved: PathBuf, reason: String },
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

fn probe_folder(dir: &Path) -> io::Result<()> {
    orbist_trace::skip!(
        "Checks that the data folder can store bytes without touching existing files"
    );
    let mut probe = tempfile::NamedTempFile::new_in(dir)?;
    probe.write_all(&[0])?;
    probe.as_file().sync_all()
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

fn scan_readable(path: &Path) -> (usize, usize) {
    orbist_trace::skip!("Counts only records that can also be exported without repair");
    let Ok(db) = ReadOnlyDatabase::open(path) else {
        return (0, 0);
    };
    let Ok(read) = db.begin_read() else {
        return (0, 0);
    };
    let mut readable = 0usize;
    let mut skipped = 0usize;
    for scope in Scope::ALL {
        if let Ok((rows, bad)) = records::read_lossy(&read, scope) {
            readable = readable.saturating_add(rows.len());
            skipped = skipped.saturating_add(bad);
        }
    }
    (readable, skipped)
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
    if schema == 0 || schema > supported {
        return Err(RestoreError::InvalidBackup(format!(
            "backup schema {schema} is outside supported versions 1 through {supported}"
        )));
    }
    let db = ReadOnlyDatabase::open(path)
        .map_err(|error| RestoreError::InvalidBackup(error.to_string()))?;
    let read = db
        .begin_read()
        .map_err(|error| RestoreError::InvalidBackup(error.to_string()))?;
    let mut record_count = 0usize;
    let mut replicated = false;
    for scope in Scope::ALL {
        let rows = records::read(&read, scope)
            .map_err(|error| RestoreError::InvalidBackup(error.to_string()))?;
        replicated |= !rows.is_empty() && matches!(scope, Scope::Consensus | Scope::Log);
        record_count = record_count.saturating_add(rows.len());
    }
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("backup.redb")
        .to_owned();
    let mut digest = Sha256::new();

    let mut input = File::open(path).map_err(StoreError::Io)?;
    let mut block = [0; 8192];
    loop {
        let count = input.read(&mut block).map_err(StoreError::Io)?;
        if count == 0 {
            break;
        }
        digest.update(&block[..count]);
    }
    let info = BackupInfo {
        replicated,
        digest: digest.finalize().into(),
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

#[must_use]
pub fn discover_backups(store_path: &Path, supported: u64) -> Vec<BackupInfo> {
    orbist_trace::skip!("Discovers and verifies compatible backups without modifying saved data");
    let dir = data_dir(store_path);
    let stem = store_stem(store_path);
    let mut candidates = BTreeSet::new();
    let prefix = format!("{stem}-");
    if let Ok(entries) = fs::read_dir(dir.join(BACKUPS_DIR)) {
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with(&prefix)
                && path.extension().and_then(|ext| ext.to_str()) == Some("redb")
            {
                candidates.insert(path);
            }
        }
    }
    let prefix = format!("{stem}.backup-");
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(&prefix)
                && path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("redb"))
            {
                candidates.insert(path);
            }
        }
    }
    let legacy = sibling(store_path, "bak");
    if is_regular_file(&legacy) {
        candidates.insert(legacy);
    }
    let mut verified: Vec<BackupInfo> = candidates
        .into_iter()
        .filter_map(|path| verify_backup(&path, supported).ok())
        .filter(|backup| !backup.replicated)
        .collect();
    verified.sort_by(|a, b| {
        b.modified_unix_secs
            .cmp(&a.modified_unix_secs)
            .then_with(|| b.name.cmp(&a.name))
    });
    verified
}

fn at<T>(
    step: RestoreStep,
    result: io::Result<T>,
    hook: &mut impl FnMut(RestoreStep) -> io::Result<()>,
) -> Result<T, RestoreError> {
    orbist_trace::skip!(
        "Attaches the completed recovery step to filesystem errors and fault injection"
    );
    result
        .and_then(|value| hook(step).map(|()| value))
        .map_err(|source| RestoreError::Io { step, source })
}

fn temp_prefix(store: &Path) -> String {
    orbist_trace::skip!("Names private restore scratch files for one store");
    format!(
        ".{}.restore-",
        store.file_name().unwrap_or_default().to_string_lossy()
    )
}

fn restore_temp(store: &Path, dir: &Path) -> io::Result<tempfile::NamedTempFile> {
    orbist_trace::skip!("Creates exclusive scratch files in the destination filesystem");
    tempfile::Builder::new()
        .prefix(&temp_prefix(store))
        .tempfile_in(dir)
}

pub(crate) fn finish_restore(store: &Path) -> io::Result<()> {
    orbist_trace::skip!(
        "Under the exclusive lease, finish a pending rename and discard only abandoned scratch files"
    );
    let parent = data_dir(store);
    let backups = parent.join(BACKUPS_DIR);
    if !fs::symlink_metadata(&backups).is_ok_and(|meta| meta.is_dir()) {
        return Ok(());
    }
    sync_dir(parent)?;
    let prefix = temp_prefix(store);
    for dir in [parent, backups.as_path()] {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if entry
                .file_name()
                .to_string_lossy()
                .strip_prefix(&prefix)
                .is_some_and(|suffix| {
                    suffix.len() == 6 && suffix.bytes().all(|c| c.is_ascii_alphanumeric())
                })
                && is_regular_file(&entry.path())
            {
                drop(fs::remove_file(entry.path()));
            }
        }
    }
    Ok(())
}

fn revoke_restored_access(staging: &Path) -> Result<usize, StoreError> {
    orbist_trace::skip!(
        "Drops pairing grants only on verified restore staging, never on the source copy"
    );
    let changes = {
        let db = ReadOnlyDatabase::open(staging).map_err(StoreError::database)?;
        let read = db.begin_read().map_err(StoreError::database)?;
        let mut changes = Vec::new();
        for scope in [Scope::Devices, Scope::Credentials, Scope::Engine] {
            for row in records::read(&read, scope)? {
                if scope != Scope::Engine
                    || matches!(
                        row.key.as_str(),
                        "desktop/pairing" | "personal-cloud/mobile"
                    )
                    || [
                        "enroll/request/",
                        "remote/desktop/",
                        "remote/request/",
                        "phone/device/",
                        "phone/invite/",
                    ]
                    .iter()
                    .any(|prefix| row.key.starts_with(prefix))
                {
                    changes.push(crate::Change::Delete {
                        scope,
                        key: row.key,
                    });
                }
            }
        }
        changes
    };
    if !changes.is_empty() {
        let db = redb::Database::open(staging).map_err(StoreError::database)?;
        let transaction = db.begin_write().map_err(StoreError::database)?;
        records::apply(&transaction, &changes)?;
        transaction.commit().map_err(StoreError::database)?;
    }
    Ok(changes.len())
}

fn preserve_original(
    store: &Path,
    label: &str,
    hook: &mut impl FnMut(RestoreStep) -> io::Result<()>,
) -> Result<PathBuf, RestoreError> {
    orbist_trace::skip!("Callers record publication only after both directory entries are durable");
    let parent = data_dir(store);
    let dir = parent.join(BACKUPS_DIR);
    at(RestoreStep::EnsureDir, fs::create_dir_all(&dir), hook)?;
    if !fs::symlink_metadata(&dir).map_err(StoreError::Io)?.is_dir() || !is_regular_file(store) {
        return Err(RestoreError::InvalidBackup(
            "expected a regular store and local backup directory".into(),
        ));
    }
    at(RestoreStep::SyncParent, sync_dir(parent), hook)?;
    let dest = unique_backup_path(&dir, &store_stem(store), label).map_err(StoreError::Io)?;
    let mut tmp = at(
        RestoreStep::CreateOriginalCopy,
        restore_temp(store, &dir),
        hook,
    )?;
    let mut original = File::open(store).map_err(StoreError::Io)?;
    at(
        RestoreStep::CopyOriginal,
        io::copy(&mut original, &mut tmp),
        hook,
    )?;
    at(
        RestoreStep::SyncOriginalCopy,
        tmp.as_file().sync_all(),
        hook,
    )?;
    at(
        RestoreStep::PublishOriginalCopy,
        tmp.persist_noclobber(&dest).map_err(|err| err.error),
        hook,
    )?;
    at(RestoreStep::SyncBackupDir, sync_dir(&dir), hook)?;
    Ok(dest)
}

pub fn create_backup(store_path: &Path, supported: u64) -> Result<BackupInfo, RestoreError> {
    let schema = read_schema_readonly(store_path)
        .map_err(|error| RestoreError::InvalidBackup(error.to_string()))?;
    let dest = preserve_original(store_path, &format!("v{schema}"), &mut |_| Ok(()))?;
    let info = verify_backup(&dest, supported)?;
    orbist_trace::event!("store.backup_created", "schema": info.schema, "records": info.record_count);
    Ok(info)
}

pub fn restore_backup(
    store_path: &Path,
    backup_path: &Path,
    supported: u64,
    confirmation: RestoreConfirmation<'_>,
) -> Result<RestoreReceipt, RestoreError> {
    orbist_trace::skip!("Production restore has no fault injector");
    restore_backup_with_hook(store_path, backup_path, supported, confirmation, |_| Ok(()))
}

fn restore_backup_with_hook(
    store_path: &Path,
    backup_path: &Path,
    supported: u64,
    confirmation: RestoreConfirmation<'_>,
    mut hook: impl FnMut(RestoreStep) -> io::Result<()>,
) -> Result<RestoreReceipt, RestoreError> {
    let RestoreConfirmation::Confirmed {
        store,
        backup,
        digest,
    } = confirmation
    else {
        return Err(RestoreError::Unconfirmed);
    };
    if store != store_path || backup != backup_path || store == backup {
        return Err(RestoreError::Unconfirmed);
    }
    let _lease = acquire(&sibling(store_path, "lock"))?;
    at(RestoreStep::AcquireLock, Ok(()), &mut hook)?;
    if let Ok(found) = read_schema_readonly(store_path)
        && found > supported
    {
        return Err(StoreError::Newer { found, supported }.into());
    }
    let backup = verify_backup(backup_path, supported)?;
    if backup.replicated {
        return Err(RestoreError::InvalidBackup(
            "replicated state requires fleet recovery".into(),
        ));
    }
    if digest != backup.digest {
        return Err(RestoreError::Unconfirmed);
    }
    at(RestoreStep::VerifyBackup, Ok(()), &mut hook)?;
    let parent = data_dir(store_path);
    let preserved = preserve_original(store_path, "before-restore", &mut hook)?;
    let mut staging = at(
        RestoreStep::CreateStaging,
        restore_temp(store_path, parent),
        &mut hook,
    )?;
    let mut source = File::open(backup_path).map_err(StoreError::Io)?;
    at(
        RestoreStep::CopyBackupToStaging,
        io::copy(&mut source, &mut staging),
        &mut hook,
    )?;
    at(
        RestoreStep::SyncStaging,
        staging.as_file().sync_all(),
        &mut hook,
    )?;
    let staging = staging.into_temp_path();
    let staged = verify_backup(&staging, supported)?;
    if staged.digest != backup.digest {
        return Err(RestoreError::InvalidBackup("staged copy changed".into()));
    }
    at(RestoreStep::VerifyStaging, Ok(()), &mut hook)?;
    let removed = revoke_restored_access(&staging)?;
    at(RestoreStep::ResetAccess, Ok(()), &mut hook)?;
    at(
        RestoreStep::SyncAccess,
        File::options()
            .write(true)
            .open(&staging)
            .and_then(|file| file.sync_all()),
        &mut hook,
    )?;
    let restored_records = backup.record_count.saturating_sub(removed);
    if removed > 0 && verify_backup(&staging, supported)?.record_count != restored_records {
        return Err(RestoreError::InvalidBackup(
            "unexpected restored record count".into(),
        ));
    }
    staging
        .persist(store_path)
        .map_err(|err| RestoreError::Io {
            step: RestoreStep::ReplaceOriginal,
            source: err.error,
        })?;
    hook(RestoreStep::ReplaceOriginal)
        .and_then(|()| sync_dir(parent))
        .and_then(|()| hook(RestoreStep::SyncDir))
        .map_err(|error| RestoreError::Published {
            preserved: preserved.clone(),
            reason: error.to_string(),
        })?;
    orbist_trace::event!("store.backup_restored", "schema": backup.schema, "records": backup.record_count);
    Ok(RestoreReceipt {
        restored_from: backup.path,
        preserved_original: Some(preserved),
        backup_schema: backup.schema,
        restored_records,
    })
}

pub fn export_readable(
    store_path: &Path,
    destination: &Path,
) -> Result<ReadableExportReceipt, StoreError> {
    let db = ReadOnlyDatabase::open(store_path).map_err(StoreError::database)?;
    let read = db.begin_read().map_err(StoreError::database)?;
    let schema = read.open_table(META).ok().and_then(|table| {
        table
            .get(SCHEMA_KEY)
            .ok()
            .flatten()
            .map(|entry| entry.value())
    });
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
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(destination)?;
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

#[must_use]
pub fn inspect(store_path: &Path, supported: u64, failure: OpenFailure) -> RecoveryReport {
    let dir = data_dir(store_path);
    if !failure.inspects_data() {
        return unavailable(failure, supported);
    }
    let _lease = match acquire(&sibling(store_path, "lock")) {
        Ok(lease) => lease,
        Err(error) => return unavailable(OpenFailure::from(&error), supported),
    };
    if let Err(error) = probe_folder(dir) {
        return unavailable(OpenFailure::from_io(&error), supported);
    }
    let staging = sibling(store_path, "migrating");
    let blocked = fs::symlink_metadata(&staging).is_ok_and(|meta| !meta.is_file());
    let version = crate::migration::version(store_path);
    let schema_found = version.as_ref().ok().copied();
    let (readable_records, skipped) = if schema_found.is_some_and(|found| found > supported) {
        (0, 0)
    } else {
        scan_readable(store_path)
    };
    let kind = match version {
        Ok(found) if found > supported => OpenFailure::Newer,
        Ok(_) if blocked || failure == OpenFailure::Migration => OpenFailure::Migration,
        Ok(_) if skipped > 0 => OpenFailure::Damaged,
        Ok(_) => OpenFailure::Retry,
        Err(error) => match OpenFailure::from(&error) {
            OpenFailure::MissingFolder if dir.is_dir() => OpenFailure::Retry,
            cause => cause,
        },
    };
    if kind == OpenFailure::Damaged {
        let destination = dir.join(BACKUPS_DIR);
        match fs::symlink_metadata(&destination) {
            Ok(meta) if !meta.is_dir() => return unavailable(OpenFailure::Retry, supported),
            Ok(_) => {
                if let Err(error) = probe_folder(&destination) {
                    return unavailable(OpenFailure::from_io(&error), supported);
                }
            }
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return unavailable(OpenFailure::from_io(&error), supported);
            }
            Err(_) => {}
        }
    }
    let backups = if kind == OpenFailure::Damaged {
        discover_backups(store_path, supported)
    } else {
        Vec::new()
    };
    let mut report = unavailable(kind, supported);
    report.schema_found = schema_found;
    report.readable_records = readable_records;
    report.backups = backups;
    report.folder_writable = true;
    report.plan = decide_recovery(RecoveryFacts {
        schema_found,
        schema_supported: supported,
        failure: kind,
        verified_backup_count: report.backups.len(),
        readable_record_count: readable_records,
        folder_writable: true,
    });
    orbist_trace::event!("store.recovery_inspected", "backups": report.backups.len(), "readable":readable_records);
    report
}

fn unavailable(failure: OpenFailure, supported: u64) -> RecoveryReport {
    orbist_trace::event!("store.open_blocked","cause":failure as u8);
    RecoveryReport {
        plan: decide_recovery(RecoveryFacts {
            schema_found: None,
            schema_supported: supported,
            failure,
            verified_backup_count: 0,
            readable_record_count: 0,
            folder_writable: false,
        }),
        schema_found: None,
        schema_supported: supported,
        backups: vec![],
        readable_records: 0,
        folder_writable: false,
        disk_full: failure == OpenFailure::Full,
        kind: failure,
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::*;

    fn any_facts() -> RecoveryFacts {
        orbist_trace::skip!("Constructs symbolic inputs for Kani only");
        RecoveryFacts {
            schema_found: if kani::any() { Some(kani::any()) } else { None },
            schema_supported: kani::any(),
            failure: OpenFailure::from_exit(i32::from(kani::any::<u8>()))
                .unwrap_or(OpenFailure::Retry),
            verified_backup_count: kani::any(),
            readable_record_count: kani::any(),
            folder_writable: kani::any(),
        }
    }

    #[kani::proof]
    #[kani::unwind(10)]
    fn recovery_refuses_unsafe_restore_and_export() {
        orbist_trace::skip!("Symbolic recovery inputs exist only during Kani verification");
        let facts = any_facts();
        let plan = decide_recovery(facts);
        kani::cover!(facts.verified_backup_count == 0 && !plan.can_restore);
        kani::cover!(!facts.folder_writable && !plan.can_export_readable);
        if facts.verified_backup_count == 0 || !facts.folder_writable {
            assert!(!plan.can_restore);
        }
        if facts.readable_record_count == 0 || !facts.folder_writable {
            assert!(!plan.can_export_readable);
        }
        if let Some(found) = facts.schema_found
            && found > facts.schema_supported
            && matches!(
                facts.failure,
                OpenFailure::Newer | OpenFailure::Damaged | OpenFailure::Migration
            )
        {
            assert!(matches!(plan.cause, RecoveryCause::NewerSchema { .. }));
            assert!(!plan.can_restore);
            assert_eq!(plan.main_action, RecoveryAction::CheckForUpdates);
        }
    }

    #[kani::proof]
    #[kani::unwind(10)]
    fn decide_recovery_main_action_is_always_safe_and_consistent() {
        orbist_trace::skip!("Symbolic recovery inputs exist only during Kani verification");
        let facts = any_facts();
        let plan = decide_recovery(facts);
        kani::cover!(matches!(plan.cause, RecoveryCause::NewerSchema { .. }));
        kani::cover!(matches!(plan.main_action, RecoveryAction::OpenDataFolder));
        if !facts.failure.inspects_data() {
            assert_eq!(plan.cause, RecoveryCause::Blocked(facts.failure));
        }
        match plan.cause {
            RecoveryCause::Blocked(reason) => {
                assert!(!plan.can_restore && !plan.can_export_readable);
                assert_eq!(
                    plan.main_action,
                    if reason == OpenFailure::MissingFolder {
                        RecoveryAction::CreateFolder
                    } else {
                        RecoveryAction::TryAgain
                    }
                );
            }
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
            failure: OpenFailure::Migration,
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

        let upgrade = decide_recovery(RecoveryFacts {
            schema_found: Some(1),
            schema_supported: 2,
            failure: OpenFailure::Migration,
            verified_backup_count: 0,
            readable_record_count: 2,
            folder_writable: true,
        });
        assert!(matches!(
            upgrade.cause,
            RecoveryCause::UnfinishedUpgrade { from: 1, to: 2 }
        ));
        assert_eq!(upgrade.main_action, RecoveryAction::TryAgain);
        assert!(!upgrade.can_restore);
        assert!(upgrade.can_export_readable);

        let damaged_with_backup = decide_recovery(RecoveryFacts {
            schema_found: None,
            schema_supported: 1,
            failure: OpenFailure::Damaged,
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
            failure: OpenFailure::Damaged,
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
            failure: OpenFailure::Damaged,
            verified_backup_count: 2,
            readable_record_count: 5,
            folder_writable: false,
        });
        assert_eq!(damaged_readonly.main_action, RecoveryAction::OpenDataFolder);
        assert!(!damaged_readonly.can_restore);
        assert!(!damaged_readonly.can_export_readable);
    }

    const STEPS: &[RestoreStep] = &[
        RestoreStep::AcquireLock,
        RestoreStep::VerifyBackup,
        RestoreStep::EnsureDir,
        RestoreStep::SyncParent,
        RestoreStep::CreateOriginalCopy,
        RestoreStep::CopyOriginal,
        RestoreStep::SyncOriginalCopy,
        RestoreStep::PublishOriginalCopy,
        RestoreStep::SyncBackupDir,
        RestoreStep::CreateStaging,
        RestoreStep::CopyBackupToStaging,
        RestoreStep::SyncStaging,
        RestoreStep::VerifyStaging,
        RestoreStep::ResetAccess,
        RestoreStep::SyncAccess,
        RestoreStep::ReplaceOriginal,
        RestoreStep::SyncDir,
    ];
    const CORRUPT: &[u8] = b"damaged data with irreplaceable contents";

    fn assert_restart(store: &Path, backup: &Path, step: RestoreStep, selected: &[u8]) {
        assert_eq!(fs::read(backup).unwrap(), selected);
        let dir = data_dir(store);
        let original_kept = fs::read_dir(dir.join(BACKUPS_DIR))
            .into_iter()
            .flatten()
            .flatten()
            .any(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .contains("before-restore")
                    && fs::read(entry.path()).unwrap() == CORRUPT
            });
        if matches!(step, RestoreStep::ReplaceOriginal | RestoreStep::SyncDir) {
            assert!(original_kept, "lost original after {step:?}");
            assert_eq!(fs::read(store).unwrap(), selected);
            assert_eq!(
                Store::open(store)
                    .unwrap()
                    .records(Scope::Engine)
                    .unwrap()
                    .len(),
                2
            );
        } else {
            assert_eq!(fs::read(store).unwrap(), CORRUPT);
            let error = Store::open(store).err().unwrap();
            let report = inspect(store, 1, OpenFailure::from(&error));
            assert_eq!(report.plan.cause, RecoveryCause::Damaged);
            assert_eq!(report.plan.main_action, RecoveryAction::RestoreBackup);
            assert!(report.backups.iter().any(|info| info.path == backup));
            assert_eq!(fs::read(store).unwrap(), CORRUPT);
        }
        for folder in [dir.to_owned(), dir.join(BACKUPS_DIR)] {
            assert!(
                !fs::read_dir(folder)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .any(|entry| entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with(&temp_prefix(store)))
            );
        }
    }

    #[test]
    fn restore_survives_exit_full_disk_and_read_only_after_each_step() {
        const CHILD: &str = "ORBIST_RESTORE_CRASH_AT";
        if let Ok(index) = std::env::var(CHILD) {
            let step = STEPS[index.parse::<usize>().unwrap()];
            let store = PathBuf::from(std::env::var_os("ORBIST_RESTORE_PATH").unwrap());
            let backup = sibling(&store, "bak");
            restore_backup_with_hook(
                &store,
                &backup,
                1,
                RestoreConfirmation::Confirmed {
                    store: &store,
                    backup: &backup,
                    digest: verify_backup(&backup, 1).unwrap().digest,
                },
                |done| {
                    if done == step {
                        std::process::exit(73);
                    }
                    Ok(())
                },
            )
            .unwrap();
            panic!("missed {step:?}");
        }
        let seed = tempfile::tempdir().unwrap();
        let path = seed.path().join("data");
        drop(seed_store(&path));
        let selected = fs::read(path).unwrap();
        for (index, &step) in STEPS.iter().enumerate() {
            for failure in [
                None,
                Some(io::ErrorKind::StorageFull),
                Some(io::ErrorKind::ReadOnlyFilesystem),
            ] {
                let dir = tempfile::tempdir().unwrap();
                let store = dir.path().join("orbist.redb");
                let backup = sibling(&store, "bak");
                fs::write(&store, CORRUPT).unwrap();
                fs::write(&backup, &selected).unwrap();
                if let Some(kind) = failure {
                    let mut completed_steps = Vec::new();
                    let result = restore_backup_with_hook(
                        &store,
                        &backup,
                        1,
                        RestoreConfirmation::Confirmed {
                            store: &store,
                            backup: &backup,
                            digest: verify_backup(&backup, 1).unwrap().digest,
                        },
                        |done| {
                            completed_steps.push(done);
                            if done == step {
                                return Err(kind.into());
                            }
                            Ok(())
                        },
                    );
                    assert_eq!(completed_steps, &STEPS[..=index]);
                    assert!(result.is_err(), "{step:?} {kind:?}");
                } else {
                    let status = std::process::Command::new(std::env::current_exe().unwrap())
                        .args(["--exact", "recovery::tests::restore_survives_exit_full_disk_and_read_only_after_each_step"])
                        .env(CHILD, index.to_string()).env("ORBIST_RESTORE_PATH", &store)
                        .output().unwrap();
                    assert_eq!(status.status.code(), Some(73), "{step:?} {status:?}");
                }
                assert_restart(&store, &backup, step, &selected);
            }
        }
    }

    #[test]
    fn restore_refuses_unconfirmed_and_preserves_original() {
        let dir = tempfile::tempdir().unwrap();
        let store_path = dir.path().join("orbist.redb");
        drop(seed_store(&store_path));
        let backup = create_backup(&store_path, 1).unwrap();
        let corrupt = b"corrupted bytes kept intact";
        fs::write(&store_path, corrupt).unwrap();

        let refused = restore_backup(&store_path, &backup.path, 1, RestoreConfirmation::Missing);
        assert!(matches!(refused, Err(RestoreError::Unconfirmed)));
        assert_eq!(fs::read(&store_path).unwrap(), corrupt);

        let receipt = restore_backup(
            &store_path,
            &backup.path,
            1,
            RestoreConfirmation::Confirmed {
                store: &store_path,
                backup: &backup.path,
                digest: backup.digest,
            },
        )
        .unwrap();
        assert_eq!(receipt.restored_records, 2);
        let preserved = receipt.preserved_original.unwrap();
        assert_eq!(fs::read(preserved).unwrap(), corrupt);
        let reopened = Store::open(&store_path).unwrap();
        assert_eq!(reopened.records(Scope::Engine).unwrap().len(), 2);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn restore_fails_closed_on_a_real_file_size_limit() {
        const KEY: &str = "ORBIST_LIMIT_RESTORE";
        if let Some(path) = std::env::var_os(KEY) {
            let store = PathBuf::from(path);
            let backup = sibling(&store, "bak");
            let result = restore_backup(
                &store,
                &backup,
                1,
                RestoreConfirmation::Confirmed {
                    store: &store,
                    backup: &backup,
                    digest: verify_backup(&backup, 1).unwrap().digest,
                },
            );
            assert!(
                matches!(result, Err(RestoreError::Io {step: RestoreStep::CopyOriginal, source}) if OpenFailure::from_io(&source) == OpenFailure::Full)
            );
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("orbist.redb");
        let backup = sibling(&store, "bak");
        drop(seed_store(&backup));
        let bytes = fs::read(&backup).unwrap();
        let original = vec![7; 16384];
        fs::write(&store, &original).unwrap();
        let output = std::process::Command::new("bash")
            .args(["-c", r#"trap '' XFSZ && ulimit -f 1 && exec "$1" --exact recovery::tests::restore_fails_closed_on_a_real_file_size_limit"#, "limit"])
            .arg(std::env::current_exe().unwrap()).env(KEY, &store).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(fs::read(&store).unwrap(), original);
        assert_eq!(fs::read(&backup).unwrap(), bytes);
        let report = inspect(&store, 1, OpenFailure::Full);
        assert!(report.disk_full && !report.plan.can_restore);
        assert_eq!(report.plan.main_action, RecoveryAction::TryAgain);
    }

    #[test]
    fn consent_does_not_follow_a_changed_copy_or_another_store() {
        let root = tempfile::tempdir().unwrap();
        let store = root.path().join("orbist.redb");
        let prefs = root.path().join("desktop.redb");
        drop(seed_store(&store));
        drop(seed_store(&prefs));
        let selected = create_backup(&store, 1).unwrap();
        create_backup(&prefs, 1).unwrap();
        let probe = sibling(&store, "probe");
        fs::write(&store, CORRUPT).unwrap();
        fs::hard_link(&store, &probe).unwrap();
        assert!(Store::open(&store).is_err());
        assert_eq!(fs::read(&probe).unwrap(), CORRUPT);
        assert_eq!(discover_backups(&store, 1), vec![selected.clone()]);
        let replacement = root.path().join("replacement");
        drop(Store::open(&replacement).unwrap());
        fs::copy(replacement, &selected.path).unwrap();
        let result = restore_backup(
            &store,
            &selected.path,
            1,
            RestoreConfirmation::Confirmed {
                store: &store,
                backup: &selected.path,
                digest: selected.digest,
            },
        );
        assert!(matches!(result, Err(RestoreError::Unconfirmed)));
        assert_eq!(fs::read(&store).unwrap(), CORRUPT);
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
        let bad = dir.path().join("backups").join("orbist-bad.redb");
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
        let parsed: serde_json::Value = serde_json::from_slice(&fs::read(&dest).unwrap()).unwrap();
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

        let report = inspect(&store_path, 1, OpenFailure::Damaged);
        if !report.folder_writable {
            assert!(!report.plan.can_restore);
            assert!(!report.plan.can_export_readable);
            assert_eq!(report.plan.main_action, RecoveryAction::TryAgain);
            let err = restore_backup(
                &store_path,
                &backup.path,
                1,
                RestoreConfirmation::Confirmed {
                    store: &store_path,
                    backup: &backup.path,
                    digest: backup.digest,
                },
            );
            assert!(err.is_err());
            assert_eq!(fs::read(&store_path).unwrap(), corrupt);
        }

        fs::set_permissions(dir.path(), fs::Permissions::from_mode(original_mode)).unwrap();
    }

    #[test]
    fn all_store_errors_keep_their_typed_cause() {
        for (error, expected) in [
            (StoreError::Locked, OpenFailure::Locked),
            (
                StoreError::Newer {
                    found: 3,
                    supported: 1,
                },
                OpenFailure::Newer,
            ),
            (
                StoreError::Migration {
                    from: 1,
                    to: 2,
                    reason: "damaged".into(),
                },
                OpenFailure::Migration,
            ),
            (StoreError::Unconfirmed, OpenFailure::Retry),
            (
                StoreError::Damaged("permission denied".into()),
                OpenFailure::Damaged,
            ),
            (
                StoreError::Io(io::Error::new(io::ErrorKind::PermissionDenied, "damaged")),
                OpenFailure::Permission,
            ),
            (
                StoreError::database(redb::Error::DatabaseAlreadyOpen),
                OpenFailure::Locked,
            ),
            (
                StoreError::database(redb::Error::Corrupted("locked".into())),
                OpenFailure::Damaged,
            ),
        ] {
            assert_eq!(OpenFailure::from(&error), expected);
            assert_eq!(OpenFailure::from_exit(expected as i32), Some(expected));
        }
        assert_eq!(OpenFailure::from_exit(1), None);
    }

    #[test]
    fn held_lease_precedes_backup_discovery() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("orbist.redb");
        drop(seed_store(&path));
        create_backup(&path, 1).unwrap();
        let _holder = Store::open(&path).unwrap();
        let error = Store::open(&path).unwrap_err();
        assert_eq!(OpenFailure::from(&error), OpenFailure::Locked);
        assert_eq!(
            inspect(&path, 1, OpenFailure::Damaged).kind,
            OpenFailure::Locked
        );
        let report = inspect(&path, 1, OpenFailure::from(&error));
        assert_eq!(report.backups, Vec::<BackupInfo>::new());
        assert_eq!(report.plan.main_action, RecoveryAction::TryAgain);
        assert!(!report.plan.can_restore && !report.plan.can_export_readable);
    }

    #[test]
    fn missing_data_folder_is_not_damage() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("gone/orbist.redb");
        let error = Store::open(&path).unwrap_err();
        let report = inspect(&path, 1, OpenFailure::from(&error));
        assert_eq!(report.plan.main_action, RecoveryAction::CreateFolder);
    }

    #[test]
    fn permission_denied_is_not_damage() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("orbist.redb");
        let _service = seed_store(&path);
        let error = StoreError::Io(io::ErrorKind::PermissionDenied.into());
        let report = inspect(&path, 1, OpenFailure::from(&error));
        assert_eq!(report.kind, OpenFailure::Permission);
        for failure in [OpenFailure::MissingFolder, OpenFailure::Full] {
            assert!(!failure.inspects_data());
            assert_eq!(inspect(&path, 1, failure).kind, failure);
        }
    }

    #[test]
    fn restart_cleans_only_owned_restore_temps() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("orbist.redb");
        drop(seed_store(&path));
        let backup = create_backup(&path, 1).unwrap();
        let kept = root.path().join("backups/.tmp-unrelated");
        fs::write(&kept, b"mine").unwrap();
        for folder in [root.path().to_owned(), root.path().join("backups")] {
            let tmp = folder.join(".orbist.redb.restore-123456");
            fs::write(&tmp, b"interrupted").unwrap();
            drop(Store::open(&path).unwrap());
            assert!(!tmp.exists());
        }
        assert!(backup.path.exists() && kept.exists());
    }

    #[test]
    fn killed_writer_needs_retry_not_restore() {
        const KEY: &str = "ORBIST_KILLED_WRITER";
        if let Some(path) = std::env::var_os(KEY) {
            let store = Store::open(Path::new(&path)).unwrap();
            let _write = store.database.begin_write().unwrap();
            std::process::exit(73);
        }
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("orbist.redb");
        drop(seed_store(&path));
        create_backup(&path, 1).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "recovery::tests::killed_writer_needs_retry_not_restore",
            ])
            .env(KEY, &path)
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(73));
        let report = inspect(&path, 1, OpenFailure::Retry);
        assert_eq!(report.plan.main_action, RecoveryAction::TryAgain);
        assert!(!report.plan.can_restore);
        assert_eq!(
            Store::open(&path)
                .unwrap()
                .records(Scope::Engine)
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn restoring_a_copy_requires_pairing_again() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("orbist.redb");
        let store = seed_store(&path);
        let grants = [
            (Scope::Devices, "old member"),
            (Scope::Credentials, "spent code"),
            (Scope::Engine, "enroll/request/pending"),
            (Scope::Engine, "desktop/pairing"),
            (Scope::Engine, "remote/desktop/key"),
            (Scope::Engine, "remote/request/pending"),
            (Scope::Engine, "phone/device/old"),
            (Scope::Engine, "phone/invite/code"),
            (Scope::Engine, "personal-cloud/mobile"),
        ];
        for (scope, key) in grants {
            store
                .apply(&[Change::Put(Record {
                    scope,
                    key: key.into(),
                    updated_at: 1,
                    value: json!({"revoked":false,"counter":1}),
                })])
                .unwrap();
        }
        drop(store);
        let backup = create_backup(&path, 1).unwrap();
        fs::write(&path, CORRUPT).unwrap();
        let receipt = restore_backup(
            &path,
            &backup.path,
            1,
            RestoreConfirmation::Confirmed {
                store: &path,
                backup: &backup.path,
                digest: backup.digest,
            },
        )
        .unwrap();
        let reopened = Store::open(&path).unwrap();
        for (scope, key) in grants {
            assert!(reopened.lookup(scope, key).unwrap().is_none(), "{key}");
        }
        assert_eq!(reopened.records(Scope::Engine).unwrap().len(), 2);
        assert_eq!(verify_backup(&backup.path, 1).unwrap(), backup);
        assert_eq!(
            fs::read(receipt.preserved_original.unwrap()).unwrap(),
            CORRUPT
        );
    }

    #[test]
    fn replication_history_is_never_replayed_by_local_restore() {
        for scope in [Scope::Log, Scope::Consensus] {
            let root = tempfile::tempdir().unwrap();
            let path = root.path().join("orbist.redb");
            let store = seed_store(&path);
            store
                .apply(&[Change::Put(Record {
                    scope,
                    key: "old".into(),
                    updated_at: 1,
                    value: json!({"revoked":false}),
                })])
                .unwrap();
            drop(store);
            let backup = create_backup(&path, 1).unwrap();
            fs::write(&path, CORRUPT).unwrap();
            assert_eq!(discover_backups(&path, 1), Vec::<BackupInfo>::new());
            assert!(matches!(
                restore_backup(
                    &path,
                    &backup.path,
                    1,
                    RestoreConfirmation::Confirmed {
                        store: &path,
                        backup: &backup.path,
                        digest: backup.digest
                    }
                ),
                Err(RestoreError::InvalidBackup(_))
            ));
            assert_eq!(fs::read(&path).unwrap(), CORRUPT);
        }
    }

    #[test]
    fn blocked_backup_directory_never_offers_restore() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("orbist.redb");
        drop(seed_store(&path));
        fs::copy(&path, sibling(&path, "bak")).unwrap();
        fs::write(root.path().join("backups"), b"keep").unwrap();
        fs::write(&path, CORRUPT).unwrap();
        let report = inspect(&path, 1, OpenFailure::Damaged);
        assert!(!report.plan.can_restore);
        assert_eq!(fs::read(root.path().join("backups")).unwrap(), b"keep");
    }
}
