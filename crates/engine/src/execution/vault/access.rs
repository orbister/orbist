use super::{DeviceVault, Store, Vault, VaultError, unavailable};
use secrecy::SecretString;
use std::{path::Path, time::SystemTime};

const HISTORY: &str = ".reads";

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct SecretRead {
    pub name: String,
    pub scope: String,
    pub seconds: u64,
}

#[derive(Debug)]
pub struct TaskVault {
    device: DeviceVault,
    scope: &'static str,
}

fn reads(store: &Store) -> Result<Vec<SecretRead>, VaultError> {
    orbist_trace::skip!("Access metadata stays on this computer");
    store.read_value(HISTORY, 16 * 1024 * 1024)?.map_or_else(
        || Ok(Vec::new()),
        |bytes| serde_json::from_slice(&bytes).map_err(unavailable),
    )
}

impl TaskVault {
    #[must_use]
    pub fn new(data: &Path, scope: &'static str) -> Self {
        orbist_trace::skip!("Binds the caller's disclosure scope without reading a credential");
        Self {
            device: DeviceVault::new(data),
            scope,
        }
    }

    #[must_use]
    pub fn status(&self) -> (&'static str, bool) {
        orbist_trace::skip!("Credential store availability is local settings data");
        match self
            .device
            .keyring
            .load(&self.device.entry("settings-probe"))
        {
            Ok(_) => ("System keyring", true),
            Err(error) if cfg!(unix) && error.0 == super::OFFLINE => {
                ("Secret Service unavailable · sealed device vault", true)
            }
            Err(_) => ("System keyring locked or unavailable", false),
        }
    }

    pub fn history(&self) -> Result<Vec<SecretRead>, VaultError> {
        orbist_trace::skip!("Read history is private to the device");
        reads(&Store::open(&self.device.folder)?)
    }

    pub fn clear(&self) -> Result<(), VaultError> {
        orbist_trace::event!("vault.history_cleared");
        Store::open(&self.device.folder)?.remove(HISTORY)
    }

    pub fn export(&self) -> Result<std::path::PathBuf, VaultError> {
        orbist_trace::event!("vault.history_export");
        let store = Store::open(&self.device.folder)?;
        let name = ".access-history.json";
        store.write(
            name,
            &serde_json::to_vec_pretty(&reads(&store)?).map_err(unavailable)?,
        )?;
        Ok(self.device.folder.join(name))
    }
}

impl Vault for TaskVault {
    fn contains(&self, name: &str) -> Result<bool, VaultError> {
        orbist_trace::skip!("Availability checks do not disclose credentials or record a read");
        self.device.contains(&format!("desktop-{name}"))
    }

    fn store(&self, name: &str, secret: &SecretString) -> Result<(), VaultError> {
        orbist_trace::skip!("Credential contents and names must remain private");
        self.device.store(&format!("desktop-{name}"), secret)
    }

    fn remove(&self, name: &str) -> Result<(), VaultError> {
        orbist_trace::skip!("Credential names must remain private");
        self.device.remove(&format!("desktop-{name}"))
    }

    fn load(&self, name: &str) -> Result<Option<SecretString>, VaultError> {
        orbist_trace::skip!("Disclosure details belong only in local history");
        let value = self.device.load(&format!("desktop-{name}"))?;
        if value.is_some() {
            let store = Store::open(&self.device.folder)?;
            let mut history = reads(&store)?;
            history.push(SecretRead {
                name: name.to_owned(),
                scope: self.scope.to_owned(),
                seconds: SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .map_err(unavailable)?
                    .as_secs(),
            });
            let bytes = serde_json::to_vec(&history).map_err(unavailable)?;
            if bytes.len() > 16 * 1024 * 1024 {
                return Err(unavailable(()));
            }
            store.write(HISTORY, &bytes)?;
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution::vault::tests::Memory;
    use std::sync::{Arc, atomic::Ordering};

    #[test]
    fn keyring_recovery_and_reads_are_scoped_to_this_device() {
        let data = tempfile::tempdir().unwrap();
        let ring = Arc::new(Memory::default());
        let vault = TaskVault {
            device: DeviceVault::with_keyring(data.path(), Box::new(ring.clone())),
            scope: "test task",
        };
        ring.fail.store(true, Ordering::SeqCst);
        assert!(!vault.status().1);
        ring.fail.store(false, Ordering::SeqCst);
        assert_eq!(vault.status(), ("System keyring", true));
        vault
            .store("KEY", &SecretString::from("planted-value"))
            .unwrap();
        assert!(vault.contains("KEY").unwrap());
        ring.fail.store(true, Ordering::SeqCst);
        assert!(vault.store("KEY", &"replacement".into()).is_err());
        ring.fail.store(false, Ordering::SeqCst);
        assert!(vault.history().unwrap().is_empty());
        let preserved = secrecy::ExposeSecret::expose_secret(&vault.load("KEY").unwrap().unwrap())
            == "planted-value";
        assert!(preserved);
        let log = std::fs::read_to_string(vault.export().unwrap()).unwrap();
        assert!(log.contains("test task") && !log.contains("planted-value"));
        vault.clear().unwrap();
        assert!(vault.history().unwrap().is_empty());
    }

    #[derive(Clone, Copy, Debug)]
    enum Fault {
        Before,
        Partial,
        After,
        Corrupt,
        Interrupted,
        Cleanup,
    }

    #[derive(Debug)]
    struct Faulty(Arc<Memory>, Fault);

    impl Vault for Faulty {
        fn store(&self, name: &str, secret: &SecretString) -> Result<(), VaultError> {
            match self.1 {
                Fault::Cleanup => return self.0.store(name, secret),
                Fault::Before => {}
                Fault::Partial => self.0.store(name, &"partial".into())?,
                Fault::After => self.0.store(name, secret)?,
                Fault::Corrupt => return self.0.store(name, &"partial".into()),
                Fault::Interrupted => {
                    self.0.store(name, secret)?;
                    panic!("simulated interruption before commit");
                }
            }
            Err(unavailable(()))
        }

        fn load(&self, name: &str) -> Result<Option<SecretString>, VaultError> {
            self.0.load(name)
        }

        fn remove(&self, name: &str) -> Result<(), VaultError> {
            if matches!(self.1, Fault::Cleanup) {
                return Err(unavailable(()));
            }
            self.0.remove(name)
        }
    }

    #[test]
    fn failed_migration_keeps_the_legacy_credential_readable() {
        use secrecy::ExposeSecret;
        let data = tempfile::tempdir().unwrap();
        let ring = Arc::new(Memory::default());
        let faulty =
            DeviceVault::with_keyring(data.path(), Box::new(Faulty(ring.clone(), Fault::Partial)));
        Store::open(&faulty.folder)
            .unwrap()
            .write("desktop-KEY", b"original")
            .unwrap();
        assert!(faulty.contains("desktop-KEY").is_err());
        let reopened = DeviceVault::with_keyring(data.path(), Box::new(ring));
        assert_eq!(
            reopened
                .load("desktop-KEY")
                .unwrap()
                .unwrap()
                .expose_secret(),
            "original"
        );
        assert!(!reopened.folder.join("desktop-KEY").exists());
    }

    #[test]
    fn interrupted_replacement_preserves_last_verified_slot_across_restart() {
        use crate::execution::Custodian;
        use secrecy::ExposeSecret;
        for fault in [
            Fault::Before,
            Fault::Partial,
            Fault::After,
            Fault::Corrupt,
            Fault::Interrupted,
        ] {
            let data = tempfile::tempdir().unwrap();
            let ring = Arc::new(Memory::default());
            let task = |backend: Box<dyn Vault>| TaskVault {
                device: DeviceVault::with_keyring(data.path(), backend),
                scope: "Settings",
            };
            let open = || task(Box::new(ring.clone()));
            open().store("KEY", &"original".into()).unwrap();
            for (active, next) in [("original", "second"), ("second", "third")] {
                let result = std::panic::catch_unwind(|| {
                    let faulty = task(Box::new(Faulty(ring.clone(), fault)));
                    Custodian::backed_by(Arc::new(faulty)).keep("KEY", "candidate".into())
                });
                if matches!(fault, Fault::Interrupted) {
                    assert!(result.is_err());
                    assert_eq!(ring.secrets.lock().unwrap().len(), 2);
                    open().device.protect_output().unwrap();
                    assert_eq!(ring.secrets.lock().unwrap().len(), 1);
                } else {
                    assert!(result.unwrap().is_err());
                }
                assert_eq!(open().load("KEY").unwrap().unwrap().expose_secret(), active);
                open().store("KEY", &next.into()).unwrap();
                assert_eq!(open().load("KEY").unwrap().unwrap().expose_secret(), next);
                assert_eq!(ring.secrets.lock().unwrap().len(), 1);
            }
            open().remove("KEY").unwrap();
            assert!(ring.secrets.lock().unwrap().is_empty());
        }
    }

    #[test]
    fn end_access_retries_failed_cleanup_of_both_keyring_slots() {
        use secrecy::ExposeSecret;
        let data = tempfile::tempdir().unwrap();
        let ring = Arc::new(Memory::default());
        let vault = |backend: Box<dyn Vault>| TaskVault {
            device: DeviceVault::with_keyring(data.path(), backend),
            scope: "Settings",
        };
        let healthy = vault(Box::new(ring.clone()));
        let faulty = vault(Box::new(Faulty(ring.clone(), Fault::Cleanup)));
        healthy.store("KEY", &"old".into()).unwrap();
        faulty.store("KEY", &"new".into()).unwrap();
        assert_eq!(ring.secrets.lock().unwrap().len(), 2);
        assert!(faulty.remove("KEY").is_err());
        assert_eq!(healthy.load("KEY").unwrap().unwrap().expose_secret(), "new");
        healthy.remove("KEY").unwrap();
        assert!(ring.secrets.lock().unwrap().is_empty());
        assert!(!healthy.contains("KEY").unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn interrupted_sealed_upgrade_requires_keyring_cleanup_before_revocation() {
        use crate::execution::vault::tests::Broken;
        use secrecy::ExposeSecret;
        let data = tempfile::tempdir().unwrap();
        let ring = Arc::new(Memory::default());
        let offline = || DeviceVault::with_keyring(data.path(), Box::new(Broken));
        offline().store("key", &"original".into()).unwrap();
        let interrupted = std::panic::catch_unwind(|| {
            DeviceVault::with_keyring(
                data.path(),
                Box::new(Faulty(ring.clone(), Fault::Interrupted)),
            )
            .store("key", &"candidate".into())
        });
        assert!(interrupted.is_err());
        assert_eq!(ring.secrets.lock().unwrap().len(), 1);
        assert!(offline().remove("key").is_err());
        assert_eq!(
            offline().load("key").unwrap().unwrap().expose_secret(),
            "original"
        );
        let online = DeviceVault::with_keyring(data.path(), Box::new(ring.clone()));
        online.protect_output().unwrap();
        assert!(ring.secrets.lock().unwrap().is_empty());
        assert_eq!(
            online.load("key").unwrap().unwrap().expose_secret(),
            "original"
        );
        offline().remove("key").unwrap();
        assert!(online.load("key").unwrap().is_none());
    }

    #[test]
    fn startup_retries_inactive_cleanup_and_switches_remove_the_previous_slot() {
        use secrecy::ExposeSecret;
        let data = tempfile::tempdir().unwrap();
        let ring = Arc::new(Memory::default());
        let open = || DeviceVault::with_keyring(data.path(), Box::new(ring.clone()));
        let faulty =
            DeviceVault::with_keyring(data.path(), Box::new(Faulty(ring.clone(), Fault::Cleanup)));
        open().store("key", &"first".into()).unwrap();
        faulty.store("key", &"second".into()).unwrap();
        faulty.protect_output().unwrap();
        assert_eq!(ring.secrets.lock().unwrap().len(), 2);
        open().protect_output().unwrap();
        assert_eq!(ring.secrets.lock().unwrap().len(), 1);
        assert_eq!(
            open().load("key").unwrap().unwrap().expose_secret(),
            "second"
        );
        for next in ["third", "fourth"] {
            open().store("key", &next.into()).unwrap();
            assert_eq!(ring.secrets.lock().unwrap().len(), 1);
            assert_eq!(open().load("key").unwrap().unwrap().expose_secret(), next);
        }
    }

    #[test]
    fn end_access_resumes_tombstone_cleanup_after_fault_at_each_step() {
        use crate::execution::vault::store::{StoreFault, inject_fault};
        for target in ["desktop-KEY", ".sealed-desktop-KEY", ".source-desktop-KEY"] {
            for panic in [false, true] {
                let data = tempfile::tempdir().unwrap();
                let ring = Arc::new(Memory::default());
                let open = || TaskVault {
                    device: DeviceVault::with_keyring(data.path(), Box::new(ring.clone())),
                    scope: "Settings",
                };
                open().store("KEY", &"original".into()).unwrap();
                let store = Store::open(&open().device.folder).unwrap();
                store.write("desktop-KEY", b"legacy").unwrap();
                if target == ".sealed-desktop-KEY" {
                    let sealed = crate::execution::vault::sealed::seal(
                        &store.master(true).unwrap(),
                        &open().device.entry("desktop-KEY"),
                        "original",
                    )
                    .unwrap();
                    store.write(".sealed-desktop-KEY", &sealed).unwrap();
                    store.write(".source-desktop-KEY", b"sealed").unwrap();
                }
                drop(store);
                let result = {
                    let _fault = inject_fault(StoreFault::Remove {
                        name: target.to_owned(),
                        panic,
                    });
                    std::panic::catch_unwind(|| open().remove("KEY"))
                };
                if panic {
                    assert!(result.is_err(), "{target}");
                } else {
                    assert!(result.unwrap().is_err(), "{target}");
                }
                assert!(ring.secrets.lock().unwrap().is_empty(), "{target}");
                assert_eq!(
                    std::fs::read(open().device.folder.join(".source-desktop-KEY")).unwrap(),
                    b"remove",
                    "{target}"
                );
                open().device.protect_output().unwrap();
                assert!(open().load("KEY").unwrap().is_none(), "{target}");
                assert!(!open().contains("KEY").unwrap(), "{target}");
                for leftover in ["desktop-KEY", ".sealed-desktop-KEY", ".source-desktop-KEY"] {
                    assert!(!open().device.folder.join(leftover).exists(), "{leftover}");
                }
            }
        }
        let data = tempfile::tempdir().unwrap();
        let ring = Arc::new(Memory::default());
        let open = || TaskVault {
            device: DeviceVault::with_keyring(data.path(), Box::new(ring.clone())),
            scope: "Settings",
        };
        open().store("KEY", &"original".into()).unwrap();
        {
            let _fault = inject_fault(StoreFault::Write {
                name: ".source-desktop-KEY".to_owned(),
                panic: false,
            });
            assert!(open().remove("KEY").is_err());
        }
        let store = Store::open(&open().device.folder).unwrap();
        store.write(".source-desktop-KEY", b"remove").unwrap();
        drop(store);
        let offline = DeviceVault::with_keyring(
            data.path(),
            Box::new(crate::execution::vault::tests::Broken),
        );
        offline.protect_output().unwrap();
        assert!(offline.load("desktop-KEY").is_err());
        assert!(offline.contains("desktop-KEY").is_err());
        assert!(open().load("KEY").unwrap().is_none());
        assert!(!open().device.folder.join(".source-desktop-KEY").exists());
        let store = Store::open(&open().device.folder).unwrap();
        store.write(".source-desktop-KEY", b"remove").unwrap();
        drop(store);
        open().store("KEY", &"fresh".into()).unwrap();
        assert_eq!(
            secrecy::ExposeSecret::expose_secret(&open().load("KEY").unwrap().unwrap()),
            "fresh"
        );
        assert_eq!(
            std::fs::read(open().device.folder.join(".source-desktop-KEY")).unwrap(),
            b"native"
        );
    }

    #[test]
    fn native_replacement_handles_marker_write_and_sync_faults() {
        use crate::execution::vault::store::{StoreFault, inject_fault};
        use secrecy::ExposeSecret;
        let data = tempfile::tempdir().unwrap();
        let ring = Arc::new(Memory::default());
        let open = || TaskVault {
            device: DeviceVault::with_keyring(data.path(), Box::new(ring.clone())),
            scope: "Settings",
        };
        open().store("KEY", &"original".into()).unwrap();
        {
            let _fault = inject_fault(StoreFault::Write {
                name: ".source-desktop-KEY".to_owned(),
                panic: false,
            });
            assert!(open().store("KEY", &"candidate".into()).is_err());
        }
        assert_eq!(ring.secrets.lock().unwrap().len(), 1);
        assert_eq!(
            open().load("KEY").unwrap().unwrap().expose_secret(),
            "original"
        );
        let crash = {
            let _fault = inject_fault(StoreFault::Write {
                name: ".source-desktop-KEY".to_owned(),
                panic: true,
            });
            std::panic::catch_unwind(|| open().store("KEY", &"candidate".into()))
        };
        assert!(crash.is_err());
        assert_eq!(ring.secrets.lock().unwrap().len(), 2);
        open().device.protect_output().unwrap();
        assert_eq!(ring.secrets.lock().unwrap().len(), 1);
        assert_eq!(
            open().load("KEY").unwrap().unwrap().expose_secret(),
            "original"
        );
        {
            let _fault = inject_fault(StoreFault::Sync { fail: true });
            open().store("KEY", &"second".into()).unwrap();
            assert_eq!(ring.secrets.lock().unwrap().len(), 2);
            open().device.protect_output().unwrap();
            assert_eq!(ring.secrets.lock().unwrap().len(), 2);
        }
        open().device.protect_output().unwrap();
        assert_eq!(ring.secrets.lock().unwrap().len(), 1);
        assert_eq!(
            open().load("KEY").unwrap().unwrap().expose_secret(),
            "second"
        );
    }

    #[cfg(unix)]
    #[test]
    fn sealed_upgrade_handles_marker_write_and_sync_faults() {
        use crate::execution::vault::store::{StoreFault, inject_fault};
        use crate::execution::vault::tests::Broken;
        use secrecy::ExposeSecret;
        let data = tempfile::tempdir().unwrap();
        let ring = Arc::new(Memory::default());
        let offline = || DeviceVault::with_keyring(data.path(), Box::new(Broken));
        let online = || DeviceVault::with_keyring(data.path(), Box::new(ring.clone()));
        offline().store("key", &"sealed-v1".into()).unwrap();
        {
            let _fault = inject_fault(StoreFault::Write {
                name: ".source-key".to_owned(),
                panic: false,
            });
            assert!(online().store("key", &"native-v2".into()).is_err());
        }
        assert!(ring.secrets.lock().unwrap().is_empty());
        assert_eq!(
            offline().load("key").unwrap().unwrap().expose_secret(),
            "sealed-v1"
        );
        {
            let _fault = inject_fault(StoreFault::Sync { fail: true });
            assert!(online().store("key", &"native-v2".into()).is_err());
        }
        assert!(ring.secrets.lock().unwrap().is_empty());
        assert_eq!(
            offline().load("key").unwrap().unwrap().expose_secret(),
            "sealed-v1"
        );
        let store = Store::open(&online().folder).unwrap();
        store.write(".source-key", b"staged").unwrap();
        drop(store);
        {
            let _fault = inject_fault(StoreFault::Write {
                name: ".source-key".to_owned(),
                panic: false,
            });
            assert!(online().store("key", &"native-v2".into()).is_err());
        }
        assert!(ring.secrets.lock().unwrap().is_empty());
        online().protect_output().unwrap();
        assert_eq!(
            std::fs::read(online().folder.join(".source-key")).unwrap(),
            b"sealed"
        );
        assert_eq!(
            offline().load("key").unwrap().unwrap().expose_secret(),
            "sealed-v1"
        );
        let store = Store::open(&online().folder).unwrap();
        store.write(".source-key", b"staged").unwrap();
        drop(store);
        {
            let _fault = inject_fault(StoreFault::Sync { fail: true });
            online().store("key", &"native-v2".into()).unwrap();
            assert!(online().folder.join(".sealed-key").exists());
        }
        online().protect_output().unwrap();
        assert!(!online().folder.join(".sealed-key").exists());
        assert_eq!(
            online().load("key").unwrap().unwrap().expose_secret(),
            "native-v2"
        );
    }

    #[test]
    fn old_single_slot_layout_upgrades_and_downgrade_writes_are_ignored() {
        use secrecy::ExposeSecret;
        let data = tempfile::tempdir().unwrap();
        let ring = Arc::new(Memory::default());
        let open = || DeviceVault::with_keyring(data.path(), Box::new(ring.clone()));
        let single_slot = open().entry("key");
        ring.store(&single_slot, &"pre-marker".into()).unwrap();
        assert!(!open().folder.join(".source-key").exists());
        assert_eq!(
            open().load("key").unwrap().unwrap().expose_secret(),
            "pre-marker"
        );
        assert_eq!(
            std::fs::read(open().folder.join(".source-key")).unwrap(),
            b"native"
        );
        open().store("key", &"rotated".into()).unwrap();
        assert_eq!(
            std::fs::read(open().folder.join(".source-key")).unwrap(),
            b"other"
        );
        assert!(!ring.secrets.lock().unwrap().contains_key(&single_slot));
        ring.store(&single_slot, &"downgrade-stale".into()).unwrap();
        assert_eq!(
            open().load("key").unwrap().unwrap().expose_secret(),
            "rotated"
        );
        open().protect_output().unwrap();
        assert!(!ring.secrets.lock().unwrap().contains_key(&single_slot));
        assert_eq!(ring.secrets.lock().unwrap().len(), 1);
        assert_eq!(
            open().load("key").unwrap().unwrap().expose_secret(),
            "rotated"
        );
        for marker in [b"other".as_slice(), b"staged", b"remove"] {
            assert!(!matches!(marker, b"native" | b"sealed"));
        }
    }
}
