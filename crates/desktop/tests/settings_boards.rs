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
            "Claude · Personal pace: 48% used, 44% expected, on pace or ahead, resets in 3h 10m",
            "Antigravity · Personal pace: 74% used, 40% expected, using quota faster than planned, resets in 2d",
            "Claude · Personal: active",
            "Add account: Custom API",
            "First mate model: claude-sonnet-5-5",
        ],
    );
    click(cx, "Codex · Work: More");
    click(cx, "Codex · Work: Advanced");
    assert_seen(
        cx,
        &["Codex · Work: Disconnect", "Codex · Work: Bind crewmate"],
    );
    click(cx, "Codex · Work: Back");
    click(cx, "Codex · Work: Make active");
    assert_seen(cx, &["Codex · Work: active"]);
    click(cx, "Codex · Work: More");
    click(cx, "Codex · Work: Advanced");
    click(cx, "Codex · Work: Disconnect");
    click(cx, "Codex · Work: Confirm disconnect");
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
            "Ask before spending more than $5.00 · per task",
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
            "Silence",
            "Context ceiling (tokens)",
        ],
    );
    assert!(!seen(cx, "System 1 & Decisions"));
}

#[gpui::test]
fn usage_has_the_boards_sections(cx: &mut TestAppContext) {
    let (_shell, cx) = open_settings(cx, FixtureWorkspace::every_state(), SettingsTab::Usage);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(3600.0)));
    assert_seen(
        cx,
        &[
            "Today · UTC: 1.3M tokens · $2.46, estimated",
            "Last 7 days · UTC: 2.1M tokens · $6.34, estimated",
            "Show usage as: Tokens",
            "Work: All",
            "Wrapped",
            "Total: 2.3M tokens in 30 days",
            "Per day: 377k",
            "Per task: 323k",
            "12-14: 1.3M",
            "First mate: 29%",
            "gpt-5.5-codex: 1.3M",
            "Cache write: 86k",
            "Fix session copy symlinks: 77k tokens",
        ],
    );
    click(cx, "claude-sonnet-5-5: 799k");
    assert_seen(cx, &["Cache write: 53k"]);
    assert!(!seen(cx, "Add the export button: 140k tokens"));
    click(cx, "Recent tasks: See more");
    assert_seen(cx, &["Add the export button: 140k tokens"]);
    click(cx, "Work: All");
    click(cx, "Work option: orbist");
    assert!(!seen(cx, "First mate: 29%"));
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
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(2200.0)));
    assert_seen(
        cx,
        &[
            "Pause all, off",
            "Search automations",
            "Dependency sweep: Retry",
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
fn automation_offers_only_the_transition_for_its_state(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(
        cx,
        FixtureWorkspace::every_state(),
        SettingsTab::AutomationRule(0),
    );
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(2200.0)));
    let check = |cx: &mut gpui::VisualTestContext, state: &str, action: Option<&str>| {
        assert_seen(cx, &[&format!("State: {state}")]);
        for label in ["Turn on", "Pause", "Resume"] {
            assert_eq!(seen(cx, label), action == Some(label), "{state}: {label}");
        }
    };
    check(cx, "Draft", Some("Turn on"));
    click(cx, "Turn on");
    check(cx, "On", Some("Pause"));
    click(cx, "Pause");
    check(cx, "Paused", Some("Resume"));
    click(cx, "Resume");
    check(cx, "On", Some("Pause"));
    shell.update(cx, |shell, cx| {
        shell.sources().pause_all();
        cx.notify();
    });
    check(cx, "Paused", None);
    shell.update(cx, |shell, cx| {
        shell.sources().resume_all();
        shell.sources().edit_rule(0, "Review the release");
        cx.notify();
    });
    check(cx, "Changed, approve again", Some("Turn on"));
}

#[gpui::test]
fn new_automation_opens_unsaved_draft_and_confirms_discard(cx: &mut TestAppContext) {
    let workspace = FixtureWorkspace::every_state();
    let create_calls = workspace.settings_data.create_rule_calls.clone();
    let (shell, cx) = open_settings(cx, workspace, SettingsTab::Automation);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(2200.0)));
    let initial = shell.read_with(cx, |shell, _| shell.sources().rules().len());
    click(cx, "New automation");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.sources().rules().len()),
        initial
    );
    assert_eq!(create_calls.get(), 0);
    assert_seen(
        cx,
        &[
            "Automation name",
            "Save draft",
            "Auto (let Orbist decide), on",
        ],
    );
    click(cx, "Back");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.sources().rules().len()),
        initial
    );
    cx.simulate_keystrokes("n");
    cx.run_until_parked();
    type_into(cx, "Nightly audit");
    click(cx, "Back");
    assert_seen(cx, &["Discard draft?", "Keep editing", "Discard draft"]);
    click(cx, "Keep editing");
    assert_seen(cx, &["Save draft"]);
    click(cx, "What happens");
    type_into(cx, "Check open pull requests");
    click(cx, "Simulate");
    assert_seen(cx, &["Simulation (no side effects)"]);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.sources().rules().len()),
        initial
    );
    assert_eq!(create_calls.get(), 0);
    click(cx, "Auto (let Orbist decide), on");
    assert_seen(cx, &["Use project placement if unavailable, off"]);
    let save = common::center_of(cx, "Save draft");
    cx.simulate_click(save, gpui::Modifiers::default());
    cx.simulate_click(save, gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(
        create_calls.get(),
        1,
        "double-clicking Save draft must send exactly one create request from the draft"
    );
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.sources().rules().len()),
        initial + 1
    );
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.sources().rules()[initial].name.clone()),
        "Nightly audit"
    );
    assert_seen(cx, &["Saved automation draft", "Tab: Setup"]);
}

#[gpui::test]
fn automation_failed_save_preserves_the_draft_and_escape_requests_confirmation(
    cx: &mut TestAppContext,
) {
    let workspace = FixtureWorkspace::every_state();
    let create_error = workspace.settings_data.create_rule_error.clone();
    let create_calls = workspace.settings_data.create_rule_calls.clone();
    let (shell, cx) = open_settings(cx, workspace, SettingsTab::Automation);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(2200.0)));
    let initial = shell.read_with(cx, |shell, _| shell.sources().rules().len());
    click(cx, "New automation");
    click(cx, "What happens");
    type_into(cx, "Remember this");
    click(cx, "Save draft");
    assert_seen(cx, &["Name is required", "Save draft"]);
    assert_eq!(create_calls.get(), 1);
    *create_error.borrow_mut() = Some("Service refused: rule limit reached".to_owned());
    click(cx, "Automation name");
    type_into(cx, "Nightly audit");
    click(cx, "Save draft");
    assert_seen(cx, &["Service refused: rule limit reached", "Save draft"]);
    assert_eq!(create_calls.get(), 2);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.sources().rules().len()),
        initial
    );
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_seen(cx, &["Discard draft?"]);
    click(cx, "Keep editing");
    click(cx, "Save draft");
    assert_eq!(create_calls.get(), 3);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.sources().rules().len()),
        initial + 1
    );
    let saved = shell.read_with(cx, |shell, _| shell.sources().rules()[initial].clone());
    assert_eq!(saved.name, "Nightly audit");
    assert_eq!(saved.what, "Remember this");
}

#[gpui::test]
fn changing_rule_placement_clears_approval_and_simulates_without_side_effects(
    cx: &mut TestAppContext,
) {
    let (shell, cx) = open_settings(
        cx,
        FixtureWorkspace::every_state(),
        SettingsTab::AutomationRule(1),
    );
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(2200.0)));
    let before = shell.read_with(cx, |shell, _| shell.sources().rules()[1].approved.clone());
    assert!(
        before.is_some(),
        "test must start from an already approved rule"
    );
    assert_seen(cx, &["Auto (let Orbist decide), on"]);
    click(cx, "Auto (let Orbist decide), on");
    assert_seen(cx, &["Use project placement if unavailable, off"]);
    let approved = shell.read_with(cx, |shell, _| shell.sources().rules()[1].approved.clone());
    assert!(approved.is_none(), "changing placement must clear approval");
    let count = shell.read_with(cx, |shell, _| shell.sources().rules().len());
    click(cx, "Simulate");
    assert_seen(cx, &["Simulation (no side effects)"]);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.sources().rules().len()),
        count
    );
    assert!(
        shell
            .read_with(cx, |shell, _| shell.sources().rules()[1].approved.clone())
            .is_none()
    );
}

#[test]
fn fixture_automation_respects_quota_offline_and_project_pins() {
    use orbist_desktop::sources::AutomationSource;
    use orbist_engine::desktop::{PinnedTargetState, RulePlacement, RuleReason};
    let settings = FixtureWorkspace::every_state().settings_data;
    let pin = RulePlacement::Pinned {
        device: "studio-mac".into(),
        harness: "codex".into(),
        account: None,
        model: None,
    };
    assert!(settings.rule_pin_fits(Some(2), &pin));
    assert!(!settings.rule_pin_fits(Some(3), &pin));
    settings.set_rule_placement(1, &pin, true).expect("pin");
    settings.choose_rule(
        1,
        &orbist_desktop::sources::RuleChoice::Project(3, "orbist".into()),
    );
    let updated = settings.rules().remove(1);
    assert_eq!(updated.placement, RulePlacement::Auto);
    assert!(!updated.fallback_to_auto);
    for (reason, cause) in [
        ("offline", PinnedTargetState::Offline),
        ("quota", PinnedTargetState::OutOfQuota),
    ] {
        settings.fleet.borrow_mut().workers[0].reason = Some(reason.to_owned());
        for fallback in [false, true] {
            let sim =
                settings.simulate_rule(None, "issue", "Check", "", "UTC", Some(1), &pin, fallback);
            let device = "studio-mac".to_owned();
            assert_eq!(
                sim.reason,
                Some(if fallback {
                    RuleReason::FellBackToProject { device, cause }
                } else {
                    RuleReason::Waiting { device, cause }
                })
            );
        }
    }
}

#[gpui::test]
fn german_held_pinned_rule_translates_engine_reasons(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::every_state(), SettingsTab::Automation);
    orbist_desktop::locale::choose("Deutsch");
    common::show_settings(&shell, cx, SettingsTab::Automation);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(2200.0)));
    cx.run_until_parked();
    let items = common::laid_out(cx);
    assert!(
        items
            .iter()
            .any(|(label, _)| label.contains("Wartet auf studio-mac: offline")),
        "expected German held reason in Automation list"
    );
    assert!(
        !items
            .iter()
            .any(|(label, _)| label.contains("Waiting for") || label.contains("Fell back")),
        "found untranslated English engine reason in German Automation list"
    );
    shell.update(cx, |shell, cx| {
        shell
            .sources()
            .set_rule_placement(
                1,
                &orbist_engine::desktop::RulePlacement::Pinned {
                    device: "missing-box".to_owned(),
                    harness: "codex".to_owned(),
                    account: None,
                    model: None,
                },
                false,
            )
            .expect("set pin");
        cx.notify();
    });
    common::show_settings(&shell, cx, SettingsTab::AutomationRule(1));
    click(cx, "Simulieren");
    let rule_items = common::laid_out(cx);
    orbist_desktop::locale::choose("English");
    assert!(
        rule_items
            .iter()
            .any(|(label, _)| label.contains("Angepinnter Computer entfernt")),
        "expected German removed-computer reason in simulation panel"
    );
    assert!(
        !rule_items
            .iter()
            .any(|(label, _)| label.contains("Pinned computer removed")
                || label.contains("Waiting for")
                || label.contains("Fell back")),
        "found untranslated English reason in German simulation panel"
    );
}

#[test]
fn localize_history_note_never_doubles_prefix_in_any_locale() {
    use orbist_desktop::sources::RuleHistoryEntry;
    use orbist_desktop::ui::localize_history_note;
    use orbist_engine::desktop::{PinnedTargetState, RuleReason};
    let reasons = [
        RuleReason::Auto,
        RuleReason::FollowsProjectPin,
        RuleReason::Pinned {
            device: "studio-mac".into(),
            harness: "codex".into(),
            explicit_only_override: false,
        },
        RuleReason::Pinned {
            device: "studio-mac".into(),
            harness: "codex".into(),
            explicit_only_override: true,
        },
        RuleReason::PinnedRemoved,
        RuleReason::Waiting {
            device: "studio-mac".into(),
            cause: PinnedTargetState::Offline,
        },
        RuleReason::FellBackToAuto {
            device: "studio-mac".into(),
            cause: PinnedTargetState::Offline,
        },
        RuleReason::FellBackToProject {
            device: "studio-mac".into(),
            cause: PinnedTargetState::OutOfQuota,
        },
        RuleReason::ProjectMissing,
        RuleReason::DeclarationChanged,
        RuleReason::UnsupportedActions,
        RuleReason::CannotVerifyPlacement,
    ];
    for (language, code) in orbist_desktop::locale::LOCALES {
        orbist_desktop::locale::choose(language);
        let waiting = orbist_desktop::locale::shown("Waiting").to_owned();
        let missed = orbist_desktop::locale::shown("Missed").to_owned();
        let failed = orbist_desktop::locale::shown("Failed").to_owned();
        for reason in &reasons {
            for (is_missed, is_retryable, is_failed) in [
                (false, true, false),
                (true, false, false),
                (false, false, true),
                (false, false, false),
            ] {
                let entry = RuleHistoryEntry {
                    missed: is_missed,
                    retryable: is_retryable,
                    occurrence: "occ".into(),
                    day: "Dec 14".into(),
                    note: String::new(),
                    failed: is_failed,
                    reason: Some(reason.clone()),
                };
                let shown = localize_history_note(&entry);
                for prefix in [&waiting, &missed, &failed] {
                    let doubled = format!("{prefix} · {prefix}");
                    assert!(
                        !shown.contains(&doubled),
                        "{code}: doubled prefix {doubled:?} in {shown:?} for {reason:?}"
                    );
                }
                if matches!(reason, RuleReason::Waiting { .. }) && is_retryable && !is_missed {
                    assert!(
                        !shown.contains(" · "),
                        "{code}: waiting reason should not prepend another status label: {shown:?}"
                    );
                }
            }
        }
    }
    orbist_desktop::locale::choose("English");
}

#[gpui::test]
fn waiting_history_shows_reason_once_and_is_not_failed(cx: &mut TestAppContext) {
    use orbist_desktop::sources::AutomationSource;
    let workspace = FixtureWorkspace::every_state();
    let entries = workspace.settings_data.rule_history_entries(1);
    assert_eq!(entries.len(), 1);
    assert!(entries[0].retryable, "waiting run should be retryable");
    assert!(
        !entries[0].failed,
        "waiting run must not be flagged as failed"
    );

    let (_shell, cx) = open_settings(cx, workspace, SettingsTab::Automation);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(2200.0)));
    cx.run_until_parked();
    let items = common::laid_out(cx);
    assert!(
        items
            .iter()
            .any(|(label, _)| label.contains("Waiting for studio-mac: offline")),
        "expected waiting reason in Automation list"
    );
    assert!(
        !items
            .iter()
            .any(|(label, _)| label.contains("Waiting · Waiting")),
        "waiting reason must not say waiting twice: {items:?}"
    );
}

#[gpui::test]
fn simulate_draft_without_what_shows_field_error_and_simulates_nothing(cx: &mut TestAppContext) {
    let (_shell, cx) = open_settings(cx, FixtureWorkspace::every_state(), SettingsTab::Automation);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(2200.0)));
    click(cx, "New automation");
    click(cx, "Simulate");
    assert!(
        !seen(cx, "Simulation (no side effects)"),
        "draft without What happens must not simulate"
    );
    assert!(
        common::laid_out(cx)
            .iter()
            .any(|(label, _)| label.contains("Describe what should happen")),
        "expected inline error for missing What happens"
    );
}

#[gpui::test]
fn new_draft_uses_system_time_zone_and_saved_rule_keeps_its_zone(cx: &mut TestAppContext) {
    let workspace = FixtureWorkspace::every_state();
    *workspace.settings_data.system_zone.borrow_mut() = Some(Some("Asia/Tokyo".to_owned()));
    let (shell, cx) = open_settings(cx, workspace, SettingsTab::Automation);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(2200.0)));
    click(cx, "New automation");
    assert_seen(cx, &["Time zone: Asia/Tokyo"]);
    click(cx, "Time zone: Asia/Tokyo");
    assert_seen(
        cx,
        &["Time zone option: Asia/Tokyo", "Time zone option: UTC"],
    );
    let items = common::laid_out(cx);
    let bounds = |name: &str| {
        items
            .iter()
            .find(|(label, _)| label == name)
            .map(|(_, bounds)| *bounds)
            .unwrap_or_else(|| panic!("missing picker element {name}"))
    };
    let tokyo = bounds("Time zone option: Asia/Tokyo");
    let utc = bounds("Time zone option: UTC");
    assert!(
        tokyo.origin.y < utc.origin.y,
        "system zone must appear before UTC"
    );
    for (option, text) in [
        (tokyo, "text:Asia/Tokyo (UTC+09:00)"),
        (utc, "text:UTC (UTC+00:00)"),
    ] {
        assert!(
            option.contains(&bounds(text).center()),
            "{text} outside its option"
        );
    }
    click(cx, "Search time zones");
    type_into(cx, "sydney");
    assert_seen(cx, &["Time zone option: Australia/Sydney"]);
    assert!(!seen(cx, "Time zone option: Asia/Tokyo"));
    click(cx, "Time zone option: Australia/Sydney");
    assert_seen(cx, &["Time zone: Australia/Sydney"]);

    common::show_settings(&shell, cx, SettingsTab::AutomationRule(0));
    assert_seen(cx, &["Time zone: Europe/Berlin"]);
}

#[gpui::test]
fn new_draft_with_unknown_system_zone_falls_back_to_utc_with_notice(cx: &mut TestAppContext) {
    let workspace = FixtureWorkspace::every_state();
    *workspace.settings_data.system_zone.borrow_mut() = Some(Some("Mars/Olympus".to_owned()));
    let (_shell, cx) = open_settings(cx, workspace, SettingsTab::Automation);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(2200.0)));
    click(cx, "New automation");
    assert_seen(
        cx,
        &[
            "Time zone: UTC",
            "Could not determine this computer's time zone; using UTC.",
        ],
    );
}

#[gpui::test]
fn switching_settings_page_guards_unsaved_automation_draft(cx: &mut TestAppContext) {
    let (_shell, cx) = open_settings(cx, FixtureWorkspace::every_state(), SettingsTab::Automation);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(2200.0)));
    click(cx, "New automation");
    click(cx, "Appearance");
    assert!(!seen(cx, "Discard draft?"));
    assert_seen(cx, &["Language: English"]);
    click(cx, "Automation");
    click(cx, "New automation");
    type_into(cx, "Unsaved draft");
    click(cx, "Appearance");
    assert_seen(cx, &["Discard draft?", "Keep editing", "Discard draft"]);
    click(cx, "Keep editing");
    assert_seen(cx, &["Save draft"]);
    assert!(!seen(cx, "Language: English"));
    click(cx, "Appearance");
    assert_seen(cx, &["Discard draft?"]);
    click(cx, "Discard draft");
    assert_seen(cx, &["Language: English"]);
    click(cx, "Automation");
    assert_seen(cx, &["New automation"]);
    assert!(!seen(cx, "Save draft"));
}

#[gpui::test]
fn quitting_with_unsaved_automation_draft_prompts_before_exit(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::every_state(), SettingsTab::Automation);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(2200.0)));
    click(cx, "New automation");
    let allow_untouched =
        cx.update(|window, cx| shell.update(cx, |shell, cx| shell.request_quit(window, cx)));
    assert!(allow_untouched);
    click(cx, "New automation");
    type_into(cx, "Unsaved draft");
    let allow_dirty =
        cx.update(|window, cx| shell.update(cx, |shell, cx| shell.request_quit(window, cx)));
    assert!(!allow_dirty);
    cx.run_until_parked();
    assert_seen(cx, &["Discard draft?", "Keep editing", "Discard draft"]);
    click(cx, "Keep editing");
    assert_seen(cx, &["Save draft"]);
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
    assert_seen(cx, &["Review removal", "home-server: Confirm retirement"]);
    click(cx, "home-server: Confirm retirement");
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

#[gpui::test]
fn accounts_show_origins_models_polling_and_shared_routing_limits(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(
        cx,
        FixtureWorkspace::every_state(),
        SettingsTab::Intelligence,
    );
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(2600.0)));
    assert_seen(
        cx,
        &[
            "Claude usage polling",
            "Polling interval",
            "CLI versions",
            "Recheck Claude on laptop",
            "Copy update command for Codex",
        ],
    );
    let items = common::laid_out(cx);
    for label in [
        "OAuth personal",
        "saved",
        "native",
        "Finish active sessions to update",
    ] {
        common::bounds_of(&items, &format!("text:{label}"));
    }
    assert!(!seen(cx, "Update Claude on laptop"));

    click(cx, "Claude · Personal: More");
    click(cx, "Claude · Personal: Inspect models");
    assert_seen(cx, &["Claude · Personal: Available models"]);
    let models = common::laid_out(cx);
    for model in ["claude-sonnet-5-5", "claude-opus-4-6"] {
        common::bounds_of(&models, &format!("text:{model}"));
    }
    click(cx, "Claude · Personal: More");
    click(cx, "Claude · Personal: Hide models");
    assert!(!seen(cx, "Claude · Personal: Available models"));
    assert!(
        !common::laid_out(cx)
            .iter()
            .any(|(label, _)| label == "text:claude-opus-4-6")
    );

    let initial_polling =
        shell.read_with(cx, |shell, _| shell.sources().intelligence().claude_polling);
    assert!(!initial_polling.enabled);
    assert!(
        orbist_engine::execution::CLAUDE_POLL_INTERVALS.contains(&initial_polling.interval_seconds)
    );
    assert_eq!(initial_polling.interval_seconds, 300);
    assert_seen(cx, &["Claude usage polling, off"]);
    click(cx, "Claude usage polling, off");
    assert_seen(cx, &["Claude usage polling, on"]);
    assert!(shell.read_with(cx, |shell, _| {
        shell.sources().intelligence().claude_polling.enabled
    }));
    click(cx, "Polling interval: 15m");
    assert_eq!(
        shell.read_with(cx, |shell, _| {
            shell
                .sources()
                .intelligence()
                .claude_polling
                .interval_seconds
        }),
        900
    );

    click(cx, "Add account: Claude");
    click(cx, "Add account: Codex");
    click(cx, "Refresh");
    let sign_ins = shell.read_with(cx, |shell, _| shell.sources().intelligence().sign_ins);
    assert_eq!(sign_ins.len(), 2);
    assert_ne!(sign_ins[0].session, sign_ins[1].session);
    assert_seen(cx, &["Claude · claude-1", "Codex · codex-2"]);

    click(cx, "Routing");
    assert_seen(cx, &["Account priority", "Claude · Personal: priority 2"]);
    click(cx, "Limits & safeguards");
    assert_seen(
        cx,
        &[
            "Account concurrency",
            "Claude · Personal: concurrency cap 3",
        ],
    );
}
