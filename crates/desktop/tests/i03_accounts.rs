mod common;

use common::{assert_seen, assert_spoken, click, open_rows, open_settings, show_settings};
use gpui::TestAppContext;
use orbist_desktop::card::fact;
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::pages::SettingsTab;

#[gpui::test]
fn explain_waiting_route(cx: &mut TestAppContext) {
    let rows = vec![
        fact("Route", "claude-opus on the work account"),
        fact("Skipped", "personal account: policy forbids this project"),
        fact("Allowance", "about 40% left, estimated"),
        fact("Waiting", "because the work account resets in 2h 10m"),
        fact("Cost of this task", "$1.84, 88k tokens"),
        fact("Today", "$6.20 across 4 tasks"),
    ];
    let (_, cx) = open_rows(cx, "Why this task waits", rows.clone());
    assert_spoken(cx, &rows);
}

#[gpui::test]
fn models_and_usage_explain_routes_and_cost(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Routing);
    assert_seen(
        cx,
        &[
            "Chosen: claude-sonnet-5-5 on the work account",
            "Skipped: personal account: policy forbids this project",
            "Waiting: the work account resets in 2h 10m",
            "Allowance: about 40% left, estimated",
        ],
    );
    assert_seen(cx, &["low: claude-haiku-5-5 first, then gpt-5.5-mini"]);
    click(cx, "Routing mode: Preview");
    let mode = shell.read_with(cx, |shell, _| shell.sources().models().routing_mode);
    assert_eq!(mode, 1);
    show_settings(&shell, cx, SettingsTab::Usage);
    click(cx, "Show usage as: Cost");
    assert_seen(
        cx,
        &[
            "Spent: $7.04, estimated in 30 days",
            "Fit routing on one row: $1.84, estimated",
        ],
    );
    click(cx, "Period: 7 days");
    assert_seen(cx, &["Spent: $6.34, estimated in 7 days"]);
}

#[gpui::test]
fn claude_chip_opens_sign_in_without_prefilling_the_composer(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Intelligence);
    click(cx, "Add account: Claude");
    assert_seen(
        cx,
        &["Claude · claude-1", "Waiting for sign-in…", "Accounts"],
    );
    assert_eq!(
        shell.read_with(cx, orbist_desktop::ui::Shell::composer_text),
        ""
    );
}

#[gpui::test]
fn submit_and_dismiss_a_sign_in_code(cx: &mut TestAppContext) {
    let (_, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Intelligence);
    click(cx, "Add account: Claude");
    click(cx, "Refresh");
    assert_seen(cx, &["Claude · claude-1", "Waiting for sign-in…", "Cancel"]);
    click(cx, "Sign-in code");
    common::type_into(cx, "sample-code");
    click(cx, "Submit");
    assert_seen(cx, &["Signed in", "Done"]);
    click(cx, "Done");
    assert!(!common::seen(cx, "Signed in"));
}

#[gpui::test]
fn a_waiting_claude_sign_in_without_a_link_says_why_and_shows_the_recovery_command(
    cx: &mut TestAppContext,
) {
    let (_, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Intelligence);
    click(cx, "Add account: Claude");
    click(cx, "Refresh");
    assert_seen(
        cx,
        &[
            "The CLI did not print a usable sign-in link. Run the recovery command in a terminal, or enter the code if it asks for one.",
            "Recovery command",
            "Copy Recovery command",
        ],
    );
    assert!(!common::seen(cx, "Open in browser"));
}

#[gpui::test]
fn codex_starts_with_device_code_and_can_cancel(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Intelligence);
    click(cx, "Add account: Codex");
    assert_eq!(
        shell.read_with(cx, orbist_desktop::ui::Shell::composer_text),
        ""
    );
    click(cx, "Refresh");
    assert_seen(
        cx,
        &[
            "Device code",
            "Copy Device code",
            "Open in browser",
            "Copy link",
        ],
    );
    click(cx, "Cancel");
    assert!(!common::seen(cx, "Device code"));
}

#[cfg(unix)]
#[gpui::test]
#[allow(clippy::expect_used)]
fn intelligence_projects_a_bound_key_without_its_credential(cx: &mut TestAppContext) {
    use orbist_desktop::{live::LiveWorkspace, sources::IntelligenceSource};
    use orbist_engine::{
        desktop,
        execution::{Lease, Programs, store_lease},
    };
    use orbist_store::{Change, Record, Scope};
    use std::rc::Rc;

    let folder = tempfile::tempdir().expect("temporary home");
    let home = common::served::Served::new(folder.path(), Programs::none());
    let machine=home.seed(|coordinator|{
        let holder=coordinator.identity().device_name.clone();
        coordinator.commit_with(None,&[Change::Put(Record{
            scope: Scope::Engine,key:"sign-in/1/key".into(),updated_at:1,
            value:serde_json::json!({"harness":"Codex","method":"Key","identity":"sk-private-account","version":""}),
        })]).expect("legacy sign-in");
        store_lease(&mut desktop::Journal(coordinator),&Lease{account:"sk-private-account".into(),holder:holder.clone(),epoch:1,bound:true,refreshing:false}).expect("bind");
        holder
    });
    let board = home.intelligence();
    let account = &board.accounts[0];
    assert_eq!(account.holder.as_ref(), Some(&machine));
    assert_eq!(account.machines, [machine.as_str()]);
    assert!(!format!("{board:?}").contains("sk-private-account"));
    let (shell, cx) = common::open_with(cx, Rc::new(LiveWorkspace::new(Rc::clone(&home))));
    common::press(cx, "enter");
    cx.simulate_resize(gpui::size(gpui::px(1440.), gpui::px(2400.)));
    show_settings(&shell, cx, SettingsTab::Intelligence);
    click(cx, &format!("{}: More", account.id()));
    assert_seen(
        cx,
        &[&format!(
            "Key · CLI unknown · Held by {machine} · Use on {machine}"
        )],
    );
}

#[gpui::test]
fn accounts_and_usage_share_independent_windows_and_separate_balances(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Intelligence);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(3600.0)));
    assert_seen(
        cx,
        &[
            "5-hour session: 48% used, 44% expected, resets in 3h 10m",
            "Weekly: 62% used, 50% expected, resets in 3d 12h",
            "Fable weekly: 72% used, 50% expected, resets in 3d 12h",
            "Gemini weekly: 74% used, 40% expected, resets in 2d",
            "Claude 5-hour: 22% used, 40% expected, resets in 2h 40m",
            "Extra balance: USD 12.40 / 50.00",
            "Extra balance: 14.50 credits",
        ],
    );
    let accounts = shell.read_with(cx, |shell, _| shell.sources().intelligence().accounts);
    for provider in ["Cursor", "Pi"] {
        let acct = accounts
            .iter()
            .find(|a| a.provider == provider)
            .expect("fixture provider account");
        assert!(
            acct.windows.is_empty(),
            "{provider} must not invent windows"
        );
        assert_eq!(acct.used, None, "{provider} must not invent used percent");
    }
    show_settings(&shell, cx, SettingsTab::Usage);
    assert_seen(
        cx,
        &[
            "Today · UTC: 1.3M tokens · $2.46, estimated",
            "Last 7 days · UTC: 2.1M tokens · $6.34, estimated",
            "Subscription usage: 804k tokens",
            "API-charged usage: 1.5M tokens",
            "Unknown billing: 0 tokens",
            "Reported API charges: $3.02",
            "Estimated API cost: $4.02",
            "Capacity & upcoming resets",
            "Fable weekly: 72% used, 50% expected, resets in 3d 12h",
            "Gemini weekly: 74% used, 40% expected, resets in 2d",
            "Extra balance: USD 12.40 / 50.00",
            "Extra balance: 14.50 credits",
        ],
    );
    let items = common::laid_out(cx);
    assert!(
        items
            .iter()
            .any(|(label, _)| label == "text:Over 6 days with data"),
        "missing days-with-data note in Usage"
    );
}

#[gpui::test]
#[allow(clippy::too_many_lines)]
fn usage_filters_and_task_drill_in_preserve_filters(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Usage);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(4200.0)));
    assert_seen(
        cx,
        &[
            "Today · UTC: 1.3M tokens · $2.46, estimated",
            "Total: 2.3M tokens in 30 days",
            "Subscription usage: 804k tokens",
            "API-charged usage: 1.5M tokens",
            "Reported API charges: $3.02",
            "Estimated API cost: $4.02",
            "Gemini weekly: 74% used, 40% expected, resets in 2d",
        ],
    );

    click(cx, "Account: All");
    click(cx, "Account option: Studio");
    assert_seen(
        cx,
        &[
            "Today · UTC: 981k tokens · $0.62, reported",
            "Total: 981k tokens in 30 days",
            "Subscription usage: 0 tokens",
            "API-charged usage: 981k tokens",
            "Reported API charges: $0.62",
            "Estimated API cost: —",
            "5-hour session: 12% used, 20% expected, resets in 3d",
            "gpt-5.5-codex: 981k",
            "Codex output truncation: 981k tokens",
        ],
    );
    assert!(!common::seen(cx, "Total: 2.3M tokens in 30 days"));
    assert!(!common::seen(
        cx,
        "Gemini weekly: 74% used, 40% expected, resets in 2d"
    ));
    assert!(!common::seen(cx, "Fit routing on one row: 307k tokens"));

    click(cx, "Codex output truncation: 981k tokens");
    assert_seen(
        cx,
        &["Contributing task", "Back to tasks", "Computer: studio-mac"],
    );
    click(cx, "Back to tasks");
    assert_seen(
        cx,
        &[
            "Codex output truncation: 981k tokens",
            "Total: 981k tokens in 30 days",
        ],
    );
    let view = shell.read_with(cx, |shell, _| shell.settings_usage_view());
    assert!(view.account > 0);
    assert_eq!(view.selected_task, None);

    click(cx, "Account: Studio");
    click(cx, "Account option: All");
    click(cx, "Model: All");
    click(cx, "Model option: gemini-3-pro");
    assert_seen(
        cx,
        &[
            "Total: 96k tokens in 30 days",
            "Subscription usage: 96k tokens",
            "API-charged usage: 0 tokens",
            "Reported API charges: —",
            "Estimated API cost: $0.22",
            "Gemini weekly: 74% used, 40% expected, resets in 2d",
            "Trim the onboarding copy: 96k tokens",
        ],
    );
    assert!(!common::seen(
        cx,
        "Claude 5-hour: 22% used, 40% expected, resets in 2h 40m"
    ));
    assert!(!common::seen(
        cx,
        "Fable weekly: 72% used, 50% expected, resets in 3d 12h"
    ));
    assert!(!common::seen(cx, "Codex output truncation: 981k tokens"));

    click(cx, "Model: gemini-3-pro");
    click(cx, "Model option: All");
    click(cx, "Work: All");
    click(cx, "Work option: docs-site");
    assert_seen(
        cx,
        &[
            "Total: 236k tokens in 30 days",
            "docs-site: 100%",
            "Trim the onboarding copy: 96k tokens",
            "Add the export button: 140k tokens",
        ],
    );
    assert!(!common::seen(cx, "Fit routing on one row: 307k tokens"));
    assert!(!common::seen(
        cx,
        "5-hour session: 12% used, 20% expected, resets in 3d"
    ));

    click(cx, "Work: docs-site");
    click(cx, "Work option: All");
    click(cx, "Computer: All");
    click(cx, "Computer option: studio-mac");
    assert_seen(
        cx,
        &[
            "Total: 1.2M tokens in 30 days",
            "Codex output truncation: 981k tokens",
            "Linked tool usage: 184k tokens",
        ],
    );
    assert!(!common::seen(cx, "Fit routing on one row: 307k tokens"));
    assert!(!common::seen(
        cx,
        "Gemini weekly: 74% used, 40% expected, resets in 2d"
    ));

    click(cx, "Work: All");
    click(cx, "Work option: docs-site");
    assert_seen(
        cx,
        &[
            "Today · UTC: No dated usage recorded",
            "Total: 0 tokens in 30 days",
            "No matching tasks",
        ],
    );
}

#[gpui::test]
fn custom_api_form_keeps_labels_reuse_guidance_and_actions(cx: &mut TestAppContext) {
    let (_, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Intelligence);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(3600.0)));
    click(cx, "Add account: Custom API");
    assert_seen(
        cx,
        &[
            "Base URL",
            "API key",
            "Leave the key blank to reuse the key saved for this exact URL.",
            "Cancel",
            "Connect",
        ],
    );
}

#[gpui::test]
fn remote_accounts_hide_custom_api_and_pi_key_chips(cx: &mut TestAppContext) {
    let workspace = FixtureWorkspace::sample();
    workspace.set_intelligence_remote(true);
    let (_, cx) = open_settings(cx, workspace, SettingsTab::Intelligence);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(3600.0)));
    assert_seen(
        cx,
        &[
            "Add account: Claude",
            "Add account: Codex",
            "Add account: Antigravity",
        ],
    );
    assert!(!common::seen(cx, "Add account: Custom API"));
    assert!(!common::seen(cx, "Add account: Pi"));
    assert!(!common::seen(cx, "Base URL"));
}

struct LocaleGuard(&'static str);

impl Drop for LocaleGuard {
    fn drop(&mut self) {
        orbist_desktop::locale::choose(self.0);
    }
}

#[allow(clippy::expect_used)]
fn locale_translations(code: &str) -> std::collections::BTreeMap<String, String> {
    let raw = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("locales/{code}.yml")),
    )
    .expect("locale yml");
    raw.lines()
        .filter(|line| line.starts_with('"'))
        .flat_map(|line| {
            serde_json::from_str::<std::collections::BTreeMap<String, String>>(&format!(
                "{{{line}}}"
            ))
            .expect("quoted key and value")
        })
        .filter(|(k, v)| k != v && k.len() >= 4)
        .collect()
}

fn is_translated_by_dict(dict: &std::collections::BTreeMap<String, String>, visible: &str) -> bool {
    dict.values().any(|translated| {
        translated == visible
            || (translated.contains('{') && template_matches_english(translated, visible))
    })
}

fn template_matches_english(template: &str, visible: &str) -> bool {
    if !template.contains('{') {
        return template == visible;
    }
    let mut parts = Vec::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}') else {
            return false;
        };
        parts.push(&rest[..open]);
        rest = &rest[open + close + 1..];
    }
    parts.push(rest);
    let non_empty_literals: usize = parts.iter().map(|p| p.trim().len()).sum();
    if non_empty_literals < 3 {
        return false;
    }
    let Some(mut cursor) = visible.strip_prefix(parts[0]) else {
        return false;
    };
    let last = *parts.last().unwrap_or(&"");
    let Some(end_trimmed) = cursor.strip_suffix(last) else {
        return false;
    };
    cursor = end_trimmed;
    for middle in &parts[1..parts.len().saturating_sub(1)] {
        let Some(pos) = cursor.find(middle) else {
            return false;
        };
        if pos == 0 {
            return false;
        }
        cursor = &cursor[pos + middle.len()..];
    }
    !cursor.is_empty() || parts.len() == 2
}

fn overlaps(a: gpui::Bounds<gpui::Pixels>, b: gpui::Bounds<gpui::Pixels>) -> bool {
    let ax1 = a.origin.x + a.size.width;
    let ay1 = a.origin.y + a.size.height;
    let bx1 = b.origin.x + b.size.width;
    let by1 = b.origin.y + b.size.height;
    a.origin.x < bx1 && ax1 > b.origin.x && a.origin.y < by1 && ay1 > b.origin.y
}

#[gpui::test]
fn disconnect_with_running_work_warns_before_confirming(cx: &mut TestAppContext) {
    let workspace = FixtureWorkspace::sample();
    workspace.set_account_running_tasks("Claude · Personal", vec!["ORB-10".into()]);
    let (shell, cx) = open_settings(cx, workspace, SettingsTab::Intelligence);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(3600.0)));
    click(cx, "Claude · Personal: More");
    click(cx, "Claude · Personal: Advanced");
    click(cx, "Claude · Personal: Disconnect");
    assert_seen(
        cx,
        &[
            "1 active task uses this account. Disconnecting removes it from new routing; a process already running will finish on its own unless you stop it, and it cannot resume on this account.",
            "Claude · Personal: Confirm disconnect",
        ],
    );
    click(cx, "Cancel");
    assert!(shell.read_with(cx, |shell, _| {
        shell
            .sources()
            .intelligence()
            .accounts
            .iter()
            .any(|a| a.id() == "Claude · Personal")
    }));
    click(cx, "Claude · Personal: More");
    click(cx, "Claude · Personal: Advanced");
    click(cx, "Claude · Personal: Disconnect");
    click(cx, "Claude · Personal: Confirm disconnect");
    assert!(!shell.read_with(cx, |shell, _| {
        shell
            .sources()
            .intelligence()
            .accounts
            .iter()
            .any(|a| a.id() == "Claude · Personal")
    }));
}

#[gpui::test]
#[allow(clippy::too_many_lines)]
fn accounts_and_usage_contain_content_at_150_percent_and_long_locale(cx: &mut TestAppContext) {
    let _guard = LocaleGuard("English");
    let (shell, cx) = open_settings(cx, FixtureWorkspace::crowded(), SettingsTab::Appearance);
    click(cx, "Size: 150%");
    orbist_desktop::locale::choose("Deutsch");
    let de = locale_translations("de");
    let allow_english_exact: std::collections::BTreeSet<&str> = [
        "Claude",
        "Codex",
        "Antigravity",
        "Cursor",
        "OpenRouter",
        "First mate",
        "Direct",
        "Homebrew",
        "Laptop",
        "Studio-mac",
        "Plus",
        "Team",
        "Work",
        "Personal",
        "Plan",
        "Model",
        "Cost",
        "Token",
        "Status",
        "Limit",
        "Update",
        "Copy",
        "Details",
    ]
    .into_iter()
    .collect();
    let mut problems = Vec::new();
    for tab in [SettingsTab::Intelligence, SettingsTab::Usage] {
        show_settings(&shell, cx, tab);
        cx.simulate_resize(gpui::size(
            gpui::px(common::MINIMUM_WINDOW.0),
            gpui::px(9000.0),
        ));
        let items = common::laid_out(cx);
        for (label, _) in &items {
            if let Some(visible) = label.strip_prefix("text:") {
                let trimmed = visible.trim();
                if !allow_english_exact.contains(trimmed) && !is_translated_by_dict(&de, trimmed) {
                    if let Some(translated) = de.get(trimmed) {
                        panic!(
                            "{tab:?}: untranslated visible text {trimmed:?} (de: {translated:?})"
                        );
                    }
                    if let Some((template, translated)) = de
                        .iter()
                        .find(|(k, _)| k.contains('{') && template_matches_english(k, trimmed))
                    {
                        panic!(
                            "{tab:?}: untranslated templated text {trimmed:?} matching {template:?} (de: {translated:?})"
                        );
                    }
                }
            }
            assert!(
                !label.contains("credits"),
                "{tab:?}: untranslated unit 'credits' in {label}"
            );
            assert_ne!(label, "Arbeit: All");
        }
        problems.extend(common::containment_problems(
            cx,
            &format!("{tab:?}, Deutsch, 150%"),
        ));
        if tab == SettingsTab::Intelligence {
            cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(9000.0)));
            let wide = common::laid_out(cx);
            let bounds = |text: &str| common::bounds_of(&wide, &format!("text:{text}"));
            let used = bounds("48% verbraucht");
            let reset = bounds("Zurücksetzung in 3h 10m");
            let used_right = used.origin.x + used.size.width;
            let reset_right = reset.origin.x + reset.size.width;
            assert!(
                (reset_right - used_right).abs() <= gpui::px(2.0),
                "reset time right edge drifted from amount column: used={used:?} reset={reset:?}"
            );
            assert!(
                reset.origin.y >= used.origin.y + used.size.height - gpui::px(2.0),
                "reset time did not sit below amount column: used={used:?} reset={reset:?}"
            );
            let toggle = common::bounds_of(&wide, "Claude-Nutzungsabfrage, aus");
            let policy = bounds(
                "Die Prüfung der Claude-Nutzung kann den Nutzungsendpunkt von Anthropic kontaktieren.",
            );
            assert!(
                policy.origin.x + policy.size.width >= toggle.origin.x,
                "policy description stopped short of toggle: policy={policy:?} toggle={toggle:?}"
            );
            assert!(
                policy.origin.x + policy.size.width
                    <= toggle.origin.x + toggle.size.width + gpui::px(2.0),
                "policy description overflowed row right edge: policy={policy:?} toggle={toggle:?}"
            );
            assert!(
                policy.size.height <= used.size.height * 2.0 + gpui::px(8.0),
                "policy description exceeded two lines: policy={policy:?} line={used:?}"
            );
            let cli_texts = [
                "Update verfügbar",
                "1 aktiv · geschützt",
                "Aktive Sitzungen zum Aktualisieren beenden",
            ];
            let cli_boxes: Vec<_> = cli_texts.iter().map(|t| (*t, bounds(t))).collect();
            for (i, (la, ba)) in cli_boxes.iter().enumerate() {
                for (lb, bb) in &cli_boxes[i + 1..] {
                    assert!(
                        !overlaps(*ba, *bb),
                        "CLI texts overlap: {la:?}={ba:?} and {lb:?}={bb:?}"
                    );
                }
            }
        }
        if tab == SettingsTab::Usage {
            cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(9000.0)));
            let wide = common::laid_out(cx);
            let bounds = |text: &str| common::bounds_of(&wide, &format!("text:{text}"));
            for (text, peer) in [("FM3K-112", "codex"), ("claude-sonnet-5-5", "composer-2")] {
                assert_eq!(
                    bounds(text).size.height,
                    bounds(peer).size.height,
                    "{text} wrapped"
                );
            }
            for (text, maximum) in [
                ("Zurücksetzung in 3d 12h", 32.0),
                ("Orbist + 3 CLIs", 44.0),
                ("1.3M Token · $2.46, geschätzt", 36.0),
                ("2.1M Token · $6.34, geschätzt", 36.0),
            ] {
                let line = bounds(text);
                assert!(
                    line.size.height <= gpui::px(maximum),
                    "{text} wrapped: {line:?}"
                );
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[gpui::test]
fn accounts_and_usage_translate_visible_text_in_all_twelve_locales(cx: &mut TestAppContext) {
    let _guard = LocaleGuard("English");
    let allow_english_exact: std::collections::BTreeSet<&str> = [
        "Claude",
        "Codex",
        "Antigravity",
        "Cursor",
        "OpenRouter",
        "First mate",
        "Direct",
        "Homebrew",
        "Laptop",
        "Studio-mac",
        "Plus",
        "Team",
        "Work",
        "Personal",
        "Plan",
        "Model",
        "Cost",
        "Token",
        "Status",
        "Limit",
        "Update",
        "Copy",
        "Details",
    ]
    .into_iter()
    .collect();
    let (shell, cx) = open_settings(cx, FixtureWorkspace::crowded(), SettingsTab::Intelligence);
    for &(language, code) in orbist_desktop::locale::LOCALES {
        if code == "en" {
            continue;
        }
        orbist_desktop::locale::choose(language);
        let dict = locale_translations(code);
        for tab in [SettingsTab::Intelligence, SettingsTab::Usage] {
            show_settings(&shell, cx, tab);
            cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(9000.0)));
            for (label, _) in common::laid_out(cx) {
                let Some(visible) = label.strip_prefix("text:") else {
                    continue;
                };
                let trimmed = visible.trim();
                if allow_english_exact.contains(trimmed) || is_translated_by_dict(&dict, trimmed) {
                    continue;
                }
                if let Some(translated) = dict.get(trimmed) {
                    panic!(
                        "{code} {tab:?}: untranslated visible text {trimmed:?} (expected {translated:?})"
                    );
                }
                if let Some((template, translated)) = dict
                    .iter()
                    .find(|(k, _)| k.contains('{') && template_matches_english(k, trimmed))
                {
                    panic!(
                        "{code} {tab:?}: untranslated templated text {trimmed:?} matching {template:?} (expected {translated:?})"
                    );
                }
            }
        }
    }
}

#[gpui::test]
fn account_unavailable_stays_on_one_line_at_150(cx: &mut TestAppContext) {
    let _guard = common::LocaleGuard::choose("English");
    let (shell, cx) = open_settings(cx, FixtureWorkspace::crowded(), SettingsTab::Appearance);
    click(cx, "Size: 150%");
    show_settings(&shell, cx, SettingsTab::Intelligence);
    let items = common::laid_out(cx);
    let status = common::bounds_of(&items, "text:unavailable");
    let amount = common::bounds_of(&items, "text:48% used");
    let column = common::bounds_of(&items, "settings-column");
    assert!(
        status.size.height < amount.size.height * 1.5 && status.right() <= column.right(),
        "{status:?} vs {amount:?}"
    );
}

#[gpui::test]
fn pairing_labels_above_inputs_at_150(cx: &mut TestAppContext) {
    use orbist_desktop::model::Workspace as _;
    let mut locale = common::LocaleGuard::choose("English");
    let workspace = FixtureWorkspace::sample();
    workspace.sources().set_enrollment(Some(Default::default()));
    let (shell, cx) = open_settings(cx, workspace, SettingsTab::Appearance);
    click(cx, "Size: 150%");
    for language in ["English", "Deutsch"] {
        locale.set(language);
        show_settings(&shell, cx, SettingsTab::Devices);
        let items = common::laid_out(cx);
        let form = common::bounds_of(
            &items,
            orbist_desktop::locale::shown("Enter address and fingerprint manually"),
        );
        cx.simulate_accessibility_activation();
        let tree = common::a11y_tree(cx);
        for (key, hint) in [
            ("Address (for example 192.168.1.20)", "192.168.1.20"),
            ("Fingerprint from the other computer", "8EFWkwRU…"),
        ] {
            let name = orbist_desktop::locale::shown(key);
            let field = common::bounds_of(&items, name);
            let label = common::bounds_of(&items, &format!("text:{name}"));
            assert!(
                tree["nodes"].as_object().is_some_and(|nodes| nodes
                    .values()
                    .any(|node| node["aria"]["placeholder"] == hint)),
                "missing {hint}"
            );
            let hint_width = cx.update(|window, _| {
                window
                    .text_system()
                    .shape_line(
                        hint.into(),
                        window.rem_size(),
                        &[window.text_style().to_run(hint.len())],
                        None,
                    )
                    .width
            });
            assert!(
                hint_width + gpui_component::Size::default().input_px() * 2.0 <= field.size.width,
                "{hint} exceeds {field:?}"
            );
            assert!(
                label.bottom() <= field.top()
                    && label.left() >= form.left()
                    && label.right() <= form.right()
                    && field.right() <= form.right(),
                "{language} {key}: {label:?} {field:?} {form:?}"
            );
        }
    }
}
