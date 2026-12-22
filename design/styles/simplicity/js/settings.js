// Settings. One surface per page: section name, setting, explanation and control share one line.
const PAGES = [
  ["Intelligence", [
    ["accounts", "Accounts", "sparkles", ["login", "subscription", "claude", "codex", "quota", "allowance"]],
    ["routing", "Routing", "route", ["models", "levels", "fallback"]],
    ["tokens", "Token optimization", "gauge", ["system 1", "savings", "compress"]],
    ["usage", "Usage & costs", "chart-column", ["spend", "price", "tokens"]],
    ["limits", "Limits & safeguards", "shield", ["budget", "timeout", "memory"]]]],
  ["Personal", [
    ["general", "General", "sliders-horizontal", ["login", "updates", "dictation", "reset", "uninstall", "delete"]],
    ["appearance", "Appearance", "palette", ["theme", "dark", "light", "size", "font", "language", "motion"]],
    ["keyboard", "Keyboard", "keyboard", ["shortcuts", "keys"]],
    ["panels", "Panels", "panel-left", ["layout", "rail"]]]],
  ["Workspace", [
    ["projects", "Projects", "folder", ["repo", "folder", "workspace"]],
    ["skills", "Skills", "book-open", ["runbooks", "workflow"]],
    ["automation", "Automation", "repeat", ["schedule", "cron"]]]],
  ["Connections", [
    ["devices", "Devices", "monitor", ["computer", "phone", "pair", "cloud", "sync"]],
    ["integrations", "Integrations", "plug", ["github", "slack", "mcp"]],
    ["secrets", "Secrets", "key", ["token", "password", "keyring"]]]],
  ["Developer", [["observe", "Observe", "flask-conical", ["trace", "session"]]]]
];
const pageInfo = id => PAGES.flatMap(g => g[1]).find(p => p[0] === id);

const srow = (label, hint, control, o = {}) => `<div class="srow ${o.cls || ""}" ${o.id ? `data-row="${o.id}"` : ""}><div class="lab">${o.icon || ""}<span>${o.raw ? label : T(label)}</span></div><div class="hint muted small">${hint ? (o.rawHint ? hint : T(hint)) : ""}</div><div class="ctl">${control || ""}</div></div>`;
const sec = (h, rows, o = {}) => ({ h, rows: rows.filter(Boolean), ...o });
const link = (label, act) => `<button type="button" class="btn" data-act="${esc(act)}">${T(label)}${ic("chevron-right", "s")}</button>`;
const more = (label, act) => ibtn("ellipsis", label, act);
const text = v => `<span class="muted">${T(v)}</span>`;
const plain = v => `<span>${v}</span>`;

// A risky action asks in its own row before it runs.
function risky(key, label, hint, verb, question, done) {
  if (S.confirm === key) return srow(label, question, btn("Cancel", "confirm:", { kind: "quiet" }) + btn(verb, "confirmed:" + (done || label), { kind: "danger" }), { cls: "asking" });
  return srow(label, hint, btn(verb + "…", "confirm:" + key, { kind: "danger" }));
}
const COMPUTERS = ["This computer", "studio-mac", "home-server"];
const onComputer = () => val("scope", "This computer");
const here = () => onComputer() === "This computer";
const scopeSec = (rows, remote) => sec("On a computer", [srow("Computer", here() ? "These settings stay here and do not sync." : "Online. Changes are applied there and confirmed here.", pick("scope", COMPUTERS, "This computer", "Computer")), ...(here() ? rows : remote || rows)]);

const pace = (label, used, plan, reset) => {
  const fast = used >= plan + 10;
  return `<div class="pace"><span class="small row"><span class="grow cut muted">${T(label)}</span><span class="num${fast ? " fast" : ""}">${used}%${fast ? ` · ${T("fast")}` : ""}</span></span><span data-css="position:relative;display:block">${meter(used, `${t(label)}: ${used}%`, fast)}<i class="goal" data-css="inset-inline-start:${plan}%"></i></span><span class="small muted">${T(reset)}</span></div>`;
};
const ACC = [
  ["claude", "Personal", "Max 20x, extra 12.40 of 50.00 USD", [["5-hour session", 48, 44, "resets in 3 h 10 min"], ["Weekly", 62, 55, "resets in 3 d 12 h"], ["Weekly, Fable", 72, 55, "resets in 3 d 12 h"]]],
  ["claude", "Team seat", "Team", [["5-hour session", 33, 42, "resets in 5 h 20 min"], ["Weekly", 52, 55, "resets in 3 d 12 h"], ["Weekly, Fable", 40, 55, "resets in 3 d 12 h"]]],
  ["codex", "Work", "Pro, extra 14.50 credits", [["5-hour session", 31, 52, "resets in 4 h"], ["Weekly", 51, 46, "resets in 4 d 6 h"]]],
  ["codex", "Studio", "Plus", [["5-hour session", 12, 20, "resets in 3 h"], ["Weekly", 32, 45, "resets in 4 d 6 h"]]],
  ["antigravity", "Personal", "AI Pro", [["Gemini, weekly", 74, 40, "resets in 2 d"], ["Claude, 5 hours", 22, 40, "resets in 2 h 40 min"]]],
  ["gemini", "Personal", "API key", [["Month", 29, 70, "resets in 9 d"]]],
  ["cursor", "Pro", "Pro", [["Plan", 55, 56, "resets in 9 d"]]],
  ["pi", "OpenRouter", "18 USD credit", [["Credit", 22, 30, "reset time unknown"]]]
];
const SKILLS = [
  ["Rigor levels", "What Quick, Default and Careful ask of a change", true], ["Delivery judgment", "How crewmates judge checks and readiness to merge", true],
  ["Batched pull requests", "Merge approved changes as one batch", false], ["Pull request comments", "A crewmate answers comments until it merges", true],
  ["Testing rules", "Testing guidance for plans and code changes", true], ["Commit and PR naming", "Conventional names for commits and branches", true],
  ["Common workflows", "How to plan, build, fix and research", true], ["Casual projects", "Setting up small projects for fun", true],
  ["Heartbeat", "A look over work that waits after 55 quiet minutes", true], ["Programs", "Work a script can decide becomes a program", true],
  ["Computer cleanup", "Choose which leftovers to stop or delete", true], ["Outside work items", "Tell the ticket how the work ended", true],
  ["Moving secrets in", "Move secrets into Secrets, no agent sees a value", true], ["Feedback", "Turns /feedback into an issue you review", true],
  ["Lessons", "Guidance for learning and practising", true], ["Advanced architecture", "Map a project and see what a change moves. Experimental.", false],
  ["Formal verification", "Check each rule across many cases. Experimental.", false]
];
const RULES = [
  ["Morning review", "clock", "orbist", "Every day at 08:30", "Draft"], ["Dependency sweep", "calendar", "orbist", "Monday at 09:00", "On"],
  ["New email from a customer", "mail", "fieldnotes", "When it happens", "On"], ["Release day check", "circle-check", "orbist", "Friday at 16:00", "Paused"]
];
const KEYS = [
  ["Talking", [["Search", "Ctrl+K"], ["Main message", "Ctrl+L"], ["Switch project", "Ctrl+Tab"], ["Record or accept", "Alt+M"], ["Abandon recording", "Alt+B"]]],
  ["Cards", [["Open cards", "Ctrl+J"], ["Previous card", "Ctrl+Shift+["], ["Next card", "Ctrl+Shift+]"], ["Put card aside", "Ctrl+Shift+X"], ["Put every card aside", "Ctrl+Alt+X"], ["Maximize the card", "Ctrl+Shift+E"], ["Find in this card", "Ctrl+F"], ["Point at a part", "Ctrl+Shift+A"]]],
  ["Tasks", [["Task board", "Ctrl+B"], ["Find a task", "Ctrl+Shift+F"], ["Previous crewmate", "Alt+←"], ["Next crewmate", "Alt+→"]]],
  ["Windows", [["Settings", "Ctrl+,"], ["Larger text", "Ctrl+="], ["Smaller text", "Ctrl+−"], ["Usual text size", "Ctrl+0"], ["Close or go back", "Esc"]]]
];
const keyOf = (name, first) => S.keys[name] ?? first;
const INTEG = [
  ["GitHub", "git-branch", "Healthy, as octo-example", [["Read repositories", "Always"], ["Open pull requests", "Ask me"], ["Merge pull requests", "Ask me"], ["Create issues", "Off"], ["Delete branches", "Off"]]],
  ["Google", "mail", "Healthy, as octo@example.com", [["Read mail", "Ask me"], ["Send mail", "Off"], ["Read calendar", "Always"], ["Change calendar", "Off"]]],
  ["Slack", "message-square", null, [["Read #crew", "Always"], ["Post to #crew", "Ask me"], ["Upload files", "Off"]]],
  ["mcp-files", "plug", "Healthy, runs ./tools/mcp-files on home-server", [["Read files", "Always"], ["Write files", "Ask me"]]],
  ["Team search", "plug", "Healthy, at mcp.example.com", [["Search", "Always"]]]
];
const SECRETS = [["NPM_TOKEN", "codex", "ORB-28"], ["STRIPE_TEST_KEY", "codex", "ORB-26"], ["SENTRY_DSN", "claude", "ORB-27"], ["OPENAI_API_KEY", null, null]];
const RUNS = Array.from({ length: 30 }, (_, i) => [({ 19: 172, 25: 90, 26: 170, 27: 70, 28: 470, 29: 1300 })[i] || 0, i < 8 ? `${23 + i} Nov` : `${i - 7} Dec`]);

const SP = {
  accounts() {
    const groups = [...new Set(ACC.map(a => a[0]))];
    return {
      lede: "Your AI subscriptions. The mark on each bar is an even pace; “fast” is well ahead of it.", action: `<span class="muted small">${T("Read at 09:40")}</span>${ibtn("refresh-cw", "Read again", "said:Read again just now")}${btn("Add account", "menu:pick:addacc", { kind: "primary", icon: "plus" })}`,
      secs: [
        ...groups.map(g => sec(AGENTS[g].name, ACC.filter(a => a[0] === g).map(([id, name, plan, q, extra]) => `<div class="arow"><div class="lab">${agent(id, 1.5)}<span><span class="strong">${esc(name)}</span><br><span class="small muted">${T(plan)}</span></span></div><div class="paces">${q.map(x => pace(...x)).join("")}</div><div class="ctl">${ibtn("ellipsis", t("More for {name}", { name }), "menu:acc")}</div>${extra ? `<p class="small muted extra">${T(extra)}</p>` : ""}</div>`))),
        sec("Sharing work", ["Claude", "Codex"].map(n => srow(n, "How work is split between your two accounts", seg("spread:" + n, ["Spread", "One at a time"], "Spread", n)))),
        sec("First mate", [srow("Model", "Orbist itself runs on this", pick("fm:model", ["claude-sonnet-5-5", "gpt-5.5-codex", "gemini-3-pro"], "claude-sonnet-5-5", "Model")), srow("Account", "", pick("fm:acc", ["Claude · Personal", "Claude · Team seat", "Codex · Work"], "Claude · Personal", "Account"))]),
        sec("Reading usage", [srow("Read Claude usage", "May contact Anthropic's usage endpoint", pick("poll:every", ["Every minute", "Every 5 minutes", "Every 15 minutes", "Never"], "Every minute", "How often"))]),
        sec("Agent versions", [srow("Claude on this computer", "2.0.0 is installed, 2.1.0 is available. 1 session is active, so it can't update yet.", btn("Check again", "said:Still 1 active session")), srow("Codex on studio-mac", `0.142.0 ${T("is installed, 0.143.0 is available. Run")} <code dir="ltr">brew upgrade --cask codex</code>`, btn("Copy", "copy", { icon: "copy" }), { rawHint: true })])
      ]
    };
  },
  routing() {
    const L = [["Level 1", "One step, one file", "Gemini", "Pi"], ["Level 2", "A few steps in one area", "Codex", "Claude"], ["Level 3", "Many files, with tests", "Claude", "Codex"], ["Level 4", "A long plan, or saved data", "Claude", "Nothing else, wait"]];
    const names = ["Claude", "Codex", "Antigravity", "Gemini", "Cursor", "Pi", "Nothing else, wait"];
    return {
      lede: "Where each kind of task goes first, and what it falls back to.",
      secs: [
        sec("Mode", [srow("Routing mode", { Active: "Tasks go where this page says.", Preview: "Orbist only notes where a task would have gone.", Upstream: "Orbist's own defaults decide." }[val("route", "Active")], seg("route", ["Active", "Preview", "Upstream"], "Active", "Routing mode"))]),
        sec("Levels", L.map(([l, h, a, b]) => srow(l, h, `<span class="pair">${pick("r1:" + l, names.slice(0, -1), a, t(l) + ", " + t("first"))}<span class="muted small">${T("then")}</span>${pick("r2:" + l, names, b, t(l) + ", " + t("then"))}</span>`))),
        sec("Choosing", [srow("Prefer the account with more left", "Between accounts that fit equally well", sw("r:left", true, "Prefer the account with more left")), srow("Latest choice", "Migrate device grants went to Claude on home-server: level 3, 3 free slots. Antigravity was skipped, 26% left.", link("Open", "open:ORB-31"))]),
        scopeSec([srow("Workload", { Balanced: "Work shares this computer with you.", Background: "Work slows down while you use this computer.", Dedicated: "Work may use everything.", Paused: "No new work starts here." }[val("preset", "Balanced")], seg("preset", ["Dedicated", "Balanced", "Background", "Paused"], "Balanced", "Workload")), srow("Agents at once", "Your policy allows up to 2 here", seg("slots", ["1", "2"], "2", "Agents at once"))])
      ]
    };
  },
  tokens() {
    const on = val("s1", false);
    const sub = (k, l, h, v) => srow(l, h, sw("s1:" + k, v, l, on ? {} : { disabled: true }));
    return {
      lede: "Smaller models and local rules can reduce token use. Calls to a provider may cost money.",
      secs: [
        sec("Last 30 days", [`<div class="srow figs">${figures([["Saved, estimated", "6.8M"], ["Spent on it", "890k, $0.14"], ["Net", "5.9M"], ["Counted in", "Orbist, Claude, Codex, OpenCode"]])}</div>`]),
        sec("System 1", [srow("Use System 1", on ? "On" : "Off. Needs a provider key.", sw("s1", false, "Use System 1")), srow("Order of models", "The first that answers decides", pick("s1:chain", ["Clef, Clairic, Jev, cheapest", "Jev, cheapest", "Cheapest only"], "Clef, Clairic, Jev, cheapest", "Order of models")), sub("skills", "Pick skills", "Adds only the skill descriptions a task needs", true), sub("out", "Shorten tool output", "Keeps errors. The full output is stored.", true), sub("mcp", "Shorten tool lists", "Trims long MCP lists", true), sub("terse", "Ask for short answers", "Also asks to reuse existing code", false), sub("cli", "Also outside Orbist", "Hooks for Claude, Codex and OpenCode in your terminal", true)]),
        sec("Learning", [srow("Learn my preferences", "Remembers your corrections for later tasks. Uses tokens.", sw("learn", false, "Learn my preferences"))]),
        sec("Helpers", [srow("Web search", "Built in", link("Add a service", "said:Add a search service")), srow("Pictures", "", pick("img", ["gpt-image-1", "None"], "gpt-image-1", "Pictures"))])
      ]
    };
  },
  usage() {
    const cost = val("u:as", "Tokens") === "Cost";
    const max = 1300;
    const M = [["codex", "gpt-5.5-codex", 1300, "$0.00"], ["claude", "claude-sonnet-5-5", 799, "$3.02"], ["antigravity", "gemini-3-pro", 96, "$0.55"], ["cursor", "composer-2", 77, "$0.45"]];
    const k = v => v >= 1000 ? (v / 1000).toFixed(1) + "M" : v + "k";
    return {
      lede: "What the crew spent, by day, project and model.", action: pick("u:period", ["7 days", "30 days", "90 days"], "30 days", "Period") + pick("u:work", ["All projects", "orbist", "fieldnotes"], "All projects", "Project") + pick("u:acc", ["All accounts", "Claude", "Codex", "Antigravity", "Cursor"], "All accounts", "Account"),
      secs: [
        sec("Total", [`<div class="srow figs">${figures([["Tokens", "2.3M"], ["Each day", "75k"], ["Each task", "323k"], ["API charges, reported", "$3.02"], ["API cost, estimated", "$4.02"]])}</div>`]),
        sec("Each day", [`<div class="srow figs"><div class="bars" role="img" aria-label="${T("Tokens each day")}: ${RUNS.filter(r => r[0]).map(r => `${r[1]} ${k(r[0])}`).join(", ")}">${RUNS.map(([v, d], i) => `<span data-tip="${d}: ${k(v)}"><span class="small num">${v === max ? k(v) : ""}</span><i data-css="height:${v ? Math.max(3, v / max * 100) : 0}%"></i></span>`).join("")}</div><p class="row small muted barfoot"><span class="grow">${RUNS[0][1]}</span><span>${T("Today")}</span></p></div>`]),
        sec("By project", [["orbist", 60, "1.4M"], ["Orbist itself", 29, "659k"], ["fieldnotes", 11, "250k"]].map(([n, p, v]) => srow(n, `<span class="barline">${meter(p, `${p}%`)}</span>`, `<span class="num fig">${v}</span>`, { rawHint: true, raw: true }))),
        sec("By model", M.map(([a, n, v, c]) => srow(esc(n), `<span class="barline">${meter(v / max * 100, k(v))}</span>`, `<span class="num fig">${cost ? c : k(v)}</span>`, { rawHint: true, raw: true, icon: agent(a, 1.25) })), { ctl: seg("u:as", ["Tokens", "Cost"], "Tokens", "Show") }),
        sec("Tasks", ["ORB-28", "ORB-26", "ORB-31", "ORB-27"].map(id => srow(TASKS[id].title, id, `<span class="num fig">${TASKS[id].tokens}</span>`, { icon: agent(TASKS[id].agent, 1.25) })).concat(srow("Claude may run out early", "Weekly allowance ends about 30 minutes before its reset. ORB-31 and ORB-27 would wait, or move to Codex.", link("Routing", "set:routing"))))
      ]
    };
  },
  limits() {
    const r = (id, l, h, o, d) => srow(l, h, seg("lim:" + id, o, d, l));
    return {
      lede: "When work pauses, stops or asks you first.",
      secs: [
        sec("Spending", [srow("Ask before a task spends more than", "Counts API charges, not subscriptions", `<span class="money"><span class="muted">USD</span>${field("lim:usd", "5.00", "Ask before a task spends more than", { inputmode: "decimal" })}</span>`), srow("Usage reporting", "Counts tokens for the Usage page. Stays on your computers.", sw("lim:report", true, "Usage reporting"))]),
        sec("Quiet work", [r("silence", "No output for", "Orbist looks whether the agent still runs", ["5 min", "10 min", "30 min"], "10 min"), r("prog", "No progress for", "The task stops and asks you", ["10 min", "30 min", "60 min"], "30 min"), r("dur", "Longest run", "Then it asks to go on", ["Off", "1 h", "2 h"], "2 h")]),
        sec("One command", [r("cmd", "Longest time", "Then it is ended", ["10 min", "30 min", "60 min"], "30 min"), r("mem", "Most memory", "", ["4 GB", "8 GB", "16 GB"], "8 GB")]),
        sec("Long conversations", [r("sum", "Summarize at", "", ["Automatic", "Each model's limit"], "Automatic"), r("ctx", "Never above", "Tokens", ["Off", "100k", "200k"], "Off"), r("turn", "Warn about a message above", "Tokens", ["50k", "100k", "200k"], "200k"), r("cc", "Keep Claude's cache", "", ["Off", "5 min", "1 h"], "5 min"), r("cx", "Keep Codex's cache", "", ["Off", "5 min", "1 h"], "5 min")]),
        sec("Every task gets", [srow("Instructions and skills", "Your global instructions and 2 skills", link("Edit", "set:skills"))])
      ]
    };
  },
  general() {
    const ch = val("g:ch", "Stable");
    return {
      lede: "How Orbist starts, talks and keeps its files.",
      secs: [
        sec("Everyday", [srow("Start at login", "", sw("g:login", false, "Start at login")), srow("Notify me when my first mate needs me", "", sw("g:notify", true, "Notify me when my first mate needs me")), srow("Ask before restarting while work runs", "Ask for confirmation before pausing active tasks to restart the service", sw("g:ask", true, "Ask before restarting while work runs"))]),
        sec("Working files", [srow("Keep a closed task's working files", "Off removes eligible copies at the next sweep after closure", sw("g:keep", true, "Keep a closed task's working files")), srow("How long to keep working files", "Only clean copies whose changes are saved elsewhere are removed", seg("g:days", ["1 day", "7 days", "30 days", "Forever"], "Forever", "How long to keep working files"))]),
        sec("Permissions", [srow("Claude crewmates", "Claude Code runs without its own prompts. Orbist asks before publish, deploy, secrets and spend.", text("Orbist approves")), S.set["g:revoked"] ? srow("npm test", "orbist, any computer", text("Ended"), { cls: "code1" }) : srow("npm test", "orbist, any computer", btn("End", "put:g:revoked|1"), { cls: "code1" })]),
        sec("Dictation", [srow("Base URL", "Used when you record to cloud", field("g:url", "https://api.example.com/v1", "Base URL", { dir: "ltr" })), srow("Model", "", field("g:model", "whisper-1", "Model", { dir: "ltr" })),
          srow("API key", S.set["g:checked"] ? "It answered." : "Optional · blank keeps key for same URL", `<span class="pair">${field("g:key", "", "API key", { type: "password", autocomplete: "off" })}${btn("Verify", "put:g:checked|1")}</span>`)], { local: true }),
        sec("Updates", [srow("Release channel", "Orbist v0.1.0", seg("g:ch", ["Stable", "Nightly"], ch, "Release channel")), srow("Install updates automatically", S.set["g:upd"] ? "This is the latest version." : "Only while no task runs", `<span class="pair">${btn("Check for updates", "put:g:upd|1")}${sw("g:auto", false, "Install updates automatically")}</span>`)], { local: true }),
        sec("Start over", S.set["g:over"] ? [
          risky("purge", "Purge task data", "Erases saved task attempts. Keeps settings, other service data, history and project folders.", "Purge", "Erase all saved task attempts now?"),
          risky("wipe", "Delete all local data", "Erases engine state, attempts, requests, approvals, effects and checkpoints. Keeps desktop settings, devices, credentials, history and project folders.", "Delete", "Erase all of this from this computer now?"),
          risky("reset", "Reset this computer", "Erases local data, settings, traces, checkout leases, Orbist credentials and autostart, then quits. Keeps projects, checkouts and provider logins.", "Reset", "Reset Orbist on this computer and quit?"),
          risky("gone", "Remove the app", "Erases local data, settings, traces, checkout leases, Orbist credentials, autostart, app, launcher and icons, then quits. Keeps projects, checkouts and provider logins.", "Uninstall", "Remove Orbist from this computer and quit?")
        ] : [srow("Erase, reset or remove", "Nothing happens before you confirm it", btn("Show", "toggle:g:over"))])
      ]
    };
  },
  appearance() {
    const mode = S.themeSet || (S.theme === "dark" ? "Dark" : "Light");
    S.set.theme = mode; S.set.size = S.size + "%"; S.set.still = S.still; S.set.lang = { en: "English", de: "Deutsch", ar: "العربية" }[S.lang];
    return {
      lede: "Size, color, fonts and sound.", action: btn("Restore defaults", "restorelook"),
      secs: [
        sec("Look", [srow("Theme", "", seg("theme", ["System", "Dark", "Light"], "Dark", "Theme")), srow("Other palette", "Your own palettes are files in ~/Orbist/themes", pick("palette", ["None", "Tokyo Night", "Dracula", "Catppuccin Mocha", "Make my own…"], "None", "Other palette")), srow("Size", "", seg("size", ["80%", "90%", "100%", "110%", "125%", "150%"], "100%", "Size")), srow("Language", "", pick("lang", ["English", "Deutsch", "العربية"], "English", "Language")), srow("Reduce motion", "Nothing turns while agents work", sw("still", false, "Reduce motion"))]),
        sec("Cards", [srow("Default card size", "", seg("ap:card", ["Usual", "Wide", "Full", "Maximized"], "Usual", "Default card size")), srow("Keep cards maximized", "Remembers it for the next card", sw("ap:max", false, "Keep cards maximized")), srow("Show views side by side", "On wide windows", sw("ap:side", true, "Show views side by side"))]),
        sec("Crew", [srow("Model names", "Under each agent's name", sw("ap:model", true, "Model names")), srow("Group crew by project", "In Global", sw("ap:group", true, "Group crew by project"))]),
        sec("Fonts", [srow("App", "", pick("f:app", ["Geist", "System"], "Geist", "App")), srow("Reading", "", pick("f:read", ["Same as the app", "Geist", "System"], "Same as the app", "Reading")), srow("Code", "", pick("f:code", ["Geist Mono", "JetBrains Mono", "System"], "Geist Mono", "Code"))]),
        sec("Sound", [srow("Ambient music", "Plays while the crew works", sw("ap:music", false, "Ambient music"))])
      ]
    };
  },
  keyboard() {
    const q = (S.set["q:keys"] || "").toLowerCase();
    const secs = KEYS.map(([h, rows]) => sec(h, rows.filter(([n, k]) => (t(n) + keyOf(n, k)).toLowerCase().includes(q)).map(([n, k]) => {
      const cur = keyOf(n, k), rec = S.record === n;
      return srow(n, rec ? (S.clash ? `<span class="state failed">${T("{key} is used by {name}.", { key: S.clash[0], name: t(S.clash[1]) })}</span>` : T("Press the new keys, or Esc to cancel.")) : "", rec ? (S.clash ? btn("Use it here", "takekey") : "") + btn("Cancel", "record:", { kind: "quiet" }) : `<kbd dir="ltr">${esc(cur || t("None"))}</kbd>${btn("Change", "record:" + n, { kind: "quiet", "aria-label": `${t("Change")}: ${t(n)}` })}${cur !== k ? btn("Reset", "resetkey:" + n, { kind: "quiet" }) : ""}`, { rawHint: true });
    }), { duo: true })).filter(s => s.rows.length);
    return { lede: "Shortcuts work only while Orbist is in front.", action: `<span data-css="width:14rem">${search("q:keys", "Search keys")}</span>${seg("k:preset", ["Orbist", "Tmux"], "Orbist", "Preset")}`, secs: secs.length ? secs : [sec("", [`<p class="srow muted">${T("No match")}</p>`])] };
  },
  panels() {
    const P = [["Activity", "What happened, newest first"], ["Tasks", "Tasks by state"], ["Knowledge", "Shows once there is knowledge"], ["Automation", "Next runs"], ["Batches", "Steps of a batch"], ["Standup notes", "Your own panel, 2 projects"]];
    const shown = P.filter(p => (S.set["panel:" + p[0]] || "") === "Open").length;
    return {
      lede: "Keep a panel open beside the crew, or leave it behind its button.", action: btn("Reset to defaults", "resetpanels", { off: !shown }),
      secs: [sec("Panels", P.map(([n, h]) => srow(n, h, `<span class="pair">${pick("side:" + n, ["Left", "Right"], ["Activity", "Tasks", "Knowledge"].includes(n) ? "Left" : "Right", t("Side of {name}", { name: t(n) }))}${seg("panel:" + n, ["Open", "Button", "Hidden"], n === "Standup notes" ? "Hidden" : "Button", n)}</span>`))), sec("Your own", [srow("Make a panel", "Describe it, and a crewmate builds it", link("Ask", "ask:Make a panel that shows "))])]
    };
  },
  projects() {
    return {
      lede: "One line each. Open a project for its settings.", action: btn("Add project", "menu:pick:addproj", { kind: "primary", icon: "plus" }),
      secs: [
        sec("Your projects", [["orbist", "folder", "~/work/orbist", "1 repository, pull requests", "Ready"], ["fieldnotes", "zap", "~/work/fieldnotes", "No repository", "Ready"], ["apps", "code", "~/work/apps", "2 repositories, pull requests", null]].map(([n, i, p, r, ok]) => `<button type="button" class="srow go inset" data-act="set:projects/${n}"><div class="lab">${ic(i)}<span class="strong">${n}</span></div><div class="hint small muted"><code dir="ltr">${p}</code><span class="gap">${T(r)}</span></div><div class="ctl"><span class="small">${ok ? text(ok) : state("need", t("No computer can run it"))}</span>${ic("chevron-right", "s")}</div></button>`)),
        sec("New projects", [srow("Folder", "Where a new project goes", field("p:dir", "~/work", "Folder", { dir: "ltr" })), srow("Task key", "The letters before a task number", field("p:key", "ORB", "Task key", { dir: "ltr" }))]),
        sec("Workspaces", [srow("default", "3 projects", text("Active")), srow("New workspace", "", `<span class="pair">${field("p:ws", "", "Workspace name", { placeholder: "Workspace name" })}${btn("Create", "said:Workspace created")}</span>`)])
      ]
    };
  },
  "projects/one"(name) {
    const broken = name === "apps" && !S.set["fixed"];
    const auto = [["Open a pull request", true], ["Run checks", true], ["Ask another agent to review", false], ["Merge", false], ["Deploy", false]];
    return {
      title: name, up: ["projects", "Projects"], lede: "Where its work lives and how changes leave it.",
      secs: [
        sec("Ready to run", [srow(broken ? "No computer can run it" : "Ready", broken ? "It needs a Mac, and studio-mac is not allowed to run it." : "Checked 4 minutes ago", broken ? btn("Allow studio-mac", "put:fixed|1", { kind: "primary" }) : btn("Check again", "said:Everything is ready"), { icon: `<span class="state ${broken ? "need" : "done"}">${ic(broken ? "circle-alert" : "circle-check")}</span>` })]),
        sec("About", [srow("Name", "", field("p1:name", name, "Name")), srow("Goal", "", field("p1:goal", name === "fieldnotes" ? "Make field research searchable" : "Build a local-first workspace for delegated work", "Goal"), { cls: "widectl" }), srow("Icon", "", seg("p1:icon", ["Folder", "Bolt", "Branch", "Book", "Code"], "Folder", "Icon")), srow("Instructions", "AGENTS.md, 42 lines", link("Edit", "said:Opened AGENTS.md")), srow("Living spec", "Orbist keeps docs/product.md up to date", sw("p1:spec", true, "Living spec"))]),
        sec("Code", [srow("Folder", "", path("~/work/" + name)), name === "fieldnotes" ? null : srow("Repository", "github.com/octo-example/" + name, link("Change", "said:Pick a repository")), name === "fieldnotes" ? null : srow("Goes into", "The branch finished work lands on", path("main")), name === "fieldnotes" ? null : srow("Changes leave as", { "Pull request": "Opened for review", "Local merge": "Merged on this computer", Batch: "Several tasks in one pull request" }[val("p1:out", "Pull request")], seg("p1:out", ["Pull request", "Local merge", "Batch"], "Pull request", "Changes leave as"))]),
        sec("Without asking", auto.map(([l, v]) => srow(l, "", sw("p1:auto:" + l, v, l))), { duo: true }),
        sec("How careful", [srow("Rigor", { Quick: "One check, no review", Default: "Checks and a self-review", Careful: "Checks and a second agent's review" }[val("p1:rigor", "Default")], seg("p1:rigor", ["Quick", "Default", "Careful"], "Default", "Rigor")), srow("Ask before tools", "Agents ask before each tool, not only before commands that change something outside", sw("p1:tools", false, "Ask before tools")), srow("Runs on", "", pick("p1:on", ["Any computer", "This computer", "home-server"], "Any computer", "Runs on"))]),
        sec("Tags", [srow("bug", "Something that used to work and is broken now", more("Edit bug", "said:Edit the tag")), srow("feature", "Something people can do that they could not before", more("Edit feature", "said:Edit the tag")), srow("New tag", "", `<span class="pair">${field("p1:tag", "", "Tag name", { placeholder: "Tag name" })}${btn("Add", "said:Tag added")}</span>`)])
      ]
    };
  },
  skills() {
    const row = ([n, h, on], own) => srow(n, S.set["sk:" + n + ":open"] ? `${T(h)}<span class="reader">${T("When")}: ${T("a task matches this skill.")}<br>${T("Steps")}: ${T("read the project's rules, do the work, check it, say what changed.")}<br>${btn(own ? "Edit" : "Make your own", "said:" + (own ? "Opened the editor" : "Copied. Edit your version."))}</span>` : T(h), `${btn(S.set["sk:" + n + ":open"] ? "Close" : "View", "toggle:sk:" + n + ":open", { kind: "quiet", "aria-label": `${t("View")}: ${t(n)}` })}${sw("sk:" + n, on, n)}`, { rawHint: true });
    return {
      lede: "Guidance and workflows your crew follows. Runbooks now live here.", action: btn("Open folder", "said:Opened ~/.local/state/orbist/skills") + btn("New skill", "ask:Write a skill that ", { kind: "primary", icon: "plus" }),
      secs: [sec("Yours", [row(["Release checklist", "Steps before every release of the app", true], true), row(["Weekly tidy", "Close stale branches and old drafts", false], true)], { duo: true }), sec("Built in", SKILLS.map(s => row(s)), { duo: true })]
    };
  },
  automation() {
    const paused = val("au:pause", false);
    return {
      lede: "Work your first mate starts on its own.", action: `<label class="row"><span>${T("Pause all")}</span>${sw("au:pause", false, "Pause all")}</label>${btn("New automation", "set:automation/new", { kind: "primary", icon: "plus" })}`,
      secs: [
        sec("Rules", RULES.map(([n, i, p, w, s]) => `<button type="button" class="srow go inset" data-act="set:automation/${esc(n)}"><div class="lab">${ic(i)}<span class="strong">${T(n)}</span></div><div class="hint small muted"><span>${T(w)}</span><span class="gap">${p}</span></div><div class="ctl"><span class="small">${paused || s === "Paused" ? state("stopped", t("Paused")) : text(s)}</span>${ic("chevron-right", "s")}</div></button>`)),
        sec("Inbox", [srow("Update dependencies", "Pull request on github.com. Refused, because no rule allows it.", link("Look", "said:Opened the pull request"))]),
        sec("Kept running", [["Dev server on port 3000", "This computer, checked 2 min ago"], ["Build watcher", "studio-mac, checked 14 min ago"]].map(([n, h]) => srow(n, h, btn("Check", "said:Running") + btn("Stop", "said:Stopped", { kind: "danger" }))))
      ]
    };
  },
  "automation/one"(name) {
    const fresh = name === "new";
    const on = S.set["ar:on"];
    return {
      title: fresh ? "New automation" : name, up: ["automation", "Automation"], lede: on ? "On. Next run tomorrow at 08:30." : "Draft. It does not run yet.", action: (fresh ? "" : S.confirm === "rule" ? `<span class="small">${T("Delete this rule?")}</span>${btn("Cancel", "confirm:", { kind: "quiet" })}${btn("Delete", "confirmed:Rule deleted", { kind: "danger" })}` : btn("Delete", "confirm:rule", { kind: "danger" })) + btn(on ? "Pause" : "Turn on", "toggle:ar:on", { kind: on ? "" : "primary" }),
      secs: [
        sec("When", [srow("Repeats", "", `<span class="pair">${pick("ar:when", ["Every day", "Every weekday", "Every Monday", "When something happens"], "Every day", "Repeats")}<span class="muted">${T("at")}</span><span data-css="width:5rem">${field("ar:time", "08:30", "Time", { dir: "ltr" })}</span>${pick("ar:zone", ["Europe/Berlin", "UTC", "America/New_York"], "Europe/Berlin", "Time zone")}</span>`), srow("Next runs", "Tuesday, Wednesday and Thursday at 08:30", "")]),
        sec("What happens", [srow("Ask Orbist", "", field("ar:ask", fresh ? "" : "Look over what landed overnight, then tell me what needs me first.", "Ask Orbist", { placeholder: "What should happen?" }), { cls: "widectl" }), srow("Only if", "", field("ar:if", "", "Only if", { placeholder: "Optional condition" }), { cls: "widectl" })]),
        sec("Where", [srow("Project", "", pick("ar:p", ["orbist", "fieldnotes"], "orbist", "Project")), srow("Wait between runs", "", pick("ar:gap", ["30 min", "1 h", "4 h"], "30 min", "Wait between runs"))]),
        sec("Try it", [srow("Preview", S.set["ar:prev"] ? "Would ask Claude on this computer. Nothing was started." : "Shows what a run would do. Nothing starts.", btn("Preview", "put:ar:prev|1"))]),
        fresh ? null : sec("History", [srow("No runs yet", "", "")])
      ].filter(Boolean)
    };
  },
  devices() {
    const d = [["This computer", "laptop", "Claude, Codex", ["done", "Up to date"], null], ["studio-mac", "monitor", "No accounts", ["done", "Up to date"], "studio-mac"], ["home-server", "server", "Claude", ["working", "Updating, 42%"], "home-server"], ["iPhone", "smartphone", "Phone, paired 2 weeks ago", ["done", "Connected"], "phone"]];
    return {
      lede: "Where your first mates live and which devices reach them.", action: btn("Add a phone", "pair") + btn("Add a computer", "pair:computer", { kind: "primary", icon: "plus" }),
      secs: [
        S.set["dv:ask"] ? null : sec("Asks to connect", [srow("A desktop, as a worker", `${T("Its fingerprint must match the one on its screen")}: <code dir="ltr">7F3A 91C0 5E2D 88B4</code>`, btn("Refuse", "put:dv:ask|1") + btn("Allow", "put:dv:ask|1", { kind: "primary" }), { rawHint: true, icon: `<span class="state need">${ic("circle-alert")}</span>` })]),
        sec("Devices", d.map(([n, i, a, s, to]) => { const inner = `<div class="lab">${ic(i)}<span class="strong">${T(n)}</span></div><div class="hint small muted">${T(a)}</div><div class="ctl"><span class="small">${s[0] === "done" ? text(s[1]) : state(s[0], t(s[1]))}</span>${to ? ic("chevron-right", "s") : ""}</div>`; return to ? `<button type="button" class="srow go inset" data-act="set:devices/${to}">${inner}</button>` : `<div class="srow">${inner}</div>`; })),
        sec("First mates", [srow("Global", "Lives on this computer", ""), srow("orbist", "Lives on this computer", ""), srow("fieldnotes", "Lives on home-server", S.confirm === "take" ? btn("Cancel", "confirm:", { kind: "quiet" }) + btn("Move it here", "confirmed:Moved to this computer", { kind: "primary" }) : btn("Take over…", "confirm:take"))]),
        sec("Personal cloud", [srow("Copy of your work", "Local only. No cloud copy exists.", link("Open", "set:devices/cloud"))])
      ].filter(Boolean)
    };
  },
  "devices/one"(id) {
    const up = ["devices", "Devices"];
    if (id === "phone") return { title: "iPhone", up, lede: "Connected. Last contact 14:31.", secs: [sec("May do", [srow("Read tasks and cards", "", text("Always")), srow("Send messages and answer questions", "", sw("ph:write", true, "Send messages and answer questions")), srow("Approve new devices", "Also lets it end access of others", sw("ph:dev", false, "Approve new devices")), srow("Allow commands", "Only a computer can do this", text("Never"))]), sec("Remove", [risky("ph", "Remove this phone", "Ends its access at once and erases what it stored", "Remove", "End access for iPhone now?", "Phone removed")])] };
    if (id === "cloud") {
      const net = val("cl:net", "Online"), at = val("cl:at", "Local");
      return { title: "Personal cloud", up, lede: "Where your work is copied, and how you get it back.", secs: [
        sec("Network", [srow("Orbist may use the network", { Online: "Everything works.", Privacy: "Your computers and agents connect. Orbist's own services do not.", Offline: "Nothing leaves this computer." }[net], seg("cl:net", ["Online", "Privacy", "Offline"], "Online", "Orbist may use the network"))]),
        sec("Copy", [srow("Kept in", { Local: "Only on your paired computers. There is no cloud recovery.", "Orbist Managed": "Encrypted, up to 100 MB. Needs an Orbist account.", Cloudflare: "Encrypted, in your own account.", Docker: "Encrypted, on your own server." }[at], seg("cl:at", ["Local", "Orbist Managed", "Cloudflare", "Docker"], "Local", "Kept in")), srow("Last copy", at === "Local" ? "None" : "Waiting for you to sign in", at === "Local" ? "" : btn("Sign in", "said:Opened your browser", { kind: "primary" })), srow("Include uncommitted work", "", sw("cl:raw", false, "Include uncommitted work", at === "Local" ? { disabled: true } : {})), srow("Include secrets", "Encrypted for your computers only", sw("cl:sec", false, "Include secrets", at === "Local" ? { disabled: true } : {}))]),
        sec("Recovery", [srow("Recovery kit", "One key, shown once. Store it offline.", btn("Export…", "said:Confirm offline storage first", { off: at === "Local" })), srow("Recover on this computer", "Shows what would be replaced first", btn("Recover…", "said:Choose a copy first", { off: at === "Local" }))])] };
    }
    const srv = id === "home-server";
    return { title: id, up, lede: srv ? "Updating to 0.1.0, 42%. Running work finishes first." : "Up to date. Last contact 14:31.", action: btn("Remove…", "confirm:dev", { kind: "danger" }), secs: [
      S.confirm === "dev" ? sec("Remove", [srow("Remove " + id, "2 tasks run there. They stop at their next checkpoint.", btn("Cancel", "confirm:", { kind: "quiet" }) + btn("Remove", "confirmed:Computer removed", { kind: "danger" }), { raw: true })]) : null,
      sec("Now", [`<div class="srow figs">${figures(srv ? [["Processor", "38%"], ["Memory free", "21 of 64 GB"], ["Disk free", "410 GB"], ["Tasks", "3"], ["Power", "Mains"]] : [["Processor", "12%"], ["Memory free", "9 of 32 GB"], ["Disk free", "180 GB"], ["Tasks", "1"], ["Power", "Mains"]])}</div>`]),
      sec("Work", [srow("Takes work", { Auto: "Orbist may send tasks here.", "Only when I pick it": "Tasks come here only if you choose it.", Paused: "No new tasks. Running ones finish." }[val("dv:take:" + id, "Auto")], seg("dv:take:" + id, ["Auto", "Only when I pick it", "Paused"], "Auto", "Takes work")), srow("Access", "Runs tasks, reads their projects, uses no secrets unless a task needs one", text("Worker"))]),
      sec("Reach", [srow("Address", "", path(srv ? "home-server.example.com" : "studio-mac.example.com")), srow("Standby", "Takes over if this computer is lost", sw("dv:standby:" + id, srv, "Standby"))]),
      sec("Agents", [srow("Claude", srv ? "2.1.0, signed in" : "Not signed in", srv ? text("Ready") : btn("Sign in there", "said:Opened on " + id), { icon: agent("claude") }), srow("Codex", srv ? "0.143.0, signed in" : "0.142.0, not signed in", srv ? text("Ready") : btn("Sign in there", "said:Opened on " + id), { icon: agent("codex") })])
    ].filter(Boolean) };
  },
  integrations() {
    return {
      lede: "What Orbist can reach, and what it may do there.", action: btn("Connect", "menu:pick:addint", { kind: "primary", icon: "plus" }),
      secs: [
        ...INTEG.map(([n, i, s, acts], idx) => { const open = val("in:open:" + n, idx === 0); return sec("", [`<div class="srow"><div class="lab">${ic(i)}<span class="strong">${esc(n)}</span></div><div class="hint small muted">${s ? T(s) : `<span class="state failed">${ic("circle-x", "s")}${T("Sign-in expired")}</span>`}</div><div class="ctl">${s ? "" : btn("Sign in again", "said:Opened your browser", { kind: "primary" })}${btn(open ? "Close" : acts.length === 1 ? t("1 permission") : t("{n} permissions", { n: acts.length }), "toggle:in:open:" + n, { kind: "quiet", "aria-expanded": open ? "true" : "false" })}</div></div>`, ...(open ? acts.map(([a, v]) => srow(a, "", seg(`in:${n}:${a}`, ["Always", "Ask me", "Off"], v, a), { cls: "sub" })) : []), open ? srow("Remove " + n, "", btn("Check now", "said:It answers") + btn("Sign out and remove", "said:Removed", { kind: "danger" }), { cls: "sub quietlab" }) : null], { tight: true }); }),
        sec("", [srow("Commits are signed as", "octo-example, octo@example.com", btn("Edit", "said:Edit your name and address"), { icon: ic("user") }), srow("Notes to yourself", "12 notes", link("Open", "said:Opened your notes"), { icon: ic("mail") })], { tight: true })
      ]
    };
  },
  secrets() {
    return {
      lede: "Keys and sign-ins, kept in the keyring and lent for one task.",
      secs: [
        sec("Keyring", [srow("Unlocked", "System keyring on this computer, 4 secrets", btn("Check again", "said:Still unlocked"), { icon: `<span class="state done">${ic("circle-check")}</span>` })]),
        sec("Add", [srow("New secret", "", `<span class="pair">${field("s:name", "", "Name", { placeholder: "NAME", dir: "ltr" })}${field("s:val", "", "Value", { placeholder: "Value", type: "password", autocomplete: "off" })}${btn("Save", "said:Saved in the keyring", { kind: "primary" })}</span>`)]),
        sec("Secrets", SECRETS.map(([n, a, k]) => { const ended = S.set["s:end:" + n]; const used = a && !ended; return S.confirm === "s:" + n ? srow(n, t("{a} loses it for {k} at once.", { a: AGENTS[a].name, k }), btn("Cancel", "confirm:", { kind: "quiet" }) + btn("End access", "endsecret:" + n, { kind: "danger" }), { cls: "code1 asking" }) : srow(n, used ? `<span class="row">${agent(a, 1)}${T("{a} may use it for {k}", { a: AGENTS[a].name, k })}</span>` : T("Not in use"), `${used ? btn("End access…", "confirm:s:" + n) : ""}${more(t("More for {name}", { name: n }), "menu:pick:secret")}`, { rawHint: true, cls: "code1" }); })),
        sec("Records", [srow("Who read what", "3 reads in the last 14 days", btn("Export", "said:Saved secrets-reads.csv")), srow("Bring secrets over", "From another tool, one at a time. No agent sees a value.", link("Start", "said:Choose a tool"))])
      ]
    };
  },
  observe() {
    const s = ["ORB-26", "ORB-31", "ORB-29", "ORB-33", "ORB-27"], cur = val("ob:cur", "ORB-26");
    const turns = [["Read the task and the failing test", "4.1k", [["read_file", "src/replay.ts", true], ["grep", "restart src/", true]]], ["Plan the change in three steps", "9.6k", [["edit_file", "src/replay.ts", true], ["bash", "npm test -- replay, exit 1", false]]], ["Fix the failing assertion", "7.0k", [["edit_file", "tests/replay.test.ts", true], ["bash", "npm test -- replay, exit 0", true]]]];
    return {
      lede: "Watch a session message by message. Only in development builds.", action: btn("Export", "said:Saved the session") + btn(S.set["ob:rec"] ? "Stop recording" : "Record freezes", "toggle:ob:rec"),
      raw: `<div class="split obs"><div class="surface list">${s.map(k => `<button type="button" class="item inset" data-act="put:ob:cur|${k}" ${k === cur ? 'aria-current="true"' : ""}>${agent(TASKS[k].agent, 1.25)}<span class="grow"><span class="strong">${k}</span><br><span class="small muted cut" data-css="display:block">${T(TASKS[k].title)}</span></span><span class="small muted num">${mins(TASKS[k].min)}</span></button>`).join("")}</div>
        <div class="surface list">${turns.map(([h, n, tools], i) => `<div class="item turn"><div class="row"><span class="muted num">${i + 1}</span><span class="grow strong">${T(h)}</span><span class="small muted num">${n} ${T("tokens")}</span></div>${tools.map(([a, b, ok]) => `<div class="row small tool"><span class="state ${ok ? "" : "failed"}">${ic(ok ? "check" : "x", "s")}</span><code>${a}</code><code class="muted cut" dir="ltr">${esc(b)}</code></div>`).join("")}</div>`).join("")}</div></div>`,
      secs: [scopeSec([srow("Health in the trace", "How often processor and memory are written down", seg("ob:h", ["Off", "Normal", "Often"], "Normal", "Health in the trace"))])]
    };
  }
};

function settingsView() {
  const [id, sub] = S.page.split("/");
  const info = pageInfo(id);
  const p = sub ? SP[id + "/one"](sub) : SP[id]();
  const title = p.title || info[1];
  const q = (S.set["q:set"] || "").toLowerCase();
  const groups = PAGES.map(([g, ps]) => [g, ps.filter(x => t(x[1]).toLowerCase().includes(q) || (q && x[3].some(w => w.includes(q))))]).filter(g => g[1].length);
  const phone = S.w === "phone";
  const nav = `<nav class="setnav" aria-label="${T("Settings")}"><button type="button" class="navi strong" data-act="leaveset">${ic("arrow-left")}<span>${T("Settings")}</span></button>${search("q:set", "Find a setting")}
    <div class="navs">${groups.map(([g, ps]) => `<p class="small muted">${T(g)}</p>${ps.map(([pid, l, icon]) => `<button type="button" class="navi inset" data-act="set:${pid}" ${pid === id ? 'aria-current="page"' : ""}>${ic(icon)}<span>${T(l)}</span></button>`).join("")}`).join("") || `<p class="muted">${T("No match")}</p>`}</div></nav>`;
  const wideHead = S.setw >= 60;
  const body = `${p.raw || ""}${p.secs.length ? `<div class="surface sets${wideHead ? " gut" : ""}${S.setw >= 88 ? " big" : ""}${S.setw < 38 ? " slim" : ""}">${p.secs.map(s => `<section class="${s.tight ? "tight" : ""}">${s.h ? `<header><h2>${T(s.h)}</h2>${s.local ? `<span class="small muted">${T("On this computer")}</span>` : ""}${s.ctl || ""}</header>` : wideHead && !s.tight ? "<header></header>" : ""}<div class="rows${s.duo && S.setw >= 68 ? " duo" : ""}">${s.rows.join("")}</div></section>`).join("")}</div>` : ""}`;
  const main = `<main class="setmain" data-keep="set:${esc(S.page)}"><div class="setcol"><header class="sethead">${phone ? ibtn("arrow-left", "Back", p.up ? "set:" + p.up[0] : "setlist") : ""}<div class="grow"><h1 class="title">${p.up && !phone ? `<button type="button" class="crumb" data-act="set:${p.up[0]}">${T(p.up[1])}</button><span class="muted" aria-hidden="true"> / </span>` : ""}${T(title)}</h1><p class="muted">${T(p.lede)}</p></div><div class="acts">${p.action || ""}</div></header>${body}</div></main>`;
  return `<div class="settings${S.em < 76 && !phone ? " tight" : ""}">${phone ? (S.setlist ? nav : main) : nav + main}</div>`;
}
const pairView = () => S.pair && `<div class="over" data-act-self="unpair"><section class="card surface" role="dialog" aria-label="${T("Pair")}" tabindex="-1"><header class="cardhead"><h2 class="title grow">${T(S.pair === "phone" ? "Add a phone" : "Add a computer")}</h2>${ibtn("x", "Close", "unpair")}</header><div class="body">${S.pair === "phone" ? `<div class="pairing">${qr()}<div class="stack"><p>${T("Scan this with the camera on your phone, then confirm this computer there.")}</p>${facts([["Works for", T("10 minutes, once")], ["Or type", path("this-computer.example.com:47624")]])}</div></div>` : `<div class="stack"><p>${T("Run this on the other computer. The code works once.")}</p><pre class="code">orbist --headless join --token-file ~/orbist-join</pre>${facts([["Works for", T("10 minutes, once")], ["It may", T("Run tasks and read their projects. No secrets.")]])}</div>`}</div><footer class="foot">${btn("Revoke", "unpair", { kind: "danger" })}<span class="grow"></span>${btn("New code", "said:New code")}${btn(S.pair === "phone" ? "Copy link" : "Copy", "copy", { kind: "primary", icon: "copy" })}</footer></section></div>`;
// A picture of a code, not a working one.
function qr() {
  let x = 7, d = ""; const n = 25;
  const eye = (r, c) => [[0, 0], [0, 18], [18, 0]].some(([a, b]) => r >= a && r < a + 7 && c >= b && c < b + 7);
  for (let r = 0; r < n; r++) for (let c = 0; c < n; c++) { x = (x * 1103515245 + 12345) & 0x7fffffff; if (!eye(r, c) && x % 100 < 48) d += `M${c} ${r}h1v1h-1z`; }
  for (const [a, b] of [[0, 0], [0, 18], [18, 0]]) d += `M${b} ${a}h7v7h-7zM${b + 1} ${a + 1}v5h5v-5zM${b + 2} ${a + 2}h3v3h-3z`;
  return `<span class="qr"><svg viewBox="-2 -2 29 29" role="img" aria-label="${T("Sample code")}"><rect x="-2" y="-2" width="29" height="29" fill="#fff"/><path fill-rule="evenodd" d="${d}" fill="#000"/></svg></span>`;
}
