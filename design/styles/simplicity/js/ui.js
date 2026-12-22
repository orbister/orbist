// The components. Every view is built from these functions and css/components.css.
const esc = s => String(s ?? "").replace(/[&<>"]/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const seen = new Set();
function t(text, vars) {
  seen.add(text);
  let out = (S.lang !== "en" && I18N[S.lang] && I18N[S.lang][text]) || text;
  if (vars) for (const k in vars) out = out.replace(`{${k}}`, vars[k]);
  return out;
}
const T = (text, vars) => esc(t(text, vars));

// Sizes and places that are computed go in data-css and are set from here, so that a page
// policy that forbids inline styles does not drop them.
function put(node, html) {
  node.innerHTML = html;
  node.querySelectorAll("[data-css]").forEach(e => { e.style.cssText = e.dataset.css; });
}

const FLIP = new Set(["arrow-left", "arrow-right", "chevron-left", "chevron-right"]);
const ic = (name, cls = "") => `<svg class="ic ${cls}${FLIP.has(name) ? " flip" : ""}" viewBox="0 0 24 24" aria-hidden="true">${ICONS[name]}</svg>`;
const spinner = (cls = "") => ic("loader-circle", "spin " + cls);

function agent(id, size = 1.25) {
  if (id === "orbist") return `<span class="ag" data-css="--sz:${size}rem">${mark()}</span>`;
  if (id === "you") return `<span class="ag" data-css="--sz:${size}rem;display:grid;place-items:center">${ic("user")}</span>`;
  const a = AGENTS[id];
  if (a.png) return `<span class="ag" data-css="--sz:${size}rem"><img src="icons/agents/${a.png}.png" alt=""></span>`;
  const g = AGENT_GLYPHS[a.glyph];
  return `<span class="ag" data-css="--sz:${size}rem"><svg viewBox="${g.vb}"${g.fill ? ` fill="${g.fill}"` : ""}${g.rule ? ` fill-rule="${g.rule}"` : ""} aria-hidden="true">${g.body}</svg></span>`;
}
// crates/desktop/assets/brand/tray-template.svg, in the text colour
const mark = () => `<svg viewBox="0 0 120 120" aria-hidden="true"><g fill="none" stroke="currentColor" stroke-linecap="round" transform="rotate(-20 60 60)"><path d="M6 60A54 15 0 0 1 114 60" stroke-width="8"/><path d="M6 60A54 15 0 0 0 114 60" stroke-width="10"/></g><circle cx="60" cy="60" r="19" fill="currentColor"/></svg>`;

const attrs = o => Object.entries(o).filter(([, v]) => v !== undefined && v !== false && v !== null).map(([k, v]) => v === true ? k : `${k}="${esc(v)}"`).join(" ");
function btn(label, act, o = {}) {
  const { kind = "", icon, key, off, cls = "", ...rest } = o;
  return `<button type="button" class="btn ${kind} ${cls}" data-act="${esc(act)}" ${attrs({ disabled: off, ...rest })}>${icon ? ic(icon) : ""}<span>${T(label)}</span>${key ? `<kbd aria-hidden="true">${esc(key)}</kbd>` : ""}</button>`;
}
const ibtn = (icon, label, act, o = {}) => { const { cls = "", ...rest } = o; return `<button type="button" class="btn quiet icon ${cls}" data-act="${esc(act)}" aria-label="${T(label)}" data-tip="${T(label)}" ${attrs(rest)}>${ic(icon)}</button>`; };

const val = (key, first) => (key in S.set ? S.set[key] : (S.set[key] = first));
function sw(key, on, label, o = {}) {
  const v = val(key, on);
  return `<button type="button" role="switch" class="switch" aria-checked="${v}" aria-label="${T(label)}" data-act="toggle:${esc(key)}" ${attrs(o)}></button>`;
}
function seg(key, options, first, label) {
  const v = val(key, first);
  return `<span class="seg" role="radiogroup" aria-label="${T(label)}">${options.map(o => `<button type="button" role="radio" aria-checked="${o === v}" tabindex="${o === v ? 0 : -1}" data-act="choose:${esc(key)}|${esc(o)}">${T(o)}</button>`).join("")}</span>`;
}
function pick(key, options, first, label) {
  const v = val(key, first);
  PICKS[key] = options;
  return `<button type="button" class="pick" aria-haspopup="menu" aria-expanded="${S.menu?.id === "pick:" + key}" aria-label="${T(label)}: ${T(v)}" data-act="menu:pick:${esc(key)}"><span class="cut">${T(v)}</span>${ic("chevron-down", "s")}</button>`;
}
const PICKS = {
  addacc: ["Claude", "Codex", "Antigravity", "Pi with a provider key", "Custom API"],
  addproj: ["Find a repo", "Paste a GitHub link", "Folder on this computer", "New project", "Import an existing setup"],
  addint: ["GitHub", "GitHub Enterprise", "Google", "Slack", "Notion", "Linear", "Atlassian", "MCP server"],
  secret: ["Check it", "Copy value", "Replace"]
};
function field(key, first, label, o = {}) {
  const v = val(key, first);
  return `<input class="field" data-bind="${esc(key)}" value="${esc(v)}" aria-label="${T(label)}" ${attrs({ ...o, placeholder: o.placeholder && t(o.placeholder) })}>`;
}
const search = (key, label) => `<label class="search">${ic("search")}${field(key, "", label, { placeholder: label, type: "search" })}</label>`;

const STATE = {
  starting: ["Starting", "working"], working: ["Working", "working"], queued: ["Queued", "queued"],
  need: ["Needs you", "need"], failed: ["Failed", "failed"], done: ["Done", "done"], stopped: ["Stopped", "stopped"]
};
const STATE_ICON = { working: "loader-circle", queued: "clock", need: "circle-alert", failed: "circle-x", done: "circle-check", stopped: "pause" };
function state(st, words) {
  const [label, kind] = STATE[st];
  return `<span class="state ${kind}">${ic(STATE_ICON[kind], "s" + (kind === "working" ? " spin" : ""))}<span>${words ? esc(words) : T(label)}</span></span>`;
}
function disc(id, st, d = 3) {
  const kind = st ? STATE[st][1] : "";
  const marks = { need: "!", failed: "x", done: "check", stopped: "pause" };
  const m = marks[kind];
  return `<span class="disc ${kind}" data-css="--d:${d}rem">${kind === "working" ? `<svg class="rim" viewBox="0 0 58 58" aria-hidden="true"><path d="M29 2a27 27 0 0 1 27 27" stroke-linecap="round" vector-effect="non-scaling-stroke"/></svg>` : ""}${agent(id, d * .54)}${m ? `<span class="mark${d < 2.5 ? " sm" : ""}">${m === "!" ? `<svg class="ic" viewBox="0 0 24 24"><path d="M12 5v9M12 19v.01"/></svg>` : ic(m)}</span>` : ""}</span>`;
}
const stepText = k => { const x = S.tasks[k]; return x.at < x.steps.length ? t("Step {a} of {b}", { a: x.at + 1, b: x.steps.length }) : t("All {b} steps done", { b: x.steps.length }); };
const place = id => PLACES.find(p => p.id === id);

function choice(key, i, title, text, on) {
  return `<button type="button" class="choice" role="radio" aria-checked="${on}" data-act="answer:${esc(key)}|${i}"><span class="n">${ic("check")}</span><span class="grow"><span class="strong">${T(title)}</span>${text ? `<br><span class="small muted">${T(text)}</span>` : ""}</span></button>`;
}
const meter = (pct, label, hot) => `<span class="meter${hot ? " hot" : ""}" role="img" aria-label="${esc(label)}"><i data-css="width:${pct}%"></i></span>`;

function toast(n, i, fixed) {
  return `<div class="toast" role="status">${`<span class="state ${n.tone || ""}">${ic(n.icon)}</span>`}<div class="grow"><p class="strong">${T(n.title)}</p><p class="small muted">${T(n.text)}</p></div>${n.label ? btn(n.label, n.act) : ""}${ibtn("x", "Dismiss", fixed ? "noop" : "dismiss:" + i, { cls: "tiny" })}</div>`;
}

function chat(o = {}) {
  const p = place(S.place), a = S.agent && AGENTS[S.agent];
  const id = o.id || "chat";
  const files = o.files || S.files;
  const text = o.text ?? S.draft;
  const phone = o.phone ?? S.w === "phone";
  return `<form class="chat ${o.cls || ""}" data-form="send" aria-label="${T("Message")}">
    ${files.length ? `<div class="files">${files.map((f, i) => `<span class="chip">${ic(f.endsWith(".png") ? "image" : "file", "s")}<span class="cut" dir="ltr">${esc(f)}</span><button type="button" data-act="unfile:${i}" aria-label="${T("Remove")} ${esc(f)}">${ic("x", "s")}</button></span>`).join("")}</div>` : ""}
    ${S.rec && !o.id ? `<div class="row" data-css="padding:.375rem .5rem .5rem;min-height:2.25rem"><span class="state need">${ic("mic")}</span><span class="grow">${S.rec === "cloud" ? T("Recording. Audio goes to api.example.com.") : T("Recording on this computer.")}</span>${btn("Discard", "rec:drop", { kind: "quiet" })}${btn("Use text", "rec:use")}</div>`
      : `<textarea id="${id}" rows="${o.rows || 1}" data-draft placeholder="${T("Ask your first mate…")}" aria-label="${T("Ask your first mate…")}">${esc(text)}</textarea>`}
    <div class="bar">
      ${ibtn("plus", "Attach a file", "attach")}
      <button type="button" class="btn quiet" data-act="menu:place" aria-haspopup="menu" aria-expanded="${S.menu?.id === "place"}" aria-label="${T("Where it runs")}: ${T(p.name)}">${ic(p.icon)}<span class="cut">${T(p.name)}</span>${ic("chevron-down", "s")}</button>
      <button type="button" class="btn quiet" data-act="menu:agent" aria-haspopup="menu" aria-expanded="${S.menu?.id === "agent"}" aria-label="${T("Agent and model")}: ${a ? esc(a.name) : T("Auto")}">${a ? agent(S.agent, 1) : ic("sparkles")}${phone ? "" : `<span class="cut">`}${a ? phone ? "" : esc(a.name) + (phone || S.w === "narrow" ? "" : ` · ${T(a.model)}`) : phone ? "" : T("Auto")}${phone ? "" : "</span>"}${ic("chevron-down", "s")}</button>
      <span class="grow"></span>
      ${ibtn("mic", "Dictate", "menu:mic", { "aria-haspopup": "menu" })}
      <button type="submit" class="btn icon send" aria-label="${T("Send")}" data-tip="${T("Send")}" ${text.trim() || files.length ? "" : "disabled"}>${ic("arrow-up")}</button>
    </div>
  </form>`;
}
