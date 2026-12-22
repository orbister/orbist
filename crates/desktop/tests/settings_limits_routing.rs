#![allow(clippy::expect_used)]

mod common;

use common::{
    assert_seen, click, containment_problems, open_settings, show_settings, text_escaping,
};
use gpui::{Bounds, Pixels, TestAppContext, point, px, size};
use orbist_desktop::{fixture::FixtureWorkspace, pages::SettingsTab};

fn check_budget_text(cx: &mut gpui::VisualTestContext, label: &str, text: &str) {
    let items = common::laid_out(cx);
    let mut content = common::bounds_of(&items, label);
    content.origin.x += px(13.0);
    content.size.width -= px(26.0);
    let selector = format!("text:{text}");
    let bounds = common::bounds_of(&items, &selector);
    assert!(content.contains(&bounds.origin), "{content:?} {bounds:?}");
    let problems = text_escaping(&[(selector, bounds)], &[(label.to_owned(), content)]);
    assert!(problems.is_empty(), "{problems:?}");
}

#[gpui::test]
fn unset_budget_has_no_currency_and_edits_inline(cx: &mut TestAppContext) {
    let workspace = FixtureWorkspace::every_state();
    workspace.settings_data.models.borrow_mut().ask_above = None;
    let (shell, cx) = open_settings(cx, workspace, SettingsTab::Limits);
    assert_seen(
        cx,
        &[
            "Ask before spending more than: Not configured · per task",
            "Each new task gets its own limit. Per task including children · warns at 80%, holds at 100%. A turn can exceed the limit before cost is reported. Worker changes apply from the next turn.",
            "Silence: 10 min",
            "Large turn (tokens): 200k",
        ],
    );
    check_budget_text(
        cx,
        "Ask before spending more than: Not configured · per task",
        "Not configured",
    );
    cx.simulate_accessibility_activation();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let tree = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("screen reader tree");
    assert!(
        !tree.contains("$ Not configured") && !tree.contains("$Not configured"),
        "unset budget must not carry currency in visible or accessible labels"
    );
    assert!(
        containment_problems(cx, "limits unset en").is_empty(),
        "unset budget row must fit inside card"
    );

    click(
        cx,
        "Ask before spending more than: Not configured · per task",
    );
    assert_seen(cx, &["Save", "Clear", "Cancel"]);
    shell.read_with(cx, |s, _| {
        s.sources()
            .set_budget("1234567.89")
            .expect("large budget parses");
    });
    show_settings(&shell, cx, SettingsTab::Routing);
    show_settings(&shell, cx, SettingsTab::Limits);
    assert_seen(
        cx,
        &["Ask before spending more than $1234567.89 · per task"],
    );
    assert!(
        containment_problems(cx, "limits large en").is_empty(),
        "large budget must stay inside card"
    );

    check_budget_text(
        cx,
        "Ask before spending more than $1234567.89 · per task",
        "$1234567.89",
    );
    click(cx, "Ask before spending more than $1234567.89 · per task");
    click(cx, "Clear");
    assert_seen(
        cx,
        &["Ask before spending more than: Not configured · per task"],
    );
}

#[test]
fn inner_text_escape_negative_control_is_caught() {
    let control_bounds = Bounds {
        origin: point(px(100.0), px(100.0)),
        size: size(px(120.0), px(30.0)),
    };
    let card_bounds = Bounds {
        origin: point(px(40.0), px(60.0)),
        size: size(px(500.0), px(120.0)),
    };
    let leaking_text = Bounds {
        origin: point(px(112.0), px(108.0)),
        size: size(px(160.0), px(16.0)),
    };
    let column_bounds = Bounds {
        origin: point(px(0.0), px(0.0)),
        size: size(px(640.0), px(480.0)),
    };
    let outer_items = vec![
        ("card-limits".to_owned(), card_bounds),
        ("budget-button".to_owned(), control_bounds),
    ];
    assert!(
        common::escaping(&outer_items, column_bounds).is_empty(),
        "outer box alone looks contained"
    );
    let inner_items: Vec<(String, Bounds<Pixels>)> =
        vec![("text:$ Not configured".to_owned(), leaking_text)];
    let controls = vec![("budget-button".to_owned(), control_bounds)];
    let problems = text_escaping(&inner_items, &controls);
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("overflows control"));
}

#[gpui::test]
fn budget_limits_long_locale_and_scaled_text_stay_contained(cx: &mut TestAppContext) {
    let workspace = FixtureWorkspace::every_state();
    workspace.settings_data.models.borrow_mut().ask_above = None;
    let (shell, cx) = open_settings(cx, workspace, SettingsTab::Appearance);
    click(cx, "Size: 150%");
    orbist_desktop::locale::choose("Deutsch");
    show_settings(&shell, cx, SettingsTab::Limits);
    cx.simulate_resize(size(px(640.0), px(4000.0)));
    check_budget_text(
        cx,
        "Nachfragen vor Ausgaben darüber: Nicht eingerichtet · pro Aufgabe",
        "Nicht eingerichtet",
    );
    assert_seen(
        cx,
        &[
            "Stille: 10 Min.",
            "Zusammenfassen bei: Automatisch",
            "Zusammenfassen bei: Modellgrenze",
        ],
    );
    let problems = containment_problems(cx, "limits unset de narrow");
    orbist_desktop::locale::choose("English");
    assert!(problems.is_empty(), "German narrow layout: {problems:?}");
}

#[gpui::test]
fn system1_setup_wizard_handles_missing_key_and_cancel(cx: &mut TestAppContext) {
    let workspace = FixtureWorkspace::every_state();
    {
        let mut models = workspace.settings_data.models.borrow_mut();
        for p in &mut models.system1_providers {
            p.token_present = false;
        }
    }
    let (shell, cx) = open_settings(cx, workspace, SettingsTab::Models);
    assert_seen(
        cx,
        &[
            "API key (off until setup)",
            "Sample comparison · local estimate",
            "Saved key status",
        ],
    );
    click(cx, "Enable System 1, off");
    assert_seen(
        cx,
        &[
            "Setup pending",
            "Enter your Cloudflare Clef API key to finish setup.",
            "Save and enable",
        ],
    );
    click(cx, "Save and enable");
    cx.simulate_accessibility_activation();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let tree = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("screen reader tree");
    assert!(
        tree.contains("Enter your API key to continue."),
        "missing inline setup error in a11y tree"
    );
    click(cx, "Cancel");
    assert_seen(cx, &["Enable System 1, off", "API key (off until setup)"]);
    click(cx, "Check saved key");
    assert_seen(cx, &["No eligible key saved yet. Local rules stay active."]);
    let _ = shell;
}

#[gpui::test]
fn routing_shows_stable_unassigned_levels_and_simulator(cx: &mut TestAppContext) {
    let workspace = FixtureWorkspace::every_state();
    {
        let mut models = workspace.settings_data.models.borrow_mut();
        models.levels = orbist_desktop::sources::LEVELS
            .iter()
            .map(|name| orbist_desktop::sources::Level {
                name: (*name).to_owned(),
                preferred: "Unassigned".to_owned(),
                fallback: "Not configured".to_owned(),
                reasoning: "Default".to_owned(),
            })
            .collect();
        models.available_models.clear();
    }
    let (_, cx) = open_settings(cx, workspace, SettingsTab::Routing);
    assert_seen(
        cx,
        &[
            "Low: Set up an account",
            "Medium: Set up an account",
            "High: Set up an account",
            "Simulate a task",
        ],
    );
    assert!(!common::seen(cx, "unsupported"));
    assert!(!common::seen(cx, "Retry"));
    assert!(!common::seen(cx, "Low reasoning: Medium"));
    let controls = common::laid_out(cx);
    for caption in ["Simulate task kind", "Simulate level", "Simulate stage"] {
        common::bounds_of(&controls, &format!("text:{caption}"));
    }
    let problems = containment_problems(cx, "empty routing");
    assert!(problems.is_empty(), "{problems:?}");
    click(cx, "Simulate");
    assert_seen(
        cx,
        &[
            "Decision path",
            "Tier",
            "Simulated locally using production routing rules; no work launched and zero tokens spent.",
        ],
    );
}

#[test]
fn simulation_with_no_models_has_no_route() {
    use orbist_desktop::sources::ModelSource;

    let workspace = FixtureWorkspace::every_state();
    {
        let mut models = workspace.settings_data.models.borrow_mut();
        models.available_models.clear();
        for level in &mut models.levels {
            level.preferred = "Unassigned".to_owned();
        }
    }
    let result = workspace
        .settings_data
        .simulate_route("Build", "Medium", "Build")
        .expect("simulation");
    assert_eq!(result.rule, "No eligible route");
    assert!(result.model.is_none());
    assert!(result.account.is_none());
    assert!(result.computer.is_none());
}

#[cfg(unix)]
#[gpui::test]
fn live_routing_shows_empty_levels_and_creates_slot_on_first_pick(cx: &mut TestAppContext) {
    use std::rc::Rc;

    use common::{open_with, press};
    use orbist_desktop::live::LiveWorkspace;
    use orbist_engine::execution::Programs;

    let dir = tempfile::tempdir().expect("tempdir");
    let served = common::served::Served::new(dir.path(), Programs::none());
    served.settle();
    let (shell, cx) = open_with(cx, Rc::new(LiveWorkspace::new(Rc::clone(&served))));
    press(cx, "enter");
    show_settings(&shell, cx, SettingsTab::Routing);
    assert_seen(
        cx,
        &[
            "Low: Set up an account",
            "Medium: Set up an account",
            "High: Set up an account",
        ],
    );
    assert!(
        shell.read_with(cx, |s, _| s.sources().models().ask_above.is_none()),
        "live absent budget must be None"
    );
    assert!(
        shell.read_with(cx, |s, _| {
            s.sources()
                .simulate_route("Build", "Medium", "Build")
                .expect("simulate works with zero accounts")
                .account
                .is_none()
        }),
        "empty profile simulation reports no eligible route"
    );
}

#[cfg(unix)]
#[gpui::test]
fn saved_route_budget_never_becomes_a_machine_dollar_limit(cx: &mut TestAppContext) {
    use orbist_desktop::live::LiveWorkspace;
    use orbist_engine::{desktop, execution};
    use std::rc::Rc;

    let dir = tempfile::tempdir().expect("tempdir");
    let served = common::served::Served::new(dir.path(), execution::Programs::none());
    served.seed(|home| {
        execution::keep_route_job(
            &mut desktop::Journal(home),
            "prior",
            &execution::RouteJob {
                mode: "Active".into(),
                level: "low".into(),
                stage: "build".into(),
                budget: Some(50_000),
                estimate: 100,
            },
        )
        .expect("legacy route");
    });
    let (shell, cx) = common::open_with(cx, Rc::new(LiveWorkspace::new(Rc::clone(&served))));
    common::press(cx, "enter");
    show_settings(&shell, cx, SettingsTab::Limits);
    assert_seen(
        cx,
        &["Ask before spending more than: Not configured · per task"],
    );
    shell.read_with(cx, |s, _| {
        s.sources().set_budget("2.75").expect("set dollars");
    });
    served.settle();
    served.seed(|home| {
        assert_eq!(
            execution::limits::policy(&desktop::Journal(home), "")
                .expect("saved")
                .ask_above_micros,
            Some(2_750_000)
        );
    });
    shell.read_with(cx, |s, _| {
        s.sources().set_budget("").expect("clear dollars");
    });
    served.settle();
    served.seed(|home| {
        let journal = desktop::Journal(home);
        assert_eq!(
            execution::route_job(&journal, "prior")
                .expect("read")
                .expect("route")
                .budget,
            Some(50_000)
        );
        assert_eq!(
            execution::limits::policy(&journal, "")
                .expect("policy")
                .ask_above_micros,
            None
        );
    });
}

#[test]
fn tier_explanation_and_switch_helpers_match_spec() {
    use orbist_engine::execution;

    let (tier, reason) = execution::tier_explanation("low", true, Some("fix"));
    assert_eq!(tier, "low");
    assert!(reason.contains("System 1") && reason.contains("fix"));

    let (off_tier, off_reason) = execution::tier_explanation("high", false, None);
    assert_eq!(off_tier, "high");
    assert!(off_reason.contains("System 1 tiers off"));
}
