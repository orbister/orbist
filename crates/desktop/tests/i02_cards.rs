mod common;

use common::{
    assert_seen, click, composer_focused, keycap, open, open_cards, open_settings, overlay, press,
    primary_key, seen, type_into,
};
use gpui::{TestAppContext, VisualTestContext};
use orbist_desktop::card::{Card, Chip, MASK};
use orbist_desktop::cases;
use orbist_desktop::deck::{Answer, CardView};
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::flows::{Download, GlobalOverlay, Scale, Voice};
use orbist_desktop::keys::{Command, Keymap};
use orbist_desktop::pages::SettingsTab;
use orbist_desktop::session::{Focus, Overlay, Panel, Stage};
use orbist_desktop::ui::Shell;

type Handle = gpui::Entity<Shell>;

fn stage(shell: &Handle, cx: &mut VisualTestContext) -> Stage {
    shell.read_with(cx, |shell, _| shell.session().stage().clone())
}

fn answer(shell: &Handle, cx: &mut VisualTestContext, id: &str) -> Option<Answer> {
    shell.read_with(cx, |shell, _| shell.deck().answer(id))
}

#[gpui::test]
fn reach_stage_views(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, FixtureWorkspace::every_state());
    press(cx, &primary_key("b"));
    assert_eq!(stage(&shell, cx), Stage::Board);
    assert_seen(cx, &["Task board"]);
    press(cx, "enter");
    assert!(matches!(stage(&shell, cx), Stage::Record(_)));
    assert_seen(cx, &["Task record", "Plan"]);
    press(cx, "escape");
    assert_eq!(stage(&shell, cx), Stage::Orbit);
    assert!(composer_focused(&shell, cx));
    for (button, expected, label) in [
        ("Knowledge", Stage::Knowledge, "Project knowledge"),
        ("Browser", Stage::Browser, "Built-in browser"),
    ] {
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.show_stage(expected.clone(), window, cx);
            });
        });
        assert_eq!(stage(&shell, cx), expected, "{button}");
        assert_seen(cx, &[label]);
        press(cx, "escape");
        assert!(composer_focused(&shell, cx), "after {button}");
    }
    press(cx, &primary_key(","));
    assert_eq!(overlay(&shell, cx), Some(Overlay::Settings));
    press(cx, "escape");
    assert!(composer_focused(&shell, cx));
    press(cx, &primary_key("shift-f"));
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.session().panel()),
        Some(Panel::Tasks)
    );
    assert_seen(cx, &["Tasks panel", "Find a task"]);
    press(cx, "escape");
    assert!(composer_focused(&shell, cx));
}

#[gpui::test]
fn inspect_media(cx: &mut TestAppContext) {
    let (shell, cx) = open_cards(cx, vec![cases::evidence_card()]);
    press(cx, "enter");
    assert_eq!(stage(&shell, cx), Stage::Viewer(0));
    assert_seen(
        cx,
        &[
            "Evidence widget.png, 1 of 3",
            "Zoom 100%",
            "From card The widget journey passed",
        ],
    );
    press(cx, "right");
    assert_eq!(stage(&shell, cx), Stage::Viewer(1));
    press(cx, "+ +");
    assert_seen(cx, &["Zoom 150%", "Evidence journey.log, 2 of 3"]);
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.remove_source("journey.log", window, cx);
        });
    });
    assert_seen(cx, &["journey.log is missing"]);
    assert!(!seen(cx, "Evidence widget.png, 1 of 3"));
    press(cx, "escape");
    assert_eq!(stage(&shell, cx), Stage::Orbit);
    assert_eq!(overlay(&shell, cx), Some(Overlay::Cards));
}

#[gpui::test]
fn switch_card_views(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, FixtureWorkspace::every_state());
    cx.simulate_resize(gpui::size(gpui::px(760.0), gpui::px(720.0)));
    press(cx, &primary_key("j"));
    press(cx, &primary_key("shift-]"));
    let current = shell.read_with(cx, |shell, _| shell.current_card().map(|card| card.id));
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| shell.focus_reply(window, cx));
    });
    type_into(cx, "hold on");
    for (key, view) in [
        ("alt-1", CardView::List),
        ("alt-3", CardView::Conversation),
        ("alt-2", CardView::Stack),
    ] {
        press(cx, key);
        shell.read_with(cx, |shell, _| {
            assert_eq!(shell.deck().view, view);
            assert_eq!(shell.current_card().map(|card| card.id), current);
            let id = current.clone().unwrap_or_default();
            assert_eq!(shell.deck().draft(&id), "hold on");
        });
        assert_seen(cx, &["List view", "Stack view", "Conversation view"]);
    }
    assert_seen(cx, &["Card 2 of 3"]);
    assert!(!seen(cx, "Decision, Choose pairing scope"));
}

#[gpui::test]
fn choose_card_action(cx: &mut TestAppContext) {
    let (shell, cx) = open_cards(cx, vec![cases::questions(), cases::plan(), cases::merge()]);
    let one = format!("Linux first, {}", keycap("1"));
    assert_seen(
        cx,
        &[
            "Which platforms matter first?, now",
            &one,
            "Your own answer",
        ],
    );
    press(cx, &primary_key("2"));
    assert_eq!(answer(&shell, cx, "questions"), Some(Answer::Choice(1)));
    assert_seen(cx, &["Chosen: macOS first"]);
    press(cx, &primary_key("shift-]"));
    assert_seen(
        cx,
        &[
            "Update docs, waiting, starts after Move owners",
            "Approve plan, ⏎",
        ],
    );
    press(cx, &primary_key("shift-]"));
    assert_seen(
        cx,
        &[
            "Merge, Merge \"iOS framework search path fix\" into main?",
            "Checks: 2 passed",
            "Target: main",
        ],
    );
    for detail in 0..3 {
        cx.update(|_, cx| {
            shell.update(cx, |shell, cx| shell.toggle_detail(detail, cx));
        });
    }
    let merge = format!("Merge when checks pass, {}", keycap("enter"));
    assert_seen(
        cx,
        &[
            "Widget journey recorded",
            "Add RELEASE_KEY to Secrets",
            "Update the iOS docs",
            &merge,
        ],
    );
    press(cx, &primary_key("enter"));
    assert_eq!(answer(&shell, cx, "merge"), Some(Answer::Action(0)));
}

#[gpui::test]
fn attend_required_actions(cx: &mut TestAppContext) {
    let cards = vec![
        cases::sign_in(),
        cases::allowance(),
        cases::stalled(),
        cases::turn_failed(),
        cases::setup(),
        cases::consent(),
        cases::required_action(),
    ];
    for card in &cards {
        assert!(!card.lead.is_empty(), "{} consequence", card.id);
        assert!(card.primary_action().is_some(), "{} remedy", card.id);
        let spoken = card.spoken().join("\n");
        assert!(!spoken.contains("sk-example"), "{spoken}");
        assert!(!spoken.contains("abc123"), "{spoken}");
    }
    let (_, cx) = open_cards(cx, cards.clone());
    cx.update(|_, cx| cx.set_reduce_motion(true));
    for card in &cards {
        let title = format!("{}, {}", card.chip.label(), card.title);
        let action = card.primary_action().map(|action| action.label.clone());
        assert_seen(cx, &[&title, &card.lead]);
        assert!(action.is_some());
        press(cx, &primary_key("shift-]"));
    }
    press(cx, &primary_key("shift-["));
    press(cx, &primary_key("shift-["));
    let masked = format!("OPENAI_API_KEY: OPENAI_API_KEY={MASK}");
    assert_seen(cx, &[&masked]);
}

#[gpui::test]
fn inert_history(cx: &mut TestAppContext) {
    let mut past = cases::plan();
    past.chip = Chip::Past;
    let (shell, cx) = open_cards(cx, vec![cases::questions(), cases::ended(), past]);
    press(cx, &primary_key("1"));
    press(cx, &primary_key("shift-x"));
    assert_eq!(shell.read_with(cx, |shell, _| shell.deck().aside()), 1);
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| shell.restore_card("questions", window, cx));
    });
    assert_seen(cx, &["Chosen: Linux first"]);
    press(cx, &primary_key("2"));
    press(cx, "enter");
    assert_eq!(answer(&shell, cx, "questions"), Some(Answer::Choice(0)));
    press(cx, &primary_key("shift-]"));
    press(cx, &primary_key("1"));
    press(cx, "enter");
    assert_eq!(answer(&shell, cx, "ended"), None);
    assert_seen(cx, &["Nothing more to do on this card"]);
}

#[gpui::test]
fn search_project_scope(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, FixtureWorkspace::sample());
    let request = shell.update(cx, |shell, _| shell.begin_task_search("index"));
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| shell.activate("fieldnotes", window, cx));
    });
    let late = shell.update(cx, |shell, _| {
        shell.deliver_task_search(&request, vec!["Restore tab history".to_owned()])
    });
    assert!(!late, "a late match from another project is dropped");
    press(cx, &primary_key("k"));
    assert_seen(cx, &["Index field notes"]);
    assert!(!seen(cx, "Restore tab history"));
    press(cx, "escape");
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| shell.activate("global", window, cx));
    });
    press(cx, &primary_key("k"));
    assert_seen(cx, &["Stop all crewmates, Nothing is running"]);
    assert_seen(cx, &["Restore tab history"]);
}

#[gpui::test]
fn remap_shortcuts(cx: &mut TestAppContext) {
    let mut keymap = Keymap::default();
    assert_eq!(
        keymap.record(Command::Search, &primary_key("shift-=")),
        Err(Command::ZoomIn)
    );
    assert_eq!(
        keymap.record(Command::Search, &primary_key("j")),
        Err(Command::Cards)
    );
    let (shell, cx) = open(cx, FixtureWorkspace::sample());
    let record = |cx: &mut VisualTestContext, keys: Option<String>| {
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| match keys {
                Some(keys) => shell.record_key(Command::Search, &keys, window, cx),
                None => shell.reset_key(Command::Search, window, cx),
            })
        })
    };
    assert_eq!(record(cx, Some(primary_key("y"))), Ok(()));
    type_into(cx, "draft");
    press(cx, &primary_key("k"));
    assert_eq!(overlay(&shell, cx), None, "old binding is released");
    press(cx, &primary_key("a"));
    type_into(cx, "kept");
    assert_eq!(
        shell.read_with(cx, orbist_desktop::ui::Shell::composer_text),
        "kept",
        "text editing stays"
    );
    press(cx, &primary_key("y"));
    assert_eq!(overlay(&shell, cx), Some(Overlay::Search));
    press(cx, "escape");
    assert!(composer_focused(&shell, cx));
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.remove_key(Command::Search, window, cx);
        });
    });
    press(cx, &primary_key("y"));
    assert_eq!(overlay(&shell, cx), None);
    assert_eq!(record(cx, None), Ok(()));
    press(cx, &primary_key("k"));
    assert_eq!(overlay(&shell, cx), Some(Overlay::Search));
    press(cx, "escape");
    assert_eq!(record(cx, Some(primary_key("j"))), Err(Command::Cards));
    press(cx, &primary_key(","));
    cx.update(|_, cx| {
        shell.update(cx, orbist_desktop::ui::Shell::show_keyboard_page);
    });
    let collision = format!("{} already runs Open cards", keycap("j"));
    assert_seen(cx, &["Where it works: Also while typing", &collision]);
}

#[gpui::test]
fn recording_consumes_existing_commands(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Keyboard);
    click(cx, "Record, Search");
    press(cx, &primary_key("j"));
    assert_eq!(overlay(&shell, cx), Some(Overlay::Settings));
    assert_seen(cx, &[&format!("{} already runs Open cards", keycap("j"))]);
    click(cx, "Record, Search");
    press(cx, "s");
    assert_seen(cx, &["Where it works: When not typing"]);
    press(cx, "escape");
    type_into(cx, "s");
    assert_eq!(shell.read_with(cx, Shell::composer_text), "s");
    press(cx, &primary_key("b"));
    press(cx, "s");
    assert_eq!(overlay(&shell, cx), Some(Overlay::Search));
}

#[gpui::test]
fn search_keyboard_shortcuts(cx: &mut TestAppContext) {
    let (_, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Keyboard);
    click(cx, "Search keys");
    type_into(cx, "task board");
    assert_seen(cx, &[&format!("Task board: {}", keycap("b"))]);
    assert!(!seen(cx, &format!("Open cards: {}", keycap("j"))));
}

#[gpui::test]
fn search_keyboard_by_binding(cx: &mut TestAppContext) {
    let (_, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Keyboard);
    click(cx, "Search keys");
    type_into(cx, &keycap("b"));
    assert_seen(cx, &[&format!("Task board: {}", keycap("b"))]);
    assert!(!seen(cx, &format!("Open cards: {}", keycap("j"))));
}

#[gpui::test]
fn test_shortcut_does_not_execute_it(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Keyboard);
    common::tab_to(cx, "Test shortcuts");
    press(cx, "enter");
    press(cx, &primary_key("b"));
    assert_seen(cx, &["Would run: Task board"]);
    assert_eq!(overlay(&shell, cx), Some(Overlay::Settings));
}

#[gpui::test]
fn keyboard_only_reassign_and_recover(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Keyboard);
    let activate = |cx: &mut VisualTestContext, label: &str| {
        common::tab_to(cx, label);
        press(cx, "enter");
    };
    activate(cx, &format!("Open cards: {}", keycap("j")));
    activate(cx, "Record, Open cards");
    press(cx, &primary_key("k"));
    assert_seen(cx, &[&format!("{} already runs Search", keycap("k"))]);
    shell.read_with(cx, |shell, _| {
        assert_eq!(shell.keymap(), &Keymap::default());
    });
    activate(cx, "Reassign to Open cards");
    assert_seen(
        cx,
        &["Search: unbound", &format!("Open cards: {}", keycap("k"))],
    );
    activate(cx, "Reset, Open cards");
    activate(cx, "Search: unbound");
    activate(cx, "Reset, Search");
    shell.read_with(cx, |shell, _| {
        assert_eq!(shell.keymap(), &Keymap::default());
    });
    press(cx, "escape");
    assert_eq!(overlay(&shell, cx), None);
}

#[gpui::test]
fn shortcut_editor_survives_removing_open(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Keyboard);
    common::tab_to(
        cx,
        &format!("Open: {}", Keymap::default().keycap(Command::Open)),
    );
    press(cx, "enter");
    common::tab_to(cx, "Remove, Open");
    press(cx, "enter");
    assert_seen(cx, &["Open: unbound"]);
    common::tab_to(cx, "Reset, Open");
    press(cx, "enter");
    shell.read_with(cx, |shell, _| {
        assert_eq!(shell.keymap(), &Keymap::default());
    });
}

#[gpui::test]
fn shortcut_preview_consumes_destructive_and_reserved_keys(cx: &mut TestAppContext) {
    let (shell, cx) = open_settings(cx, FixtureWorkspace::every_state(), SettingsTab::Keyboard);
    let aside = shell.read_with(cx, |shell, _| shell.deck().aside());
    click(cx, "Test shortcuts");
    press(cx, Command::PutAllAside.default_keystroke());
    assert_seen(cx, &["Would run: Put every card aside"]);
    assert_eq!(shell.read_with(cx, |shell, _| shell.deck().aside()), aside);
    for (stroke, name) in [("alt-m", "Talk to your first mate"), ("alt-b", "Abandon")] {
        click(cx, "Test shortcuts");
        press(cx, stroke);
        assert_seen(cx, &[&format!("Would run: {name}")]);
        click(cx, "Record, Search");
        press(cx, stroke);
        let cap = orbist_desktop::keys::keycap_for(stroke);
        assert_seen(cx, &[&format!("{cap} already runs {name}")]);
        assert!(!seen(cx, "Reassign to Search"));
        shell.read_with(cx, |shell, _| {
            assert_eq!(shell.keymap(), &Keymap::default());
        });
    }
    assert_eq!(overlay(&shell, cx), Some(Overlay::Settings));
}

#[gpui::test]
fn overlay_availability(cx: &mut TestAppContext) {
    let (_, settings) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Keyboard);
    assert_seen(
        settings,
        &["Showing cards over other apps is unavailable. Shortcuts work only in Orbist."],
    );
    let mut unsupported = GlobalOverlay {
        focused_app: "Editor".to_owned(),
        ..GlobalOverlay::default()
    };
    assert!(!unsupported.register("cmd-space"));
    assert!(!unsupported.summon("cmd-space"));
    assert_eq!(unsupported.focused_app, "Editor");
    assert_eq!(unsupported.registered, None);
    let mut supported = GlobalOverlay {
        supported: true,
        focused_app: "Editor".to_owned(),
        ..GlobalOverlay::default()
    };
    assert!(supported.register("cmd-space"));
    assert!(supported.summon("cmd-space"));
    supported.dismiss();
    assert_eq!(supported.focused_app, "Editor");
    let (shell, cx) = open(cx, FixtureWorkspace::sample());
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.session().focus().clone()),
        Focus::Composer
    );
}

#[gpui::test]
fn desktop_zoom(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, FixtureWorkspace::sample());
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.session().focus().clone()),
        Focus::Composer
    );
    for (key, percent) in [
        ("=", 110),
        ("shift-=", 120),
        ("-", 110),
        ("0", 100),
        ("-", 90),
        ("-", 80),
        ("-", 80),
        ("0", 100),
        ("+", 110),
        ("=", 120),
        ("=", 130),
        ("=", 140),
        ("=", 150),
        ("=", 150),
        ("0", 100),
    ] {
        press(cx, &primary_key(key));
        assert_eq!(
            shell.read_with(cx, |shell, _| shell.sources().appearance().scale),
            percent,
            "{key}"
        );
        let rem = cx.update(|window, _| f32::from(window.rem_size()));
        assert!((rem - 20.0 * f32::from(percent) / 100.0).abs() < 0.01);
    }
}

#[gpui::test]
fn accessible_appearance(cx: &mut TestAppContext) {
    assert_eq!(Scale::clamped(20), Scale::Percent(80));
    assert_eq!(Scale::clamped(400), Scale::Percent(150));
    let (shell, cx) = open_cards(cx, vec![cases::merge()]);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    for percent in [80, 150] {
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.set_scale(Scale::clamped(percent), window, cx);
            });
        });
        let merge = format!("Merge when checks pass, {}", keycap("enter"));
        assert_seen(
            cx,
            &[&merge, "Checks: 2 passed", "Target: main", "Figure: rows"],
        );
        let rem = cx.update(|window, _| f32::from(window.rem_size()));
        assert!((rem - 20.0 * f32::from(percent) / 100.0).abs() < 0.01);
    }
}

#[gpui::test]
fn voice_model_recovery(cx: &mut TestAppContext) {
    let mut voice = Voice {
        download: Download::Running(40),
        muted: false,
        music: false,
        volume: 30,
    };
    voice.fail("the disk is full");
    let failed = voice.notice();
    assert_eq!(failed, "Voice model stopped at 40%: the disk is full");
    let (shell, cx) = open(cx, FixtureWorkspace::sample());
    cx.update(|_, cx| {
        shell.update(cx, |shell, cx| shell.set_notice(Some(failed.clone()), cx));
    });
    assert_seen(cx, &[&failed]);
    press(cx, &primary_key("k"));
    press(cx, "escape");
    assert_seen(cx, &[&failed]);
    voice.retry();
    assert_eq!(voice.download, Download::Running(40));
    voice.muted = true;
    voice.finish();
    assert_eq!(voice.chime(), 0);
    voice.muted = false;
    assert_eq!((voice.chime(), voice.music), (30, false));
}

#[gpui::test]
fn collapse_task_panels(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, FixtureWorkspace::every_state());
    assert!(shell.read_with(cx, |shell, _| shell.session().rails_collapsed()));
    assert_seen(
        cx,
        &[
            "Asking you: 1",
            "Working: 1",
            "Queued: 1",
            "Blocked: 1",
            "Landed: 1",
            "Failed: 1",
        ],
    );
    press(cx, &primary_key("shift-f"));
    assert_seen(
        cx,
        &[
            "Waiting: 2",
            "Working: 1",
            "Queued: 2",
            "Done: 1",
            "Find a task",
            "Task board, Ctrl+B",
        ],
    );
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            let mut updated = FixtureWorkspace::every_state();
            if let Some(crew) = updated.crew_mut("orbist") {
                crew.retain(|member| member.key != "ORB-27" && member.key != "ORB-28");
            }
            shell.replace_workspace(std::rc::Rc::new(updated), window, cx);
        });
    });
    assert_seen(cx, &["Queued: 0"]);
    press(cx, "escape");
    assert_seen(cx, &["Working: 1", "Task board, Ctrl+B"]);
}

#[gpui::test]
fn appearance_page_changes_size_and_motion(cx: &mut TestAppContext) {
    let (_, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Appearance);
    assert_seen(cx, &["Theme: Dracula", "Language: English", "Size: 100%"]);
    for percent in [80_u16, 150] {
        click(cx, &format!("Size: {percent}%"));
        let rem = cx.update(|window, _| f32::from(window.rem_size()));
        assert!((rem - 20.0 * f32::from(percent) / 100.0).abs() < 0.01);
        assert_seen(cx, &["Window wash: 40%", "Volume: 60%"]);
    }
    click(cx, "Reduce motion, off");
    assert_seen(cx, &["Reduce motion, on"]);
    assert!(cx.update(|_, cx| cx.reduce_motion()));
    click(cx, "Window wash: More");
    assert_seen(cx, &["Window wash: 50%"]);
}

#[gpui::test]
fn the_board_filters_by_tag_view_and_project(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, FixtureWorkspace::sample());
    press(cx, &primary_key("b"));
    assert_seen(
        cx,
        &["All tags", "Tag ui", "No tag", "Working: 1", "Queued: 1"],
    );
    assert_seen(cx, &["Backlog: 0", "Waiting: 1"]);
    click(cx, "Tag ui");
    assert_seen(cx, &["Waiting: 1", "Working: 0", "Queued: 0"]);
    click(cx, "All tags");
    assert_seen(cx, &["Working: 1"]);
    click(cx, "Done · 7d");
    assert_seen(cx, &["Done: 1", "Open task ORB-22 Restore tab history"]);
    assert!(!seen(cx, "Open task ORB-26 Verify checkpoint replay"));
    click(cx, "By tag");
    assert_seen(cx, &["infra: 1", "ios: 1"]);
    click(cx, "Board");
    click(cx, "All projects");
    assert_seen(cx, &["Working: 2", "Waiting: 2"]);
    click(cx, "Open task FLD-12 Index field notes");
    assert_eq!(stage(&shell, cx), Stage::Record("FLD-12".to_owned()));
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.session().active().to_owned()),
        "fieldnotes"
    );
}

#[gpui::test]
fn the_viewer_saves_the_picture_by_button_or_key(cx: &mut TestAppContext) {
    let card = Card::new("shot", Chip::Note, "A picture", "fixture").evidence(&["widget.png"]);
    let (shell, cx) = open_cards(cx, vec![card]);
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.show_stage(Stage::Viewer(0), window, cx);
        });
    });
    cx.run_until_parked();
    press(cx, &primary_key("s"));
    assert!(
        shell
            .read_with(cx, |shell, _| shell.notice().map(str::to_owned))
            .is_some_and(|notice| notice.starts_with("Saved to Downloads"))
    );
    assert_seen(cx, &[&format!("Save, {}", keycap("s"))]);
}

#[gpui::test]
fn a_status_bar_meter_switches_the_account_in_place(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, FixtureWorkspace::sample());
    let chosen = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, _| shell.sources().intelligence().mate_account)
    };
    let meter = "Claude quota 62% used";
    click(cx, meter);
    let other = shell.read_with(cx, |shell, _| {
        let board = shell.sources().intelligence();
        board
            .accounts
            .iter()
            .map(orbist_desktop::sources::Account::id)
            .find(|id| id.starts_with("Claude") && *id != board.mate_account)
            .expect("a second Claude account")
    });
    click(cx, &format!("Use {other}"));
    assert_eq!(chosen(cx), other);
    assert!(!seen(cx, &format!("Use {other}")));
    click(cx, meter);
    press(cx, "escape");
    assert!(!seen(cx, &format!("Use {other}")));
}

#[gpui::test]
fn the_task_record_shows_spend_rigor_tags_and_knowledge(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, FixtureWorkspace::sample());
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.show_stage(Stage::Record("ORB-26".to_owned()), window, cx);
        });
    });
    cx.run_until_parked();
    assert_seen(
        cx,
        &[
            "Spend: —",
            "Rigor: Default",
            "Tags: infra",
            "Knowledge used: 2 notes",
        ],
    );
}

#[gpui::test]
fn the_browser_names_its_address_copies_it_and_expands(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, FixtureWorkspace::sample());
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| shell.show_stage(Stage::Browser, window, cx));
    });
    cx.run_until_parked();
    assert_seen(cx, &["Address: localhost:5173/cards, not secure"]);
    press(cx, &primary_key("l"));
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.notice().map(str::to_owned)),
        Some("Copied localhost:5173/cards".to_owned())
    );
    click(cx, "Expand");
    assert_seen(cx, &["Shrink"]);
}

#[gpui::test]
fn the_card_list_shows_each_row_age(cx: &mut TestAppContext) {
    let card = Card::new("row", Chip::Note, "A result", "ORB-1 · codex · 11 min");
    let (_, cx) = open_cards(cx, vec![card]);
    click(cx, "List view");
    assert_seen(cx, &["Age: 11 min"]);
}

#[gpui::test]
fn first_run_is_a_standalone_step_without_workspace_chrome(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, FixtureWorkspace::first_run());
    assert!(seen(cx, "Continue with GitHub"));
    assert!(!seen(cx, "Add project"));
    assert!(!seen(cx, "Computer this computer"));
}

#[gpui::test]
fn the_browser_more_menu_copies_the_address(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, FixtureWorkspace::sample());
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| shell.show_stage(Stage::Browser, window, cx));
    });
    cx.run_until_parked();
    click(cx, "More");
    assert_seen(cx, &["Open over http", "Report a problem"]);
    click(cx, "Copy page address");
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("localhost:5173/cards"));
}

#[gpui::test]
fn the_record_model_cell_opens_the_model_settings(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, FixtureWorkspace::sample());
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.show_stage(Stage::Record("ORB-26".to_owned()), window, cx);
        });
    });
    cx.run_until_parked();
    click(cx, "Change the model");
    assert_eq!(overlay(&shell, cx), Some(Overlay::Settings));
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.settings_tab()),
        SettingsTab::Routing
    );
}

#[gpui::test]
fn the_activity_panel_names_the_task_what_happened_and_how_long_ago(cx: &mut TestAppContext) {
    let (_, cx) = open(cx, FixtureWorkspace::sample());
    click(cx, "Activity");
    assert_seen(cx, &["ORB-24, asked a question, 9m"]);
}

#[gpui::test]
fn a_result_note_states_its_claims(cx: &mut TestAppContext) {
    let (_, cx) = open_cards(cx, cases::notes());
    assert_seen(
        cx,
        &[
            "App and widget open before iOS 26",
            "Signing untouched",
            "New test covers both bundles",
        ],
    );
}

#[test]
fn keyboard_boards_list_desktop_commands() {
    let canvas = include_str!("../../../design/gpui-redesign/canvas/Set-Keyboard.dc.html");
    let preview = include_str!("../../../design/gpui-redesign/orbist.html");
    for (source, start) in [(canvas, "const CMDS = ["), (preview, "const shortcuts = [")] {
        let rows = source
            .split(start)
            .nth(1)
            .unwrap_or_default()
            .split("];")
            .next()
            .unwrap_or_default();
        for command in Command::ALL {
            assert_eq!(
                rows.matches(&format!("\"{}\"", command.name())).count(),
                1,
                "{}",
                command.name()
            );
        }
    }
}

#[test]
fn recording_reserves_voice_and_only_offers_implemented_commands() {
    let mut map = Keymap::default();
    for (key, owner) in [("alt-m", Command::Talk), ("alt-b", Command::Abandon)] {
        assert_eq!(map.record(Command::Search, key), Err(owner));
        assert!(!map.changed(Command::Search));
    }
    for command in Command::ALL {
        assert!(!matches!(
            command.name(),
            "Find in this card" | "Point at a part"
        ));
    }
}

#[gpui::test]
fn held_shortcuts_are_delayed_exact_and_follow_remaps(cx: &mut TestAppContext) {
    use gpui::Modifiers;
    use std::time::Duration;
    let (shell, cx) = open(cx, FixtureWorkspace::sample());
    let primary = Modifiers {
        control: !cfg!(target_os = "macos"),
        platform: cfg!(target_os = "macos"),
        ..Modifiers::none()
    };
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            assert!(
                shell
                    .record_key(Command::Search, "alt-y", window, cx)
                    .is_ok()
            );
            shell.remove_key(Command::Cards, window, cx);
            assert!(
                shell
                    .record_key(Command::Board, &primary_key("shift-u"), window, cx)
                    .is_ok()
            );
        });
    });
    assert!(!seen(cx, "badge:Y"));
    for (held, key) in [
        (Modifiers::alt(), "Y"),
        (primary, ","),
        (
            Modifiers {
                shift: true,
                ..primary
            },
            "U",
        ),
    ] {
        cx.simulate_modifiers_change(held);
        cx.run_until_parked();
        let badge = format!("badge:{key}");
        assert!(!seen(cx, &badge));
        cx.executor().advance_clock(Duration::from_millis(320));
        cx.run_until_parked();
        assert!(seen(cx, &badge), "{badge}");
        for other in ["Y", ",", "U", "J", "K"] {
            if key != other {
                assert!(!seen(cx, &format!("badge:{other}")));
            }
        }
        cx.simulate_modifiers_change(Modifiers::none());
        assert!(!seen(cx, &badge));
        assert!(composer_focused(&shell, cx));
    }
    assert_eq!(shell.read_with(cx, Shell::composer_text), "");
}

#[test]
fn keycap_and_label_format_both_platforms() {
    use orbist_desktop::keys::{keycap_for_platform, labelled};
    assert_eq!(keycap_for_platform("alt-b", false), "Alt+B");
    assert_eq!(keycap_for_platform("alt-m", false), "Alt+M");
    assert_eq!(keycap_for_platform("alt-b", true), "⌥B");
    assert_eq!(keycap_for_platform("alt-m", true), "⌥M");
    assert_eq!(
        labelled("Abandon recording", &keycap_for_platform("alt-b", false)),
        "Abandon recording, Alt+B"
    );
    assert_eq!(
        labelled("Abandon recording", &keycap_for_platform("alt-b", true)),
        "Abandon recording, ⌥B"
    );
    assert_eq!(
        labelled("Talk", &keycap_for_platform("alt-m", false)),
        "Talk, Alt+M"
    );
    assert_eq!(
        labelled("Talk", &keycap_for_platform("alt-m", true)),
        "Talk, ⌥M"
    );
}

#[test]
fn reserved_keys_are_rejected_and_cleaned_on_load() {
    let mut map = Keymap::default();
    assert_eq!(map.record(Command::Search, "alt-m"), Err(Command::Talk));
    assert_eq!(map.record(Command::Search, "alt-b"), Err(Command::Abandon));
    for digit in 1..=9 {
        let stroke = format!("alt-{digit}");
        assert_eq!(map.record(Command::Search, &stroke), Err(Command::Cards));
    }
    for digit in 1..=4 {
        assert_eq!(
            map.record(Command::Search, &format!("ctrl-{digit}")),
            Err(Command::Cards)
        );
        assert_eq!(
            map.record(Command::Search, &format!("cmd-{digit}")),
            Err(Command::Cards)
        );
    }
    assert_eq!(map.record(Command::Search, "alt-0"), Ok(()));

    let saved = r#"{
        "Search": "alt-m",
        "Board": "alt-b",
        "Cards": "alt-1",
        "Settings": "alt-9",
        "FindTask": "alt-y",
        "Talk": null,
        "Abandon": "alt-z"
    }"#;
    let loaded: Keymap = serde_json::from_str(saved).expect("valid saved keymap");
    assert_eq!(
        loaded.keystroke(Command::Search).as_deref(),
        Some(Command::Search.default_keystroke())
    );
    assert_eq!(
        loaded.keystroke(Command::Board).as_deref(),
        Some(Command::Board.default_keystroke())
    );
    assert_eq!(
        loaded.keystroke(Command::Cards).as_deref(),
        Some(Command::Cards.default_keystroke())
    );
    assert_eq!(
        loaded.keystroke(Command::Settings).as_deref(),
        Some(Command::Settings.default_keystroke())
    );
    assert_eq!(
        loaded.keystroke(Command::FindTask).as_deref(),
        Some("alt-y")
    );
    assert_eq!(
        loaded.keystroke(Command::Talk).as_deref(),
        Some(Command::Talk.default_keystroke())
    );
    assert_eq!(
        loaded.keystroke(Command::Abandon).as_deref(),
        Some(Command::Abandon.default_keystroke())
    );

    let fallback_collision = format!(
        r#"{{"Search":"alt-m","Cards":"{}"}}"#,
        Command::Search.default_keystroke()
    );
    let (cleaned, entries) = Keymap::clean_json(
        &serde_json::from_str(&fallback_collision).expect("valid collision json"),
    );
    assert_eq!(
        cleaned.keystroke(Command::Cards).as_deref(),
        Some(Command::Search.default_keystroke())
    );
    assert_eq!(cleaned.keystroke(Command::Search), None);
    assert!(entries.contains(&Command::Search));

    let duplicate = serde_json::json!({
        "Search": "alt-q",
        "Board": "alt-q",
        "FindTask": "ctrl-1",
    });
    let (dup_clean, dup_entries) = Keymap::clean_json(&duplicate);
    assert_eq!(
        dup_clean.keystroke(Command::Search).as_deref(),
        Some("alt-q")
    );
    assert_eq!(dup_clean.keystroke(Command::Board), None);
    assert_eq!(
        dup_clean.keystroke(Command::FindTask).as_deref(),
        Some(Command::FindTask.default_keystroke())
    );
    assert!(dup_entries.contains(&Command::Board));
    assert!(dup_entries.contains(&Command::FindTask));
}

#[gpui::test]
fn remapped_keys_update_browser_knowledge_viewer_and_reply(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, FixtureWorkspace::sample());
    let main_cap = orbist_desktop::keys::keycap_for("alt-l");
    let open_cap = orbist_desktop::keys::keycap_for("alt-o");
    let save_cap = orbist_desktop::keys::keycap_for("alt-w");
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell
                .record_key(Command::MainMessage, "alt-l", window, cx)
                .expect("free key");
            shell
                .record_key(Command::Open, "alt-o", window, cx)
                .expect("free key");
            shell
                .record_key(Command::Save, "alt-w", window, cx)
                .expect("free key");
            shell.show_stage(Stage::Browser, window, cx);
        });
    });
    cx.simulate_modifiers_change(gpui::Modifiers::alt());
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(320));
    cx.run_until_parked();
    assert!(
        seen(cx, "badge:L"),
        "browser address bar follows MainMessage remap"
    );
    cx.simulate_modifiers_change(gpui::Modifiers::none());
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.show_stage(Stage::Knowledge, window, cx);
        });
    });
    assert_seen(cx, &[&format!("Ask about this, {open_cap}")]);
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.show_stage(Stage::Viewer(0), window, cx);
        });
    });
    assert_seen(cx, &[&format!("Save, {save_cap}")]);
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.show_stage(Stage::Orbit, window, cx);
            shell.open_overlay(Overlay::Cards, window, cx);
        });
    });
    cx.simulate_modifiers_change(gpui::Modifiers::alt());
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(320));
    cx.run_until_parked();
    assert!(seen(cx, "badge:O"), "card reply follows Open remap");
    cx.simulate_modifiers_change(gpui::Modifiers::none());
    let _ = main_cap;
}

#[gpui::test]
fn badges_clear_on_early_release_blur_dispatch_and_reject_ctrl_alt(cx: &mut TestAppContext) {
    use gpui::Modifiers;
    use std::time::Duration;
    let (_shell, cx) = open(cx, FixtureWorkspace::every_state());
    let primary = Modifiers {
        control: !cfg!(target_os = "macos"),
        platform: cfg!(target_os = "macos"),
        ..Modifiers::none()
    };
    let any_badge = |cx: &mut VisualTestContext| {
        common::laid_out(cx)
            .into_iter()
            .any(|(label, _)| label.starts_with("badge:"))
    };

    assert!(!any_badge(cx), "no badge at rest");
    assert!(!seen(cx, "keycap"), "no keycap of any kind at rest");

    cx.simulate_modifiers_change(primary);
    cx.executor().advance_clock(Duration::from_millis(150));
    cx.run_until_parked();
    assert!(!any_badge(cx), "no badge before delay");
    cx.simulate_modifiers_change(Modifiers::none());
    cx.executor().advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
    assert!(!any_badge(cx), "early release must cancel badge timer");

    cx.simulate_modifiers_change(primary);
    cx.executor().advance_clock(Duration::from_millis(320));
    cx.run_until_parked();
    assert!(seen(cx, "badge:K"), "primary hold reveals K");
    cx.deactivate_window();
    cx.run_until_parked();
    assert!(!any_badge(cx), "window blur clears badges");

    cx.update(|window, _| window.activate_window());
    cx.simulate_modifiers_change(primary);
    cx.executor().advance_clock(Duration::from_millis(320));
    cx.run_until_parked();
    assert!(seen(cx, "badge:K"), "reactivated hold reveals K");
    press(cx, &primary_key("k"));
    assert!(!any_badge(cx), "dispatch clears badges");
    press(cx, "escape");

    cx.simulate_modifiers_change(Modifiers {
        control: true,
        alt: true,
        ..Modifiers::none()
    });
    cx.executor().advance_clock(Duration::from_millis(320));
    cx.run_until_parked();
    for key in ["K", "B", "J", "M", ","] {
        assert!(
            !seen(cx, &format!("badge:{key}")),
            "Ctrl+Alt must not match {key}"
        );
    }
}

#[gpui::test]
fn shift_release_keeps_settings_input(cx: &mut TestAppContext) {
    let (_, cx) = open_settings(cx, FixtureWorkspace::sample(), SettingsTab::Keyboard);
    click(cx, "Search keys");
    type_into(cx, "task ");
    cx.simulate_modifiers_change(gpui::Modifiers::shift());
    type_into(cx, "B");
    cx.simulate_modifiers_change(gpui::Modifiers::none());
    type_into(cx, "oard");
    assert_seen(cx, &[&format!("Task board: {}", keycap("b"))]);
    type_into(cx, "QQ");
    assert!(!seen(cx, &format!("Task board: {}", keycap("b"))));
}
