#![allow(dead_code, clippy::expect_used)]

#[cfg(unix)]
pub mod served;

use std::rc::Rc;

use gpui::{Entity, TestAppContext, VisualTestContext};
use orbist_desktop::card::{Card, Chip, Fact, primary};
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::model::Workspace;
use orbist_desktop::pages::SettingsTab;
use orbist_desktop::session::Overlay;
use orbist_desktop::ui::{self, Motion, Shell};

pub fn open_with(
    cx: &mut TestAppContext,
    workspace: Rc<dyn Workspace>,
) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.update(ui::init);
    let (shell, cx) =
        cx.add_window_view(|window, cx| Shell::new(workspace, Motion::Frozen(0.0), window, cx));
    cx.update(|window, cx| {
        window.activate_window();
        shell.update(cx, |shell, cx| shell.sync_focus(window, cx));
    });
    cx.run_until_parked();
    (shell, cx)
}

pub fn open(
    cx: &mut TestAppContext,
    workspace: FixtureWorkspace,
) -> (Entity<Shell>, &mut VisualTestContext) {
    open_with(cx, Rc::new(workspace))
}

pub fn open_cards(
    cx: &mut TestAppContext,
    cards: Vec<Card>,
) -> (Entity<Shell>, &mut VisualTestContext) {
    let (shell, cx) = open(cx, FixtureWorkspace::with_cards(cards));
    press(cx, &primary_key("j"));
    (shell, cx)
}

pub fn open_rows<'a>(
    cx: &'a mut TestAppContext,
    title: &str,
    rows: Vec<Fact>,
) -> (Entity<Shell>, &'a mut VisualTestContext) {
    let card = Card::new("rows", Chip::Note, title, "fixture")
        .rows(title, rows)
        .action(primary("Got it"));
    open_cards(cx, vec![card])
}

pub fn primary_key(keys: &str) -> String {
    orbist_desktop::keys::primary_keystroke(keys)
}

pub fn keycap(keys: &str) -> String {
    orbist_desktop::keys::keycap_for(&primary_key(keys))
}

pub fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

pub fn seen(cx: &mut VisualTestContext, label: &str) -> bool {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let label: &'static str = Box::leak(label.to_owned().into_boxed_str());
    cx.debug_bounds(label).is_some()
}

#[track_caller]
pub fn assert_seen(cx: &mut VisualTestContext, labels: &[&str]) {
    for label in labels {
        assert!(seen(cx, label), "missing {label:?}");
    }
}

pub fn bounds_of(
    items: &[(String, gpui::Bounds<gpui::Pixels>)],
    selector: &str,
) -> gpui::Bounds<gpui::Pixels> {
    let bounds = items
        .iter()
        .find(|(label, _)| label == selector)
        .map(|(_, bounds)| *bounds);
    assert!(bounds.is_some(), "missing laid-out element {selector:?}");
    bounds.unwrap_or_default()
}

#[track_caller]
pub fn assert_spoken(cx: &mut VisualTestContext, facts: &[Fact]) {
    for fact in facts {
        let line = fact.spoken();
        assert!(seen(cx, &line), "missing {line:?}");
    }
}

pub fn overlay(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<Overlay> {
    shell.read_with(cx, |shell, _| shell.session().overlay().cloned())
}

pub fn composer_focused(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| shell.read(cx).composer_is_focused(window, cx))
}

pub fn type_into(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    cx.run_until_parked();
}

#[track_caller]
pub fn center_of(cx: &mut VisualTestContext, label: &str) -> gpui::Point<gpui::Pixels> {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let label: &'static str = Box::leak(label.to_owned().into_boxed_str());
    let bounds = cx.debug_bounds(label);
    assert!(bounds.is_some(), "missing {label:?}");
    bounds.map_or_else(gpui::Point::default, |bounds| bounds.center())
}

pub fn open_settings(
    cx: &mut TestAppContext,
    workspace: FixtureWorkspace,
    tab: SettingsTab,
) -> (Entity<Shell>, &mut VisualTestContext) {
    let (shell, cx) = open(cx, workspace);
    show_settings(&shell, cx, tab);
    cx.simulate_resize(gpui::size(gpui::px(1440.0), gpui::px(2400.0)));
    (shell, cx)
}

pub fn show_settings(shell: &Entity<Shell>, cx: &mut VisualTestContext, tab: SettingsTab) {
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| shell.show_settings(tab, window, cx));
    });
    cx.run_until_parked();
}

#[track_caller]
pub fn click(cx: &mut VisualTestContext, label: &str) {
    let mut at = center_of(cx, label);
    let height = cx.update(|window, _| window.viewport_size().height);
    if at.y >= height && cx.debug_bounds("settings-column").is_some() {
        let middle = height / 2.0;
        cx.simulate_event(gpui::ScrollEvent {
            position: gpui::point(at.x, middle),
            delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.0), middle - at.y)),
            modifiers: gpui::Modifiers::default(),
            touch_phase: gpui::TouchPhase::Moved,
            source: gpui::ScrollSource::Pointer,
        });
        cx.run_until_parked();
        at = center_of(cx, label);
        assert!(at.y < height, "{label} is below the Settings viewport");
    }
    cx.simulate_click(at, gpui::Modifiers::default());
    cx.run_until_parked();
}

pub fn a11y_tree(cx: &mut VisualTestContext) -> serde_json::Value {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let tree = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("accessibility tree");
    serde_json::from_str(&tree).expect("valid tree")
}

pub fn count_labelled(cx: &mut VisualTestContext, label: &str) -> usize {
    let tree = a11y_tree(cx);
    tree["nodes"].as_object().map_or(0, |nodes| {
        nodes
            .values()
            .filter(|node| node["aria"]["label"].as_str() == Some(label))
            .count()
    })
}

pub fn focused_node(cx: &mut VisualTestContext) -> Option<(String, String)> {
    let tree = a11y_tree(cx);
    let id = tree["gpui_focus"].as_str()?;
    let label = tree["nodes"][id]["aria"]["label"].as_str()?;
    Some((id.to_owned(), label.to_owned()))
}

pub fn tab_to(cx: &mut VisualTestContext, wanted: &str) {
    cx.simulate_accessibility_activation();
    let reached = (0..160).any(|_| {
        press(cx, "tab");
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let tree = cx
            .update(|window, _| window.debug_a11y_tree_json())
            .expect("accessibility tree");
        let tree: serde_json::Value = serde_json::from_str(&tree).expect("valid tree");
        let label = tree["gpui_focus"]
            .as_str()
            .and_then(|id| tree["nodes"][id]["aria"]["label"].as_str());
        label == Some(wanted)
    });
    assert!(reached, "{wanted:?} must be reachable by keyboard");
}

pub const MINIMUM_WINDOW: (f32, f32) = (640.0, 480.0);

pub fn laid_out(cx: &mut VisualTestContext) -> Vec<(String, gpui::Bounds<gpui::Pixels>)> {
    orbist_desktop::ui::probe::record();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let mut labels = orbist_desktop::ui::probe::take();
    labels.sort();
    labels.dedup();
    let mut found: Vec<_> = labels
        .into_iter()
        .filter_map(|label| {
            let selector: &'static str = Box::leak(label.clone().into_boxed_str());
            cx.debug_bounds(selector).map(|bounds| (label, bounds))
        })
        .collect();
    found.extend(
        cx.debug_bounds("settings-column")
            .map(|bounds| ("settings-column".to_owned(), bounds)),
    );
    found
}

pub fn text_escaping(
    items: &[(String, gpui::Bounds<gpui::Pixels>)],
    controls: &[(String, gpui::Bounds<gpui::Pixels>)],
) -> Vec<String> {
    let slack = gpui::px(1.0);
    let area = |bounds: &gpui::Bounds<gpui::Pixels>| {
        f32::from(bounds.size.width) * f32::from(bounds.size.height)
    };
    let mut problems = Vec::new();
    for (label, bounds) in items {
        if !label.starts_with("text:") || bounds.size.width <= gpui::px(0.0) {
            continue;
        }
        let nearest = controls
            .iter()
            .filter(|(_, ctrl)| ctrl.contains(&bounds.origin))
            .min_by(|(_, one), (_, other)| area(one).total_cmp(&area(other)));
        if let Some((name, ctrl)) = nearest
            && (bounds.right() > ctrl.right() + slack || bounds.left() < ctrl.left() - slack)
        {
            problems.push(format!("{label:?} overflows control {name:?}"));
        }
    }
    problems
}

pub fn escaping(
    items: &[(String, gpui::Bounds<gpui::Pixels>)],
    column: gpui::Bounds<gpui::Pixels>,
) -> Vec<String> {
    let slack = gpui::px(1.0);
    let cards: Vec<_> = items
        .iter()
        .filter(|(label, _)| label.starts_with("card-"))
        .collect();
    let area = |bounds: &gpui::Bounds<gpui::Pixels>| {
        f32::from(bounds.size.width) * f32::from(bounds.size.height)
    };
    let mut problems = Vec::new();
    for (label, bounds) in items {
        let inside_column = bounds.origin.x >= column.left() - slack
            && bounds.origin.x < column.right()
            && bounds.origin.y >= column.top() - slack;
        if label.starts_with("card-")
            || label == "settings-column"
            || bounds.size.width <= gpui::px(0.0)
            || !inside_column
        {
            continue;
        }
        if bounds.right() > column.right() + slack {
            problems.push(format!("{label:?} leaves the column"));
        }
        let nearest = cards
            .iter()
            .filter(|(_, card)| card.contains(&bounds.origin))
            .min_by(|(_, one), (_, other)| area(one).total_cmp(&area(other)));
        if let Some((name, card)) = nearest
            && (bounds.right() > card.right() + slack || bounds.left() < card.left() - slack)
        {
            problems.push(format!("{label:?} leaves {name}"));
        } else if let Some((name, card)) = nearest
            && label.starts_with("text:")
            && bounds.left() < card.left() + gpui::px(6.0)
        {
            problems.push(format!("{label:?} touches the edge of {name}"));
        }
    }
    problems
}

pub fn containment_problems(cx: &mut VisualTestContext, what: &str) -> Vec<String> {
    let items = laid_out(cx);
    let column = items
        .iter()
        .find(|(label, _)| label == "settings-column")
        .map(|(_, bounds)| *bounds);
    let Some(column) = column else {
        return vec![format!("{what}: the settings column was not drawn")];
    };
    let inside = items
        .iter()
        .filter(|(_, bounds)| column.contains(&bounds.origin))
        .count();
    if inside < 4 {
        return vec![format!("{what}: only {inside} elements inside the column")];
    }
    escaping(&items, column)
        .into_iter()
        .map(|problem| format!("{what}: {problem}"))
        .collect()
}

pub fn repeated_glyphs(items: &[(String, gpui::Bounds<gpui::Pixels>)]) -> Vec<String> {
    let area = |bounds: &gpui::Bounds<gpui::Pixels>| {
        f32::from(bounds.size.width) * f32::from(bounds.size.height)
    };
    let cards: Vec<_> = items
        .iter()
        .filter(|(label, _)| label.starts_with("card-"))
        .collect();
    let mut seen_in: std::collections::BTreeMap<(String, String), usize> =
        std::collections::BTreeMap::new();
    for (label, bounds) in items {
        let Some(name) = label
            .strip_prefix("glyph:")
            .and_then(|rest| rest.split('#').next())
        else {
            continue;
        };
        let nearest = cards
            .iter()
            .filter(|(_, card)| card.contains(&bounds.origin))
            .min_by(|(_, one), (_, other)| area(one).total_cmp(&area(other)));
        if let Some((card, _)) = nearest {
            *seen_in
                .entry(((*card).clone(), name.to_owned()))
                .or_default() += 1;
        }
    }
    seen_in
        .into_iter()
        .filter(|(_, count)| *count > 1)
        .map(|((card, name), count)| format!("{name} appears {count} times in {card}"))
        .collect()
}

static LOCALE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub struct LocaleGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
    previous: String,
}

impl LocaleGuard {
    pub fn choose(language: &str) -> Self {
        let lock = LOCALE_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let previous = rust_i18n::locale().to_string();
        orbist_desktop::locale::choose(language);
        Self {
            _lock: lock,
            previous,
        }
    }

    pub fn set(&mut self, language: &str) {
        orbist_desktop::locale::choose(language);
    }
}

impl Drop for LocaleGuard {
    fn drop(&mut self) {
        rust_i18n::set_locale(&self.previous);
    }
}
