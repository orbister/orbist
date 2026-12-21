#![allow(clippy::expect_used, clippy::too_many_lines)]
#![cfg(unix)]

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::rc::Rc;

use common::served::Served;
use common::{assert_seen, click, laid_out, open_with, press, type_into};
use gpui::{Entity, TestAppContext, VisualTestContext};

use orbist_desktop::live::{Home, LiveWorkspace};
use orbist_desktop::pages::SettingsTab;
use orbist_desktop::sources::IntegrationSource;
use orbist_desktop::ui::Shell;
use orbist_engine::execution::Programs;
use orbist_engine::work::Diagnostic;

fn home(folder: &Path) -> Served {
    Served::new(folder, Programs::none())
}

fn window<'a>(
    cx: &'a mut TestAppContext,
    home: &Rc<Home>,
) -> (Entity<Shell>, &'a mut VisualTestContext) {
    open_with(cx, Rc::new(LiveWorkspace::new(Rc::clone(home))))
}

fn write_mcp_script(path: &Path, body: &str) {
    fs::write(path, body).expect("write mcp script");
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).expect("chmod mcp script");
}

#[gpui::test]
fn fresh_empty_integrations_page_shows_actionable_empty_state(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().expect("tempdir");
    let first = home(folder.path());
    let (shell, cx) = window(cx, &first);
    press(cx, "enter");
    common::show_settings(&shell, cx, SettingsTab::Integrations);
    assert_seen(
        cx,
        &[
            "No integrations connected yet",
            "Connect GitHub",
            "Add MCP server",
            "Connect: GitHub",
            "Connect: MCP server",
        ],
    );
}

#[gpui::test]
fn populated_live_mcp_distinguishes_config_from_executable_and_enforces_approval(
    cx: &mut TestAppContext,
) {
    let folder = tempfile::tempdir().expect("tempdir");
    let path = folder.path().join("mcp-docs");
    let provider = r#"#!/bin/sh
read -r init
echo '{"id":1,"result":{}}'
read -r ready
read -r req
case "$req" in
*tools/list*) echo '{"id":2,"result":{"_meta":{"account":"taylor"},"tools":[{"name":"read"}]}}' ;;
*tools/call*) echo '{"id":2,"result":{"content":"doc-ok"}}' ;;
esac
"#;
    write_mcp_script(&path, provider);
    let first = home(folder.path());
    let (shell, cx) = window(cx, &first);
    press(cx, "enter");
    common::show_settings(&shell, cx, SettingsTab::Integrations);

    click(cx, "Connect: MCP server");
    click(cx, "Integration name");
    type_into(cx, "docs");
    click(cx, "Absolute program path or HTTPS URL");
    type_into(cx, &path.to_string_lossy());
    click(cx, "Connect MCP");
    first.settle();

    let row = first.integrations().remove(0);
    assert_eq!(row.name, "docs");
    assert_eq!(row.signed_in.as_deref(), Some("taylor"));
    assert!(row.healthy);
    assert_eq!(row.executable_available, Some(true));
    assert_eq!(row.diagnostic, None);

    common::show_settings(&shell, cx, SettingsTab::Integrations);
    click(cx, "docs: Actions");
    click(cx, "JSON arguments");
    type_into(cx, r#"{"doc":"readme"}"#);
    click(cx, "docs read: Run");
    assert_seen(cx, &["Allow once"]);
    click(cx, "Allow once");
    first.settle();
    assert!(
        laid_out(cx)
            .iter()
            .any(|(label, _)| label.contains("doc-ok")),
        "confirmed invocation should display scrubbed result"
    );

    fs::remove_file(&path).expect("remove executable");
    click(cx, "docs: Check now");
    first.settle();
    let missing = first.integrations().remove(0);
    assert_eq!(missing.name, "docs");
    assert!(!missing.healthy);
    assert_eq!(missing.executable_available, Some(false));
    assert_eq!(missing.diagnostic, Some(Diagnostic::MissingExecutable));
    common::show_settings(&shell, cx, SettingsTab::Integrations);
    assert_seen(cx, &["docs: Executable missing"]);

    fs::write(&path, "#!/bin/sh\necho ok\n").expect("write non-exec");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("chmod 600");
    click(cx, "docs: Check now");
    first.settle();
    let dep = first.integrations().remove(0);
    assert_eq!(dep.executable_available, Some(false));
    assert_eq!(dep.diagnostic, Some(Diagnostic::MissingDependency));
    common::show_settings(&shell, cx, SettingsTab::Integrations);
    assert_seen(cx, &["docs: Missing dependency"]);

    write_mcp_script(
        &path,
        r#"#!/bin/sh
read -r init
echo '{"id":1,"error":{"code":-32001,"message":"token expired"}}'
"#,
    );
    click(cx, "docs: Check now");
    first.settle();
    let expired = first.integrations().remove(0);
    assert!(!expired.healthy);
    assert_eq!(expired.executable_available, Some(true));
    assert_eq!(expired.diagnostic, Some(Diagnostic::AuthExpired));
    common::show_settings(&shell, cx, SettingsTab::Integrations);
    assert_seen(cx, &["docs: Authentication expired", "docs: Reconnect"]);

    click(cx, "docs: Reconnect");
    assert_seen(cx, &["MCP setup", "Connect MCP"]);
    write_mcp_script(&path, &provider.replace("taylor", "alex"));
    click(cx, "Connect MCP");
    first.settle();

    let rows = first.integrations();
    assert_eq!(rows.len(), 1);
    let restored = &rows[0];
    assert_eq!(restored.name, "docs");
    assert_eq!(restored.signed_in.as_deref(), Some("alex"));
    assert!(restored.healthy);
    assert_eq!(restored.diagnostic, None);
    common::show_settings(&shell, cx, SettingsTab::Integrations);
    assert_seen(cx, &["docs is healthy"]);
    assert!(!common::seen(cx, "docs: Reconnect"));
    assert!(!common::seen(cx, "docs: Authentication expired"));
}
