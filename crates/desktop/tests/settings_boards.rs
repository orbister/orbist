mod common;

use common::{assert_seen, click, open_settings, seen, type_into};
use gpui::TestAppContext;
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::pages::SettingsTab;
use orbist_desktop::sources::IntelligenceSource;

#[gpui::test]
fn every_page_offers_a_way_back(cx: &mut TestAppContext) {
    let (_shell, cx) = open_settings(cx, FixtureWorkspace::every_state(), SettingsTab::Appearance);
    assert_seen(cx, &["Back to the workspace"]);
    click(cx, "Back to the workspace");
    assert!(!seen(cx, "Settings page"));
}

#[gpui::test]
fn appearance_has_the_boards_sections(cx: &mut TestAppContext) {
    let (_shell, cx) = open_settings(cx, FixtureWorkspace::every_state(), SettingsTab::Appearance);
    assert_seen(
        cx,
        &[
            "Language: English",
            "Default card size, Usual chosen",
            "Theme: Make my own",
            "App font: Space Grotesk",
            "Reading font: Same as the app font",
            "Code font: JetBrains Mono",
            "Style: Orbist",
            "Yours: 2 styles",
            "Your own music: Describe your own",
            "Window wash: 40%",
        ],
    );
    click(cx, "Default card size: Wide");
    assert_seen(cx, &["Default card size, Wide chosen"]);
    click(cx, "App font: Change");
    assert_seen(cx, &["App font: System"]);
    click(cx, "Style: Change");
    assert_seen(cx, &["Style: Deep field"]);
    click(cx, "Group crew animation by project, on");
    assert_seen(cx, &["Group crew animation by project, off"]);
}

#[gpui::test]
fn intelligence_pages_preserve_controls(cx: &mut TestAppContext) {
    let (_shell, cx) = open_settings(
        cx,
        FixtureWorkspace::every_state(),
        SettingsTab::Intelligence,
    );
    assert_seen(
        cx,
        &[
            "Accounts as of 09:40",
            "Refresh",
            "Provider: Claude",
            "Provider: Codex",
            "Claude · Personal pace: 48% used, 44% expected, on pace or ahead, resets 3h 10m",
            "Antigravity · Personal pace: 74% used, 40% expected, behind, resets 2d",
            "Claude · Personal: active",
            "Add account: Custom API",
            "First mate model: claude-sonnet-5-5",
        ],
    );
    click(cx, "Codex · Work: More");
    assert_seen(
        cx,
        &["Codex · Work: Disconnect", "Codex · Work: Bind crewmate"],
    );
    click(cx, "Codex · Work: Make active");
    assert_seen(cx, &["Codex · Work: active"]);
    click(cx, "Codex · Work: More");
    click(cx, "Codex · Work: Disconnect");
    assert!(!seen(cx, "Codex · Work: More"));
    click(cx, "Refresh");
    assert_seen(cx, &["Accounts as of just now"]);
    click(cx, "Token optimization");
    assert_seen(
        cx,
        &[
            "System 1 & Decisions",
            "Web search: Built in",
            "Helper: Image generation",
        ],
    );
    click(cx, "Routing");
    assert_seen(cx, &["Task Plan", "medium model: claude-sonnet-5-5"]);
    click(cx, "medium model: claude-sonnet-5-5");
    click(cx, "medium model option: gpt-5.5");
    assert_seen(cx, &["medium model: gpt-5.5"]);
    click(cx, "Limits & safeguards");
    assert_seen(
        cx,
        &[
            "Ask before spending more than $5.00",
            "Global instructions and skills: research-notes (User), release-checklist (Project)",
        ],
    );
    click(cx, "Usage reporting, on");
    assert_seen(cx, &["Usage reporting, off"]);
    click(cx, "Summarize at: Each model's limit");
    assert_seen(cx, &["Summarize at Each model's limit"]);
    assert_seen(
        cx,
        &[
            "Setting Usage reporting",
            "Silence (seconds)",
            "Context ceiling (tokens)",
        ],
    );
    assert!(!seen(cx, "System 1 & Decisions"));
}

#[gpui::test]
fn usage_has_the_boards_sections(cx: &mut TestAppContext) {
    let (_shell, cx) = open_settings(cx, FixtureWorkspace::every_state(), SettingsTab::Usage);
    assert_seen(
        cx,
        &[
            "Today · UTC: 394k tokens · $0.98, estimated",
            "Last 7 days · UTC: 3.1M tokens · $7.72, estimated",
            "Show usage as: Tokens",
            "Work: All",
            "Wrapped",
            "Total: 18.4M tokens in 30 days",
            "Per day: 613k",
            "Per task: 219k",
            "Dec 14: 394k",
            "First mate: 34%",
            "gpt-5.5-codex: 7.0M",
            "Cache write: 420k",
            "Fix session copy symlinks: 77k tokens",
        ],
    );
    click(cx, "claude-sonnet-5-5: 5.7M");
    assert_seen(cx, &["Cache write: 290k"]);
    assert!(!seen(cx, "Add the export button: 140k tokens"));
    click(cx, "Recent tasks: See more");
    assert_seen(cx, &["Add the export button: 140k tokens"]);
    click(cx, "Work: All");
    click(cx, "Work option: orbist");
    assert!(!seen(cx, "First mate: 34%"));
}

#[gpui::test]
fn runbooks_show_the_whole_shelf(cx: &mut TestAppContext) {
    let (_shell, cx) = open_settings(cx, FixtureWorkspace::every_state(), SettingsTab::Runbooks);
    assert_seen(
        cx,
        &[
            "18 built in · 2 yours",
            "Delivery judgment: View",
            "Formal verification: experimental",
            "Weekly tidy, off",
            "New skill",
            "Your skills folder: ~/.local/state/orbist/skills",
            "Open folder",
        ],
    );
    click(cx, "Weekly tidy, off");
    assert_seen(cx, &["Weekly tidy, on"]);
    click(cx, "Rule wording");
    type_into(cx, "Headings use sentence case");
    click(cx, "Approval: Approve");
    assert_seen(
        cx,
        &["Headings use sentence case, on", "18 built in · 3 yours"],
    );
}

#[gpui::test]
fn skills_view_copy_duplicate_new_edit_delete_and_dry_run_work_without_an_account(
    cx: &mut TestAppContext,
) {
    let (_shell, cx) = open_settings(cx, FixtureWorkspace::every_state(), SettingsTab::Runbooks);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(2400.0)));
    click(cx, "Delivery judgment: View");
    assert_seen(cx, &["Skill preview", "Close viewer"]);
    click(cx, "Close viewer");

    click(cx, "Delivery judgment: Make your own");
    assert_seen(cx, &["Copied as My Delivery judgment", "Edit skill"]);
    click(cx, "Cancel edit");
    click(cx, "Delivery judgment: Make your own");
    assert_seen(cx, &["My Delivery judgment already exists", "Open"]);
    assert!(!seen(cx, "outside the granted device or role"));

    click(cx, "Open");
    assert_seen(cx, &["Skill preview", "My Delivery judgment: Edit"]);
    click(cx, "Close viewer");
    click(cx, "New skill");
    click(cx, "Save skill");
    assert_seen(
        cx,
        &["Name is required; Add at least one step or instruction"],
    );
    click(cx, "Skill name");
    type_into(cx, "Deploy check");
    click(cx, "Steps or instructions");
    type_into(cx, "1. Read {{input}}\n2. git push origin main");
    click(cx, "Validate skill");
    assert!(!seen(cx, "Deploy check: Edit"));
    click(cx, "Preview steps");
    assert_seen(
        cx,
        &[
            "Retry preview",
            "Recent results",
            "Deploy check: Failed · step 1 · 2 steps · No side effects ran",
        ],
    );
    click(cx, "Sample input for dry run");
    type_into(cx, "PR #42");
    click(cx, "Retry preview");
    assert_seen(
        cx,
        &[
            "1: Read PR #42",
            "Deploy check: Passed · 2 steps · No side effects ran",
        ],
    );
    assert!(!seen(cx, "Deploy check: Edit"));
    assert_eq!(
        common::containment_problems(cx, "skill preview"),
        Vec::<String>::new()
    );
    click(cx, "Save skill");
    assert_seen(cx, &["Saved Deploy check"]);
    click(cx, "Delete skill");
    assert_seen(cx, &["Keep skill"]);
    assert!(!seen(cx, "Save skill"));
    click(cx, "Confirm delete skill");
    assert_seen(cx, &["Skill deleted"]);
    assert!(!seen(cx, "Deploy check: View"));

    click(cx, "Open folder");
    assert_seen(cx, &["Folder ready: ~/.local/state/orbist/skills"]);
}

#[gpui::test]
fn projects_validate_readiness_and_isolate_drafts_across_switch(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(
        cx,
        FixtureWorkspace::every_state(),
        SettingsTab::ProjectPage(0),
    );
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(2400.0)));
    assert_seen(cx, &["Readiness", "Validate project"]);
    click(cx, "Validate project");
    click(cx, "Name: Edit");
    click(cx, "Project name");
    type_into(cx, "leaked-draft");
    let second = shell.read_with(cx, |shell, _| {
        shell.sources().projects()[1].project.name.clone()
    });
    click(cx, "Back: Projects");
    click(cx, &format!("{second}: Open"));
    click(cx, "Name: Edit");
    click(cx, "Name: Rename");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.sources().projects()[1]
            .project
            .name
            .clone()),
        second
    );
    click(cx, "Name: Edit");
    click(cx, "Project name");
    cx.simulate_keystrokes("ctrl-a");
    type_into(cx, "isolated");
    click(cx, "Name: Rename");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.sources().projects()[1]
            .project
            .name
            .clone()),
        "isolated"
    );
}

#[gpui::test]
fn automation_lists_rules_and_kept_processes(cx: &mut TestAppContext) {
    let (_shell, cx) = open_settings(cx, FixtureWorkspace::every_state(), SettingsTab::Automation);
    assert_seen(
        cx,
        &[
            "Pause all, off",
            "Search automations",
            "New automation",
            "Release day check: mobile-app, Fri 16:00, Paused",
            "Build watcher: checked 14m ago, studio-mac",
        ],
    );
    click(cx, "Build watcher: Check");
    assert_seen(cx, &["Build watcher: checked just now, studio-mac"]);
    click(cx, "Build watcher: Remove");
    assert!(!seen(cx, "Build watcher: checked just now, studio-mac"));
    click(cx, "Search automations");
    type_into(cx, "sweep");
    assert!(!seen(cx, "Morning review: Open"));
    assert_seen(cx, &["Dependency sweep: Open"]);
}

#[gpui::test]
fn automation_rule_is_an_editable_form(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(
        cx,
        FixtureWorkspace::every_state(),
        SettingsTab::AutomationRule(0),
    );
    assert_seen(
        cx,
        &[
            "Back: Automation",
            "Tab: History",
            "Frequency: every day",
            "Time zone: Europe/Berlin",
            "Project: orbist",
            "Preview",
            "Save draft",
            "Turn on",
            "Delete",
        ],
    );
    let before = shell.read_with(cx, |shell, _| shell.sources().rules()[0].clone());
    click(cx, "Preview");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.sources().rules()[0].clone()),
        before
    );
    assert!(
        common::laid_out(cx)
            .iter()
            .any(|(label, _)| label.starts_with("Preview: ") && label.contains("Next: "))
    );
    click(cx, "Only if");
    type_into(cx, "the build is green");
    click(cx, "Turn on");
    let rule = shell.read_with(cx, |shell, _| shell.sources().rules()[0].clone());
    assert_eq!(rule.only_if, "the build is green");
    assert_eq!(rule.approved, None, "unseen text is never approved");
    assert_seen(cx, &[&format!("Exact text: {}", rule.declared())]);
    click(cx, "Turn on");
    assert_seen(cx, &["State: On"]);
    click(cx, "Frequency: every day");
    click(cx, "Frequency option: every Monday");
    assert_seen(cx, &["State: Changed, approve again"]);
    click(cx, "Tab: History");
    click(cx, "Back: Automation");
    assert_seen(cx, &["Morning review: Open"]);
}

#[gpui::test]
fn changing_schedule_keeps_other_unsaved_rule_fields(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(
        cx,
        FixtureWorkspace::every_state(),
        SettingsTab::AutomationRule(0),
    );
    click(cx, "Only if");
    type_into(cx, "the build is green");
    click(cx, "Frequency: every day");
    click(cx, "Frequency option: every Monday");
    click(cx, "Save draft");
    let rule = shell.read_with(cx, |shell, _| shell.sources().rules()[0].clone());
    assert_eq!(rule.only_if, "the build is green");
    assert!(rule.when.starts_with("every Monday"));
}

#[gpui::test]
fn integrations_expand_to_permissions_and_offer_more(cx: &mut TestAppContext) {
    let (_shell, cx) = open_settings(
        cx,
        FixtureWorkspace::every_state(),
        SettingsTab::Integrations,
    );
    assert_seen(
        cx,
        &[
            "Connect: Atlassian",
            "Slack is failing",
            "Commit identity: octo-example, octo@example.com",
            "Notes to yourself: 12 notes",
            "Delete Google content: 1.2 GB",
        ],
    );
    assert!(
        common::laid_out(cx)
            .iter()
            .any(|(label, _)| label == "text:failing")
    );
    common::tab_to(cx, "GitHub: Actions");
    common::press(cx, "enter");
    assert_seen(cx, &["GitHub Create issues, off"]);
    click(cx, "GitHub Create issues, off");
    assert_seen(
        cx,
        &["GitHub Create issues, on", "Create issues: asks first"],
    );
    click(cx, "GitHub: Sign out and remove");
    assert_seen(cx, &["Remove saved settings for GitHub?"]);
    click(cx, "Remove");
    assert!(!seen(cx, "GitHub is healthy"));
}

#[gpui::test]
fn secrets_are_added_and_copied_without_being_shown(cx: &mut TestAppContext) {
    let (_shell, cx) = open_settings(cx, FixtureWorkspace::every_state(), SettingsTab::Secrets);
    assert_seen(
        cx,
        &[
            "Check again",
            "PROD_DB_URL: not in use",
            "linear.app: 2 logins",
            "Bring your secrets over",
            "Export history",
            "Delete history",
        ],
    );
    click(cx, "OPENAI_API_KEY: Copy value");
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("fixture-value"));
    click(cx, "Secret name");
    type_into(cx, "DEMO_TOKEN");
    click(cx, "Secret value");
    type_into(cx, "abc123");
    click(cx, "Save secret");
    assert_seen(cx, &["DEMO_TOKEN: not in use"]);
    assert!(!seen(cx, "abc123"));
}

#[gpui::test]
fn replacement_is_masked_and_requires_confirmation(cx: &mut TestAppContext) {
    let (_shell, cx) = open_settings(cx, FixtureWorkspace::every_state(), SettingsTab::Secrets);
    common::tab_to(cx, "NPM_TOKEN: Replace");
    common::press(cx, "enter");
    assert_seen(
        cx,
        &["Replace NPM_TOKEN? Affected use: codex may use it for FM3K-121"],
    );
    assert_eq!(
        common::containment_problems(cx, "Replacement"),
        Vec::<String>::new()
    );
    type_into(cx, "private-canary");
    assert!(
        common::laid_out(cx)
            .iter()
            .all(|(label, _)| !label.contains("private-canary"))
    );
    common::tab_to(cx, "Cancel");
    common::press(cx, "enter");
    assert!(!seen(cx, "Confirm replacement"));
    common::tab_to(cx, "NPM_TOKEN: Replace");
    common::press(cx, "enter");
    common::tab_to(cx, "Confirm replacement");
    common::press(cx, "enter");
    assert_seen(cx, &["Enter a secret name and value."]);
    common::tab_to(cx, "Cancel");
    common::press(cx, "enter");
    common::tab_to(cx, "NPM_TOKEN: Replace");
    common::press(cx, "enter");
    type_into(cx, "private-canary");
    common::tab_to(cx, "Confirm replacement");
    common::press(cx, "enter");
    assert_seen(
        cx,
        &[
            "Credential replaced",
            "NPM_TOKEN: codex may use it for FM3K-121",
        ],
    );
    assert!(
        common::laid_out(cx)
            .iter()
            .all(|(label, _)| !label.contains("private-canary"))
    );
    assert!(!seen(cx, "PROD_DB_URL: Replace"));
}

#[gpui::test]
fn devices_follow_the_board(cx: &mut TestAppContext) {
    let (_shell, cx) = open_settings(cx, FixtureWorkspace::every_state(), SettingsTab::Devices);
    assert_seen(
        cx,
        &[
            "An update waits on home-server: 0.8.20",
            "Studio first mate: Leave",
            "Home first mate: Take over",
            "Topology: octo-desktop, studio-mac, home-server, laptop, iPhone",
            "Add a phone",
            "100.64.0.21:7421: added 3d ago",
            "Tailscale: Connected 100.64.0.3",
        ],
    );
    click(cx, "home-server: More");
    assert_seen(cx, &["home-server: Restart Orbist", "home-server: Remove"]);
    click(cx, "home-server: Remove");
    assert!(!seen(cx, "home-server: More"));
    click(cx, "100.64.0.21:7421: End");
    assert!(!seen(cx, "100.64.0.21:7421: added 3d ago"));
}

#[gpui::test]
fn observe_joins_sessions_and_turns(cx: &mut TestAppContext) {
    let (_shell, cx) = open_settings(cx, FixtureWorkspace::every_state(), SettingsTab::Observe);
    assert_seen(
        cx,
        &[
            "Only in development and alpha builds",
            "Session first mate",
            "Turn 2: Plan the change in three steps",
            "bash pnpm test row.test.ts · exit 1, failed",
            "Done · landed on the shelf",
        ],
    );
}

#[gpui::test]
fn skills_folder_error_is_visible_on_desktop(cx: &mut TestAppContext) {
    let workspace = FixtureWorkspace::every_state();
    workspace
        .settings_data
        .set_open_skills_folder_result(Some(Ok(orbist_desktop::sources::SkillsFolderOutcome {
            path: "~/.local/state/orbist/skills".to_owned(),
            opened: false,
            note: Some(orbist_desktop::sources::SkillsFolderNote::OpenerFailed {
                program: "xdg-open".to_owned(),
                error: "missing opener".to_owned(),
            }),
        })));
    let (_shell, cx) = open_settings(cx, workspace, SettingsTab::Runbooks);
    click(cx, "Open folder");
    assert_seen(
        cx,
        &["Could not open file manager (xdg-open): missing opener: ~/.local/state/orbist/skills"],
    );
}

#[gpui::test]
fn every_skills_control_works_or_explains_itself_without_an_account(cx: &mut TestAppContext) {
    let workspace = FixtureWorkspace::every_state();
    workspace.settings_data.clear_accounts();
    assert_eq!(workspace.settings_data.intelligence().accounts, Vec::new());
    let (shell, cx) = open_settings(cx, workspace, SettingsTab::Runbooks);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(2800.0)));
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.sources().intelligence().accounts.len()),
        0
    );

    click(cx, "Delivery judgment, on");
    assert_seen(cx, &["Delivery judgment, off"]);
    click(cx, "Delivery judgment, off");
    assert_seen(cx, &["Delivery judgment, on"]);

    click(cx, "Delivery judgment: View");
    assert_seen(cx, &["Skill preview", "Close viewer"]);
    click(cx, "Delivery judgment: Make your own");
    assert_seen(cx, &["Copied as My Delivery judgment", "Edit skill"]);
    click(cx, "Cancel edit");

    click(cx, "Delivery judgment: Make your own");
    assert_seen(cx, &["My Delivery judgment already exists", "Open"]);
    assert!(!seen(cx, "outside the granted device or role"));
    click(cx, "Open");
    assert_seen(cx, &["Skill preview", "My Delivery judgment: Edit"]);
    click(cx, "My Delivery judgment: Edit");
    assert_seen(cx, &["Edit skill", "Cancel edit"]);
    click(cx, "Cancel edit");

    click(cx, "Weekly tidy, off");
    assert_seen(cx, &["Weekly tidy, on"]);
    click(cx, "Weekly tidy: View");
    assert_seen(cx, &["Skill preview", "Close viewer"]);
    click(cx, "Close viewer");
    click(cx, "Weekly tidy: Edit");
    assert_seen(cx, &["Edit skill", "Cancel edit"]);
    click(cx, "Cancel edit");

    click(cx, "New skill");
    assert_seen(cx, &["Ask a crewmate to draft it · No accounts"]);
    click(cx, "Scope: orbist");
    click(cx, "Scope: Personal");
    click(cx, "Save skill");
    assert_seen(
        cx,
        &["Name is required; Add at least one step or instruction"],
    );
    click(cx, "Skill name");
    type_into(cx, "Offline check");
    click(cx, "Short description");
    type_into(cx, "Runs without an account");
    click(cx, "Steps or instructions");
    type_into(cx, "1. Read {{input}}\n2. git push origin main");
    click(cx, "Validate skill");
    click(cx, "Preview steps");
    assert_seen(
        cx,
        &[
            "Retry preview",
            "Recent results",
            "Offline check: Failed · step 1 · 2 steps · No side effects ran",
        ],
    );
    click(cx, "Sample input for dry run");
    type_into(cx, "docs");
    click(cx, "Retry preview");
    assert_seen(
        cx,
        &[
            "1: Read docs",
            "Offline check: Passed · 2 steps · No side effects ran",
        ],
    );
    click(cx, "Save skill");
    assert_seen(cx, &["Saved Offline check"]);
    click(cx, "Cancel edit");
    click(cx, "Offline check: Edit");
    click(cx, "Delete skill");
    assert_seen(cx, &["Keep skill", "Confirm delete skill"]);
    click(cx, "Keep skill");
    assert_seen(cx, &["Save skill"]);
    click(cx, "Delete skill");
    click(cx, "Confirm delete skill");
    assert_seen(cx, &["Skill deleted"]);
    assert!(!seen(cx, "Offline check: View"));

    click(cx, "Open folder");
    assert_seen(cx, &["Folder ready: ~/.local/state/orbist/skills"]);

    click(cx, "Rule wording");
    type_into(cx, "Use sentence case offline");
    click(cx, "Approval: Approve");
    assert_seen(cx, &["Use sentence case offline, on"]);
}

#[gpui::test]
fn saving_externally_edited_skill_refuses_overwrite_and_offers_reload(cx: &mut TestAppContext) {
    let workspace = std::rc::Rc::new(FixtureWorkspace::every_state());
    let (shell, cx) = common::open_with(cx, workspace.clone());
    common::show_settings(&shell, cx, SettingsTab::Runbooks);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(2400.0)));
    click(cx, "Weekly tidy: Edit");
    workspace
        .settings_data
        .edit_personal_skill_externally("Weekly tidy", "External update on disk");
    click(cx, "Save skill");
    assert_seen(
        cx,
        &[
            "This skill changed on disk. Reload it before saving.",
            "Reload",
        ],
    );
    click(cx, "Reload");
    assert!(!seen(
        cx,
        "This skill changed on disk. Reload it before saving."
    ));
}

#[gpui::test]
fn projects_show_delivery_and_state_dots(cx: &mut TestAppContext) {
    let (_shell, cx) = open_settings(cx, FixtureWorkspace::every_state(), SettingsTab::Projects);
    assert_seen(
        cx,
        &[
            "Tool permission: Inherit · Default",
            "orbist: 1 working, 1 waiting",
            "orbist delivers As a pull request",
            "Add: Find a repo",
            "Add: Migrate a kunchenguid/firstmate setup",
            "Task key",
            "New projects go in ~/work",
            "Close settings",
        ],
    );
    assert!(!seen(cx, "unsupported"));
    click(cx, "Close settings");
    assert!(!seen(cx, "Settings page"));
}

#[gpui::test]
fn creating_a_project_sets_up_assignment_and_access_in_one_flow(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().expect("tempdir");
    let project_dir = temp.path().join("my-app");
    std::fs::create_dir_all(&project_dir).expect("create project dir");
    let folder = project_dir.to_string_lossy().into_owned();
    let (shell, cx) = open_settings(cx, FixtureWorkspace::every_state(), SettingsTab::Projects);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(3600.0)));

    click(cx, "Add: Folder on this computer");
    click(cx, "Folder to add");
    type_into(cx, &folder);
    click(cx, "Goal of the project");
    type_into(cx, "Ship the desktop app");
    click(cx, "New project: Add project");
    assert_seen(cx, &["my-app: Open"]);

    click(cx, "my-app: Open");
    click(cx, "Repository folder");
    type_into(cx, &folder);
    click(cx, "Add a repository: Add");
    assert_seen(cx, &["Delivery target: my-app"]);

    click(cx, "Delivery: Local merge");
    click(cx, "Rigor: Careful");
    click(cx, "Autonomy: Ask first");
    click(cx, "Priority: High");
    click(cx, "Ask before tools: On");
    click(cx, "Open PR, off");
    click(cx, "Check, off");
    click(cx, "Cost limit: Own amount");
    click(cx, "Project cap");
    type_into(cx, "250");
    click(cx, "Save project cap");
    click(cx, "Validate project");
    assert_seen(cx, &["Validated — ready to run"]);

    let created = shell.read_with(cx, |shell, _| {
        shell.sources().projects().pop().expect("created project")
    });
    assert_eq!(created.project.name, "my-app");
    assert_eq!(created.project.goal, "Ship the desktop app");
    assert_eq!(created.project.repositories, vec!["my-app"]);
    assert_eq!(created.delivery, 1);
    assert_eq!(created.rigor, 2);
    assert_eq!(created.autonomy, 0);
    assert_eq!(created.priority, "High");
    assert!(created.ask_before_tools);
    assert!(created.grants.contains(&"pr".to_owned()));
    assert!(created.grants.contains(&"check".to_owned()));
    assert_eq!(created.cost_limit, 1);
    assert_eq!(created.cap, Some(250));
}

#[gpui::test]
fn expired_credentials_show_what_expired_and_how_to_fix_it(cx: &mut TestAppContext) {
    let workspace = FixtureWorkspace::every_state();
    workspace.settings_data.expire_account("Claude", "Personal");
    let (shell, cx) = open_settings(cx, workspace, SettingsTab::Projects);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(2400.0)));
    assert_seen(cx, &["1 issue"]);

    click(cx, "orbist: Open");
    click(cx, "Validate project");
    assert_seen(
        cx,
        &[
            "Needs attention before running",
            "Credentials expired for Claude · Personal. Sign in again in Accounts.",
            "Sign in again",
        ],
    );
    click(cx, "Sign in again");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.settings_tab()),
        SettingsTab::Intelligence
    );
}

#[gpui::test]
fn project_page_renames_tags_and_sets_rigor(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(
        cx,
        FixtureWorkspace::every_state(),
        SettingsTab::ProjectPage(1),
    );
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(3200.0)));
    assert_seen(
        cx,
        &[
            "Back: Projects",
            "Rigor, Default chosen",
            "As a pull request, chosen",
            "Cost limit, Follow app chosen",
        ],
    );
    click(cx, "Rigor: Careful");
    assert_seen(cx, &["Rigor, Careful chosen"]);
    click(cx, "Add a tag: Add");
    click(cx, "New tag");
    type_into(cx, "chore");
    click(cx, "Add a tag: Save");
    assert_seen(cx, &["Tag: chore"]);
    click(cx, "Name: Edit");
    click(cx, "Project name");
    cx.simulate_keystrokes("ctrl-a");
    type_into(cx, "atlas");
    click(cx, "Name: Rename");
    let name = shell.read_with(cx, |shell, _| {
        shell.sources().projects()[1].project.name.clone()
    });
    assert_eq!(name, "atlas");
    click(cx, "atlas: Remove");
    let count = shell.read_with(cx, |shell, _| shell.sources().projects().len());
    assert_eq!(count, 2);
}

#[gpui::test]
fn locked_keyring_hides_credential_actions_until_retry(cx: &mut TestAppContext) {
    let workspace = FixtureWorkspace::every_state();
    workspace.settings_data.lock_keyring();
    let (_, cx) = open_settings(cx, workspace, SettingsTab::Secrets);
    assert!(
        common::laid_out(cx)
            .iter()
            .any(|(id, _)| id.starts_with("glyph:lock-closed#"))
    );
    assert_seen(
        cx,
        &[
            "Keyring: system keyring · locked",
            "A copy may still be stored. Unlock the keyring or start Secret Service, then select Check again to manage or end access.",
            "NPM_TOKEN: codex may use it for FM3K-121",
            "Expiry unknown",
        ],
    );
    for label in [
        "NPM_TOKEN: Check secret",
        "NPM_TOKEN: Copy value",
        "NPM_TOKEN: Replace",
        "NPM_TOKEN: End access",
        "Save secret",
    ] {
        assert!(!seen(cx, label), "{label}");
    }
    common::tab_to(cx, "Check again");
    common::press(cx, "enter");
    assert!(
        common::laid_out(cx)
            .iter()
            .any(|(id, _)| id.starts_with("glyph:lock#"))
    );
    assert_seen(
        cx,
        &[
            "Keyring: system keyring · unlocked",
            "NPM_TOKEN: Copy value",
            "Expiry unknown",
        ],
    );
    assert!(!seen(
        cx,
        "A copy may still be stored. Unlock the keyring or start Secret Service, then select Check again to manage or end access."
    ));
    #[cfg(unix)]
    assert_seen(cx, &["NPM_TOKEN: Check secret"]);
}

#[gpui::test]
fn keyboard_revocation_reviews_active_use_and_excludes_protected_entries(cx: &mut TestAppContext) {
    let (_shell, cx) = open_settings(cx, FixtureWorkspace::every_state(), SettingsTab::Secrets);
    assert_seen(cx, &["PROD_DB_URL: not in use"]);
    assert!(!seen(cx, "PROD_DB_URL: End access"));
    common::tab_to(cx, "NPM_TOKEN: End access");
    common::press(cx, "enter");
    assert_seen(
        cx,
        &["End access for NPM_TOKEN? Affected use: codex may use it for FM3K-121"],
    );
    common::tab_to(cx, "NPM_TOKEN: Confirm ending access");
    common::press(cx, "enter");
    assert_seen(cx, &["NPM_TOKEN: not in use", "PROD_DB_URL: not in use"]);
}
