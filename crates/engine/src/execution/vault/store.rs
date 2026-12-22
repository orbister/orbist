use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
};

use secrecy::zeroize::Zeroizing;
#[cfg(unix)]
use {
    rustix::fs::{self as at, AtFlags, Mode, OFlags},
    std::fs::OpenOptions,
    std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
};

use super::{VaultError, sealed::random, unavailable};

#[cfg(test)]
pub(super) enum StoreFault {
    Write { name: String, panic: bool },
    Sync { fail: bool },
    Remove { name: String, panic: bool },
}

#[cfg(test)]
std::thread_local! {
    static FAULT: std::cell::RefCell<Option<StoreFault>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(super) struct FaultGuard;

#[cfg(test)]
impl Drop for FaultGuard {
    fn drop(&mut self) {
        FAULT.with(|cell| {
            cell.borrow_mut().take();
        });
    }
}

#[cfg(test)]
pub(super) fn inject_fault(fault: StoreFault) -> FaultGuard {
    FAULT.with(|cell| {
        *cell.borrow_mut() = Some(fault);
    });
    FaultGuard
}

#[cfg(test)]
fn check_write_fault(target: &str) -> Result<(), VaultError> {
    let hit = FAULT.with(|cell| {
        let mut slot = cell.borrow_mut();
        match slot.as_ref() {
            Some(StoreFault::Write { name, panic }) if name == target => {
                let panic = *panic;
                slot.take();
                Some(panic)
            }
            _ => None,
        }
    });
    match hit {
        Some(true) => panic!("simulated vault write interruption"),
        Some(false) => Err(unavailable(())),
        None => Ok(()),
    }
}

#[cfg(test)]
fn check_remove_fault(target: &str) -> Result<(), VaultError> {
    let hit = FAULT.with(|cell| {
        let mut slot = cell.borrow_mut();
        match slot.as_ref() {
            Some(StoreFault::Remove { name, panic }) if name == target => {
                let panic = *panic;
                slot.take();
                Some(panic)
            }
            _ => None,
        }
    });
    match hit {
        Some(true) => panic!("simulated vault remove interruption"),
        Some(false) => Err(unavailable(())),
        None => Ok(()),
    }
}

#[cfg(test)]
fn sync_faulted() -> bool {
    FAULT.with(|cell| {
        matches!(
            cell.borrow().as_ref(),
            Some(StoreFault::Sync { fail: true })
        )
    })
}

pub(super) struct Store {
    #[cfg(unix)]
    dir: File,
    #[cfg(not(unix))]
    dir: std::path::PathBuf,
    #[cfg(not(unix))]
    _lock: File,
}

impl Store {
    pub(super) fn open(dir: &Path) -> Result<Self, VaultError> {
        let parent = dir.parent().ok_or_else(|| unavailable(()))?;
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(unavailable)?;
            if !parent.symlink_metadata().map_err(unavailable)?.is_dir() {
                return Err(unavailable(()));
            }
        }
        #[cfg(unix)]
        let created = fs::DirBuilder::new().mode(0o700).create(dir);
        #[cfg(not(unix))]
        let created = fs::create_dir(dir);
        match created {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(unavailable(err)),
        }
        if !dir.symlink_metadata().map_err(unavailable)?.is_dir() {
            return Err(unavailable(()));
        }
        #[cfg(unix)]
        {
            let dir = OpenOptions::new()
                .read(true)
                .custom_flags((OFlags::DIRECTORY | OFlags::NOFOLLOW).bits().cast_signed())
                .open(dir)
                .map_err(unavailable)?;
            let meta = dir.metadata().map_err(unavailable)?;
            if meta.uid() != rustix::process::geteuid().as_raw() {
                return Err(unavailable(()));
            }
            if meta.mode() & 0o077 != 0 {
                dir.set_permissions(fs::Permissions::from_mode(0o700))
                    .map_err(unavailable)?;
            }
            dir.lock().map_err(unavailable)?;
            Ok(Self { dir })
        }
        #[cfg(not(unix))]
        {
            let lock = open_regular(&dir.join(".lock"), true).map_err(unavailable)?;
            lock.lock().map_err(unavailable)?;
            Ok(Self {
                dir: dir.to_owned(),
                _lock: lock,
            })
        }
    }

    pub(super) fn read_value(
        &self,
        name: &str,
        limit: u64,
    ) -> Result<Option<Zeroizing<Vec<u8>>>, VaultError> {
        #[cfg(unix)]
        let opened = at::openat(
            &self.dir,
            name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map(File::from)
        .map_err(io::Error::from);
        #[cfg(not(unix))]
        let opened = open_regular(&self.dir.join(name), false);
        let file = match opened {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(unavailable(e)),
        };
        let meta = file.metadata().map_err(unavailable)?;
        if !meta.is_file() || meta.len() > limit {
            return Err(unavailable(()));
        }
        #[cfg(unix)]
        if meta.nlink() != 1
            || meta.uid() != rustix::process::geteuid().as_raw()
            || meta.mode() & 0o077 != 0
        {
            return Err(unavailable(()));
        }
        let size = usize::try_from(meta.len()).map_err(unavailable)?;
        let mut bytes = Zeroizing::new(vec![0; size]);
        (&file).read_exact(&mut bytes).map_err(unavailable)?;
        Ok(Some(bytes))
    }

    pub(super) fn synced(&self) -> bool {
        orbist_trace::skip!("The vault records deferred cleanup after a sync failure");
        #[cfg(test)]
        if sync_faulted() {
            return false;
        }
        #[cfg(unix)]
        {
            self.dir.sync_all().is_ok()
        }
        #[cfg(not(unix))]
        {
            true
        }
    }

    pub(super) fn write(&self, name: &str, bytes: &[u8]) -> Result<(), VaultError> {
        orbist_trace::skip!("Vault metadata is private to the device");
        self.commit(name, bytes)?
            .then_some(())
            .ok_or_else(|| unavailable(()))
    }

    #[cfg(unix)]
    pub(super) fn commit(&self, name: &str, bytes: &[u8]) -> Result<bool, VaultError> {
        orbist_trace::skip!("Private vault files are committed under the directory lock");
        let mut id = [0; 16];
        random(&mut id)?;
        let temp = format!(".{:032x}.tmp", u128::from_ne_bytes(id));
        let mut file = File::from(
            at::openat(
                &self.dir,
                temp.as_str(),
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::from_raw_mode(0o600),
            )
            .map_err(unavailable)?,
        );
        let result = file
            .write_all(bytes)
            .and_then(|()| file.sync_all())
            .and_then(|()| {
                #[cfg(test)]
                if check_write_fault(name).is_err() {
                    return Err(io::Error::other("simulated write fault"));
                }
                at::renameat(&self.dir, temp.as_str(), &self.dir, name).map_err(io::Error::from)
            });
        if let Err(err) = result {
            self.remove(&temp)?;
            return Err(unavailable(err));
        }
        Ok(self.synced())
    }

    #[cfg(not(unix))]
    pub(super) fn commit(&self, name: &str, bytes: &[u8]) -> Result<bool, VaultError> {
        orbist_trace::skip!("Private vault files are committed under the directory lock");
        #[cfg(test)]
        check_write_fault(name)?;
        let mut temp = tempfile::NamedTempFile::new_in(&self.dir).map_err(unavailable)?;
        temp.write_all(bytes).map_err(unavailable)?;
        temp.as_file().sync_all().map_err(unavailable)?;
        temp.persist(self.dir.join(name)).map_err(unavailable)?;
        Ok(self.synced())
    }

    pub(super) fn remove(&self, name: &str) -> Result<(), VaultError> {
        orbist_trace::skip!("Vault file removal operates only on private local metadata");
        #[cfg(test)]
        check_remove_fault(name)?;
        #[cfg(unix)]
        let result = at::unlinkat(&self.dir, name, AtFlags::empty()).map_err(io::Error::from);
        #[cfg(not(unix))]
        let result = fs::remove_file(self.dir.join(name));
        match result {
            Ok(()) => {
                #[cfg(unix)]
                self.dir.sync_all().map_err(unavailable)?;
                Ok(())
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(unavailable(err)),
        }
    }

    #[cfg(unix)]
    pub(super) fn master(&self, create: bool) -> Result<Zeroizing<Vec<u8>>, VaultError> {
        if let Some(key) = self.read_value(".master", 32)? {
            return Ok(key);
        }
        if !create {
            return Err(unavailable(()));
        }
        let mut key = Zeroizing::new(vec![0; 32]);
        random(&mut key)?;
        self.write(".master", &key)?;
        Ok(key)
    }
}

#[cfg(not(unix))]
impl Store {
    pub(super) fn master(&self, create: bool) -> Result<Zeroizing<Vec<u8>>, VaultError> {
        use sha2::{Digest, Sha256};
        use std::fmt::Write as _;
        let mut id = String::with_capacity(64);
        for byte in Sha256::digest(self.dir.as_os_str().as_encoded_bytes()) {
            write!(id, "{byte:02x}").map_err(unavailable)?;
        }
        let entry = keyring::Entry::new("orbist-vault-key", &id).map_err(unavailable)?;
        match entry.get_secret() {
            Ok(key) => Ok(Zeroizing::new(key)),
            Err(keyring::Error::NoEntry) if create => {
                let mut key = Zeroizing::new(vec![0; 32]);
                random(&mut key)?;
                entry.set_secret(&key).map_err(unavailable)?;
                Ok(key)
            }
            Err(error) => Err(unavailable(error)),
        }
    }
}

#[cfg(not(unix))]
fn open_regular(path: &Path, create: bool) -> io::Result<File> {
    let mut options = File::options();
    options.read(true).write(create).create(create);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    if path.symlink_metadata().is_ok_and(|meta| !meta.is_file()) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}
