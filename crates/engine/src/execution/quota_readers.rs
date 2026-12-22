use std::{
    io::{BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::Stdio,
    str::FromStr,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use super::{
    ExtraBalance, Harness, Model, NativeLaunch, Programs, QuotaReader, QuotaWindow, Reading,
    Sample, identity_digest, native::Driver, native_launch, tightest_applicable_window,
};

const READ_TIMEOUT: Duration = Duration::from_secs(5);
const POLL_STEP: Duration = Duration::from_millis(20);
const MAX_OUTPUT_BYTES: u64 = 256 * 1024;
const FIVE_HOURS_MS: u64 = 5 * 3_600_000;
const SEVEN_DAYS_MS: u64 = 7 * 86_400_000;
const THIRTY_DAYS_MS: u64 = 30 * 86_400_000;
const WINDOW_DURATION_TOLERANCE_MS: u64 = 60_000;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct HarnessSnapshot {
    pub reading: Option<Reading>,
    pub windows: Vec<QuotaWindow>,
    pub balances: Vec<ExtraBalance>,
    pub models: Vec<Model>,
    pub observed_identity: Option<String>,
}

impl HarnessSnapshot {
    fn from_parsed(
        windows: Vec<QuotaWindow>,
        balances: Vec<ExtraBalance>,
        models: Vec<Model>,
    ) -> Self {
        orbist_trace::skip!("Pure snapshot assembly picking the tightest legacy reading");
        let reading = tightest_applicable_window(&windows, None)
            .or_else(|| windows.first())
            .map(QuotaWindow::as_reading);
        Self {
            reading,
            windows,
            balances,
            models,
            observed_identity: None,
        }
    }
}

pub trait QuotaTransport: Send + Sync {
    fn read_snapshot(
        &self,
        harness: Harness,
        account: &str,
        include_models: bool,
    ) -> Result<HarnessSnapshot, String>;

    fn read_snapshot_with_options(
        &self,
        harness: Harness,
        account: &str,
        include_models: bool,
        allow_claude_usage: bool,
    ) -> Result<HarnessSnapshot, String> {
        orbist_trace::skip!("Default delegates to read_snapshot for custom test transports");
        let _ = allow_claude_usage;
        self.read_snapshot(harness, account, include_models)
    }
}

#[derive(Debug, Clone)]
pub struct HarnessQuotaTransport {
    data: PathBuf,
    programs: Programs,
}

impl HarnessQuotaTransport {
    #[must_use]
    pub fn new(data: PathBuf, programs: Programs) -> Self {
        orbist_trace::skip!("Pure constructor for harness quota transport");
        Self { data, programs }
    }
}

impl QuotaTransport for HarnessQuotaTransport {
    fn read_snapshot(
        &self,
        harness: Harness,
        account: &str,
        include_models: bool,
    ) -> Result<HarnessSnapshot, String> {
        orbist_trace::skip!(
            "Delegates to HarnessQuotaReader::read_snapshot which traces completion"
        );
        self.read_snapshot_with_options(harness, account, include_models, true)
    }

    fn read_snapshot_with_options(
        &self,
        harness: Harness,
        account: &str,
        include_models: bool,
        allow_claude_usage: bool,
    ) -> Result<HarnessSnapshot, String> {
        orbist_trace::skip!(
            "Delegates to HarnessQuotaReader::read_snapshot_with_options which traces completion"
        );
        HarnessQuotaReader::new(harness, self.data.clone(), self.programs.clone())
            .read_snapshot_with_options(account, include_models, allow_claude_usage)
    }
}

#[derive(Debug, Clone)]
pub struct HarnessQuotaReader {
    harness: Harness,
    data: PathBuf,
    programs: Programs,
    timeout: Duration,
}

impl HarnessQuotaReader {
    #[must_use]
    pub fn new(harness: Harness, data: PathBuf, programs: Programs) -> Self {
        orbist_trace::skip!("Pure constructor for harness quota reader");
        Self {
            harness,
            data,
            programs,
            timeout: READ_TIMEOUT,
        }
    }

    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        orbist_trace::skip!("Pure timeout builder for harness quota reader");
        self.timeout = timeout;
        self
    }

    pub fn read_snapshot(
        &self,
        account: &str,
        include_models: bool,
    ) -> Result<HarnessSnapshot, String> {
        orbist_trace::skip!("Delegates to read_snapshot_with_options with Claude usage enabled");
        self.read_snapshot_with_options(account, include_models, true)
    }

    pub fn read_snapshot_with_options(
        &self,
        account: &str,
        include_models: bool,
        allow_claude_usage: bool,
    ) -> Result<HarnessSnapshot, String> {
        if account.is_empty()
            || account.contains(['/', '\\'])
            || matches!(account, "." | "..")
            || std::path::Path::new(account)
                .file_name()
                .is_none_or(|name| name != account)
        {
            return Err("Invalid account directory".into());
        }
        let masked = orbist_protocol::account::mask_account(account);
        let outcome = match self.harness {
            Harness::Codex => self.read_codex(account, include_models),
            Harness::Antigravity => self.read_antigravity(account, include_models),
            Harness::Claude => self.read_claude(account, include_models, allow_claude_usage),
            Harness::Cursor | Harness::Grok | Harness::Pi => Ok(HarnessSnapshot::default()),
        };
        orbist_trace::event!(
            "quota.reader_finished",
            "harness": self.harness,
            "account": masked,
            "ok": outcome.is_ok(),
            "has_reading": outcome.as_ref().is_ok_and(|s| s.reading.is_some()),
            "models": outcome.as_ref().map_or(0, |s| s.models.len()),
        );
        outcome
    }

    fn login_root(&self, account: &str) -> PathBuf {
        orbist_trace::skip!("Private account directory path stays out of the trace");
        self.data.join("logins").join(account)
    }

    fn read_codex(&self, account: &str, include_models: bool) -> Result<HarnessSnapshot, String> {
        orbist_trace::skip!("read_snapshot records the harness read outcome without raw payloads");
        let launch = if account == "system-codex" {
            NativeLaunch::system(Harness::Codex)
        } else {
            native_launch(Harness::Codex, &self.login_root(account))
        }
        .ok_or_else(|| "codex launch unavailable".to_owned())?;
        let mut session = RpcSession::spawn(&launch, &self.programs, self.timeout)?;
        session.send(&json!({
            "id": 1,
            "method": "initialize",
            "params": { "clientInfo": { "name": "orbist", "version": env!("CARGO_PKG_VERSION") } },
        }))?;
        session.answer(1)?;
        session.send(&json!({ "method": "initialized" }))?;
        session.send(&json!({
            "id": 2,
            "method": "account/rateLimits/read",
            "params": {},
        }))?;
        let limits = session.answer(2)?;
        let (windows, balances) = parse_codex_snapshot(&limits);
        let models = if include_models {
            session.send(&json!({
                "id": 3,
                "method": "model/list",
                "params": {},
            }))?;
            session
                .answer(3)
                .map_or_else(|_| Vec::new(), |result| parse_models_list(&result))
        } else {
            Vec::new()
        };
        Ok(HarnessSnapshot::from_parsed(windows, balances, models))
    }

    fn read_antigravity(
        &self,
        account: &str,
        include_models: bool,
    ) -> Result<HarnessSnapshot, String> {
        orbist_trace::skip!("read_snapshot records the harness read outcome without raw payloads");
        let root = self.login_root(account);
        let launch = native_launch(Harness::Antigravity, &root)
            .ok_or_else(|| "antigravity launch unavailable".to_owned())?;
        let mut session = RpcSession::spawn(&launch, &self.programs, self.timeout)?;
        session.send(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": 1,
                "clientCapabilities": {},
                "clientInfo": { "name": "orbist", "version": env!("CARGO_PKG_VERSION") }
            }
        }))?;
        let initialized = session.answer(1)?;
        session.send(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "session/new",
            "params": {
                "cwd": root,
                "mcpServers": [],
            }
        }))?;
        let started = session.answer(2)?;
        let (windows, balances) = {
            let parsed = parse_antigravity_snapshot(&started);
            if parsed.0.is_empty() && parsed.1.is_empty() {
                parse_antigravity_snapshot(&initialized)
            } else {
                parsed
            }
        };
        let models = if include_models {
            parse_models_list(&started)
        } else {
            Vec::new()
        };
        let mut snapshot = HarnessSnapshot::from_parsed(windows, balances, models);
        snapshot.observed_identity = extract_antigravity_identity(&started)
            .or_else(|| extract_antigravity_identity(&initialized));
        Ok(snapshot)
    }

    fn read_claude(
        &self,
        account: &str,
        include_models: bool,
        allow_claude_usage: bool,
    ) -> Result<HarnessSnapshot, String> {
        orbist_trace::skip!("read_snapshot records the harness read outcome without raw payloads");
        let root = self.login_root(account);
        let launch = if account == "system-claude" {
            NativeLaunch::vendor_cli(
                "claude",
                ["auth", "status", "--json"].map(str::to_owned).to_vec(),
                Vec::new(),
                None,
            )
        } else {
            NativeLaunch::vendor_cli(
                "claude",
                ["auth", "status", "--json"].map(str::to_owned).to_vec(),
                vec![("CLAUDE_CONFIG_DIR", root.display().to_string())],
                Some(&root),
            )
        };
        let output = run_json_command(&launch, &self.programs, self.timeout)?;
        if output.get("loggedIn").and_then(Value::as_bool) == Some(false) {
            return Err("claude account is not signed in".to_owned());
        }
        let (mut windows, mut balances) = parse_claude_snapshot(&output);
        if allow_claude_usage
            && windows.is_empty()
            && balances.is_empty()
            && account != "system-claude"
        {
            let credentials = root.join(".credentials.json");
            if credentials.is_file() {
                let (fetched_windows, fetched_balances) = claude_usage(&credentials, self.timeout)?;
                windows = fetched_windows;
                balances = fetched_balances;
            }
        }
        let models = if include_models {
            parse_models_list(&output)
        } else {
            Vec::new()
        };
        Ok(HarnessSnapshot::from_parsed(windows, balances, models))
    }
}

fn extract_antigravity_identity(result: &Value) -> Option<String> {
    orbist_trace::skip!("Extracts a non-secret digest of Antigravity identity fields");
    let raw = result
        .pointer("/_meta/antigravity/identity")
        .or_else(|| result.pointer("/_meta/antigravity/email"))
        .or_else(|| result.pointer("/_meta/antigravity/accountId"))
        .or_else(|| result.pointer("/user/email"))
        .or_else(|| result.pointer("/account/email"))
        .or_else(|| result.pointer("/account/id"))
        .or_else(|| result.get("email"))
        .or_else(|| result.get("accountId"))
        .and_then(Value::as_str)?;
    identity_digest(raw)
}

fn claude_usage(
    file: &std::path::Path,
    timeout: Duration,
) -> Result<(Vec<QuotaWindow>, Vec<ExtraBalance>), String> {
    orbist_trace::skip!("OAuth credentials and provider responses must stay out of recordings");
    let credentials: Value = serde_json::from_reader(
        std::fs::File::open(file)
            .map_err(|_| "Cannot read Claude credentials")?
            .take(MAX_OUTPUT_BYTES),
    )
    .map_err(|_| "Invalid Claude credentials")?;
    let Some(token) = credentials
        .pointer("/claudeAiOauth/accessToken")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    else {
        return Ok((Vec::new(), Vec::new()));
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(timeout))
        .build()
        .into();
    let response = agent
        .get("https://api.anthropic.com/api/oauth/usage")
        .header("Authorization", format!("Bearer {token}"))
        .header("anthropic-beta", "oauth-2025-04-20")
        .call()
        .map_err(|_| "Claude usage unavailable")?;
    let payload: Value =
        serde_json::from_reader(response.into_body().into_reader().take(MAX_OUTPUT_BYTES))
            .map_err(|_| "Invalid Claude usage response")?;
    Ok(parse_claude_snapshot(&payload))
}

impl QuotaReader for HarnessQuotaReader {
    fn read(&self, account: &str) -> Option<Sample> {
        orbist_trace::skip!("read_snapshot records the harness read outcome");
        self.read_snapshot(account, false)
            .ok()
            .and_then(|snapshot| snapshot.reading)
            .map(|reading| Sample {
                window: reading.window,
                remaining: reading.remaining,
            })
    }
}

struct RpcSession {
    _driver: Driver,
    stdin: Box<dyn Write + Send>,
    lines: mpsc::Receiver<String>,
    deadline: Instant,
}

impl RpcSession {
    fn spawn(
        launch: &NativeLaunch,
        programs: &Programs,
        timeout: Duration,
    ) -> Result<Self, String> {
        orbist_trace::skip!("Bounded RPC subprocess spawn; read_snapshot records the outcome");
        let mut command = launch
            .command(programs)
            .map_err(|error| error.to_string())?;
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut driver = Driver::spawn(command).map_err(|error| error.to_string())?;
        let stdin = driver
            .0
            .stdin()
            .take()
            .ok_or_else(|| "missing stdin".to_owned())?;
        let stdout = driver
            .0
            .stdout()
            .take()
            .ok_or_else(|| "missing stdout".to_owned())?;
        let (tx, rx) = mpsc::sync_channel(64);
        thread::Builder::new()
            .spawn(move || {
                let mut reader = BufReader::new(stdout.take(MAX_OUTPUT_BYTES));
                let mut line = String::new();
                while let Ok(read) = reader.read_line(&mut line) {
                    if read == 0 {
                        break;
                    }
                    let sent = tx.send(std::mem::take(&mut line)).is_ok();
                    if !sent {
                        break;
                    }
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self {
            _driver: driver,
            stdin: Box::new(stdin),
            lines: rx,
            deadline: Instant::now() + timeout,
        })
    }

    fn send(&mut self, message: &Value) -> Result<(), String> {
        orbist_trace::skip!("Writes a JSON-RPC request frame without tracing raw wire data");
        let encoded = serde_json::to_string(message).map_err(|error| error.to_string())?;
        self.stdin
            .write_all(encoded.as_bytes())
            .and_then(|()| self.stdin.write_all(b"\n"))
            .and_then(|()| self.stdin.flush())
            .map_err(|error| error.to_string())
    }

    fn answer(&self, id: u64) -> Result<Value, String> {
        orbist_trace::skip!("Reads JSON-RPC response frames within the deadline");
        loop {
            let remaining = self.deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err("quota reader timed out".to_owned());
            }
            let line = self
                .lines
                .recv_timeout(remaining)
                .map_err(|_| "quota reader closed or timed out".to_owned())?;
            let Ok(message) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if message.get("id").and_then(Value::as_u64) != Some(id) {
                continue;
            }
            if message.get("error").is_some() {
                return Err("harness returned an error".to_owned());
            }
            return Ok(message.get("result").cloned().unwrap_or(Value::Null));
        }
    }
}

fn run_json_command(
    launch: &NativeLaunch,
    programs: &Programs,
    timeout: Duration,
) -> Result<Value, String> {
    orbist_trace::skip!("Bounded one-shot JSON CLI invocation; read_snapshot records the outcome");
    let mut command = launch
        .command(programs)
        .map_err(|error| error.to_string())?;
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut driver = Driver::spawn(command).map_err(|error| error.to_string())?;
    let stdout = driver
        .0
        .stdout()
        .take()
        .ok_or_else(|| "missing stdout".to_owned())?;
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .spawn(move || {
            let mut buffer = String::new();
            if let Ok(size) = stdout
                .take(MAX_OUTPUT_BYTES + 1)
                .read_to_string(&mut buffer)
                && size as u64 <= MAX_OUTPUT_BYTES
            {
                drop(tx.send(buffer));
            }
        })
        .map_err(|error| error.to_string())?;
    let deadline = Instant::now() + timeout;
    loop {
        match driver.success().map_err(|error| error.to_string())? {
            Some(true) => break,
            Some(false) => return Err("command exited with failure".to_owned()),
            None if Instant::now() < deadline => thread::sleep(POLL_STEP),
            None => return Err("command timed out".to_owned()),
        }
    }
    drop(driver);
    let raw = rx
        .recv_timeout(POLL_STEP * 10)
        .map_err(|_| "missing command output".to_owned())?;
    serde_json::from_str(&raw).map_err(|error| error.to_string())
}

fn parse_resets_at_ms(value: &Value) -> Option<u64> {
    orbist_trace::skip!("Pure timestamp parser for harness quota responses");
    let field = value.get("resetsAt").or_else(|| value.get("resets_at"))?;
    if let Some(number) = field.as_u64() {
        return Some(if number < 10_000_000_000 {
            number.saturating_mul(1_000)
        } else {
            number
        });
    }
    let text = field.as_str()?;
    let timestamp = jiff::Timestamp::from_str(text).ok()?;
    u64::try_from(timestamp.as_millisecond()).ok()
}

fn parse_window_ms(value: &Value) -> Option<u64> {
    orbist_trace::skip!("Pure window duration parser for harness quota responses");
    if let Some(ms) = value
        .get("window_ms")
        .or_else(|| value.get("windowMs"))
        .and_then(Value::as_u64)
    {
        return Some(ms);
    }
    if let Some(mins) = value
        .get("windowDurationMins")
        .or_else(|| value.get("window_duration_mins"))
        .and_then(Value::as_u64)
    {
        return Some(mins.saturating_mul(60_000));
    }
    value
        .get("limitWindowSeconds")
        .or_else(|| value.get("windowSeconds"))
        .or_else(|| value.get("window_seconds"))
        .and_then(Value::as_u64)
        .map(|secs| secs.saturating_mul(1_000))
}

fn percent_to_u64(value: &Value) -> Option<u64> {
    orbist_trace::skip!("Pure percentage normalizer for harness quota responses");
    if let Some(whole) = value.as_u64() {
        return (whole <= 100).then_some(whole);
    }
    let float = value.as_f64()?;
    if !(0.0..=100.0).contains(&float) {
        return None;
    }
    let clamped = float.round();
    format!("{clamped:.0}").parse::<u64>().ok()
}

fn window_id(resets_at: Option<u64>, explicit: Option<u64>) -> u64 {
    orbist_trace::skip!("Pure monotonic window key derivation");
    window_key(resets_at.map(|ms| ms / 60_000), explicit)
}

fn window_key(reset_minute: Option<u64>, explicit: Option<u64>) -> u64 {
    orbist_trace::skip!("Selects a quota window from already normalized provider fields");
    explicit.unwrap_or_else(|| reset_minute.unwrap_or_default().max(1))
}

fn parse_quota_window(window: &Value, default_window_ms: Option<u64>) -> Option<Reading> {
    orbist_trace::skip!("Pure parser for a single quota window payload");
    let object = window.as_object()?;
    let resets_at = parse_resets_at_ms(window);
    let window_ms = parse_window_ms(window).or(default_window_ms);
    let explicit_window = object.get("window").and_then(Value::as_u64);
    if let Some(remaining) = object.get("remaining").and_then(Value::as_u64) {
        return Some(Reading {
            window: window_id(resets_at, explicit_window),
            remaining,
            percentage: false,
            limit: object.get("limit").and_then(Value::as_u64),
            resets_at,
            window_ms,
        });
    }
    if let Some(used) = object
        .get("usedPercent")
        .or_else(|| object.get("used_percent"))
        .or_else(|| object.get("used_percentage"))
        .or_else(|| object.get("utilization"))
        .or_else(|| object.get("percent"))
        .and_then(percent_to_u64)
    {
        return Some(Reading {
            window: window_id(resets_at, explicit_window),
            remaining: 100_u64.saturating_sub(used),
            percentage: true,
            limit: Some(100),
            resets_at,
            window_ms,
        });
    }
    let remaining = object
        .get("remainingPercent")
        .or_else(|| object.get("remaining_percent"))
        .and_then(percent_to_u64)?;
    Some(Reading {
        window: window_id(resets_at, explicit_window),
        remaining,
        percentage: true,
        limit: Some(100),
        resets_at,
        window_ms,
    })
}

fn build_window(
    id: impl Into<String>,
    label: impl Into<String>,
    pool: Option<String>,
    model: Option<String>,
    reading: Reading,
) -> QuotaWindow {
    orbist_trace::skip!("Pure builder converting a parsed Reading into a QuotaWindow");
    QuotaWindow {
        id: id.into(),
        label: label.into(),
        pool,
        model,
        window_id: reading.window,
        remaining: reading.remaining,
        limit: reading.limit,
        percentage: reading.percentage,
        unit: reading.percentage.then(|| "%".to_owned()),
        resets_at: reading.resets_at,
        window_ms: reading.window_ms,
        observed_at: 0,
        first_at: None,
        first_remaining: None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodexWindowKind {
    Session,
    Weekly,
}

#[must_use]
pub fn classify_codex_window_kind(window_ms: Option<u64>) -> Option<CodexWindowKind> {
    orbist_trace::skip!("Pure duration classifier for Codex primary/secondary quota windows");
    let ms = window_ms?;
    if ms.abs_diff(FIVE_HOURS_MS) <= WINDOW_DURATION_TOLERANCE_MS {
        Some(CodexWindowKind::Session)
    } else if ms.abs_diff(SEVEN_DAYS_MS) <= WINDOW_DURATION_TOLERANCE_MS {
        Some(CodexWindowKind::Weekly)
    } else {
        None
    }
}

fn parse_money_minor(
    value: Option<&Value>,
    default_exponent: u8,
) -> Option<(i64, u8, Option<String>)> {
    orbist_trace::skip!("Pure money parser preserving currency minor units");
    let value = value?;
    if let Some(num) = value.as_i64() {
        return Some((num, default_exponent, None));
    }
    if let Some(num) = value.as_f64().filter(|n| n.is_finite()) {
        let scale = 10_f64.powi(i32::from(default_exponent));
        return format!("{:.0}", (num * scale).round())
            .parse::<i64>()
            .ok()
            .map(|minor| (minor, default_exponent, None));
    }
    let object = value.as_object()?;
    let minor = object.get("amount_minor")?.as_i64()?;
    let exponent = object
        .get("exponent")
        .and_then(Value::as_u64)
        .and_then(|e| u8::try_from(e).ok())
        .filter(|&e| e <= 6)
        .unwrap_or(default_exponent);
    let currency = object
        .get("currency")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    Some((minor, exponent, currency))
}

fn parse_claude_balance(node: &Value) -> Option<ExtraBalance> {
    orbist_trace::skip!("Pure parser for Claude spend and legacy extra_usage balances");
    if let Some(spend) = node.get("spend").and_then(Value::as_object) {
        let used = parse_money_minor(spend.get("used"), 2);
        let limit = parse_money_minor(spend.get("limit"), 2)
            .or_else(|| parse_money_minor(spend.get("cap").and_then(|c| c.get("money")), 2));
        let balance = parse_money_minor(spend.get("balance"), 2);
        if limit.is_some() || balance.is_some() {
            let exponent = limit
                .as_ref()
                .or(used.as_ref())
                .or(balance.as_ref())
                .map_or(2, |entry| entry.1);
            let currency = used
                .as_ref()
                .and_then(|e| e.2.clone())
                .or_else(|| limit.as_ref().and_then(|e| e.2.clone()))
                .or_else(|| balance.as_ref().and_then(|e| e.2.clone()))
                .or_else(|| Some("USD".to_owned()));
            return Some(ExtraBalance {
                unit: "currency".to_owned(),
                currency,
                balance_minor: balance.map(|e| e.0),
                spent_minor: used.map(|e| e.0),
                limit_minor: limit.map(|e| e.0),
                exponent,
                unlimited: false,
                enabled: spend
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                disabled_reason: spend
                    .get("disabled_reason")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                observed_at: 0,
            });
        }
    }
    let extra = node.get("extra_usage")?.as_object()?;
    let exponent = extra
        .get("decimal_places")
        .and_then(Value::as_u64)
        .and_then(|e| u8::try_from(e).ok())
        .filter(|&e| e <= 6)
        .unwrap_or(2);
    let limit_minor = extra.get("monthly_limit").and_then(Value::as_i64)?;
    let spent_minor = extra.get("used_credits").and_then(Value::as_i64);
    let currency = extra
        .get("currency")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("USD")
        .to_owned();
    Some(ExtraBalance {
        unit: "currency".to_owned(),
        currency: Some(currency),
        balance_minor: None,
        spent_minor,
        limit_minor: Some(limit_minor),
        exponent,
        unlimited: false,
        enabled: extra
            .get("is_enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        disabled_reason: extra
            .get("disabled_reason")
            .and_then(Value::as_str)
            .map(str::to_owned),
        observed_at: 0,
    })
}

fn parse_codex_credits(node: &Value) -> Option<ExtraBalance> {
    orbist_trace::skip!("Pure parser for Codex pay-as-you-go credits balance");
    let credits = node.get("credits")?.as_object()?;
    let unlimited = credits
        .get("unlimited")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let has_credits = credits
        .get("hasCredits")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let balance_minor = credits.get("balance").and_then(|val| {
        if let Some(n) = val.as_f64().filter(|n| n.is_finite()) {
            format!("{:.0}", (n * 100.0).round()).parse::<i64>().ok()
        } else if let Some(s) = val.as_str() {
            s.trim()
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .and_then(|n| format!("{:.0}", (n * 100.0).round()).parse::<i64>().ok())
        } else {
            None
        }
    });
    if !unlimited && !has_credits && balance_minor.is_none() {
        return None;
    }
    Some(ExtraBalance {
        unit: "credits".to_owned(),
        currency: None,
        balance_minor,
        spent_minor: None,
        limit_minor: None,
        exponent: 2,
        unlimited,
        enabled: has_credits || unlimited,
        disabled_reason: None,
        observed_at: 0,
    })
}

fn push_unique(windows: &mut Vec<QuotaWindow>, window: QuotaWindow) {
    orbist_trace::skip!("Deduplicates parsed quota windows by stable identifier");
    if !windows.iter().any(|existing| existing.id == window.id) {
        windows.push(window);
    }
}

fn push_codex_fallback_windows(
    pool_id: &str,
    prefix: &str,
    pool_label: &str,
    limits: &Value,
    has_plan: bool,
    windows: &mut Vec<QuotaWindow>,
) {
    orbist_trace::skip!("Pure fallback parser for Codex monthly and direct rate limits");
    if !has_plan
        && let Some(individual) = limits
            .get("individualLimit")
            .and_then(|n| parse_quota_window(n, Some(THIRTY_DAYS_MS)))
    {
        push_unique(
            windows,
            build_window(
                format!("{prefix}monthly"),
                format!("{pool_label}Monthly limit"),
                Some(pool_id.to_owned()),
                None,
                individual,
            ),
        );
    }
    if !windows.iter().any(|w| w.pool.as_deref() == Some(pool_id))
        && let Some(direct) = parse_quota_window(limits, None)
    {
        push_unique(
            windows,
            build_window(
                format!("{prefix}provider"),
                format!("{pool_label}Limit"),
                Some(pool_id.to_owned()),
                None,
                direct,
            ),
        );
    }
}

fn parse_codex_pool(
    pool_id: &str,
    limits: &Value,
    windows: &mut Vec<QuotaWindow>,
    balances: &mut Vec<ExtraBalance>,
) {
    orbist_trace::skip!("Pure parser for one Codex rate-limit pool");
    let prefix = if pool_id == "codex" {
        String::new()
    } else {
        format!("{pool_id}:")
    };
    let pool_label = if pool_id == "codex" {
        String::new()
    } else {
        format!("{pool_id} ")
    };
    let primary = limits
        .get("primary")
        .and_then(|n| parse_quota_window(n, None));
    let secondary = limits
        .get("secondary")
        .and_then(|n| parse_quota_window(n, None));

    let mut session: Option<Reading> = None;
    let mut weekly: Option<Reading> = None;
    let mut unclassified = Vec::new();
    for candidate in [primary, secondary].into_iter().flatten() {
        match classify_codex_window_kind(candidate.window_ms) {
            Some(CodexWindowKind::Session) if session.is_none() => session = Some(candidate),
            Some(CodexWindowKind::Weekly) if weekly.is_none() => weekly = Some(candidate),
            _ => unclassified.push(candidate),
        }
    }
    for candidate in unclassified {
        if session.is_none() && candidate.window_ms.is_none() {
            session = Some(candidate);
        } else if weekly.is_none() && candidate.window_ms.is_none() {
            weekly = Some(candidate);
        } else {
            let custom_id = format!(
                "{prefix}window:{}",
                candidate.window_ms.unwrap_or(candidate.window)
            );
            push_unique(
                windows,
                build_window(
                    custom_id,
                    format!("{pool_label}Limit"),
                    Some(pool_id.to_owned()),
                    None,
                    candidate,
                ),
            );
        }
    }
    for (suffix, label, default_ms, reading) in [
        ("session", "5-hour session", FIVE_HOURS_MS, session),
        ("weekly", "Weekly", SEVEN_DAYS_MS, weekly),
    ] {
        if let Some(reading) = reading {
            push_unique(
                windows,
                build_window(
                    format!("{prefix}{suffix}"),
                    format!("{pool_label}{label}"),
                    Some(pool_id.to_owned()),
                    None,
                    Reading {
                        window_ms: reading.window_ms.or(Some(default_ms)),
                        ..reading
                    },
                ),
            );
        }
    }
    push_codex_fallback_windows(
        pool_id,
        &prefix,
        &pool_label,
        limits,
        session.is_some() || weekly.is_some(),
        windows,
    );
    if let Some(credits) = parse_codex_credits(limits) {
        balances.push(credits);
    }
}

#[must_use]
pub fn parse_codex_snapshot(result: &Value) -> (Vec<QuotaWindow>, Vec<ExtraBalance>) {
    orbist_trace::skip!("Pure parser retaining all Codex rate-limit windows, pools and credits");
    let mut windows = Vec::new();
    let mut balances = Vec::new();
    let mut handled_codex = false;
    if let Some(limits) = result.get("rateLimits") {
        parse_codex_pool("codex", limits, &mut windows, &mut balances);
        handled_codex = true;
    }
    if let Some(by_id) = result.get("rateLimitsByLimitId").and_then(Value::as_object) {
        for (limit_id, limits) in by_id {
            if limit_id == "codex" && handled_codex {
                continue;
            }
            parse_codex_pool(limit_id, limits, &mut windows, &mut balances);
        }
    } else if !handled_codex {
        parse_codex_pool("codex", result, &mut windows, &mut balances);
    }
    (windows, balances)
}

fn antigravity_pool(id: &str, group: Option<&str>) -> String {
    orbist_trace::skip!("Pure bucket-to-pool classifier for Antigravity quota buckets");
    let id_lower = id.to_ascii_lowercase();
    let group_lower = group.unwrap_or_default().to_ascii_lowercase();
    if id_lower.starts_with("gemini") || group_lower.starts_with("gemini") {
        "gemini".to_owned()
    } else if id_lower.contains("claude") || group_lower.contains("claude") {
        "claude".to_owned()
    } else if !group_lower.is_empty() {
        group_lower
    } else {
        "3p".to_owned()
    }
}

#[must_use]
pub fn parse_antigravity_snapshot(result: &Value) -> (Vec<QuotaWindow>, Vec<ExtraBalance>) {
    orbist_trace::skip!("Pure parser retaining distinct Antigravity Gemini and Claude buckets");
    let mut windows = Vec::new();
    let balances = Vec::new();
    let containers = [
        result
            .get("_meta")
            .and_then(|meta| meta.get("antigravity"))
            .and_then(|agy| agy.get("quota")),
        result.get("_meta").and_then(|meta| meta.get("antigravity")),
        result.get("quota"),
        result.get("rateLimits"),
        Some(result),
    ];
    for container in containers.into_iter().flatten() {
        if let Some(buckets) = container.get("buckets").and_then(Value::as_array) {
            for bucket in buckets {
                let Some(reading) = parse_quota_window(bucket, None) else {
                    continue;
                };
                let raw_id = bucket
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| {
                        bucket
                            .get("name")
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                    })
                    .unwrap_or("bucket");
                let group = bucket.get("group").and_then(Value::as_str);
                let label = bucket
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(raw_id);
                let pool = antigravity_pool(raw_id, group);
                push_unique(
                    &mut windows,
                    build_window(raw_id, label, Some(pool), None, reading),
                );
            }
            if !windows.is_empty() {
                return (windows, balances);
            }
        }
    }
    for candidate in [
        result
            .get("_meta")
            .and_then(|meta| meta.get("antigravity"))
            .and_then(|agy| agy.get("quota")),
        result.get("quota"),
        result.get("rateLimits"),
    ] {
        if let Some(reading) = candidate.and_then(|node| parse_quota_window(node, None)) {
            push_unique(
                &mut windows,
                build_window(
                    "provider",
                    "Antigravity quota",
                    Some("gemini".to_owned()),
                    None,
                    reading,
                ),
            );
            break;
        }
    }
    (windows, balances)
}

fn title_case_model(name: &str) -> String {
    orbist_trace::skip!("Pure label formatter for scoped weekly model windows");
    let mut chars = name.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

fn parse_claude_scoped_limits(
    object: &serde_json::Map<String, Value>,
    windows: &mut Vec<QuotaWindow>,
) {
    orbist_trace::skip!("Pure parser for Claude model-scoped weekly limits and aliases");
    if let Some(limits) = object.get("limits").and_then(Value::as_array) {
        for entry in limits {
            if entry.get("kind").and_then(Value::as_str) != Some("weekly_scoped") {
                continue;
            }
            let Some(model_name) = entry
                .get("scope")
                .and_then(|s| s.get("model"))
                .and_then(|m| m.get("display_name"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let Some(reading) = parse_quota_window(entry, Some(SEVEN_DAYS_MS)) else {
                continue;
            };
            let slug = model_name.to_ascii_lowercase();
            push_unique(
                windows,
                build_window(
                    format!("weekly:{slug}"),
                    format!("{} weekly", title_case_model(model_name)),
                    Some("claude".to_owned()),
                    Some(slug),
                    reading,
                ),
            );
        }
    }
    for alias in ["fable_weekly", "fable_seven_day", "seven_day_fable"] {
        if let Some(reading) = object
            .get(alias)
            .and_then(|inner| parse_quota_window(inner, Some(SEVEN_DAYS_MS)))
        {
            push_unique(
                windows,
                build_window(
                    "weekly:fable",
                    "Fable weekly",
                    Some("claude".to_owned()),
                    Some("fable".to_owned()),
                    reading,
                ),
            );
        }
    }
    for (key, val) in object {
        if let Some(suffix) = key.strip_prefix("seven_day_")
            && suffix != "fable"
            && !suffix.is_empty()
            && let Some(reading) = parse_quota_window(val, Some(SEVEN_DAYS_MS))
        {
            let slug = suffix.to_ascii_lowercase();
            push_unique(
                windows,
                build_window(
                    format!("weekly:{slug}"),
                    format!("{} weekly", title_case_model(&slug)),
                    Some("claude".to_owned()),
                    Some(slug),
                    reading,
                ),
            );
        }
    }
}

fn parse_claude_node(
    node: &Value,
    windows: &mut Vec<QuotaWindow>,
    balances: &mut Vec<ExtraBalance>,
) {
    orbist_trace::skip!("Pure parser for one Claude usage payload object");
    let Some(object) = node.as_object() else {
        return;
    };
    let mut has_session_or_weekly = false;
    for (key, id, label, default_ms) in [
        ("five_hour", "session", "5-hour session", FIVE_HOURS_MS),
        ("seven_day", "weekly", "Weekly", SEVEN_DAYS_MS),
    ] {
        if let Some(reading) = object
            .get(key)
            .and_then(|inner| parse_quota_window(inner, Some(default_ms)))
        {
            has_session_or_weekly = true;
            push_unique(
                windows,
                build_window(id, label, Some("claude".to_owned()), None, reading),
            );
        }
    }
    parse_claude_scoped_limits(object, windows);
    if let Some(extra) = parse_claude_balance(node) {
        let has_plan_window = has_session_or_weekly
            || windows
                .iter()
                .any(|w| w.id == "session" || w.id == "weekly");
        if !has_plan_window
            && let (Some(spent), Some(limit)) = (extra.spent_minor, extra.limit_minor)
            && limit > 0
        {
            let used_pct = u64::try_from(
                (i128::from(spent.max(0)).saturating_mul(100) / i128::from(limit)).clamp(0, 100),
            )
            .unwrap_or(0);
            push_unique(
                windows,
                build_window(
                    "monthly",
                    "Monthly spend",
                    Some("claude".to_owned()),
                    None,
                    Reading {
                        window: 1,
                        remaining: 100_u64.saturating_sub(used_pct),
                        limit: Some(100),
                        resets_at: None,
                        window_ms: Some(THIRTY_DAYS_MS),
                        percentage: true,
                    },
                ),
            );
        }
        balances.push(extra);
    }
    if windows.is_empty()
        && let Some(reading) = object
            .get("primary")
            .and_then(|inner| parse_quota_window(inner, None))
            .or_else(|| parse_quota_window(node, None))
    {
        push_unique(
            windows,
            build_window(
                "provider",
                "Claude quota",
                Some("claude".to_owned()),
                None,
                reading,
            ),
        );
    }
}

#[must_use]
pub fn parse_claude_snapshot(value: &Value) -> (Vec<QuotaWindow>, Vec<ExtraBalance>) {
    orbist_trace::skip!("Pure parser retaining all Claude session, weekly, model and extra usage");
    let mut windows = Vec::new();
    let mut balances = Vec::new();
    for candidate in [
        value.get("quota"),
        value.get("rateLimits"),
        value.get("usage"),
        Some(value),
    ]
    .into_iter()
    .flatten()
    {
        parse_claude_node(candidate, &mut windows, &mut balances);
    }
    (windows, balances)
}

fn parse_models_list(value: &Value) -> Vec<Model> {
    orbist_trace::skip!("Pure parser for harness model list payloads");
    let array = value
        .as_array()
        .or_else(|| value.get("data").and_then(Value::as_array))
        .or_else(|| {
            value
                .get("models")
                .and_then(|models| models.get("availableModels"))
                .and_then(Value::as_array)
        })
        .or_else(|| value.get("availableModels").and_then(Value::as_array))
        .or_else(|| value.get("models").and_then(Value::as_array));
    let mut models = Vec::new();
    if let Some(entries) = array {
        for entry in entries {
            let name = entry
                .as_str()
                .or_else(|| entry.get("modelId").and_then(Value::as_str))
                .or_else(|| entry.get("id").and_then(Value::as_str))
                .or_else(|| entry.get("model").and_then(Value::as_str))
                .or_else(|| entry.get("name").and_then(Value::as_str));
            if let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) {
                let model = Model {
                    name: name.to_owned(),
                    reasoning: None,
                    speed: None,
                };
                if !models.contains(&model) {
                    models.push(model);
                }
            }
        }
    }
    if models.is_empty()
        && let Some(current) = value
            .get("models")
            .and_then(|models| models.get("currentModelId"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
    {
        models.push(Model {
            name: current.to_owned(),
            reasoning: None,
            speed: None,
        });
    }
    models
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_snapshot_preserves_session_weekly_fable_models_and_extra_usage() {
        let payload = json!({
            "five_hour": { "utilization": 20, "resets_at": "2026-12-22T05:00:00Z" },
            "seven_day": { "used_percentage": 100, "resets_at": "2026-12-28T00:00:00Z" },
            "seven_day_fable": { "utilization": 65, "resets_at": "2026-12-27T00:00:00Z" },
            "seven_day_opus": { "utilization": 40, "resets_at": "2026-12-26T00:00:00Z" },
            "extra_usage": {
                "is_enabled": true,
                "monthly_limit": 5000,
                "used_credits": 1250,
                "currency": "USD",
                "decimal_places": 2
            }
        });
        let (windows, balances) = parse_claude_snapshot(&payload);
        assert_eq!(windows.len(), 4);
        assert_eq!(
            windows
                .iter()
                .find(|w| w.id == "session")
                .unwrap()
                .remaining,
            80
        );
        assert_eq!(
            windows.iter().find(|w| w.id == "weekly").unwrap().remaining,
            0
        );
        let fable = windows.iter().find(|w| w.id == "weekly:fable").unwrap();
        assert_eq!(fable.remaining, 35);
        assert_eq!(fable.model.as_deref(), Some("fable"));
        let opus = windows.iter().find(|w| w.id == "weekly:opus").unwrap();
        assert_eq!(opus.remaining, 60);
        assert_eq!(opus.model.as_deref(), Some("opus"));
        assert!(windows.iter().all(|w| w.id != "monthly"));
        assert_eq!(balances.len(), 1);
        assert_eq!(balances[0].unit, "currency");
        assert_eq!(balances[0].spent_minor, Some(1250));
        assert_eq!(balances[0].limit_minor, Some(5000));
        let snap = HarnessSnapshot::from_parsed(windows, balances, Vec::new());
        assert_eq!(snap.reading.unwrap().remaining, 0);
    }

    #[test]
    fn claude_fable_aliases_and_monthly_fallback_work() {
        let alias = json!({
            "limits": [{
                "kind": "weekly_scoped",
                "percent": 72,
                "resets_at": "2026-12-27T00:00:00Z",
                "scope": { "model": { "display_name": "Fable" } }
            }],
            "fable_weekly": { "utilization": 10 },
            "spend": {
                "enabled": true,
                "used": { "amount_minor": 2000, "currency": "USD", "exponent": 2 },
                "limit": { "amount_minor": 10000, "currency": "USD", "exponent": 2 }
            }
        });
        let (windows, balances) = parse_claude_snapshot(&alias);
        let fable = windows.iter().find(|w| w.id == "weekly:fable").unwrap();
        assert_eq!(fable.remaining, 28);
        let monthly = windows.iter().find(|w| w.id == "monthly").unwrap();
        assert_eq!(monthly.remaining, 80);
        assert_eq!(balances.len(), 1);
        assert_eq!(balances[0].spent_minor, Some(2000));
    }

    #[test]
    fn codex_snapshot_classifies_reversed_windows_pools_and_credits() {
        let payload = json!({
            "rateLimits": {
                "primary": { "usedPercent": 80, "windowDurationMins": 10080, "resetsAt": 2_000_000_000 },
                "secondary": { "usedPercent": 15, "windowDurationMins": 300, "resetsAt": 1_999_000_000 },
                "credits": { "hasCredits": true, "unlimited": false, "balance": "14.50" }
            },
            "rateLimitsByLimitId": {
                "codex": {
                    "primary": { "usedPercent": 80, "windowDurationMins": 10080 }
                },
                "codex_spark": {
                    "primary": { "usedPercent": 5, "windowDurationMins": 300 }
                }
            }
        });
        let (windows, balances) = parse_codex_snapshot(&payload);
        assert_eq!(
            windows
                .iter()
                .find(|w| w.id == "session")
                .unwrap()
                .remaining,
            85
        );
        assert_eq!(
            windows.iter().find(|w| w.id == "weekly").unwrap().remaining,
            20
        );
        let spark = windows
            .iter()
            .find(|w| w.id == "codex_spark:session")
            .unwrap();
        assert_eq!(spark.remaining, 95);
        assert_eq!(spark.pool.as_deref(), Some("codex_spark"));
        assert_eq!(balances.len(), 1);
        assert_eq!(balances[0].unit, "credits");
        assert_eq!(balances[0].balance_minor, Some(1450));
    }

    #[test]
    fn codex_individual_limit_fallback_and_malformed_payloads() {
        let workspace = json!({
            "rateLimits": {
                "individualLimit": { "remainingPercent": 45, "resetsAt": 2_000_000_000 }
            }
        });
        let (windows, _) = parse_codex_snapshot(&workspace);
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].id, "monthly");
        assert_eq!(windows[0].remaining, 45);

        let malformed = json!({
            "five_hour": { "utilization": 999 },
            "seven_day": { "usedPercent": "bad" },
            "extra_usage": { "monthly_limit": "nope" }
        });
        let (w, b) = parse_claude_snapshot(&malformed);
        assert_eq!(w, []);
        assert_eq!(b, []);
    }

    #[test]
    fn antigravity_keeps_gemini_and_claude_buckets_distinct() {
        let payload = json!({
            "_meta": {
                "antigravity": {
                    "quota": {
                        "buckets": [
                            { "id": "gemini-weekly", "name": "Gemini weekly", "group": "Gemini", "remainingPercent": 70, "resetsAt": 2_000_000_000 },
                            { "id": "claude-5h", "name": "Claude 5-hour", "group": "Claude", "remainingPercent": 10, "resetsAt": 1_999_000_000 }
                        ]
                    }
                }
            }
        });
        let (windows, _) = parse_antigravity_snapshot(&payload);
        assert_eq!(windows.len(), 2);
        let gemini = windows.iter().find(|w| w.id == "gemini-weekly").unwrap();
        let claude = windows.iter().find(|w| w.id == "claude-5h").unwrap();
        assert_eq!(gemini.pool.as_deref(), Some("gemini"));
        assert_eq!(gemini.remaining, 70);
        assert_eq!(claude.pool.as_deref(), Some("claude"));
        assert_eq!(claude.remaining, 10);
    }
}

#[test]
fn reset_windows_cover_exact_minute_boundaries() {
    for reset in [0, 59_999, 60_000, 119_999, 120_000, 120_001, u64::MAX] {
        let key = window_id(Some(reset), None);
        if reset < 120_000 {
            assert_eq!(key, 1);
        } else {
            let start = key * 60_000;
            assert!(start <= reset && reset - start < 60_000);
        }
        assert_eq!(window_id(Some(reset), Some(0)), 0);
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::*;

    #[kani::proof]
    fn codex_window_classification_respects_tolerance_and_never_confuses_5h_with_7d() {
        orbist_trace::skip!("Bounded Kani proof harness");
        let ms: u64 = kani::any();
        let kind = classify_codex_window_kind(Some(ms));
        if ms.abs_diff(FIVE_HOURS_MS) <= WINDOW_DURATION_TOLERANCE_MS {
            assert_eq!(kind, Some(CodexWindowKind::Session));
        } else if ms.abs_diff(SEVEN_DAYS_MS) <= WINDOW_DURATION_TOLERANCE_MS {
            assert_eq!(kind, Some(CodexWindowKind::Weekly));
        } else {
            assert_eq!(kind, None);
        }
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]
    use super::*;

    #[kani::proof]
    fn window_id__reset_minutes() {
        let explicit = kani::any();
        assert_eq!(window_id(kani::any(), Some(explicit)), explicit);
        assert_eq!(window_id(None, None), 1);
        assert_eq!(window_id(Some(0), None), 1);
        assert_eq!(window_id(Some(119_999), None), 1);
        assert_eq!(window_id(Some(120_000), None), 2);
        assert_eq!(window_id(Some(u64::MAX), None), 307_445_734_561_825);
    }

    #[kani::proof]
    fn window_key__explicit_or_first_nonzero_minute() {
        let minute = kani::any();
        let explicit = kani::any();
        let key = window_key(minute, explicit);
        match (explicit, minute) {
            (Some(id), _) => assert_eq!(key, id),
            (None, Some(n)) if n > 0 => assert_eq!(key, n),
            (None, _) => assert_eq!(key, 1),
        }
        kani::cover!(explicit.is_none() && key == 2);
        kani::cover!(explicit.is_none() && key == 307_445_734_561_825);
    }
}
