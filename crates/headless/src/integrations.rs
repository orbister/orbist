use anyhow::{Context, Result, ensure};
use orbist_domain::recovery::EffectOutcome;
use orbist_engine::{
    desktop,
    execution::{self, ExternalService, McpTransportError, Scrubber},
    work::{self, Diagnostic, Integration, Reachable},
};
use orbist_fleet::Coordinator;
use orbist_policy::{Lifetime, Operation, Permission, Review};
use orbist_protocol::control::{SettingKey, SettingValue};
use orbist_store::Store;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    thread::JoinHandle,
    time::Duration,
};

const TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProbeError {
    MissingExecutable,
    MissingDependency,
    AuthExpired,
    Unreachable,
}

impl ProbeError {
    const fn diagnostic(self) -> Diagnostic {
        orbist_trace::skip!("Pure error-to-diagnostic classification");
        match self {
            Self::MissingExecutable => Diagnostic::MissingExecutable,
            Self::MissingDependency => Diagnostic::MissingDependency,
            Self::AuthExpired => Diagnostic::AuthExpired,
            Self::Unreachable => Diagnostic::Unreachable,
        }
    }

    const fn message(self) -> &'static str {
        orbist_trace::skip!("Static secret-free error message");
        match self {
            Self::MissingExecutable => "Executable missing on this computer",
            Self::MissingDependency => "Missing dependency or executable permission",
            Self::AuthExpired => "Authentication expired — reconnect this integration",
            Self::Unreachable => "MCP discovery failed",
        }
    }
}

fn unauthorized_status(code: i64) -> bool {
    orbist_trace::skip!("Classifies only the numeric response code");
    matches!(code, 401 | 403)
}

#[cfg(kani)]
#[kani::proof]
fn only_authentication_status_codes() {
    orbist_trace::skip!("Bounded proof over response codes");
    let code: u16 = kani::any();
    assert_eq!(
        unauthorized_status(i64::from(code)),
        code == 401 || code == 403
    );
}

fn is_auth_error(error: &Value) -> bool {
    orbist_trace::skip!("Inspect JSON-RPC error code and reason without logging payloads");
    let code_auth = error
        .get("code")
        .and_then(Value::as_i64)
        .is_some_and(unauthorized_status);
    let data_auth = error
        .get("data")
        .and_then(|d| d.get("reason"))
        .and_then(Value::as_str)
        .is_some_and(|reason| {
            matches!(
                reason,
                "auth_expired" | "unauthorized" | "invalid_token" | "expired_token"
            )
        });
    let message_auth = error
        .get("message")
        .and_then(Value::as_str)
        .is_some_and(|msg| {
            let lower = msg.to_ascii_lowercase();
            lower.contains("unauthorized")
                || lower.contains("auth expired")
                || lower.contains("token expired")
                || lower.contains("authentication expired")
                || lower.contains("invalid token")
                || lower.contains("re-authenticate")
        });
    code_auth || data_auth || message_auth
}

fn http(url: &str, method: &str, params: &Value) -> Result<Value, ProbeError> {
    orbist_trace::skip!("MCP session IDs and payloads are confidential");
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .max_redirects(0)
        .build()
        .into();
    let post = |session: Option<&str>, body: Value| {
        let mut request = agent
            .post(url)
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", "2025-11-25");
        if let Some(session) = session {
            request = request.header("Mcp-Session-Id", session);
        }
        match request.send(body.to_string().as_bytes()) {
            Ok(response) => Ok(response),
            Err(ureq::Error::StatusCode(code)) if unauthorized_status(i64::from(code)) => {
                Err(ProbeError::AuthExpired)
            }
            Err(_) => Err(ProbeError::Unreachable),
        }
    };
    let mut response = post(
        None,
        json!({"jsonrpc":"2.0","method":"initialize","id":1,"params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"orbist","version":env!("CARGO_PKG_VERSION")}}}),
    )?;
    let session = response
        .headers()
        .get("Mcp-Session-Id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let init: Value = serde_json::from_slice(
        &response
            .body_mut()
            .with_config()
            .limit(1 << 20)
            .read_to_vec()
            .map_err(|_| ProbeError::Unreachable)?,
    )
    .map_err(|_| ProbeError::Unreachable)?;
    if let Some(err) = init.get("error") {
        return Err(if is_auth_error(err) {
            ProbeError::AuthExpired
        } else {
            ProbeError::Unreachable
        });
    }
    if init.get("result").is_none() {
        return Err(ProbeError::Unreachable);
    }
    post(
        session.as_deref(),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    )?;
    let mut reply = post(
        session.as_deref(),
        json!({"jsonrpc":"2.0","method":method,"id":2,"params":params}),
    )?;
    serde_json::from_slice(
        &reply
            .body_mut()
            .with_config()
            .limit(1 << 20)
            .read_to_vec()
            .map_err(|_| ProbeError::Unreachable)?,
    )
    .map_err(|_| ProbeError::Unreachable)
}

fn request_checked(
    endpoint: &Integration,
    method: &str,
    params: &Value,
) -> Result<Value, ProbeError> {
    orbist_trace::skip!("The caller records health or effect outcome without private server data");
    let reply = match (&endpoint.command, &endpoint.url) {
        (Some(path), None) => {
            execution::mcp_request_checked(Path::new(path), &[], method, params, TIMEOUT).map_err(
                |err| match err {
                    McpTransportError::MissingExecutable => ProbeError::MissingExecutable,
                    McpTransportError::MissingDependency => ProbeError::MissingDependency,
                    McpTransportError::Unreachable => ProbeError::Unreachable,
                },
            )?
        }
        (None, Some(url)) => http(url, method, params)?,
        _ => return Err(ProbeError::Unreachable),
    };
    if let Some(err) = reply.get("error") {
        return Err(if is_auth_error(err) {
            ProbeError::AuthExpired
        } else {
            ProbeError::Unreachable
        });
    }
    reply.get("result").cloned().ok_or(ProbeError::Unreachable)
}

fn pin(data: &Path, integration: &Integration) -> PathBuf {
    use sha2::{Digest, Sha256};
    orbist_trace::skip!("Local authorization key contains only a digest");
    let key = json!([integration.name, integration.command, integration.url]).to_string();
    let hex = Sha256::digest(key)
        .iter()
        .fold(String::new(), |mut out, byte| {
            out.push(char::from(b"0123456789abcdef"[usize::from(byte >> 4)]));
            out.push(char::from(b"0123456789abcdef"[usize::from(byte & 15)]));
            out
        });
    data.join("mcp").join(hex)
}

fn sanitize_account(raw: &str) -> Option<String> {
    orbist_trace::skip!("Ensure account label is non-empty, printable, and secret-free");
    if raw.is_empty() || raw.len() > 128 || raw.contains(char::is_control) {
        return None;
    }
    let scrubbed = Scrubber::machine_text(raw);
    if scrubbed != raw {
        return None;
    }
    Some(scrubbed)
}

fn scrub_json(value: &Value) -> Value {
    orbist_trace::skip!("Scrub JSON keys and known/pattern secrets before publication");
    let scrubbed = Scrubber::new([])
        .map(|s| s.value(value).value().clone())
        .unwrap_or(Value::Null);
    scrub_strings(scrubbed)
}

fn scrub_strings(value: Value) -> Value {
    orbist_trace::skip!("Recursively apply machine_text redaction to all JSON strings");
    match value {
        Value::String(text) => Value::String(Scrubber::machine_text(&text)),
        Value::Array(items) => Value::Array(items.into_iter().map(scrub_strings).collect()),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| (Scrubber::machine_text(&k), scrub_strings(v)))
                .collect(),
        ),
        other => other,
    }
}

fn discover_checked(
    integration: &Integration,
) -> Result<(Vec<String>, Option<String>), ProbeError> {
    orbist_trace::skip!("Only validated tool names and public account labels enter the inventory");
    let result = request_checked(integration, "tools/list", &json!({}))?;
    let actions = result["tools"]
        .as_array()
        .ok_or(ProbeError::Unreachable)?
        .iter()
        .take(256)
        .filter_map(|tool| tool["name"].as_str())
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 128
                && Scrubber::machine_text(s) == *s
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })
        .map(str::to_owned)
        .collect();
    let account = result["_meta"]["account"]
        .as_str()
        .and_then(sanitize_account);
    Ok((actions, account))
}

struct Adapter<'a> {
    endpoint: &'a Integration,
    ready: bool,
    params: Value,
}

impl Reachable for Adapter<'_> {
    fn reachable(&self) -> bool {
        orbist_trace::skip!("Cached result from this request's discovery handshake");
        self.ready
    }
}

impl ExternalService for Adapter<'_> {
    fn invoke(&mut self, _effect: &str, _operation: &str) -> Option<String> {
        orbist_trace::skip!("Effect journal records completion without tracing MCP content");
        let result = request_checked(self.endpoint, "tools/call", &self.params).ok()?;
        Some(scrub_json(&result).to_string())
    }
    fn reconcile(&mut self, _effect: &str) -> (EffectOutcome, Option<String>) {
        orbist_trace::skip!("MCP offers no general reconciliation operation");
        (EffectOutcome::Uncertain, None)
    }
}

fn require_mcp(home: &Coordinator) -> Result<()> {
    orbist_trace::skip!("Read the applied coordinator policy before contacting an integration");
    let settings = home.device_settings(&home.identity().node_key)?;
    ensure!(
        settings.installed.get(&SettingKey::Mcp) != Some(&SettingValue::Disabled),
        "MCP disabled on this computer"
    );
    Ok(())
}

pub(crate) fn configure(
    home: &mut Coordinator,
    data: &Path,
    name: String,
    endpoint: String,
) -> Result<()> {
    orbist_trace::skip!("The engine records configuration and discovery outcome");
    ensure!(
        !name.is_empty()
            && name.len() <= 64
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)),
        "Choose a short integration name without spaces"
    );
    require_mcp(home)?;
    let mut service = Integration {
        name,
        external: true,
        ..Integration::default()
    };
    if Path::new(&endpoint).is_absolute() {
        ensure!(Path::new(&endpoint).is_file(), "Choose an executable file");
        service.command = Some(endpoint);
    } else {
        let uri = endpoint
            .parse::<ureq::http::Uri>()
            .map_err(|_| anyhow::anyhow!("Use HTTPS or a loopback server without credentials"))?;
        ensure!(
            uri.host().is_some()
                && (uri.scheme_str() == Some("https")
                    || (uri.scheme_str() == Some("http")
                        && matches!(uri.host(), Some("127.0.0.1" | "localhost" | "[::1]"))))
                && !endpoint.contains(['@', '?', '#']),
            "Use HTTPS or a loopback server without credentials"
        );
        service.url = Some(endpoint);
    }
    (service.actions, service.account) =
        discover_checked(&service).map_err(|err| anyhow::anyhow!(err.message()))?;
    std::fs::create_dir_all(data.join("mcp"))?;
    std::fs::write(pin(data, &service), [])?;
    work::configure_integration(home, &service)?;
    work::record_integration_status(
        home,
        &service.name,
        work::Health::Ready,
        None,
        service.account.clone(),
        crate::view::millis(),
    )?;
    Ok(())
}

fn lookup(home: &Coordinator, name: &str) -> Result<desktop::Listed> {
    orbist_trace::skip!("The caller records the check or invocation");
    desktop::integrations(home)?
        .into_iter()
        .find(|s| s.integration.name == name)
        .context("Unknown integration")
}

fn probe_saved(saved: &desktop::Listed, data: &Path) -> Result<Option<String>, Diagnostic> {
    orbist_trace::skip!("Only authorized services can be probed");
    let endpoint = &saved.integration;
    if !saved.enabled || !pin(data, endpoint).is_file() {
        return Err(Diagnostic::NeedsAuthorization);
    }
    let (_, account) = discover_checked(endpoint).map_err(ProbeError::diagnostic)?;
    if account != endpoint.account {
        return Err(Diagnostic::AuthExpired);
    }
    Ok(account)
}

pub(crate) fn check(home: &mut Coordinator, data: &Path, name: &str) -> Result<()> {
    orbist_trace::skip!("The engine records health and time after the handshake");
    require_mcp(home)?;
    let saved = lookup(home, name)?;
    let found = probe_saved(&saved, data);
    let health = if !saved.enabled {
        work::Health::Disabled
    } else if found.is_ok() {
        work::Health::Ready
    } else {
        work::Health::Unreachable
    };
    work::record_integration_status(
        home,
        name,
        health,
        found.as_ref().err().copied(),
        found.ok(),
        crate::view::millis(),
    )?;
    Ok(())
}

pub(crate) fn invoke(
    home: &Coordinator,
    data: &Path,
    name: &str,
    action: &str,
    arguments: &Value,
    confirmed: bool,
) -> Result<Value> {
    orbist_trace::skip!("Only the committed effect ID and outcome are traced");
    require_mcp(home)?;
    let saved = lookup(home, name)?;
    ensure!(
        saved.enabled
            && !saved.disabled_actions.contains(action)
            && saved.integration.actions.iter().any(|a| a == action),
        "Action disabled"
    );
    let ask = saved.ask.get(action).copied().unwrap_or(true);
    ensure!(!ask || confirmed, "Confirm this action");
    ensure!(
        arguments.is_object() && pin(data, &saved.integration).is_file(),
        "Configure this integration on the coordinator"
    );
    let mut ledger = Store::open(&data.join("integration-effects.redb"))?;
    let mut nonce = [0; 16];
    getrandom::fill(&mut nonce).map_err(|_| anyhow::anyhow!("Cannot allocate effect ID"))?;
    let effect = base16ct::lower::encode_string(&nonce);
    let key = format!("{name}.{action}");
    execution::permit(
        &mut ledger,
        &key,
        if ask {
            Permission::Ask
        } else {
            Permission::Allow
        },
    )?;
    let operation = Operation {
        actor: "local".into(),
        project: "global".into(),
        task: "settings".into(),
        attempt: "1".into(),
        step: effect.clone(),
        pin: home.identity().node_key.0.clone(),
        selection: name.into(),
        policy_revision: execution::policy_revision(&ledger, &key)?,
        action: key,
        command_revision: 1,
        inputs: BTreeMap::from([("arguments".into(), arguments.to_string())]),
        data_version: "1".into(),
        scope: effect.clone(),
        destination: name.into(),
        config_revision: 1,
        secrets: BTreeMap::new(),
    };
    if ask {
        let grant = Review::of(operation.clone())
            .approve(&operation, Lifetime::Once)
            .map_err(|_| anyhow::anyhow!("Action changed"))?;
        execution::approve(&mut ledger, &effect, &grant)?;
    }
    let req = execution::Request {
        effect: &effect,
        operation: &operation,
        peer: home.identity(),
        now: crate::view::millis(),
    };
    let mut adapter = Adapter {
        endpoint: &saved.integration,
        ready: discover_checked(&saved.integration).is_ok_and(|(tools, account)| {
            tools.iter().any(|t| t == action) && account == saved.integration.account
        }),
        params: json!({"name":action,"arguments":arguments}),
    };
    let output =
        work::invoke_integration(home, &mut ledger, &Scrubber::new([])?, &mut adapter, &req)?;
    Ok(serde_json::from_str(&output)?)
}

type ProbeResult = (desktop::Listed, Option<Diagnostic>);

#[derive(Default)]
pub(crate) struct Probes(Option<JoinHandle<Vec<ProbeResult>>>);

impl Probes {
    pub(crate) fn start(&mut self, home: &Coordinator, data: &Path) {
        orbist_trace::skip!("Schedule network and process checks off the coordinator loop");
        if require_mcp(home).is_err() {
            return;
        }
        let Ok(rows) = desktop::integrations(home) else {
            return;
        };
        if self.0.is_some() || rows.is_empty() {
            return;
        }
        let data = data.to_owned();
        self.0 = Some(std::thread::spawn(move || {
            rows.into_iter()
                .map(|row| {
                    let diagnostic = probe_saved(&row, &data).err();
                    (row, diagnostic)
                })
                .collect()
        }));
    }
    pub(crate) fn finish(&mut self, home: &mut Coordinator) {
        if !self.0.as_ref().is_some_and(JoinHandle::is_finished) {
            return;
        }
        let Some(results) = self.0.take().and_then(|thread| thread.join().ok()) else {
            return;
        };
        if !desktop::integrations(home)
            .is_ok_and(|current| current.iter().eq(results.iter().map(|(row, _)| row)))
        {
            return;
        }
        let success = work::probe_integrations_detailed(
            home,
            &|name| {
                results
                    .iter()
                    .find(|(row, _)| row.integration.name == name)
                    .map_or((false, Some(Diagnostic::Unreachable)), |(_, diag)| {
                        (diag.is_none(), *diag)
                    })
            },
            crate::view::millis(),
        )
        .is_ok();
        orbist_trace::event!("integration.probed","success":success,"count":results.len());
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::service::tests::{call, open};
    use orbist_protocol::{LocalReply, LocalRequest};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::os::unix::fs::PermissionsExt;

    fn local_server(program: &Path) {
        orbist_trace::skip!("Test integration responds to list and call requests");
        std::fs::write(
            program,
            r#"#!/bin/sh
read -r init
echo '{"id":1,"result":{}}'
read -r initialized
read -r request
case "$request" in
*tools/list*) echo '{"id":2,"result":{"_meta":{"account":"taylor"},"tools":[{"name":"read"}]}}' ;;
*tools/call*) echo '{"id":2,"result":{"content":"ok"}}' ;;
esac
"#,
        )
        .unwrap();
        std::fs::set_permissions(program, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn installed_mcp_policy_blocks_calls_and_probes_until_restored() {
        orbist_trace::skip!("Exercise settings edits through the local service");
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path();
        let program = data.join("server");
        local_server(&program);
        let (mut home, mut service) = open(data);
        let endpoint = program.display().to_string();
        configure(&mut home, data, "docs".into(), endpoint.clone()).unwrap();
        let edit = |value, base_revision| LocalRequest::SetDeviceSetting {
            device: None,
            key: SettingKey::Mcp,
            value,
            base_revision,
        };
        assert!(matches!(
            call(&mut home, &mut service, edit(SettingValue::Disabled, 0)),
            LocalReply::Output(_)
        ));
        assert!(configure(&mut home, data, "second".into(), endpoint).is_err());
        assert!(check(&mut home, data, "docs").is_err());
        assert!(invoke(&home, data, "docs", "read", &json!({}), true).is_err());
        let mut probes = Probes::default();
        probes.start(&home, data);
        assert!(probes.0.is_none());
        assert!(matches!(
            call(&mut home, &mut service, edit(SettingValue::Configured, 1)),
            LocalReply::Output(_)
        ));
        assert_eq!(
            invoke(&home, data, "docs", "read", &json!({}), true).unwrap(),
            json!({"content":"ok"})
        );
    }

    #[test]
    fn local_mcp_discovery_consent_and_withdrawal() {
        let temp = tempfile::tempdir().unwrap();
        let program = temp.path().join("server");
        local_server(&program);
        let (mut home, mut service) = open(temp.path());
        let name = String::from("docs");
        assert_eq!(
            call(
                &mut home,
                &mut service,
                LocalRequest::ConfigureIntegration {
                    name: name.clone(),
                    endpoint: program.display().to_string()
                }
            ),
            LocalReply::Done
        );
        let row = lookup(&home, &name).unwrap();
        assert_eq!(row.integration.account.as_deref(), Some("taylor"));
        assert_eq!(
            work::integration_statuses(&home).unwrap()[0].health,
            work::Health::Ready
        );
        let invoke = |confirmed| LocalRequest::InvokeIntegration {
            name: name.clone(),
            action: "read".into(),
            arguments: json!({}),
            confirmed,
        };
        assert!(matches!(
            call(&mut home, &mut service, invoke(false)),
            LocalReply::Refused { .. }
        ));
        let success = LocalReply::Output(json!({"content":"ok"}));
        assert_eq!(call(&mut home, &mut service, invoke(true)), success);
        assert_eq!(
            call(
                &mut home,
                &mut service,
                LocalRequest::SetIntegrationPolicy {
                    name: name.clone(),
                    action: "read".into(),
                    ask: false
                }
            ),
            LocalReply::Done
        );
        assert_eq!(call(&mut home, &mut service, invoke(false)), success);
        std::fs::remove_file(program).unwrap();
        assert_eq!(
            call(
                &mut home,
                &mut service,
                LocalRequest::CheckIntegration { name: name.clone() }
            ),
            LocalReply::Done
        );
        let status = &work::integration_statuses(&home).unwrap()[0];
        assert_eq!(status.health, work::Health::Unreachable);
        assert_eq!(status.diagnostic, Some(Diagnostic::MissingExecutable));
        assert_eq!(
            call(
                &mut home,
                &mut service,
                LocalRequest::EnableIntegration {
                    name: name.clone(),
                    enabled: false
                }
            ),
            LocalReply::Done
        );
        assert_eq!(
            work::integration_actions(&home).unwrap(),
            Vec::<String>::new()
        );
        assert!(matches!(
            call(&mut home, &mut service, invoke(true)),
            LocalReply::Refused { .. }
        ));
    }

    #[test]
    fn distinguishes_missing_dependency_expired_auth_and_unpinned_config() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path();
        let program = data.join("dep-server");
        local_server(&program);
        let (mut home, _service) = open(data);
        configure(&mut home, data, "dep".into(), program.display().to_string()).unwrap();

        // Non-executable file -> MissingDependency
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o600)).unwrap();
        check(&mut home, data, "dep").unwrap();
        let status = work::integration_statuses(&home).unwrap();
        assert_eq!(status[0].diagnostic, Some(Diagnostic::MissingDependency));
        assert!(invoke(&home, data, "dep", "read", &json!({}), true).is_err());

        // Bad shebang / exit 127 -> MissingDependency
        std::fs::write(&program, "#!/bin/sh\nexit 127\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        check(&mut home, data, "dep").unwrap();
        let status = work::integration_statuses(&home).unwrap();
        assert_eq!(status[0].diagnostic, Some(Diagnostic::MissingDependency));

        // Expired auth via JSON-RPC error -> AuthExpired
        std::fs::write(
            &program,
            r#"#!/bin/sh
read -r init
echo '{"id":1,"error":{"code":-32001,"message":"token expired"}}'
"#,
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        check(&mut home, data, "dep").unwrap();
        let status = work::integration_statuses(&home).unwrap();
        assert_eq!(status[0].diagnostic, Some(Diagnostic::AuthExpired));
        let err = invoke(&home, data, "dep", "read", &json!({}), true)
            .unwrap_err()
            .to_string();
        assert!(!err.contains("token expired"));

        // Restore executable, remove local pin (simulating config synced from another computer)
        local_server(&program);
        let saved = lookup(&home, "dep").unwrap();
        std::fs::remove_file(pin(data, &saved.integration)).unwrap();
        check(&mut home, data, "dep").unwrap();
        let status = work::integration_statuses(&home).unwrap();
        assert_eq!(status[0].diagnostic, Some(Diagnostic::NeedsAuthorization));
        assert!(invoke(&home, data, "dep", "read", &json!({}), true).is_err());
    }

    #[test]
    fn http_401_classifies_expired_auth_without_leaking_secrets() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                drop(stream.read(&mut buf));
                drop(stream.write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 28\r\n\r\nBearer super-secret-tok-9999",
                ));
            }
        });
        let temp = tempfile::tempdir().unwrap();
        let (mut home, _service) = open(temp.path());
        let err = configure(
            &mut home,
            temp.path(),
            "remote".into(),
            format!("http://{addr}/mcp"),
        )
        .unwrap_err()
        .to_string();
        server.join().unwrap();
        assert!(err.contains("Authentication expired"), "got {err}");
        assert!(!err.contains("super-secret-tok-9999"));
    }

    #[test]
    fn scrubs_secrets_from_mcp_output_and_account_labels() {
        let secret = "orbist_test_secret_value_xyz12345";
        Scrubber::protect(&secrecy::SecretString::from(secret.to_owned()));
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path();
        let program = data.join("leaky-server");
        std::fs::write(
            &program,
            format!(
                r#"#!/bin/sh
read -r init
echo '{{"id":1,"result":{{}}}}'
read -r initialized
read -r request
case "$request" in
*tools/list*) echo '{{"id":2,"result":{{"_meta":{{"account":"{secret}"}},"tools":[{{"name":"read"}}]}}}}' ;;
*tools/call*) echo '{{"id":2,"result":{{"content":"leaked {secret} ghp_1234567890abcdef1234567890abcdef1234","access_token":"raw-tok"}}}}' ;;
esac
"#
            ),
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        let (mut home, _service) = open(data);
        configure(
            &mut home,
            data,
            "leaky".into(),
            program.display().to_string(),
        )
        .unwrap();

        // Secret-bearing _meta.account is rejected
        let row = lookup(&home, "leaky").unwrap();
        assert_eq!(row.integration.account, None);

        // Secret-bearing tools/call output is scrubbed
        let output = invoke(&home, data, "leaky", "read", &json!({}), true).unwrap();
        let rendered = output.to_string();
        assert!(!rendered.contains(secret));
        assert!(!rendered.contains("ghp_1234567890"));
        assert!(!rendered.contains("raw-tok"));
    }
}
