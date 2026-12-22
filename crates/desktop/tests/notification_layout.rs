mod common;

use common::{laid_out, open};
use gpui::{Bounds, Pixels, TestAppContext, VisualTestContext, px, size};
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::flows::Scale;
use orbist_desktop::locale::shown;

type Items = Vec<(String, Bounds<Pixels>)>;

fn find(items: &Items, name: &str) -> Option<Bounds<Pixels>> {
    items.iter().find(|(l, _)| l == name).map(|(_, b)| *b)
}

fn rect(b: Bounds<Pixels>) -> String {
    format!(
        "[{:.0},{:.0} {:.0}x{:.0}]",
        f32::from(b.origin.x),
        f32::from(b.origin.y),
        f32::from(b.size.width),
        f32::from(b.size.height)
    )
}

fn settled(cx: &mut VisualTestContext) -> Items {
    for _ in 0..3 {
        let _ = laid_out(cx);
    }
    laid_out(cx)
}

fn obstacles(
    items: &Items,
    what: &str,
    roomy: bool,
    found: &mut Vec<String>,
) -> Vec<(String, Bounds<Pixels>)> {
    let mut avoid = Vec::new();
    let rail = find(items, "crew-rail");
    for (name, bounds) in [
        ("composer", find(items, "composer")),
        ("right rail", rail),
        ("layers icon", find(items, shown("Batches"))),
    ] {
        match bounds {
            Some(b) => avoid.push((name.to_owned(), b)),
            None => found.push(format!("{what}: {name} not drawn")),
        }
    }
    let pods: Vec<_> = items
        .iter()
        .filter(|_| roomy)
        .filter(|(l, b)| l.contains(", size ") && rail.is_none_or(|r| !r.contains(&b.center())))
        .collect();
    if roomy && pods.is_empty() {
        found.push(format!("{what}: no crew pod drawn"));
    }
    for (label, bounds) in pods {
        avoid.push((format!("pod {label:?}"), *bounds));
    }
    avoid
}

fn problems(
    cx: &mut VisualTestContext,
    what: &str,
    roomy: bool,
    one_line: Option<Pixels>,
) -> (Vec<String>, Option<Pixels>) {
    let items = settled(cx);
    let mut found = Vec::new();
    let Some(stack) = find(&items, "notifications") else {
        found.push(format!("{what}: stack not drawn"));
        return (found, None);
    };
    for (name, bounds) in obstacles(&items, what, roomy, &mut found) {
        if stack.intersects(&bounds) {
            found.push(format!(
                "{what}: notifications {} cover {name} {}",
                rect(stack),
                rect(bounds)
            ));
        }
    }
    let composer = find(&items, "composer").unwrap_or_default();
    let close = shown("Close notification: {message}");
    let close = close.split("{message}").next().unwrap_or_default();
    let closes: Vec<_> = items
        .iter()
        .filter(|(l, b)| l.starts_with(close) && stack.intersects(b))
        .collect();
    for (i, (a, one)) in closes.iter().enumerate() {
        if one.intersect(&stack).intersects(&composer) {
            found.push(format!("{what}: {a:?} covers the composer"));
        }
        for (b, other) in &closes[i + 1..] {
            if one.intersects(other) {
                found.push(format!("{what}: {a:?} overlaps {b:?}"));
            }
        }
    }
    let label = shown("Needs you");
    let chip = find(&items, label);
    match chip {
        None => found.push(format!("{what}: the {label:?} chip is not drawn")),
        Some(chip) => {
            if chip.intersects(&composer) {
                found.push(format!("{what}: the {label:?} chip overlaps the composer"));
            }
            for name in ["placement-advice", "placement-choices"] {
                if find(&items, name).is_none_or(|b| chip.intersects(&b)) {
                    found.push(format!("{what}: the {label:?} chip touches {name}"));
                }
            }
            if let Some(line) = one_line
                && chip.size.height > line + px(1.)
            {
                found.push(format!(
                    "{what}: the {label:?} chip wraps: {} is taller than one line {}",
                    f32::from(chip.size.height),
                    f32::from(line)
                ));
            }
        }
    }
    (found, chip.map(|c| c.size.height))
}

#[gpui::test]
fn notifications_never_cover_the_composer_or_each_other(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx, FixtureWorkspace::every_state());
    cx.update(|_, cx| {
        shell.update(cx, |shell, cx| {
            for n in 0..4 {
                shell.set_notice(Some(format!("Lange Benachrichtigung {n} ").repeat(6)), cx);
            }
        });
    });
    cx.update(|_, cx| {
        shell.update(cx, |shell, cx| {
            let one = "First mate login changed. Existing tasks are kept.";
            shell.set_notice(Some(one.to_owned()), cx);
        });
    });
    cx.simulate_resize(size(px(1280.0), px(800.0)));
    let (mut found, _) = problems(cx, "one notice", true, None);
    common::press(cx, "alt-t");
    for percent in [100, 150] {
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.set_scale(Scale::clamped(percent), window, cx);
            });
        });
        for (w, h) in [(1280.0, 800.0), (640.0, 480.0)] {
            cx.simulate_resize(size(px(w), px(h)));
            let mut one_line = None;
            for code in ["en", "de"] {
                rust_i18n::set_locale(code);
                let (more, height) =
                    problems(cx, &format!("{code} {percent}% {w}x{h}"), false, one_line);
                found.extend(more);
                one_line = one_line.or(height);
            }
        }
    }
    rust_i18n::set_locale("en");
    assert!(found.is_empty(), "{found:#?}");
}
