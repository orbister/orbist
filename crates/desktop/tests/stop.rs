mod common;

use std::{cell::RefCell, rc::Rc};

use common::{assert_seen, click, open_with, overlay, press, primary_key, seen, tab_to};
use gpui::{TestAppContext, VisualTestContext, px, size};
use orbist_desktop::{
    fixture::FixtureWorkspace,
    flows::Scale,
    keys::labelled,
    locale,
    model::{CrewState, FirstMate, Quota, Workspace},
    search::search,
    session::Stage,
    sources::SettingsSources,
};
use orbist_protocol::{StopAllReport, StopOutcomeKind, StopTaskReport};

#[derive(Default)]
struct StopLog {
    single_calls: Vec<(String, Option<String>, bool)>,
    all_calls: usize,
    continues: Vec<String>,
    stop_requested: Vec<String>,
    pending_children: Vec<(String, usize)>,
    all_reply: Option<StopAllReport>,
}

struct StopWorkspace {
    inner: FixtureWorkspace,
    mates: Vec<FirstMate>,
    log: Rc<RefCell<StopLog>>,
}

impl StopWorkspace {
    fn new(inner: FixtureWorkspace, log: Rc<RefCell<StopLog>>) -> Self {
        let mates = inner.first_mates().to_vec();
        Self { inner, mates, log }
    }

    fn idle(log: Rc<RefCell<StopLog>>) -> Self {
        let inner = FixtureWorkspace::sample();
        let mut mates = inner.first_mates().to_vec();
        for mate in &mut mates {
            mate.crew.clear();
        }
        Self { inner, mates, log }
    }

    fn with_state(mut self, task: &str, state: CrewState) -> Self {
        for mate in &mut self.mates {
            for crew in &mut mate.crew {
                if crew.key == task {
                    crew.state = state;
                }
            }
        }
        self
    }
}

impl Workspace for StopWorkspace {
    fn first_mates(&self) -> &[FirstMate] {
        &self.mates
    }

    fn quotas(&self) -> &[Quota] {
        self.inner.quotas()
    }

    fn computer(&self) -> &str {
        self.inner.computer()
    }

    fn needs_first_run(&self) -> bool {
        false
    }

    fn sources(&self) -> &dyn SettingsSources {
        self.inner.sources()
    }

    fn stop_task(&self, task: &str, attempt: Option<&str>, tree: bool) -> Result<bool, String> {
        let mut log = self.log.borrow_mut();
        log.single_calls
            .push((task.to_owned(), attempt.map(str::to_owned), tree));
        log.stop_requested.push(task.to_owned());
        Ok(false)
    }

    fn stop_all(&self) -> Result<StopAllReport, String> {
        let mut log = self.log.borrow_mut();
        log.all_calls += 1;
        Ok(log.all_reply.clone().unwrap_or_default())
    }

    fn task_attempt(&self, _task: &str) -> Option<&str> {
        Some("attempt-1")
    }

    fn task_stop_requested(&self, task: &str) -> bool {
        self.log.borrow().stop_requested.iter().any(|t| t == task)
    }

    fn task_pending_children(&self, task: &str) -> usize {
        self.log
            .borrow()
            .pending_children
            .iter()
            .find(|(t, _)| t == task)
            .map_or(0, |(_, count)| *count)
    }

    fn continue_task(&self, task: &str) -> Result<(), String> {
        self.log.borrow_mut().continues.push(task.to_owned());
        Ok(())
    }
}

fn stop_all_report_two_tasks_with_unreachable() -> StopAllReport {
    StopAllReport {
        tasks: vec![
            StopTaskReport {
                task: "ORB-26".to_owned(),
                attempt: Some("attempt-1".to_owned()),
                device: Some("Studio".to_owned()),
                outcome: StopOutcomeKind::Stopped,
                reason: None,
            },
            StopTaskReport {
                task: "FLD-12".to_owned(),
                attempt: Some("attempt-2".to_owned()),
                device: Some("dark-box".to_owned()),
                outcome: StopOutcomeKind::Failed,
                reason: Some(
                    "Device dark-box is unreachable; stop queued for reconnect".to_owned(),
                ),
            },
        ],
    }
}

fn open_record(
    shell: &gpui::Entity<orbist_desktop::ui::Shell>,
    cx: &mut VisualTestContext,
    key: &str,
) {
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.show_stage(Stage::Record(key.to_owned()), window, cx);
        });
    });
}

fn select_working_crewmate(
    shell: &gpui::Entity<orbist_desktop::ui::Shell>,
    cx: &mut VisualTestContext,
) {
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.activate("orbist", window, cx);
            shell.dismiss(window, cx);
        });
    });
    for _ in 0..8 {
        press(cx, "alt-right");
        if seen(cx, "Stop ORB-26") {
            return;
        }
    }
    assert_seen(cx, &["Stop ORB-26"]);
}

#[gpui::test]
fn every_search_entry_acts_or_is_explicitly_refused(cx: &mut TestAppContext) {
    locale::choose("English");
    let log = Rc::new(RefCell::new(StopLog::default()));
    let (shell, cx) = open_with(
        cx,
        Rc::new(StopWorkspace::new(
            FixtureWorkspace::sample(),
            Rc::clone(&log),
        )),
    );
    cx.simulate_resize(size(px(1440.0), px(900.0)));
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.activate("orbist", window, cx);
        });
    });
    let entries: Vec<_> = search(&FixtureWorkspace::sample(), "orbist", "")
        .into_iter()
        .flat_map(|group| group.entries)
        .collect();
    assert_ne!(entries, [] as [orbist_desktop::search::SearchEntry; 0]);
    for entry in entries {
        if entry.refused.is_some() {
            continue;
        }
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.dismiss(window, cx);
                shell.activate("orbist", window, cx);
            });
        });
        press(cx, &primary_key("k"));
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.search_for(&entry.title, window, cx);
            });
        });
        let before_overlay = overlay(&shell, cx);
        let before_stage = shell.read_with(cx, |shell, _| shell.session().stage().clone());
        let before_active = shell.read_with(cx, |shell, _| shell.session().active().to_owned());
        if entry.title == "Stop all crewmates" {
            click(cx, "Stop all crewmates");
            assert_seen(cx, &["Work so far is kept."]);
            press(cx, "escape");
            continue;
        }
        let label = match &entry.keycap {
            Some(keys) => labelled(&entry.title, keys),
            None => entry.title.clone(),
        };
        click(cx, &label);
        let after_overlay = overlay(&shell, cx);
        let after_stage = shell.read_with(cx, |shell, _| shell.session().stage().clone());
        let after_active = shell.read_with(cx, |shell, _| shell.session().active().to_owned());
        let has_stop_confirm = seen(cx, "Work so far is kept.");
        assert!(
            after_overlay != before_overlay
                || after_stage != before_stage
                || after_active != before_active
                || has_stop_confirm,
            "search entry {:?} was a silent no-op (overlay {before_overlay:?} -> {after_overlay:?}, stage {before_stage:?} -> {after_stage:?}, active {before_active:?} -> {after_active:?}, confirm={has_stop_confirm}, stop_all_btn={})",
            entry.title,
            seen(cx, "Stop all")
        );
        press(cx, "escape");
    }
}

#[gpui::test]
fn stop_from_summary_and_record_shows_stopping_then_stopped(cx: &mut TestAppContext) {
    locale::choose("English");
    let log = Rc::new(RefCell::new(StopLog::default()));
    let (shell, cx) = open_with(
        cx,
        Rc::new(StopWorkspace::new(
            FixtureWorkspace::sample(),
            Rc::clone(&log),
        )),
    );
    select_working_crewmate(&shell, cx);
    assert_seen(cx, &["Stop ORB-26"]);

    tab_to(cx, "Stop ORB-26");
    press(cx, "enter");

    assert_eq!(
        log.borrow().single_calls,
        vec![("ORB-26".to_owned(), Some("attempt-1".to_owned()), false)]
    );
    assert_seen(cx, &["Stop requested · ORB-26"]);

    let next = StopWorkspace::new(FixtureWorkspace::sample(), Rc::clone(&log))
        .with_state("ORB-26", CrewState::Failed);
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.replace_workspace(Rc::new(next), window, cx);
        });
    });
    assert_seen(cx, &["Stopped", "Continue ORB-26"]);

    // Also verify stopping from the task record footer.
    let log2 = Rc::new(RefCell::new(StopLog::default()));
    let (shell2, cx2) = open_with(
        cx,
        Rc::new(StopWorkspace::new(
            FixtureWorkspace::sample(),
            Rc::clone(&log2),
        )),
    );
    open_record(&shell2, cx2, "ORB-26");
    assert_seen(cx2, &["Stop ORB-26"]);
    tab_to(cx2, "Stop ORB-26");
    press(cx2, "enter");
    assert_seen(cx2, &["Stop requested · ORB-26"]);
    let next2 = StopWorkspace::new(FixtureWorkspace::sample(), Rc::clone(&log2))
        .with_state("ORB-26", CrewState::Failed);
    cx2.update(|window, cx| {
        shell2.update(cx, |shell, cx| {
            shell.replace_workspace(Rc::new(next2), window, cx);
        });
    });
    assert_seen(cx2, &["Stopped", "Continue ORB-26"]);
}

#[gpui::test]
fn stop_with_subtasks_asks_once_inline(cx: &mut TestAppContext) {
    locale::choose("English");
    let log = Rc::new(RefCell::new(StopLog {
        pending_children: vec![("ORB-26".to_owned(), 2)],
        ..StopLog::default()
    }));
    let (shell, cx) = open_with(
        cx,
        Rc::new(StopWorkspace::new(
            FixtureWorkspace::sample(),
            Rc::clone(&log),
        )),
    );
    open_record(&shell, cx, "ORB-26");
    click(cx, "Stop ORB-26");
    assert_seen(cx, &["Stop 3 tasks?"]);
    assert_eq!(log.borrow().single_calls.len(), 0);

    click(cx, "Stop 3 tasks");
    assert_eq!(
        log.borrow().single_calls,
        vec![("ORB-26".to_owned(), Some("attempt-1".to_owned()), true)]
    );
}

#[gpui::test]
fn stop_all_from_search_confirms_once_and_reports_partial_failure(cx: &mut TestAppContext) {
    locale::choose("English");
    let log = Rc::new(RefCell::new(StopLog {
        all_reply: Some(stop_all_report_two_tasks_with_unreachable()),
        ..StopLog::default()
    }));
    let (shell, cx) = open_with(
        cx,
        Rc::new(StopWorkspace::new(
            FixtureWorkspace::sample(),
            Rc::clone(&log),
        )),
    );
    press(cx, &primary_key("k"));
    click(cx, "Stop all crewmates");
    assert_seen(cx, &["Stop 3 running tasks across Fieldnotes, Orbist?"]);
    assert_eq!(log.borrow().all_calls, 0);

    click(cx, "Stop all");
    assert_eq!(log.borrow().all_calls, 1);
    assert_seen(
        cx,
        &[
            "Stopped 1 · Could not stop 1",
            "FLD-12 (dark-box): Device dark-box is unreachable; stop queued for reconnect",
        ],
    );
    press(cx, "escape");
    assert!(!seen(cx, "FLD-12 (dark-box)"));
    let _ = shell;
}

#[gpui::test]
fn stop_all_stays_listed_with_nothing_is_running_when_idle(cx: &mut TestAppContext) {
    locale::choose("English");
    let log = Rc::new(RefCell::new(StopLog::default()));
    let (_shell, cx) = open_with(cx, Rc::new(StopWorkspace::idle(log)));
    press(cx, &primary_key("k"));
    assert_seen(cx, &["Stop all crewmates, Nothing is running"]);
}

fn bounds_check(
    cx: &mut VisualTestContext,
    viewport: (f32, f32),
    what: &str,
    labels: &[&str],
) -> Vec<String> {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let slack = px(1.0);
    let view_right = px(viewport.0) + slack;
    let view_bottom = px(viewport.1) + slack;
    let mut found = Vec::new();
    let mut problems = Vec::new();
    for label in labels {
        let selector: &'static str = Box::leak((*label).to_owned().into_boxed_str());
        let Some(bounds) = cx.debug_bounds(selector) else {
            problems.push(format!("{what}: missing bounds for {label:?}"));
            continue;
        };
        if bounds.left() < -slack
            || bounds.top() < -slack
            || bounds.right() > view_right
            || bounds.bottom() > view_bottom
        {
            problems.push(format!("{what}: {label:?} leaves viewport {bounds:?}"));
        }
        found.push((*label, bounds));
    }
    for i in 0..found.len() {
        for j in (i + 1)..found.len() {
            let (la, ba) = found[i];
            let (lb, bb) = found[j];
            let overlaps = ba.left() + slack < bb.right()
                && bb.left() + slack < ba.right()
                && ba.top() + slack < bb.bottom()
                && bb.top() + slack < ba.bottom();
            if overlaps {
                problems.push(format!("{what}: {la:?} overlaps {lb:?}"));
            }
        }
    }
    problems
}

#[gpui::test]
fn stop_ui_stays_contained_at_100_and_150_in_en_de_ar(cx: &mut TestAppContext) {
    let log = Rc::new(RefCell::new(StopLog {
        all_reply: Some(stop_all_report_two_tasks_with_unreachable()),
        ..StopLog::default()
    }));
    let (shell, cx) = open_with(
        cx,
        Rc::new(StopWorkspace::new(
            FixtureWorkspace::sample(),
            Rc::clone(&log),
        )),
    );
    let mut problems = Vec::new();
    for language in ["English", "Deutsch", "العربية"] {
        locale::choose(language);
        let stop_all_entry = locale::shown("Stop all crewmates");
        let stop_all_confirm = locale::shown("Stop all");
        let cancel = locale::shown("Cancel");
        let dismiss = locale::shown("Dismiss");
        let drop_task = locale::shown("Drop task");
        let stop_orb26 = locale::fill(locale::shown("Stop {key}"), &[("key", &"ORB-26")]);
        for scale in [Scale::Percent(100), Scale::Percent(150)] {
            cx.update(|window, cx| {
                shell.update(cx, |shell, cx| {
                    shell.set_scale(scale, window, cx);
                });
            });
            for (width, height) in [(1440.0, 900.0), (1000.0, 700.0)] {
                cx.simulate_resize(size(px(width), px(height)));
                open_record(&shell, cx, "ORB-26");
                problems.extend(bounds_check(
                    cx,
                    (width, height),
                    &format!("record {language} {scale:?} {width}x{height}"),
                    &[drop_task, stop_orb26.as_str()],
                ));
                press(cx, &primary_key("k"));
                click(cx, stop_all_entry);
                problems.extend(bounds_check(
                    cx,
                    (width, height),
                    &format!("stop-all-confirm {language} {scale:?} {width}x{height}"),
                    &[cancel, stop_all_confirm],
                ));
                click(cx, stop_all_confirm);
                problems.extend(bounds_check(
                    cx,
                    (width, height),
                    &format!("stop-all-report {language} {scale:?} {width}x{height}"),
                    &[
                        dismiss,
                        "FLD-12 (dark-box): Device dark-box is unreachable; stop queued for reconnect",
                    ],
                ));
                press(cx, "escape");
            }
        }
    }
    locale::choose("English");
    assert!(problems.is_empty(), "{problems:#?}");
}
