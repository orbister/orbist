use std::{
    collections::BTreeSet,
    fs,
    io::{self, ErrorKind, Write as _},
    path::{Path, PathBuf},
};

use orbist_domain::projects::ProjectId;
use orbist_fleet::{Coordinator, ReplicaError};

use super::super::memory::{BUILT_IN, MemoryError, Runbook, runbook_key_pub};
use super::slug::{
    copy_skill_name, is_safe_existing_skill_name, is_valid_skill_slug, runbook_to_skill_slug,
};
use super::{
    MigrationReport, SkillOrigin, SkillRecord, parse_skill_md, render_skill_md, replace_skill_name,
    skill_content_hash, validate_skill,
};
use crate::journal;

const SKILL_PREFIX: &str = "skill/";
const SKILL_ENABLED_PREFIX: &str = "skill-enabled/";
pub(crate) const MIGRATED_RUNBOOKS_KEY: &str = "skills/migrated-runbooks-v1";
const RUNBOOK_PREFIX: &str = "runbook/";
const TEMP_SKILL_FILE: &str = ".SKILL.md.tmp";
const BACKUP_SKILL_FILE: &str = "SKILL.md.bak";

fn skill_prefix(project: ProjectId) -> String {
    orbist_trace::skip!("Pure journal prefix helper for project skills");
    format!("{SKILL_PREFIX}{}/", project.0)
}

fn skill_key(project: ProjectId, slug: &str) -> String {
    orbist_trace::skip!("Pure journal key helper for project skills");
    format!("{}{slug}", skill_prefix(project))
}

fn skill_enabled_key(project: ProjectId, slug: &str) -> String {
    orbist_trace::skip!("Pure journal key helper for skill enabled toggles");
    format!("{SKILL_ENABLED_PREFIX}{}/{slug}", project.0)
}

fn parse_runbook_key(key: &str) -> Option<(u64, &str)> {
    orbist_trace::skip!("Parses runbook/{project_id}/{name} journal keys");
    let (project_str, name) = key.strip_prefix(RUNBOOK_PREFIX)?.split_once('/')?;
    Some((project_str.parse().ok()?, name))
}

fn first_line(text: &str) -> String {
    orbist_trace::skip!("Extracts the first line of legacy runbook steps as a summary");
    text.lines().next().unwrap_or_default().trim().to_owned()
}

fn make_record(
    slug: String,
    name: String,
    description: String,
    body: String,
    enabled: bool,
    project: Option<u64>,
    origin: SkillOrigin,
) -> SkillRecord {
    orbist_trace::skip!("Pure SkillRecord constructor");
    SkillRecord {
        slug,
        name,
        description,
        body,
        enabled,
        project,
        icon: "runbooks".to_owned(),
        experimental: false,
        origin,
        disk_hash: None,
        sync_error: None,
    }
}

fn built_in_slugs() -> BTreeSet<String> {
    orbist_trace::skip!("Pure set of built-in skill slugs");
    BUILT_IN
        .iter()
        .map(|entry| runbook_to_skill_slug(entry.0))
        .chain(std::iter::once("orbist-config".to_owned()))
        .collect()
}

#[must_use]
pub fn personal_skills_dir(data: &Path) -> PathBuf {
    orbist_trace::skip!("Pure path helper for Orbist personal skills folder");
    data.join("skills")
}

pub fn ensure_personal_skills_dir(data: &Path) -> Result<PathBuf, io::Error> {
    orbist_trace::event!("skills.dir_ensured");
    let dir = personal_skills_dir(data);
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn io_err(err: &io::Error) -> MemoryError {
    orbist_trace::skip!("Maps filesystem errors into MemoryError::Invalid");
    MemoryError::Invalid(err.to_string())
}

fn sync_dir(dir: &Path) -> Result<(), MemoryError> {
    orbist_trace::skip!("Fsyncs directory metadata after atomic rename, link or unlink");
    #[cfg(unix)]
    {
        let handle = fs::File::open(dir).map_err(|e| io_err(&e))?;
        if let Err(err) = handle.sync_all()
            && err.kind() != ErrorKind::InvalidInput
        {
            return Err(io_err(&err));
        }
    }
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

fn write_and_sync(mut file: fs::File, path: &Path, content: &str) -> Result<(), MemoryError> {
    orbist_trace::skip!("Writes bytes and fsyncs a file, removing it on error");
    if let Err(err) = file
        .write_all(content.as_bytes())
        .and_then(|()| file.sync_all())
    {
        drop(file);
        drop(fs::remove_file(path));
        return Err(io_err(&err));
    }
    Ok(())
}

fn write_file_and_sync(path: &Path, content: &str) -> Result<(), MemoryError> {
    orbist_trace::skip!("Creates or truncates a file, writes bytes and fsyncs");
    write_and_sync(
        fs::File::create(path).map_err(|e| io_err(&e))?,
        path,
        content,
    )
}

fn create_personal_skill_exclusive(
    data: &Path,
    slug: &str,
    name: &str,
    content: &str,
) -> Result<String, MemoryError> {
    orbist_trace::skip!("Exclusively creates SKILL.md without replacing an existing file");
    if !is_valid_skill_slug(slug) {
        return Err(MemoryError::Invalid(format!("Invalid skill name: {name}")));
    }
    let parent = ensure_personal_skills_dir(data).map_err(|e| io_err(&e))?;
    let dir = parent.join(slug);
    let created_dir = match fs::create_dir(&dir) {
        Ok(()) => true,
        Err(err) if err.kind() == ErrorKind::AlreadyExists && dir.is_dir() => false,
        Err(err) => return Err(io_err(&err)),
    };
    let (target, tmp) = (dir.join("SKILL.md"), dir.join(TEMP_SKILL_FILE));
    write_file_and_sync(&tmp, content)?;
    let linked = fs::hard_link(&tmp, &target);
    drop(fs::remove_file(&tmp));
    match linked {
        Ok(()) => {}
        Err(err) if err.kind() == ErrorKind::AlreadyExists => {
            return Err(MemoryError::AlreadyExists(name.to_owned()));
        }
        Err(err) => return Err(io_err(&err)),
    }
    sync_dir(&dir)?;
    if created_dir {
        sync_dir(&parent)?;
    }
    Ok(skill_content_hash(content))
}

fn check_disk_hash(target: &Path, expected: &str, name: &str) -> Result<String, MemoryError> {
    orbist_trace::skip!("Reads SKILL.md and verifies its SHA-256 hash matches what the user saw");
    match fs::read_to_string(target) {
        Ok(raw) if skill_content_hash(&raw) == expected => Ok(raw),
        Ok(_) => Err(MemoryError::ChangedOnDisk(name.to_owned())),
        Err(err) if err.kind() == ErrorKind::NotFound => {
            Err(MemoryError::ChangedOnDisk(name.to_owned()))
        }
        Err(err) => Err(io_err(&err)),
    }
}

fn update_personal_skill_checked_with(
    data: &Path,
    slug: &str,
    name: &str,
    description: &str,
    body: &str,
    expected_hash: &str,
    before_rename: impl FnOnce() -> Result<(), MemoryError>,
) -> Result<String, MemoryError> {
    orbist_trace::skip!(
        "Checks hash, preserves non-name lines on rename, re-checks, backs up, and swaps"
    );
    if !is_safe_existing_skill_name(slug) {
        return Err(MemoryError::Invalid(format!("Invalid skill name: {name}")));
    }
    let dir = personal_skills_dir(data).join(slug);
    let (target, tmp, backup) = (
        dir.join("SKILL.md"),
        dir.join(TEMP_SKILL_FILE),
        dir.join(BACKUP_SKILL_FILE),
    );
    let opened = check_disk_hash(&target, expected_hash, name)?;
    let (_, old_desc, old_body) = parse_skill_md(&opened, name);
    let content = if description == old_desc && body.trim_end() == old_body.trim_end() {
        replace_skill_name(&opened, name)
    } else {
        render_skill_md(name, description, body)
    };
    write_file_and_sync(&tmp, &content)?;
    let swapped = before_rename()
        .and_then(|()| check_disk_hash(&target, expected_hash, name))
        .and_then(|current| write_file_and_sync(&backup, &current))
        .and_then(|()| fs::rename(&tmp, &target).map_err(|e| io_err(&e)));
    if let Err(err) = swapped {
        drop(fs::remove_file(&tmp));
        return Err(err);
    }
    sync_dir(&dir)?;
    Ok(skill_content_hash(&content))
}

fn write_migrated_skill(
    parent: &Path,
    dir: &Path,
    content: &str,
    created_dir: bool,
    hook: &mut impl FnMut(MigrationStep) -> Result<(), MemoryError>,
) -> Result<(), MemoryError> {
    orbist_trace::skip!("Atomically writes a migrated personal SKILL.md and fsyncs directories");
    let (tmp, target) = (dir.join(TEMP_SKILL_FILE), dir.join("SKILL.md"));
    write_file_and_sync(&tmp, content)?;
    if let Err(err) = hook(MigrationStep::BeforeRename)
        .and_then(|()| fs::rename(&tmp, &target).map_err(|e| io_err(&e)))
    {
        drop(fs::remove_file(&tmp));
        return Err(err);
    }
    sync_dir(dir)?;
    if created_dir {
        sync_dir(parent)?;
    }
    Ok(())
}

fn remove_personal_skill_file(data: &Path, slug: &str) -> Result<(), MemoryError> {
    orbist_trace::skip!("Removes only SKILL.md (and temp file / empty dir) inside data/skills");
    if !is_safe_existing_skill_name(slug) {
        return Err(MemoryError::Invalid(format!("Cannot delete skill: {slug}")));
    }
    let dir = personal_skills_dir(data).join(slug);
    if !dir.exists() {
        return Ok(());
    }
    let mut removed_any = false;
    for filename in ["SKILL.md", BACKUP_SKILL_FILE, TEMP_SKILL_FILE] {
        match fs::remove_file(dir.join(filename)) {
            Ok(()) => removed_any = true,
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => return Err(io_err(&err)),
        }
    }
    if removed_any {
        sync_dir(&dir)?;
    }
    match fs::remove_dir(&dir) {
        Ok(()) => sync_dir(&personal_skills_dir(data))?,
        Err(err)
            if matches!(
                err.kind(),
                ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty | ErrorKind::AlreadyExists
            ) => {}
        Err(err) => return Err(io_err(&err)),
    }
    Ok(())
}

pub(crate) fn built_in_skill_enabled(
    home: &Coordinator,
    name: &str,
    default_enabled: bool,
) -> Result<bool, ReplicaError> {
    orbist_trace::skip!("Read-only check for built-in skill enabled flag with legacy fallback");
    let slug = runbook_to_skill_slug(name);
    if let Some(enabled) = journal::get::<bool>(home, &skill_enabled_key(ProjectId(0), &slug))? {
        return Ok(enabled);
    }
    if let Some(legacy) = journal::get::<Runbook>(home, &runbook_key_pub(ProjectId(0), name))? {
        return Ok(legacy.enabled);
    }
    Ok(default_enabled)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MigrationStep {
    BeforeRename,
    AfterWriteBeforeCommit,
    BeforeCommit,
}

pub fn migrate_runbooks(
    home: &mut Coordinator,
    data: &Path,
) -> Result<MigrationReport, MemoryError> {
    orbist_trace::skip!("Migrates legacy runbooks into skills and cleans orphan enabled flags");
    migrate_runbooks_with(home, data, |_| Ok(()))
}

fn prepare_personal_migration_file(
    data: &Path,
    base: &str,
    content: &str,
    reserved: &BTreeSet<String>,
    used: &mut BTreeSet<String>,
    hook: &mut impl FnMut(MigrationStep) -> Result<(), MemoryError>,
) -> Result<String, MemoryError> {
    orbist_trace::skip!(
        "Chooses a safe unique slug and creates SKILL.md unless an identical retry file exists"
    );
    let parent = ensure_personal_skills_dir(data).map_err(|e| io_err(&e))?;
    for suffix in 1usize.. {
        let slug = if suffix == 1 {
            base.to_owned()
        } else {
            format!("{base}-{suffix}")
        };
        if !is_valid_skill_slug(&slug) || reserved.contains(&slug) || used.contains(&slug) {
            continue;
        }
        let dir = parent.join(&slug);
        match fs::create_dir(&dir) {
            Ok(()) => {
                write_migrated_skill(&parent, &dir, content, true, hook)?;
                used.insert(slug.clone());
                return Ok(slug);
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {
                if !dir.is_dir() {
                    return Err(MemoryError::Invalid(format!(
                        "Cannot create skill folder for {slug}"
                    )));
                }
                match fs::read_to_string(dir.join("SKILL.md")) {
                    Ok(existing) if existing == content => {
                        used.insert(slug.clone());
                        return Ok(slug);
                    }
                    Ok(_) => {}
                    Err(read_err) if read_err.kind() == ErrorKind::NotFound => {
                        let only_tmp = fs::read_dir(&dir)
                            .map_err(|e| io_err(&e))?
                            .all(|entry| entry.is_ok_and(|e| e.file_name() == TEMP_SKILL_FILE));
                        if only_tmp {
                            write_migrated_skill(&parent, &dir, content, false, hook)?;
                            used.insert(slug.clone());
                            return Ok(slug);
                        }
                    }
                    Err(read_err) => return Err(io_err(&read_err)),
                }
            }
            Err(err) => return Err(io_err(&err)),
        }
    }
    Err(MemoryError::Invalid("No available skill slug".to_owned()))
}

fn migrate_runbooks_with(
    home: &mut Coordinator,
    data: &Path,
    mut hook: impl FnMut(MigrationStep) -> Result<(), MemoryError>,
) -> Result<MigrationReport, MemoryError> {
    let mut report = MigrationReport::default();
    let reserved = built_in_slugs();
    let mut used_personal = migrated_personal_slugs(home)?;
    let (mut changes, mut used_project_keys) = (Vec::new(), BTreeSet::new());
    let mut runbooks = journal::entries::<Runbook>(home, RUNBOOK_PREFIX)?;
    runbooks.sort_by(|left, right| left.0.cmp(&right.0));
    for (key, book) in runbooks {
        let marker = format!("{MIGRATED_RUNBOOKS_KEY}/{key}");
        if journal::get::<String>(home, &marker)?.is_some() {
            continue;
        }
        let Some((project_id, _)) = parse_runbook_key(&key) else {
            continue;
        };
        let base = runbook_to_skill_slug(&book.name);
        if project_id == 0 && BUILT_IN.iter().any(|entry| entry.0 == book.name) {
            let ek = skill_enabled_key(ProjectId(0), &base);
            changes.push(journal::put(marker, &base)?);
            if journal::get::<bool>(home, &ek)?.is_none() {
                changes.push(journal::put(ek, &book.enabled)?);
                report.migrated += 1;
            }
        } else if project_id == 0 {
            let content = render_skill_md(&book.name, &first_line(&book.steps), &book.steps);
            match prepare_personal_migration_file(
                data,
                &base,
                &content,
                &reserved,
                &mut used_personal,
                &mut hook,
            ) {
                Ok(slug) => {
                    hook(MigrationStep::AfterWriteBeforeCommit)?;
                    changes.push(journal::put(marker, &slug)?);
                    changes.push(journal::put(
                        skill_enabled_key(ProjectId(0), &slug),
                        &book.enabled,
                    )?);
                    report.migrated += 1;
                }
                Err(err) => {
                    report.errors.insert(book.name, err.to_string());
                }
            }
        } else {
            let mut slug = base.clone();
            let mut suffix = 1usize;
            while !is_valid_skill_slug(&slug)
                || used_project_keys.contains(&skill_key(ProjectId(project_id), &slug))
                || journal::get::<SkillRecord>(home, &skill_key(ProjectId(project_id), &slug))?
                    .is_some()
            {
                suffix += 1;
                slug = format!("{base}-{suffix}");
            }
            let sk = skill_key(ProjectId(project_id), &slug);
            used_project_keys.insert(sk.clone());
            let record = make_record(
                slug.clone(),
                book.name,
                first_line(&book.steps),
                book.steps,
                book.enabled,
                Some(project_id),
                SkillOrigin::MigratedRunbook,
            );
            changes.push(journal::put(marker, &slug)?);
            changes.push(journal::put(sk, &record)?);
            changes.push(journal::put(
                skill_enabled_key(ProjectId(project_id), &slug),
                &book.enabled,
            )?);
            report.migrated += 1;
        }
    }
    if !changes.is_empty() {
        hook(MigrationStep::BeforeCommit)?;
        home.commit_with(None, &changes)?;
    }
    if report.migrated > 0 {
        orbist_trace::event!("skills.runbooks_migrated", "count": report.migrated);
    }
    Ok(report)
}

pub fn cleanup_orphan_enabled_flags(
    home: &mut Coordinator,
    data: &Path,
) -> Result<usize, MemoryError> {
    let dir = personal_skills_dir(data);
    let Ok(read_dir) = fs::read_dir(&dir) else {
        orbist_trace::skip!("Skills folder is missing or unreadable; keeping all enabled flags");
        return Ok(0);
    };
    let mut present = BTreeSet::new();
    for entry in read_dir {
        let Ok(entry) = entry else {
            orbist_trace::skip!("Skills folder entry could not be read; aborting cleanup");
            return Ok(0);
        };
        if let Ok(name) = entry.file_name().into_string() {
            present.insert(name);
        }
    }
    let reserved = built_in_slugs();
    let enabled_prefix = format!("{SKILL_ENABLED_PREFIX}0/");
    let mut changes = Vec::new();
    for (key, _) in journal::entries::<bool>(home, &enabled_prefix)? {
        let Some(slug) = key.strip_prefix(&enabled_prefix) else {
            continue;
        };
        if !reserved.contains(slug) && !present.contains(slug) {
            changes.push(journal::delete(key));
        }
    }
    let count = changes.len();
    if !changes.is_empty() {
        home.commit_with(None, &changes)?;
        orbist_trace::event!("skills.orphan_flags_cleaned", "count": count);
    }
    Ok(count)
}

fn migrated_personal_slugs(home: &Coordinator) -> Result<BTreeSet<String>, ReplicaError> {
    orbist_trace::skip!("Reads personal runbook migration markers");
    let prefix = format!("{MIGRATED_RUNBOOKS_KEY}/{RUNBOOK_PREFIX}0/");
    Ok(journal::entries::<String>(home, &prefix)?
        .into_iter()
        .map(|(_, slug)| slug)
        .collect())
}

fn append_personal_disk_skills(
    home: &Coordinator,
    data: &Path,
    migrated_personal: &BTreeSet<String>,
    seen: &mut BTreeSet<(u64, String)>,
    skills: &mut Vec<SkillRecord>,
) -> Result<(), ReplicaError> {
    orbist_trace::skip!("Reads personal SKILL.md files from disk with journal enabled overlay");
    let Ok(entries) = fs::read_dir(personal_skills_dir(data)) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let Ok(slug) = entry.file_name().into_string() else {
            continue;
        };
        if !is_safe_existing_skill_name(&slug) || seen.contains(&(0, slug.clone())) {
            continue;
        }
        let enabled =
            journal::get::<bool>(home, &skill_enabled_key(ProjectId(0), &slug))?.unwrap_or(true);
        let origin = if migrated_personal.contains(&slug) {
            SkillOrigin::MigratedRunbook
        } else {
            SkillOrigin::Personal
        };
        match fs::read_to_string(entry.path().join("SKILL.md")) {
            Ok(raw) => {
                let (name, description, body) = parse_skill_md(&raw, &slug);
                seen.insert((0, slug.clone()));
                skills.push(SkillRecord {
                    disk_hash: Some(skill_content_hash(&raw)),
                    ..make_record(slug, name, description, body, enabled, None, origin)
                });
            }
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => {
                seen.insert((0, slug.clone()));
                skills.push(SkillRecord {
                    sync_error: Some(err.to_string()),
                    ..make_record(
                        slug.clone(),
                        slug,
                        String::new(),
                        String::new(),
                        enabled,
                        None,
                        origin,
                    )
                });
            }
        }
    }
    Ok(())
}

pub fn list_skills(
    home: &Coordinator,
    data: &Path,
    project: Option<u64>,
) -> Result<Vec<SkillRecord>, ReplicaError> {
    orbist_trace::skip!("Read-only listing of built-in, personal SKILL.md, and project skills");
    let mut skills = vec![SkillRecord {
        slug: "orbist-config".to_owned(),
        name: "orbist-config".to_owned(),
        description: "Built-in Orbist configuration and offline recovery skill".to_owned(),
        body: super::super::resources::ORBIST_CONFIG.to_owned(),
        enabled: true,
        project: None,
        icon: "shield".to_owned(),
        experimental: false,
        origin: SkillOrigin::BuiltIn,
        disk_hash: None,
        sync_error: None,
    }];
    let mut seen = BTreeSet::from([(0u64, "orbist-config".to_owned())]);
    for &(name, icon, steps, default_enabled, experimental) in &BUILT_IN {
        let slug = runbook_to_skill_slug(name);
        skills.push(SkillRecord {
            slug: slug.clone(),
            name: name.to_owned(),
            description: steps.to_owned(),
            body: steps.to_owned(),
            enabled: built_in_skill_enabled(home, name, default_enabled)?,
            project: None,
            icon: icon.to_owned(),
            experimental,
            origin: SkillOrigin::BuiltIn,
            disk_hash: None,
            sync_error: None,
        });
        seen.insert((0u64, slug));
    }
    for mut record in journal::list::<SkillRecord>(home, SKILL_PREFIX)? {
        let Some(pid) = record.project.filter(|pid| *pid != 0) else {
            continue;
        };
        if project.is_some_and(|target| pid != target) {
            continue;
        }
        if let Some(enabled) =
            journal::get::<bool>(home, &skill_enabled_key(ProjectId(pid), &record.slug))?
        {
            record.enabled = enabled;
        }
        seen.insert((pid, record.slug.clone()));
        skills.push(record);
    }
    let migrated_personal = migrated_personal_slugs(home)?;
    append_personal_disk_skills(home, data, &migrated_personal, &mut seen, &mut skills)?;
    for (key, book) in journal::entries::<Runbook>(home, RUNBOOK_PREFIX)? {
        if journal::get::<String>(home, &format!("{MIGRATED_RUNBOOKS_KEY}/{key}"))?.is_some() {
            continue;
        }
        let Some((pid, _)) = parse_runbook_key(&key) else {
            continue;
        };
        if project.is_some_and(|target| pid != 0 && pid != target) {
            continue;
        }
        let slug = runbook_to_skill_slug(&book.name);
        if seen.insert((pid, slug.clone())) {
            skills.push(make_record(
                slug,
                book.name,
                first_line(&book.steps),
                book.steps,
                book.enabled,
                (pid != 0).then_some(pid),
                SkillOrigin::MigratedRunbook,
            ));
        }
    }
    skills.sort_by_key(|skill| skill.origin == SkillOrigin::BuiltIn);
    Ok(skills)
}

pub(crate) fn enabled_journal_skills(
    home: &Coordinator,
    project: ProjectId,
) -> Result<Vec<SkillRecord>, ReplicaError> {
    orbist_trace::skip!("Read-only lookup of enabled project skills for launch context");
    if project.0 == 0 {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for mut record in journal::list::<SkillRecord>(home, &skill_prefix(project))? {
        if let Some(enabled) =
            journal::get::<bool>(home, &skill_enabled_key(project, &record.slug))?
        {
            record.enabled = enabled;
        }
        if record.enabled {
            out.push(record);
        }
    }
    Ok(out)
}

pub(crate) fn disabled_skill_slugs(
    home: &Coordinator,
    project: ProjectId,
) -> Result<BTreeSet<String>, ReplicaError> {
    orbist_trace::skip!("Read-only lookup of disabled skill slugs");
    let prefix = format!("{SKILL_ENABLED_PREFIX}{}/", project.0);
    let mut disabled: BTreeSet<String> = journal::entries::<bool>(home, &prefix)?
        .into_iter()
        .filter_map(|(key, enabled)| {
            (!enabled)
                .then(|| key.strip_prefix(&prefix).map(str::to_owned))
                .flatten()
        })
        .collect();
    if project.0 != 0 {
        for record in journal::list::<SkillRecord>(home, &skill_prefix(project))? {
            if !record.enabled {
                disabled.insert(record.slug);
            }
        }
    }
    Ok(disabled)
}

pub fn save_skill(
    home: &mut Coordinator,
    data: &Path,
    project: Option<u64>,
    name: &str,
    description: &str,
    body: &str,
    enabled: bool,
) -> Result<SkillRecord, MemoryError> {
    orbist_trace::skip!("Delegates to save_skill_checked without expected disk hash or slug");
    save_skill_checked(
        home,
        data,
        project,
        None,
        name,
        description,
        body,
        enabled,
        None,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SaveStep {
    AfterFlagBeforeFile,
    AfterFileBeforeFlag,
}

#[allow(clippy::too_many_arguments)]
fn save_personal_skill_with(
    home: &mut Coordinator,
    data: &Path,
    slug: &str,
    name: &str,
    description: &str,
    body: &str,
    enabled: bool,
    expected_disk_hash: Option<&str>,
    mut hook: impl FnMut(SaveStep) -> Result<(), MemoryError>,
) -> Result<SkillRecord, MemoryError> {
    let ek = skill_enabled_key(ProjectId(0), slug);
    let hash = if let Some(expected) = expected_disk_hash {
        let hash = update_personal_skill_checked_with(
            data,
            slug,
            name,
            description,
            body,
            expected,
            || Ok(()),
        )?;
        hook(SaveStep::AfterFileBeforeFlag)
            .and_then(|()| {
                home.commit_with(None, &[journal::put(ek, &enabled)?])
                    .map_err(MemoryError::from)
            })
            .map_err(|err| MemoryError::EnabledStateSaveFailed(name.to_owned(), err.to_string()))?;
        hash
    } else {
        let target = personal_skills_dir(data).join(slug).join("SKILL.md");
        match fs::symlink_metadata(&target) {
            Ok(_) => return Err(MemoryError::AlreadyExists(name.to_owned())),
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => return Err(io_err(&err)),
        }
        let content = render_skill_md(name, description, body);
        if enabled {
            let hash = create_personal_skill_exclusive(data, slug, name, &content)?;
            hook(SaveStep::AfterFileBeforeFlag)
                .and_then(|()| {
                    home.commit_with(None, &[journal::put(ek, &true)?])
                        .map_err(MemoryError::from)
                })
                .map_err(|err| {
                    MemoryError::EnabledStateSaveFailed(name.to_owned(), err.to_string())
                })?;
            hash
        } else {
            let previous = journal::get::<bool>(home, &ek)?;
            home.commit_with(None, &[journal::put(ek.clone(), &false)?])?;
            if let Err(err) = hook(SaveStep::AfterFlagBeforeFile)
                .and_then(|()| create_personal_skill_exclusive(data, slug, name, &content))
            {
                let rollback = match previous {
                    Some(prev) => journal::put(ek, &prev)?,
                    None => journal::delete(ek),
                };
                if home.commit_with(None, &[rollback]).is_err() {
                    orbist_trace::event!("skill.flag_rollback_failed", "slug": slug);
                }
                return Err(err);
            }
            skill_content_hash(&content)
        }
    };
    orbist_trace::event!("skill.saved", "project": 0u64, "slug": slug, "enabled": enabled);
    Ok(SkillRecord {
        disk_hash: Some(hash),
        ..make_record(
            slug.to_owned(),
            name.to_owned(),
            description.to_owned(),
            body.trim_end().to_owned(),
            enabled,
            None,
            SkillOrigin::Personal,
        )
    })
}

#[allow(clippy::too_many_arguments)]
pub fn save_skill_checked(
    home: &mut Coordinator,
    data: &Path,
    project: Option<u64>,
    target_slug: Option<&str>,
    name: &str,
    description: &str,
    body: &str,
    enabled: bool,
    expected_disk_hash: Option<&str>,
) -> Result<SkillRecord, MemoryError> {
    orbist_trace::skip!("Validates skill fields and routes personal or project save");
    let validation = validate_skill(name, description, body);
    if !validation.ok {
        let msg = validation
            .errors
            .into_iter()
            .map(|e| e.message)
            .collect::<Vec<_>>()
            .join("; ");
        return Err(MemoryError::Invalid(msg));
    }
    let pid = project.unwrap_or(0);
    let (trimmed_name, trimmed_desc) = (name.trim().to_owned(), description.trim().to_owned());
    let slug = if expected_disk_hash.is_some() {
        target_slug.unwrap_or(&validation.slug).to_owned()
    } else {
        validation.slug
    };
    if pid == 0 {
        return save_personal_skill_with(
            home,
            data,
            &slug,
            &trimmed_name,
            &trimmed_desc,
            body,
            enabled,
            expected_disk_hash,
            |_| Ok(()),
        );
    }
    let record = make_record(
        slug,
        trimmed_name,
        trimmed_desc,
        body.to_owned(),
        enabled,
        Some(pid),
        SkillOrigin::Project,
    );
    home.commit_with(
        None,
        &[
            journal::put(skill_key(ProjectId(pid), &record.slug), &record)?,
            journal::put(skill_enabled_key(ProjectId(pid), &record.slug), &enabled)?,
        ],
    )?;
    orbist_trace::event!("skill.saved", "project": pid, "slug": record.slug, "enabled": enabled);
    Ok(record)
}

pub fn delete_skill(
    home: &mut Coordinator,
    data: &Path,
    project: u64,
    slug: &str,
    expected_disk_hash: Option<&str>,
) -> Result<(), MemoryError> {
    if !is_safe_existing_skill_name(slug) {
        return Err(MemoryError::Invalid(format!("Cannot delete skill: {slug}")));
    }
    if project == 0
        && BUILT_IN
            .iter()
            .any(|entry| runbook_to_skill_slug(entry.0) == slug)
    {
        return Err(MemoryError::Invalid(
            "Built-in skills cannot be deleted; turn it off instead".to_owned(),
        ));
    }
    if project == 0 {
        let target = personal_skills_dir(data).join(slug).join("SKILL.md");
        match fs::read_to_string(&target) {
            Ok(raw) => {
                if expected_disk_hash != Some(skill_content_hash(&raw).as_str()) {
                    return Err(MemoryError::ChangedOnDisk(slug.to_owned()));
                }
                remove_personal_skill_file(data, slug)?;
            }
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => return Err(io_err(&err)),
        }
        home.commit_with(
            None,
            &[journal::delete(skill_enabled_key(ProjectId(0), slug))],
        )?;
        orbist_trace::event!("skill.deleted", "project": 0u64, "slug": slug);
        return Ok(());
    }
    home.commit_with(
        None,
        &[
            journal::delete(skill_key(ProjectId(project), slug)),
            journal::delete(skill_enabled_key(ProjectId(project), slug)),
        ],
    )?;
    orbist_trace::event!("skill.deleted", "project": project, "slug": slug);
    Ok(())
}

pub fn copy_built_in_skill(
    home: &mut Coordinator,
    data: &Path,
    name_or_slug: &str,
    target_project: u64,
) -> Result<SkillRecord, MemoryError> {
    let target_slug = runbook_to_skill_slug(name_or_slug);
    let Some(&(name, icon, steps, _, _)) = BUILT_IN
        .iter()
        .find(|entry| entry.0 == name_or_slug || runbook_to_skill_slug(entry.0) == target_slug)
    else {
        return Err(MemoryError::Unknown);
    };
    let copy_name = copy_skill_name(name);
    let copy_slug = runbook_to_skill_slug(&copy_name);
    let (origin, disk_hash) = if target_project == 0 {
        let content = render_skill_md(&copy_name, steps, steps);
        let hash = create_personal_skill_exclusive(data, &copy_slug, &copy_name, &content)?;
        home.commit_with(
            None,
            &[journal::put(
                skill_enabled_key(ProjectId(0), &copy_slug),
                &true,
            )?],
        )?;
        (SkillOrigin::Personal, Some(hash))
    } else {
        let legacy = runbook_key_pub(ProjectId(target_project), &copy_name);
        let exists =
            journal::get::<SkillRecord>(home, &skill_key(ProjectId(target_project), &copy_slug))?
                .is_some()
                || (journal::get::<Runbook>(home, &legacy)?.is_some()
                    && journal::get::<String>(home, &format!("{MIGRATED_RUNBOOKS_KEY}/{legacy}"))?
                        .is_none());
        if exists {
            return Err(MemoryError::AlreadyExists(copy_name));
        }
        (SkillOrigin::Project, None)
    };
    let record = SkillRecord {
        slug: copy_slug.clone(),
        name: copy_name,
        description: steps.to_owned(),
        body: steps.to_owned(),
        enabled: true,
        project: (target_project != 0).then_some(target_project),
        icon: icon.to_owned(),
        experimental: false,
        origin,
        disk_hash,
        sync_error: None,
    };
    if target_project != 0 {
        home.commit_with(
            None,
            &[
                journal::put(skill_key(ProjectId(target_project), &copy_slug), &record)?,
                journal::put(
                    skill_enabled_key(ProjectId(target_project), &copy_slug),
                    &true,
                )?,
            ],
        )?;
    }
    orbist_trace::event!("skill.copied", "project": target_project, "slug": copy_slug);
    Ok(record)
}

pub fn toggle_skill(
    home: &mut Coordinator,
    project: u64,
    slug_or_name: &str,
    enabled: bool,
) -> Result<(), MemoryError> {
    let candidate_slug = runbook_to_skill_slug(slug_or_name);
    let matched_built_in = (project == 0)
        .then(|| {
            BUILT_IN.iter().find(|entry| {
                entry.0 == slug_or_name || runbook_to_skill_slug(entry.0) == candidate_slug
            })
        })
        .flatten();
    let slug = if let Some(&(name, _, _, _, _)) = matched_built_in {
        runbook_to_skill_slug(name)
    } else if is_safe_existing_skill_name(slug_or_name) {
        slug_or_name.to_owned()
    } else {
        candidate_slug
    };
    if slug == "orbist-config" {
        return Err(MemoryError::Invalid(
            "orbist-config stays enabled for offline recovery".to_owned(),
        ));
    }
    let mut changes = vec![journal::put(
        skill_enabled_key(ProjectId(project), &slug),
        &enabled,
    )?];
    if project != 0
        && let Some(existing) =
            journal::get::<SkillRecord>(home, &skill_key(ProjectId(project), &slug))?
    {
        changes.push(journal::put(
            skill_key(ProjectId(project), &slug),
            &SkillRecord {
                enabled,
                ..existing
            },
        )?);
    }
    let mut synced_legacy = false;
    let marker_prefix = format!("{MIGRATED_RUNBOOKS_KEY}/{RUNBOOK_PREFIX}{project}/");
    for (marker_key, mapped_slug) in journal::entries::<String>(home, &marker_prefix)? {
        if mapped_slug == slug
            && let Some(legacy_key) = marker_key.strip_prefix(&format!("{MIGRATED_RUNBOOKS_KEY}/"))
            && let Some(legacy) = journal::get::<Runbook>(home, legacy_key)?
        {
            changes.push(journal::put(
                legacy_key.to_owned(),
                &Runbook { enabled, ..legacy },
            )?);
            synced_legacy = true;
        }
    }
    if let Some(&(name, _, steps, _, _)) = matched_built_in {
        changes.push(journal::put(
            runbook_key_pub(ProjectId(0), name),
            &Runbook {
                name: name.to_owned(),
                steps: steps.to_owned(),
                enabled,
            },
        )?);
        synced_legacy = true;
    }
    if !synced_legacy {
        let legacy_key = runbook_key_pub(ProjectId(project), slug_or_name);
        if let Some(legacy) = journal::get::<Runbook>(home, &legacy_key)? {
            changes.push(journal::put(legacy_key, &Runbook { enabled, ..legacy })?);
        }
    }
    home.commit_with(None, &changes)?;
    orbist_trace::event!("skill.toggled", "project": project, "slug": slug, "enabled": enabled);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_home(dir: &Path) -> Coordinator {
        use orbist_protocol::{NodeKey, PeerIdentity, TailnetId};
        use orbist_store::Store;
        let store = Store::open(&dir.join("orbist.redb")).expect("open store");
        let identity = PeerIdentity {
            node_key: NodeKey("migration-test".to_owned()),
            tailnet_id: TailnetId("tailnet".to_owned()),
            device_name: "home".to_owned(),
        };
        Coordinator::restore(identity, ([100, 64, 0, 1], 4100).into(), store)
            .expect("restore coordinator")
    }

    fn seed_main_format_runbooks(home: &mut Coordinator) {
        use super::super::super::memory::{enable_runbook, save_runbook};
        save_runbook(home, ProjectId(0), "My Check", "1. ls").expect("save personal");
        enable_runbook(home, ProjectId(0), "My Check", false).expect("disable personal");
        save_runbook(home, ProjectId(7), "Proj Check", "1. pwd").expect("save project");
        enable_runbook(home, ProjectId(7), "Proj Check", false).expect("disable project");
    }

    fn assert_migrated_once(home: &Coordinator, data: &Path, label: &str) {
        let personal: Vec<_> = list_skills(home, data, None)
            .expect("list")
            .into_iter()
            .filter(|s| s.name == "My Check")
            .collect();
        assert_eq!(personal.len(), 1, "{label}: {personal:?}");
        assert_eq!(
            (
                personal[0].slug.as_str(),
                personal[0].project,
                personal[0].enabled
            ),
            ("my-check", None, false),
            "{label}"
        );
        assert!(
            journal::get::<SkillRecord>(home, &skill_key(ProjectId(0), "my-check"))
                .expect("lookup")
                .is_none(),
            "{label}"
        );
        let raw = fs::read_to_string(personal_skills_dir(data).join("my-check").join("SKILL.md"))
            .expect("read");
        let (name, desc, body) = parse_skill_md(&raw, "fallback");
        assert_eq!(
            (name.as_str(), desc.as_str(), body.as_str()),
            ("My Check", "1. ls", "1. ls"),
            "{label}"
        );
        assert!(
            !personal_skills_dir(data).join("my-check-2").exists(),
            "{label}"
        );
        let legacy: Runbook = journal::get(home, "runbook/0/My Check")
            .expect("get")
            .expect("untouched");
        assert_eq!(
            (legacy.steps.as_str(), legacy.enabled),
            ("1. ls", false),
            "{label}"
        );
        let proj: Vec<_> = list_skills(home, data, Some(7))
            .expect("list")
            .into_iter()
            .filter(|s| s.name == "Proj Check")
            .collect();
        assert_eq!(proj.len(), 1, "{label}");
        assert_eq!(
            (proj[0].slug.as_str(), proj[0].project, proj[0].enabled),
            ("proj-check", Some(7), false),
            "{label}"
        );
    }

    #[test]
    fn migrate_recovers_safely_from_crash_before_commit() {
        for fail_step in [
            MigrationStep::BeforeRename,
            MigrationStep::AfterWriteBeforeCommit,
            MigrationStep::BeforeCommit,
        ] {
            let temp = tempfile::tempdir().expect("tempdir");
            let data = temp.path().join("data");
            let mut home = test_home(temp.path());
            seed_main_format_runbooks(&mut home);
            let mut failed_once = false;
            let first = migrate_runbooks_with(&mut home, &data, |step| {
                if step == fail_step && !failed_once {
                    failed_once = true;
                    return Err(MemoryError::Invalid(format!("injected {step:?}")));
                }
                Ok(())
            });
            assert!(
                failed_once
                    && (first.is_err()
                        || first.as_ref().is_ok_and(|report| !report.errors.is_empty())),
                "{fail_step:?}"
            );
            assert!(
                migrate_runbooks(&mut home, &data)
                    .expect("retry")
                    .errors
                    .is_empty()
            );
            assert_eq!(
                migrate_runbooks(&mut home, &data).expect("rerun").migrated,
                0
            );
            assert_migrated_once(&home, &data, &format!("{fail_step:?}"));
        }
    }

    #[test]
    fn missing_file_after_marker_is_never_recreated() {
        let temp = tempfile::tempdir().expect("tempdir");
        let data = temp.path().join("data");
        let mut home = test_home(temp.path());
        super::super::super::memory::save_runbook(&mut home, ProjectId(0), "Gone Check", "1. ls")
            .expect("save");
        migrate_runbooks(&mut home, &data).expect("migrate");
        let skill_file = personal_skills_dir(&data)
            .join("gone-check")
            .join("SKILL.md");
        fs::remove_file(&skill_file).expect("user deletes file");
        assert_eq!(
            migrate_runbooks(&mut home, &data).expect("rerun").migrated,
            0
        );
        assert!(!skill_file.exists());
        assert!(
            !list_skills(&home, &data, None)
                .expect("list")
                .iter()
                .any(|s| s.slug == "gone-check")
        );
        fs::remove_dir(personal_skills_dir(&data).join("gone-check")).expect("remove empty dir");
        assert_eq!(
            cleanup_orphan_enabled_flags(&mut home, &data).expect("clean"),
            1
        );
        assert!(
            journal::get::<bool>(&home, &skill_enabled_key(ProjectId(0), "gone-check"))
                .expect("get")
                .is_none()
        );
        let legacy: Runbook = journal::get(&home, "runbook/0/Gone Check")
            .expect("get")
            .expect("untouched");
        assert_eq!(legacy.steps, "1. ls");
    }

    #[test]
    fn leftover_enabled_state_without_file_is_ignored_and_cleaned() {
        let temp = tempfile::tempdir().expect("tempdir");
        let data = temp.path().join("data");
        let mut home = test_home(temp.path());
        home.commit_with(
            None,
            &[journal::put(skill_enabled_key(ProjectId(0), "ghost-skill"), &false).expect("put")],
        )
        .expect("commit");
        assert!(
            !list_skills(&home, &data, None)
                .expect("list")
                .iter()
                .any(|s| s.slug == "ghost-skill")
        );
        assert_eq!(
            cleanup_orphan_enabled_flags(&mut home, &data).expect("missing dir"),
            0
        );
        assert_eq!(
            journal::get::<bool>(&home, &skill_enabled_key(ProjectId(0), "ghost-skill"))
                .expect("get"),
            Some(false)
        );
        let skills_dir = personal_skills_dir(&data);
        fs::create_dir_all(&skills_dir).expect("mkdir");
        migrate_runbooks(&mut home, &data).expect("migrate never cleans flags");
        assert_eq!(
            journal::get::<bool>(&home, &skill_enabled_key(ProjectId(0), "ghost-skill"))
                .expect("get"),
            Some(false)
        );
        assert_eq!(
            cleanup_orphan_enabled_flags(&mut home, &data).expect("cleanup"),
            1
        );
        assert!(
            journal::get::<bool>(&home, &skill_enabled_key(ProjectId(0), "ghost-skill"))
                .expect("get")
                .is_none()
        );
    }

    #[test]
    fn migrate_preserves_existing_same_name_skill_and_user_edit() {
        let temp = tempfile::tempdir().expect("tempdir");
        let data = temp.path().join("data");
        let mut home = test_home(temp.path());
        let existing_dir = personal_skills_dir(&data).join("my-check");
        fs::create_dir_all(&existing_dir).expect("mkdir");
        let existing_md = render_skill_md("My Check", "Existing", "1. pwd");
        fs::write(existing_dir.join("SKILL.md"), &existing_md).expect("write");
        super::super::super::memory::save_runbook(&mut home, ProjectId(0), "My Check", "1. ls")
            .expect("save");
        migrate_runbooks(&mut home, &data).expect("migrate");
        assert_eq!(
            fs::read_to_string(existing_dir.join("SKILL.md")).expect("read"),
            existing_md
        );
        let migrated_path = personal_skills_dir(&data)
            .join("my-check-2")
            .join("SKILL.md");
        assert!(
            fs::read_to_string(&migrated_path)
                .expect("read")
                .contains("1. ls")
        );
        let edited_md = render_skill_md("My Check", "Edited", "1. stat Cargo.toml");
        fs::write(&migrated_path, &edited_md).expect("edit");
        assert_eq!(
            migrate_runbooks(&mut home, &data).expect("rerun").migrated,
            0
        );
        assert_eq!(fs::read_to_string(&migrated_path).expect("read"), edited_md);
    }

    #[test]
    fn migrate_replaces_leftover_temp_file() {
        let temp = tempfile::tempdir().expect("tempdir");
        let data = temp.path().join("data");
        let mut home = test_home(temp.path());
        seed_main_format_runbooks(&mut home);
        let dir = personal_skills_dir(&data).join("my-check");
        fs::create_dir_all(&dir).expect("mkdir");
        fs::write(dir.join(TEMP_SKILL_FILE), "partial garbage").expect("write");
        migrate_runbooks(&mut home, &data).expect("migrate");
        assert!(!dir.join(TEMP_SKILL_FILE).exists());
        assert_migrated_once(&home, &data, "leftover temp");
    }

    #[test]
    fn save_create_is_exclusive_and_edit_rechecks_hash_with_single_backup() {
        let temp = tempfile::tempdir().expect("tempdir");
        let data = temp.path().join("data");
        let mut home = test_home(temp.path());
        let saved =
            save_skill(&mut home, &data, None, "Disk edit", "v1", "1. ls", true).expect("create");
        let h1 = saved.disk_hash.clone().expect("hash");
        assert!(matches!(
            save_skill(&mut home, &data, None, "Disk edit", "dup", "1. pwd", true),
            Err(MemoryError::AlreadyExists(_))
        ));
        let path = personal_skills_dir(&data)
            .join(&saved.slug)
            .join("SKILL.md");
        let backup = personal_skills_dir(&data)
            .join(&saved.slug)
            .join(BACKUP_SKILL_FILE);
        let v1_raw = fs::read_to_string(&path).expect("v1");
        let edited = save_skill_checked(
            &mut home,
            &data,
            None,
            Some(&saved.slug),
            "Disk edit",
            "v2",
            "1. pwd",
            true,
            Some(&h1),
        )
        .expect("v2");
        let h2 = edited.disk_hash.clone().expect("hash");
        let v2_raw = fs::read_to_string(&path).expect("v2");
        assert_eq!(fs::read_to_string(&backup).expect("backup v1"), v1_raw);
        save_skill_checked(
            &mut home,
            &data,
            None,
            Some(&saved.slug),
            "Disk edit",
            "v3",
            "1. stat Cargo.toml",
            true,
            Some(&h2),
        )
        .expect("v3");
        assert_eq!(fs::read_to_string(&backup).expect("backup v2"), v2_raw);
        let h3 = skill_content_hash(&fs::read_to_string(&path).expect("v3"));
        let late = update_personal_skill_checked_with(
            &data,
            &saved.slug,
            "Disk edit",
            "stale",
            "1. ls",
            &h3,
            || {
                fs::write(&path, "late external write").expect("late write");
                Ok(())
            },
        );
        assert!(matches!(late, Err(MemoryError::ChangedOnDisk(_))));
        assert_eq!(
            fs::read_to_string(&path).expect("preserved"),
            "late external write"
        );
    }

    #[test]
    fn delete_skill_checks_hash_and_preserves_sibling_files() {
        let temp = tempfile::tempdir().expect("tempdir");
        let data = temp.path().join("data");
        let mut home = test_home(temp.path());
        let saved =
            save_skill(&mut home, &data, None, "Notes skill", "d", "1. ls", true).expect("save");
        let old_hash = saved.disk_hash.clone().expect("hash");
        let dir = personal_skills_dir(&data).join(&saved.slug);
        fs::write(dir.join(BACKUP_SKILL_FILE), "previous backup").expect("backup");
        fs::write(dir.join("user-notes.txt"), "keep me").expect("sibling");
        assert!(matches!(
            delete_skill(&mut home, &data, 0, &saved.slug, None),
            Err(MemoryError::ChangedOnDisk(_))
        ));
        let changed = render_skill_md("Notes skill", "d2", "1. pwd");
        fs::write(dir.join("SKILL.md"), &changed).expect("edit");
        assert!(matches!(
            delete_skill(&mut home, &data, 0, &saved.slug, Some(&old_hash)),
            Err(MemoryError::ChangedOnDisk(_))
        ));
        delete_skill(
            &mut home,
            &data,
            0,
            &saved.slug,
            Some(&skill_content_hash(&changed)),
        )
        .expect("delete");
        assert!(!dir.join("SKILL.md").exists());
        assert!(!dir.join(BACKUP_SKILL_FILE).exists());
        assert_eq!(
            fs::read_to_string(dir.join("user-notes.txt")).expect("kept"),
            "keep me"
        );
        assert!(
            !list_skills(&home, &data, None)
                .expect("list")
                .iter()
                .any(|s| s.slug == saved.slug)
        );
        assert!(
            journal::get::<bool>(&home, &skill_enabled_key(ProjectId(0), &saved.slug))
                .expect("get")
                .is_none()
        );
    }

    #[test]
    fn refused_legacy_names_are_listed_deletable_and_migrated_safely() {
        let temp = tempfile::tempdir().expect("tempdir");
        let data = temp.path().join("data");
        let mut home = test_home(temp.path());
        for bad in ["aux", "con.md", "foo."] {
            #[cfg(unix)]
            {
                let dir = personal_skills_dir(&data).join(bad);
                fs::create_dir_all(&dir).expect("mkdir");
                fs::write(dir.join("SKILL.md"), render_skill_md(bad, "d", "1. ls")).expect("write");
            }
            super::super::super::memory::save_runbook(&mut home, ProjectId(0), bad, "1. pwd")
                .expect("runbook");
        }
        #[cfg(unix)]
        {
            let listed = list_skills(&home, &data, None).expect("list");
            for bad in ["aux", "con.md", "foo."] {
                let hash = listed
                    .iter()
                    .find(|s| s.slug == bad && s.disk_hash.is_some())
                    .and_then(|s| s.disk_hash.clone())
                    .expect("listed");
                delete_skill(&mut home, &data, 0, bad, Some(&hash)).expect("delete");
                assert!(!personal_skills_dir(&data).join(bad).exists());
            }
        }
        migrate_runbooks(&mut home, &data).expect("migrate");
        let after = list_skills(&home, &data, None).expect("list");
        for bad in ["aux", "con.md", "foo."] {
            let migrated = after.iter().find(|s| s.name == bad).expect("migrated");
            assert!(
                is_valid_skill_slug(&migrated.slug),
                "{bad:?} -> {:?}",
                migrated.slug
            );
            assert!(
                personal_skills_dir(&data)
                    .join(&migrated.slug)
                    .join("SKILL.md")
                    .exists()
            );
        }
    }

    #[test]
    fn main_branch_journal_data_migrates_cleanly() {
        use super::super::super::memory::{applicable, enable_runbook, save_runbook};
        let temp = tempfile::tempdir().expect("tempdir");
        let data = temp.path().join("data");
        let mut home = test_home(temp.path());
        save_runbook(&mut home, ProjectId(0), "Personal flow", "1. ls").expect("personal");
        enable_runbook(&mut home, ProjectId(0), "Rigor levels", false).expect("builtin");
        save_runbook(&mut home, ProjectId(3), "Project flow", "1. pwd").expect("project");
        assert_eq!(
            journal::keys(&home, SKILL_PREFIX).expect("keys"),
            Vec::<String>::new()
        );
        let report = migrate_runbooks(&mut home, &data).expect("migrate");
        assert!(report.errors.is_empty());
        assert_eq!(report.migrated, 3);
        let skills = list_skills(&home, &data, Some(3)).expect("list");
        assert!(
            skills
                .iter()
                .any(|s| s.slug == "rigor-levels" && !s.enabled)
        );
        assert!(
            skills
                .iter()
                .any(|s| s.slug == "personal-flow" && s.enabled && s.project.is_none())
        );
        assert!(
            skills
                .iter()
                .any(|s| s.slug == "project-flow" && s.enabled && s.project == Some(3))
        );
        assert_eq!(
            applicable(&home, ProjectId(3)).expect("applicable"),
            ["Project flow: 1. pwd"]
        );
    }

    #[test]
    fn renaming_personal_skill_keeps_folder_and_enabled_state() {
        let temp = tempfile::tempdir().expect("tempdir");
        let data = temp.path().join("data");
        let mut home = test_home(temp.path());
        let dir = personal_skills_dir(&data).join("original-name");
        fs::create_dir_all(&dir).expect("mkdir");
        let initial =
            "---\nname: \"Original name\"\ndescription: \"d\"\nextra: keep-me\n---\n\n1. ls\n";
        fs::write(dir.join("SKILL.md"), initial).expect("write");
        home.commit_with(
            None,
            &[
                journal::put(skill_enabled_key(ProjectId(0), "original-name"), &false)
                    .expect("put"),
            ],
        )
        .expect("commit");
        let old_hash = skill_content_hash(initial);

        let wrong_hash = save_skill_checked(
            &mut home,
            &data,
            None,
            Some("original-name"),
            "Renamed skill",
            "d",
            "1. ls",
            false,
            Some("deadbeef"),
        );
        assert!(matches!(wrong_hash, Err(MemoryError::ChangedOnDisk(_))));

        let renamed = save_skill_checked(
            &mut home,
            &data,
            None,
            Some("original-name"),
            "Renamed skill",
            "d",
            "1. ls",
            false,
            Some(&old_hash),
        )
        .expect("rename must keep folder and succeed");
        assert_eq!(renamed.slug, "original-name");
        assert_eq!(renamed.name, "Renamed skill");
        assert!(!renamed.enabled);
        let updated = fs::read_to_string(dir.join("SKILL.md")).expect("read");
        assert!(updated.contains("name: \"Renamed skill\""));
        assert!(updated.contains("extra: keep-me"));
        assert!(!personal_skills_dir(&data).join("renamed-skill").exists());
        assert_eq!(
            journal::get::<bool>(&home, &skill_enabled_key(ProjectId(0), "original-name"))
                .expect("get"),
            Some(false)
        );
    }

    #[test]
    fn missing_skills_folder_never_deletes_disabled_flags() {
        let temp = tempfile::tempdir().expect("tempdir");
        let data = temp.path().join("data");
        let mut home = test_home(temp.path());
        home.commit_with(
            None,
            &[
                journal::put(skill_enabled_key(ProjectId(0), "offline-skill"), &false)
                    .expect("put"),
            ],
        )
        .expect("commit");
        migrate_runbooks(&mut home, &data).expect("migrate while skills dir missing");
        assert_eq!(
            cleanup_orphan_enabled_flags(&mut home, &data).expect("cleanup while missing"),
            0
        );
        assert_eq!(
            journal::get::<bool>(&home, &skill_enabled_key(ProjectId(0), "offline-skill"))
                .expect("get"),
            Some(false)
        );
    }

    #[test]
    fn new_disabled_skill_writes_flag_before_creating_file_and_reports_partial_save() {
        let temp = tempfile::tempdir().expect("tempdir");
        let data = temp.path().join("data");
        let mut home = test_home(temp.path());
        let ek = skill_enabled_key(ProjectId(0), "quiet-skill");
        let target = personal_skills_dir(&data)
            .join("quiet-skill")
            .join("SKILL.md");

        let mut saw_flag_before_file = false;
        let rolled_back = save_personal_skill_with(
            &mut home,
            &data,
            "quiet-skill",
            "Quiet skill",
            "d",
            "1. ls",
            false,
            None,
            |step| {
                if step == SaveStep::AfterFlagBeforeFile {
                    assert!(!target.exists(), "SKILL.md must not exist before flag");
                    saw_flag_before_file = true;
                    return Err(MemoryError::Invalid("injected failure".to_owned()));
                }
                Ok(())
            },
        );
        assert!(saw_flag_before_file);
        assert!(rolled_back.is_err());
        assert!(journal::get::<bool>(&home, &ek).expect("get").is_none());

        let saved = save_personal_skill_with(
            &mut home,
            &data,
            "quiet-skill",
            "Quiet skill",
            "d",
            "1. ls",
            false,
            None,
            |step| {
                if step == SaveStep::AfterFlagBeforeFile {
                    assert!(!target.exists());
                }
                Ok(())
            },
        )
        .expect("create disabled skill");
        assert!(!saved.enabled);
        assert_eq!(journal::get::<bool>(&home, &ek).expect("get"), Some(false));

        let partial = save_personal_skill_with(
            &mut home,
            &data,
            "loud-skill",
            "Loud skill",
            "d",
            "1. ls",
            true,
            None,
            |step| {
                if step == SaveStep::AfterFileBeforeFlag {
                    return Err(MemoryError::Invalid("journal offline".to_owned()));
                }
                Ok(())
            },
        );
        assert!(
            matches!(partial, Err(MemoryError::EnabledStateSaveFailed(ref name, _)) if name == "Loud skill")
        );
        assert!(
            personal_skills_dir(&data)
                .join("loud-skill")
                .join("SKILL.md")
                .exists()
        );
    }
}
