mod common;

use common::{laid_out, open};
use gpui::{TestAppContext, px, size};
use orbist_desktop::fixture::FixtureWorkspace;
use orbist_desktop::flows::Scale;

fn problems(cx: &mut gpui::VisualTestContext, what: &str) -> Vec<String> {
    let _ = laid_out(cx);
    let items = laid_out(cx);
    let find = |name: &str| items.iter().find(|(l, _)| l == name).map(|(_, b)| *b);
    let (Some(stack), Some(composer)) = (find("notifications"), find("composer")) else {
        return vec![format!("{what}: stack or composer not drawn")];
    };
    let mut found = Vec::new();
    cx.update(|_, cx| {
        shell.update(cx, |shell, cx| {
            for n in 0..4 {
                shell.set_notice(Some(format!("Lange Benachrichtigung {n} ").repeat(6)), cx);
            }
        });
    });
    common::press(cx, "alt-t");
    for code in ["en", "de"] {
        rust_i18n::set_locale(code);
        for percent in [100, 150] {
            cx.update(|window, cx| {
                shell.update(cx, |shell, cx| {
                    shell.set_scale(Scale::clamped(percent), window, cx);
                });
            });
            for (w, h) in [(1280.0, 800.0), (640.0, 480.0)] {
                cx.simulate_resize(size(px(w), px(h)));
                found.extend(problems(cx, &format!("{code} {percent}% {w}x{h}")));
            }
        }
    }
    rust_i18n::set_locale("en");
    assert!(found.is_empty(), "{found:#?}");
}
