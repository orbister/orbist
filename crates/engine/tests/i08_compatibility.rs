#[cfg(unix)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "support/release.rs"]
mod release;

use orbist_engine::execution::{
    Drain, InstallError, InstallStep, Installation, Phase, ReleaseChannel, UpdateError, UpdateHost,
    cancel_update, check_updates, offer_release, recover_update, register_install, select_channel,
    update_now, update_state, whats_new,
};
use orbist_store::Store;
use sha2::{Digest, Sha256};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Platform {
    os: &'static str,
    signed: bool,
    busy: bool,
    interrupt: bool,
    staged: Vec<u8>,
    swaps: usize,
}

impl UpdateHost for Platform {
    fn target(&self) -> (String, String) {
        (self.os.into(), "x86_64".into())
    }
    fn drain(&mut self) -> Drain {
        if self.busy { Drain::Busy } else { Drain::Quiet }
    }
    fn download(&mut self, url: &str) -> Option<Vec<u8>> {
        Some(url.as_bytes().to_vec())
    }
    fn metadata_signed(&self, _: &str) -> bool {
        true
    }
    fn platform_signed(&self, _: &[u8]) -> bool {
        self.signed
    }
    fn free_bytes(&self) -> u64 {
        u64::MAX
    }
    fn reads_current_data(&self, _: &str) -> bool {
        true
    }
    fn restore(&mut self, _: &str) -> bool {
        false
    }
    fn apply(&mut self, _: &str, step: InstallStep<'_>) -> std::result::Result<(), InstallError> {
        match step {
            InstallStep::Stage(bytes) => self.staged = bytes.to_vec(),
            InstallStep::Swap if std::mem::take(&mut self.interrupt) => {
                return Err(InstallError::Crashed);
            }
            InstallStep::Swap => self.swaps += 1,
            _ => {}
        }
        Ok(())
    }
}

fn setup(store: &mut Store, os: &'static str) -> Result<Platform> {
    register_install(
        store,
        "home",
        Installation {
            version: "1.0.0".into(),
            ..Installation::default()
        },
    )?;
    let artifacts = ["linux","macos","windows"].map(|target| serde_json::json!({
        "os":target,"arch":"x86_64","url":target,"sha256":orbist_fleet::hex(&Sha256::digest(target.as_bytes()))
    }));
    offer_release(store,"home",&serde_json::json!({
        "schemaVersion":1,"minSupportedVersion":"1.0.0","version":"1.1.0-alpha.1","channel":"alpha",
        "releaseNotesUrl":"https://example.invalid/notes","artifacts":artifacts
    }).to_string())?;
    select_channel(store, "home", ReleaseChannel::Alpha)?;
    Ok(Platform {
        os,
        signed: true,
        busy: false,
        interrupt: false,
        staged: vec![],
        swaps: 0,
    })
}

#[test]
fn validate_platform_packages() -> Result<()> {
    for os in ["linux", "macos", "windows"] {
        let dir = tempfile::tempdir()?;
        let mut store = Store::open(&dir.path().join("state"))?;
        let mut host = setup(&mut store, os)?;
        check_updates(&mut store, "home")?;
        assert_eq!(update_state(&store, "home")?.phase, Phase::Available);
        select_channel(&mut store, "home", ReleaseChannel::Stable)?;
        update_now(&mut store, "home", &mut host)?;
        assert_eq!(host.staged, [0_u8; 0]);
        select_channel(&mut store, "home", ReleaseChannel::Alpha)?;
        host.busy = true;
        update_now(&mut store, "home", &mut host)?;
        cancel_update(&mut store, "home")?;
        assert_eq!(update_state(&store, "home")?.status[0], "deferred");
        assert!(whats_new(&store, "home", "owner")?.is_none());
        host.busy = false;
        update_now(&mut store, "home", &mut host)?;
        assert_eq!(host.staged, os.as_bytes());
        assert_eq!(host.swaps, 1);
        let notes = whats_new(&store, "home", "owner")?.ok_or("missing notes")?;
        assert_eq!(notes.notes_url, "https://example.invalid/notes");
        assert_eq!(notes.version, "1.1.0-alpha.1");
    }
    #[cfg(unix)]
    {
        use orbist_engine::execution::ReleaseHost;
        use std::{fs, os::unix::fs::PermissionsExt};
        let dir = tempfile::tempdir()?;
        let program = dir.path().join("orbist");
        fs::write(&program, release::script("0.1.0", 0))?;
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700))?;
        let release = release::publish(&release::script("0.2.0", 0), false, false)?;
        let mut host = ReleaseHost::new(&program, &release.key)?;
        let mut store = Store::open(&dir.path().join("updates"))?;
        register_install(
            &mut store,
            "local",
            Installation {
                version: "0.1.0".into(),
                ..Installation::default()
            },
        )?;
        let manifest = host.latest(&release.url).ok_or("missing local release")?;
        offer_release(&mut store, "local", &manifest)?;
        update_now(&mut store, "local", &mut host)?;
        assert_eq!(update_state(&store, "local")?.phase, Phase::Admitting);
        assert_eq!(fs::metadata(program)?.permissions().mode() & 0o777, 0o700);
    }
    Ok(())
}

#[test]
fn refuse_untrusted_package() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("state");
    let mut store = Store::open(&path)?;
    let mut host = setup(&mut store, "linux")?;
    for (signed, os, reason) in [
        (false, "linux", "invalid platform signature"),
        (true, "unsupported", "wrong OS"),
    ] {
        host.signed = signed;
        host.os = os;
        update_now(&mut store, "home", &mut host)?;
        assert_eq!(update_state(&store, "home")?.status, [reason]);
        assert_eq!(host.staged, [0_u8; 0]);
    }
    host.os = "linux";
    host.interrupt = true;
    assert!(matches!(
        update_now(&mut store, "home", &mut host),
        Err(UpdateError::Interrupted)
    ));
    drop(store);
    let mut store = Store::open(&path)?;
    assert_eq!(host.swaps, 0);
    assert_eq!(update_state(&store, "home")?.installation.version, "1.0.0");
    recover_update(&mut store, "home", &mut host)?;
    assert_eq!(host.swaps, 1);
    assert_eq!(
        update_state(&store, "home")?.installation.version,
        "1.1.0-alpha.1"
    );
    Ok(())
}

#[test]
fn disabling_a_skill_updates_the_legacy_runbook_enabled_field() -> Result<()> {
    use orbist_domain::projects::ProjectId;
    use orbist_engine::work;
    use orbist_fleet::Coordinator;
    use orbist_protocol::{NodeKey, PeerIdentity, TailnetId};

    let dir = tempfile::tempdir()?;
    let data = dir.path().join("data");
    let store = Store::open(&dir.path().join("orbist.redb"))?;
    let identity = PeerIdentity {
        node_key: NodeKey("compat-runbook".to_owned()),
        tailnet_id: TailnetId("tailnet".to_owned()),
        device_name: "home".to_owned(),
    };
    let mut home = Coordinator::restore(identity, ([100, 64, 0, 1], 4100).into(), store)?;
    let project = ProjectId(7);

    work::save_runbook(&mut home, ProjectId(0), "Personal check", "1. ls")?;
    work::save_runbook(&mut home, project, "First check", "1. pwd")?;
    work::save_runbook(&mut home, project, "First-check", "1. stat Cargo.toml")?;
    work::migrate_runbooks_to_skills(&mut home, &data)?;

    let personal_skills = work::list_skills(&home, &data, None)?;
    let personal = personal_skills
        .iter()
        .find(|s| s.name == "Personal check")
        .ok_or("missing migrated personal skill")?;
    work::toggle_skill(&mut home, 0, &personal.slug, false)?;

    let project_skills = work::list_skills(&home, &data, Some(project.0))?;
    let first = project_skills
        .iter()
        .find(|s| s.name == "First check")
        .ok_or("missing First check")?;
    let second = project_skills
        .iter()
        .find(|s| s.name == "First-check")
        .ok_or("missing First-check")?;
    work::toggle_skill(&mut home, project.0, &first.slug, false)?;
    work::toggle_skill(&mut home, 0, "Rigor levels", false)?;

    let read_legacy = |home: &Coordinator, key: &str| -> Result<work::Runbook> {
        let record = home
            .lookup(orbist_store::Scope::Engine, key)?
            .ok_or_else(|| format!("missing legacy record {key}"))?;
        Ok(serde_json::from_value(record.value)?)
    };

    let legacy_personal = read_legacy(&home, "runbook/0/Personal check")?;
    assert!(!legacy_personal.enabled);

    let legacy_first = read_legacy(&home, "runbook/7/First check")?;
    let legacy_second = read_legacy(&home, "runbook/7/First-check")?;
    assert!(!legacy_first.enabled);
    assert!(legacy_second.enabled, "collision sibling must stay enabled");

    let legacy_built_in = read_legacy(&home, "runbook/0/Rigor levels")?;
    assert!(!legacy_built_in.enabled);

    work::toggle_skill(&mut home, project.0, &second.slug, false)?;
    work::toggle_skill(&mut home, project.0, &first.slug, true)?;
    let reenabled = read_legacy(&home, "runbook/7/First check")?;
    assert!(reenabled.enabled);
    Ok(())
}
