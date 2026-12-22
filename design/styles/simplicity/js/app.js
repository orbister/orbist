// State, actions, keys, the simulated run and the demo switch.
const MAC = /Mac/.test(navigator.userAgent);
const MOD = MAC ? "⌘" : "Ctrl+", ALT = MAC ? "⌥" : "Alt+";
const $ = (q, r = document) => r.querySelector(q);
const app = $("#app");

const S = {
  theme: "dark", themeSet: "", size: 100, still: false, lang: "en",
  view: "crew", project: "orbist", page: "accounts", setlist: false, tab: "info", open: null, know: 0,
  tasks: {}, order: [], aside: [], seenDone: [], card: null, cardlist: false, answers: {}, diff: null,
  talk: [], draft: "", files: [], place: "here", agent: "", rec: "", missed: [], toasts: [],
  notice: "", alone: "", first: 0, empty: false, menu: null, q: "", hit: 0, finding: false,
  set: {}, confirm: "", record: "", clash: null, keys: {}, pair: "", w: "wide", em: 90, ow: 60, oh: 30, setw: 70
};
let anchor = null, opener = null, timers = [], demo = true, demoOpen = false, scene = "needs";

/* Scenes: where the demo can start */
const RUN = { busy: ["ORB-27", "ORB-26", "ORB-29", "ORB-33", "ORB-24", "ORB-34"], needs: ["ORB-31", "ORB-24", "ORB-30", "ORB-26", "ORB-29", "ORB-33", "ORB-34", "ORB-28", "ORB-22"] };
const START = { "ORB-31": "need", "ORB-24": "need", "ORB-28": "need", "ORB-30": "failed", "ORB-22": "done", "ORB-34": "queued" };
function load(keys, states = {}) {
  S.tasks = {};
  for (const k of [...keys, "FLD-12", "FLD-13"]) S.tasks[k] = { ...structuredClone(TASKS[k]), state: states[k] || START[k] || "working" };
  S.order = ["ORB-31", "ORB-24", "ORB-28", "ORB-30", "ORB-22"].filter(k => S.tasks[k]);
}
const SCENES = {
  "Main screen": { calm: "Calm", busy: "Busy, six agents", needs: "Something needs you", empty: "Empty project", conversation: "Conversation" },
  Cards: { approval: "Approval", question: "Question", merge: "Merge", finished: "Finished", failed: "Failed", stack: "Several waiting" },
  Views: { task: "Task record", board: "Task board", knowledge: "Knowledge", activity: "Activity", search: "Search", settings: "Settings" },
  Notifications: { toast: "One", toasts: "Several", missed: "Missed" },
  States: { first: "First run", offline: "Offline", stopped: "Stopped", unsent: "Not sent", damaged: "Damaged data" },
  Design: { components: "Components and tokens" }
};
function goScene(id) {
  timers.forEach(clearTimeout); timers = [];
  scene = id;
  const [name, sub] = id.split(":");
  Object.assign(S, { view: "crew", project: "orbist", card: null, cardlist: false, aside: [], seenDone: [], answers: {}, diff: null, notice: "", alone: "", first: 0, empty: false, menu: null, finding: false, q: "", confirm: "", pair: "", toasts: [], missed: [], talk: structuredClone(TALK), draft: "", files: [], rec: "", open: null, tab: "info", setlist: false, place: "here", agent: "" });
  load(RUN.needs);
  const quiet = () => load(["ORB-24"], { "ORB-24": "working" });
  const act = {
    calm() { quiet(); delete S.tasks["ORB-24"]; S.talk = TALK.slice(0, 1).concat({ text: "Done. All four tasks are merged." }); },
    busy() { load(RUN.busy, { "ORB-24": "working" }); },
    needs() { load(["ORB-31", "ORB-30", "ORB-26", "ORB-29", "ORB-33", "ORB-34"]); },
    empty() { S.tasks = {}; S.empty = true; S.talk = []; },
    conversation() { S.view = "talk"; },
    approval() { S.card = "ORB-31"; }, question() { S.card = "ORB-24"; S.answers["ORB-24"] = 0; }, merge() { S.card = "ORB-28"; }, finished() { S.card = "ORB-22"; }, failed() { S.card = "ORB-30"; },
    stack() { S.cardlist = true; S.card = "ORB-31"; },
    task() { S.view = "task"; S.open = sub || "ORB-26"; }, board() { S.view = "board"; }, knowledge() { S.view = "knowledge"; }, activity() { S.view = "activity"; },
    search() { S.finding = true; },
    settings() { S.view = "settings"; S.page = sub || "general"; },
    toast() { act.needs(); S.toasts = [MISSED[0]]; }, toasts() { act.needs(); S.toasts = MISSED.slice(0, 3).concat(MISSED.slice(3)); },
    missed() { act.needs(); S.missed = MISSED.slice(); S.menu = { id: "bell" }; },
    first() { S.alone = "first"; }, damaged() { S.alone = "damaged"; },
    offline() { act.needs(); S.notice = "offline"; },
    stopped() { load(["ORB-26", "ORB-29", "ORB-33"], { "ORB-26": "stopped", "ORB-29": "stopped", "ORB-33": "stopped" }); S.notice = "stopped"; },
    unsent() { act.needs(); S.notice = "unsent"; S.draft = "Move the release checks to this computer."; },
    components() { S.view = "components"; }
  };
  (act[name] || act.needs)();
  if (name !== "missed" && !["calm", "empty", "toast", "toasts"].includes(name)) S.missed = MISSED.slice(3);
}

/* Drawing */
function measure() {
  const fs = 16 * S.size / 100;
  document.documentElement.style.fontSize = fs + "px";
  document.documentElement.dataset.theme = S.theme;
  document.documentElement.lang = S.lang;
  document.documentElement.dir = S.lang === "ar" ? "rtl" : "ltr";
  app.classList.toggle("still", S.still);
  S.em = app.clientWidth / fs;
  S.w = S.em < 40 ? "phone" : S.em < 62 ? "narrow" : "wide";
  app.dataset.w = S.w;
}
const pathOf = el => el && app.contains(el) ? (el.id ? "#" + el.id : el.dataset.act ? `[data-act="${CSS.escape(el.dataset.act)}"]` : el.dataset.bind ? `[data-bind="${CSS.escape(el.dataset.bind)}"]` : null) : null;
function draw(focus) {
  measure();
  const was = document.activeElement, keep = pathOf(was), sel = was?.selectionStart !== undefined ? [was.selectionStart, was.selectionEnd] : null;
  const scrolls = {}; app.querySelectorAll("[data-keep]").forEach(e => scrolls[e.dataset.keep] = e.scrollTop);
  const V = { crew: S.empty ? emptyView : crewView, talk: talkView, task: taskView, board: boardView, knowledge: knowledgeView, activity: activityView, settings: settingsView, components: componentsView };
  if (S.view === "task" && !S.tasks[S.open]) S.view = "board";
  const inner = () => S.alone === "first" ? firstView() : S.alone === "damaged" ? damagedView()
    : (S.view === "settings" ? "" : topbar()) + notice() + `<div class="work">${panel("Left")}${V[S.view]()}${panel("Right")}</div>` + (S.w === "phone" && S.view !== "settings" ? bottomnav() : "");
  const overlays = () => (S.card || S.cardlist ? cardView() : "") + (S.pair ? pairView() : "") + (S.finding ? searchView() : "") + toastsView() + menuView();
  // Sizes that depend on the window are known before drawing.
  const px = parseFloat(document.documentElement.style.fontSize);
  S.setw = S.w === "phone" ? S.em - 2 : S.em < 76 ? S.em - 16.75 : S.em - 19;
  app.innerHTML = inner() + overlays();
  const orbit = $("#orbit");
  if (orbit) { S.ow = orbit.clientWidth / px; S.oh = orbit.clientHeight / px; orbit.innerHTML = orbitHtml(); }
  app.querySelectorAll("[data-keep]").forEach(e => e.scrollTop = e.dataset.keep in scrolls ? scrolls[e.dataset.keep] : "bottom" in e.dataset ? e.scrollHeight : 0);
  app.querySelectorAll("textarea").forEach(grow);
  placeMenu();
  const target = focus && $(focus, app) || keep && $(keep, app);
  if (target) { target.focus({ preventScroll: true }); if (sel && !focus && target.setSelectionRange && target.type !== "password") try { target.setSelectionRange(...sel); } catch {} }
  drawDemo();
}
function grow(el) { el.style.height = "auto"; el.style.height = el.scrollHeight + (el.offsetHeight - el.clientHeight) + "px"; }
function placeMenu() {
  const m = $("#menu"); if (!m) return;
  const a = anchor && $(anchor, app) || $(`[data-act="menu:${CSS.escape(S.menu.id)}"]`, app); if (!a) return;
  const r = a.getBoundingClientRect(), o = app.getBoundingClientRect(), W = o.width, H = o.height;
  const w = m.offsetWidth, h = m.offsetHeight, rtl = document.documentElement.dir === "rtl";
  let x = rtl ? r.right - o.left - w : r.left - o.left; if (S.menu.id.startsWith("crew:")) x = r.left - o.left + r.width / 2 - w / 2;
  if (x + w > W - 8) x = r.right - o.left - w;
  x = Math.max(8, Math.min(x, W - w - 8));
  let y = r.bottom - o.top + 4; if (y + h > H - 8) y = r.top - o.top - h - 4;
  m.style.left = x + "px"; m.style.top = Math.max(8, y) + "px";
}
function panel(side) {
  if (S.w !== "wide" || S.em < 84 || !["crew", "talk"].includes(S.view) || S.empty) return "";
  const all = ["Activity", "Tasks", "Knowledge", "Automation", "Batches", "Standup notes"].filter(n => S.set["panel:" + n] === "Open" && (S.set["side:" + n] || "Left") === side);
  if (!all.length) return "";
  const B = {
    Activity: () => ACTIVITY.slice(0, 6).map(([tm, who, txt]) => `<div class="item">${agent(who, 1)}<span class="grow small">${T(txt)}</span><span class="small muted num">${tm}</span></div>`),
    Tasks: () => crew().map(k => `<button type="button" class="item inset" data-act="open:${k}">${agent(S.tasks[k].agent, 1)}<span class="grow small cut">${T(S.tasks[k].title)}</span><span class="small">${state(S.tasks[k].state)}</span></button>`),
    Knowledge: () => KNOWLEDGE.slice(0, 4).map((n, i) => `<button type="button" class="item inset small" data-act="knowgo:${i}">${T(n.title)}</button>`),
    Automation: () => RULES.map(r => `<div class="item small"><span class="grow">${T(r[0])}</span><span class="muted">${T(r[3])}</span></div>`)
  };
  return `<aside class="pinned">${all.map(n => `<section class="surface list"><header class="item"><h2 class="grow">${T(n)}</h2>${ibtn("x", t("Close {name}", { name: t(n) }), "put:panel:" + n + "|Button")}</header>${B[n] ? B[n]().join("") : `<p class="item small muted">${T("Nothing to show right now")}</p>`}</section>`).join("")}</aside>`;
}
function toastsView() {
  if (!S.toasts.length || S.w === "phone" && S.card) return "";
  const max = 2, rest = S.toasts.length - max;
  return `<div class="toasts" aria-live="polite">${S.toasts.slice(0, max).map((n, i) => toast(n, i)).join("")}${rest > 0 ? btn(t("{n} more", { n: rest }), "alltoasts") : ""}</div>`;
}
function say(n) { S.toasts.unshift(typeof n === "string" ? { icon: "circle-check", tone: "", title: n, text: "Demo, nothing happened outside this page" } : n); const me = S.toasts[0]; if (me.tone !== "need" && me.tone !== "failed") later(6000, () => { S.toasts = S.toasts.filter(x => x !== me); }); }
function later(ms, f) { timers.push(setTimeout(() => { f(); draw(); }, ms)); }

/* A simulated run: start, work, ask, go on, finish. Every second message fails once. */
let sent = 0, nextKey = 35;
function send(text) {
  const key = "ORB-" + nextKey++, fails = sent++ % 2 === 1;
  const who = S.agent || "claude";
  const title = text.split(/[.\n]/)[0].slice(0, 48) || S.files[0];
  S.tasks[key] = { title, agent: who, place: S.place, min: 0, size: "Small", state: "starting", note: "Reading your message.", steps: ["Understand the task", "Do the work", "Check it"], at: 0, tokens: "2k", branch: key.toLowerCase(), files: [], project: S.project === "fieldnotes" ? "fieldnotes" : undefined };
  S.talk.push({ me: true, text }); S.talk.push({ text: t("{name} takes this on {place}.", { name: AGENTS[who].name, place: t(place(S.place).name) }) }); S.talk.push({ cards: [key] });
  S.draft = ""; S.files = []; S.empty = false;
  const x = S.tasks[key];
  later(1600, () => { x.state = "working"; x.note = "Reading the project."; });
  later(4500, () => { x.at = 1; x.min = 1; x.note = "Working on it."; });
  if (fails) later(8000, () => {
    x.state = "failed"; x.note = "The tests could not start: port 5173 is in use."; x.checks = [0, 3]; x.fails = true;
    x.card = { kind: "failed", ask: "Failed", move: false, log: "npm test\n  Error: listen EADDRINUSE 127.0.0.1:5173" };
    S.order.unshift(key); say({ icon: "circle-x", tone: "failed", title: `${AGENTS[who].name} failed`, text: title, act: "card:" + key, label: "Look" });
  });
  else later(8000, () => {
    x.state = "need"; x.note = "Two ways are possible and only you can choose.";
    x.card = { kind: "question", ask: "Answer a question", question: "How far should this change go?", options: [["Only what you asked for", "The smallest change", true], ["Also the places that use it", "Touches 3 more files"]] };
    S.order.unshift(key); say({ icon: "circle-alert", tone: "need", title: `${AGENTS[who].name} needs you`, text: title, act: "card:" + key, label: "Review" });
  });
}
function finish(k) {
  const x = S.tasks[k]; x.state = "working"; x.at = Math.min(x.at + (x.state === "done" ? 0 : 0), x.steps.length - 1);
  x.note = "Going on with your answer.";
  later(4000, () => {
    x.state = "done"; x.at = x.steps.length; x.note = "Finished. All checks passed."; if (!x.files?.length) x.files = [["src/main.ts", 12, 3], ["tests/main.test.ts", 18, 0]]; x.checks = [3, 3];
    x.card = { kind: "note", ask: "Finished" }; S.seenDone = S.seenDone.filter(y => y !== k);
    if (!S.order.includes(k)) S.order.push(k);
    say({ icon: "circle-check", tone: "done", title: `${AGENTS[x.agent].name} finished`, text: x.title, act: "card:" + k, label: "Look" });
  });
}
function closeCard() { S.card = null; S.cardlist = false; S.set.big = false; }
function answered(k) { S.order = S.order.filter(y => y !== k); S.toasts = S.toasts.filter(n => !n.act?.endsWith(k)); S.missed = S.missed.filter(n => !n.act?.endsWith(k)); const n = cards()[0]; S.diff = null; if (n && S.card === k) S.card = n; else closeCard(); }

/* Actions */
const A = {
  noop() {}, go(v) { S.view = v; closeCard(); }, back() { S.view = S.from || "board"; },
  project(id) { S.project = id; if (["task", "settings"].includes(S.view)) S.view = "crew"; closeCard(); },
  card(k) { if (!S.tasks[k]?.card) return A.open(k); if (S.w !== "phone" && S.view === "settings") S.view = "crew"; S.aside = S.aside.filter(x => x !== k); if (!S.order.includes(k)) S.order.push(k); if ((S.tasks[k].project || "orbist") !== S.project && S.project !== "global") S.project = S.tasks[k].project || "orbist"; S.card = k; S.cardlist = false; S.diff = null; return ".card"; },
  cards() { const c = cards(); S.cardlist = c.length !== 1; S.card = c[0] || null; return ".card"; },
  cardlist() { S.cardlist = true; return ".card"; }, closecard() { closeCard(); },
  step(n) { const c = cards(), i = c.indexOf(S.card) + +n; if (c[i]) { S.card = c[i]; S.diff = null; } return ".card"; },
  open(k) { if (!S.tasks[k]) { S.view = "board"; return; } if (S.view !== "task") S.from = S.view; S.view = "task"; S.open = k; S.tab = "info"; closeCard(); },
  tab(v) { S.tab = v; }, difft(a) { const id = a.replace("|", ""); S.diff = S.diff === id ? null : id; },
  answer(a) { const [k, i] = a.split("|"); S.answers[k] = +i; },
  reply(k) { S.talk.push({ me: true, text: S.set["own:" + k] || S.tasks[k].card.options[S.answers[k]][0] }); answered(k); finish(k); },
  allow(a) { const [k, always] = a.split("|"); S.talk.push({ me: true, text: always ? "Allowed for this project." : "Allowed once." }); answered(k); finish(k); },
  deny(k) { const x = S.tasks[k]; answered(k); x.state = "stopped"; x.note = "You denied the command. The task waits for other instructions."; },
  merge(k) { const x = S.tasks[k]; answered(k); x.state = "done"; x.note = "Merged into main."; S.seenDone.push(k); say({ icon: "git-merge", tone: "done", title: "Merged into main", text: x.title }); },
  gotit(k) { S.seenDone.push(k); answered(k); }, aside(k) { S.aside.push(k); closeCard(); }, asideall() { S.aside = [...S.order]; closeCard(); },
  again(k) { const x = S.tasks[k]; answered(k); S.order = S.order.filter(y => y !== k); x.note = "Trying again."; finish(k); }, move(k) { S.tasks[k].place = "here"; A.again(k); S.tasks[k].note = "Moved to this computer. Checking again."; },
  stop(k) { const x = S.tasks[k]; x.state = "stopped"; x.note = "You stopped it. Its files are kept."; if (S.card === k) answered(k); S.order = S.order.filter(y => y !== k); },
  drop(k) { delete S.tasks[k]; S.view = "board"; say("Task dropped. It stays in Tasks for 7 days."); },
  set(p) { S.view = "settings"; S.page = p; S.setlist = false; S.confirm = ""; closeCard(); S.finding = false; const g = pageInfo(p.split("/")[0]); if (!g) S.page = "general"; },
  setlist() { S.setlist = true; }, leaveset() { S.view = "crew"; },
  toggle(k) { if (k === "still") { S.still = !S.still; return; } S.set[k] = !S.set[k]; },
  put(a) { const i = a.lastIndexOf("|"); S.set[a.slice(0, i)] = a.slice(i + 1); },
  choose(a) {
    const i = a.lastIndexOf("|"), k = a.slice(0, i), v = a.slice(i + 1); S.set[k] = v;
    if (k === "theme") { S.themeSet = v; S.theme = v === "System" ? (matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark") : v.toLowerCase(); }
    if (k === "size") S.size = parseInt(v);
    if (k === "lang") S.lang = { English: "en", Deutsch: "de" }[v] || "ar";
    if (k === "addacc") say("Opened the sign-in for " + v);
    if (k === "addproj") say(v);
    if (k === "addint") say("Opened your browser");
    if (k === "secret") say(v === "Copy value" ? "Copied. Cleared in 30 seconds." : v);
  },
  confirm(k) { S.confirm = k; }, confirmed(w) { S.confirm = ""; say(w); }, said(w) { S.menu = null; S.finding = false; say(w); },
  endsecret(n) { S.confirm = ""; S.set["s:end:" + n] = true; },
  record(n) { S.record = n; S.clash = null; }, resetkey(n) { delete S.keys[n]; }, takekey() { S.keys[S.clash[1]] = ""; S.keys[S.record] = S.clash[0]; S.record = ""; S.clash = null; },
  resetpanels() { for (const k in S.set) if (/^(panel|side):/.test(k)) delete S.set[k]; }, restorelook() { S.theme = "dark"; S.themeSet = "Dark"; S.size = 100; S.still = false; for (const k in S.set) if (/^(ap|f):/.test(k) || k === "palette") delete S.set[k]; },
  know(i) { S.know = +i; }, knowgo(i) { S.know = +i; S.view = "knowledge"; }, forget() { say("Forgotten. Agents no longer read it."); },
  askabout() { S.view = "crew"; S.draft = `About "${t(KNOWLEDGE[S.know].title)}": `; return "#chat"; }, ask(w) { S.view = "crew"; S.draft = w; return "#chat"; }, focus() { return "#chat"; }, brief() { S.draft = "Goal: \nFor whom: \nFirst step: "; return "#chat"; },
  attach() { const f = ["notes.md", "screenshot.png", "log.txt"].find(f => !S.files.includes(f)); if (f) S.files.push(f); return "#chat"; }, unfile(i) { S.files.splice(+i, 1); return "#chat"; },
  place(id) { S.place = id; return "#chat"; }, agent(id) { S.agent = id; return "#chat"; },
  rec(m) { if (m === "use") { S.draft = (S.draft + " Check the release package again on this computer.").trim(); S.rec = ""; return "#chat"; } S.rec = m === "drop" ? "" : m; },
  search() { S.finding = true; S.q = ""; S.hit = 0; return "#finder"; }, closesearch() { S.finding = false; },
  menu(id, el) { if (S.menu?.id === id) { S.menu = null; return; } S.menu = { id }; anchor = el?.dataset.act ? `[data-act="${CSS.escape(el.dataset.act)}"]` : null; opener = anchor; return "#menu .mi[aria-checked=true], #menu .mi:not(:disabled), #menu .btn.primary"; },
  dismiss(i) { S.missed.unshift({ ...S.toasts[i], time: "14:33" }); S.toasts.splice(+i, 1); }, alltoasts() { S.missed = [...S.toasts.map(n => ({ time: "14:33", ...n })), ...S.missed.filter(n => !S.toasts.includes(n))]; S.toasts = []; S.menu = { id: "bell" }; anchor = null; }, clearmissed() { S.missed = []; },
  copy() { say("Copied"); }, pair(w) { S.pair = w || "phone"; return ".card"; }, unpair() { S.pair = ""; },
  retry() { S.notice = "trying"; later(2500, () => { S.notice = "offline"; }); }, resume() { S.notice = ""; Object.values(S.tasks).forEach(x => { if (x.state === "stopped") x.state = "working"; }); },
  unsent(w) { S.notice = ""; if (w === "retry") { const m = S.draft; send(m); } else S.draft = ""; },
  signin(a) { S.set["in:" + a] = true; }, firststep(n) { S.first += +n; if (S.first > 2) { S.alone = ""; goScene("empty"); return "#chat"; } return "[data-main]"; },
  restored() { S.set.restore = false; S.alone = ""; say({ icon: "circle-check", tone: "done", title: "Opened the copy from 13:40", text: "The damaged file is kept next to it" }); }
};
S.answers = {};

function run(act, el) {
  const i = act.indexOf(":"), name = i < 0 ? act : act.slice(0, i), arg = i < 0 ? "" : act.slice(i + 1);
  const inMenu = el?.closest("#menu");
  if (name !== "menu" && name !== "alltoasts") S.menu = null;
  if (el?.closest(".finder")) S.finding = false;
  if (el?.closest(".toast") && name !== "dismiss" && name !== "noop") S.toasts = S.toasts.filter(n => n.act !== act);
  let focus = A[name]?.(arg, el);
  if (!focus && inMenu && name !== "menu" && opener) focus = opener;
  draw(focus);
}
app.addEventListener("click", e => {
  const el = e.target.closest("[data-act]");
  if (el && !el.disabled) { e.preventDefault(); return run(el.dataset.act, el); }
  if (e.target.dataset?.actSelf) return run(e.target.dataset.actSelf);
  if (S.menu && !e.target.closest("#menu")) { S.menu = null; draw(); }
});
app.addEventListener("input", e => {
  const el = e.target;
  if (el.id === "finder") { S.q = el.value; S.hit = 0; return draw(); }
  if (el.id === "chat") { S.draft = el.value; grow(el); const b = $(".chat .send", app); if (b) b.disabled = !S.draft.trim() && !S.files.length; const h = $("#orbit"); if (h) { const px = parseFloat(document.documentElement.style.fontSize); if (Math.abs(h.clientHeight / px - S.oh) > .2) { S.oh = h.clientHeight / px; h.innerHTML = orbitHtml(); } } return; }
  if (el.dataset.bind) { S.set[el.dataset.bind] = el.value; if (el.tagName === "TEXTAREA") grow(el); if (/^(q:|own:|first:)/.test(el.dataset.bind)) draw(); }
});
app.addEventListener("submit", e => {
  e.preventDefault(); const f = e.target.dataset.form || "";
  if (f === "send" && (S.draft.trim() || S.files.length)) { send(S.draft.trim() || S.files.join(", ")); draw("#chat"); }
  if (f.startsWith("steer:")) { const v = e.target.elements.steer.value.trim(); if (v) { (S.tasks[f.slice(6)].steer ||= []).push(v); draw(); } }
});

/* Tooltips: names of icon buttons only */
let tip;
const untip = () => { tip?.remove(); tip = null; };
const showTip = el => { untip(); tip = document.createElement("span"); tip.className = "tip"; tip.textContent = el.dataset.tip; app.append(tip); const r = el.getBoundingClientRect(), o = app.getBoundingClientRect(); tip.style.left = Math.max(4, Math.min(r.left - o.left + r.width / 2 - tip.offsetWidth / 2, o.width - tip.offsetWidth - 4)) + "px"; const y = r.bottom - o.top + 6; tip.style.top = (y + 30 > o.height ? r.top - o.top - tip.offsetHeight - 6 : y) + "px"; };
let tipT;
app.addEventListener("pointerover", e => { const el = e.target.closest("[data-tip]"); clearTimeout(tipT); untip(); if (el) tipT = setTimeout(() => el.isConnected && showTip(el), 600); });
app.addEventListener("focusin", e => { untip(); if (e.target.matches("[data-tip]:focus-visible") && !S.menu) showTip(e.target); });
app.addEventListener("focusout", untip);

/* Keys */
document.addEventListener("keydown", e => {
  const k = e.key.toLowerCase(), mod = e.ctrlKey || e.metaKey, typing = /INPUT|TEXTAREA/.test(e.target.tagName);
  if (e.target.closest?.("#demo")) { if (k === "escape") { demoOpen = false; drawDemo(); } return; }
  if (S.record) {
    if (["control", "shift", "alt", "meta"].includes(k)) return;
    e.preventDefault(); if (k === "escape") { S.record = ""; S.clash = null; return draw(); }
    const combo = [mod && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.key.length === 1 ? e.key.toUpperCase() : e.key].filter(Boolean).join("+");
    const other = KEYS.flatMap(g => g[1]).find(([n, d]) => n !== S.record && keyOf(n, d) === combo);
    if (other) S.clash = [combo, other[0]]; else { S.keys[S.record] = combo; S.record = ""; }
    return draw();
  }
  if (k === "escape") {
    if (S.menu) { S.menu = null; return draw(opener); }
    if (S.finding) { S.finding = false; return draw(); }
    if (S.pair) { S.pair = ""; return draw(); }
    if (S.confirm) { S.confirm = ""; return draw(); }
    if (S.card || S.cardlist) { closeCard(); return draw("#chat"); }
    if (S.view === "settings") { if (S.page.includes("/")) S.page = S.page.split("/")[0]; else S.view = "crew"; return draw(); }
    if (S.view === "task") { A.back(); return draw(); }
    if (S.view !== "crew") { S.view = "crew"; return draw("#chat"); }
    return;
  }
  if (S.finding) {
    const hits = [...app.querySelectorAll("[data-hit]")];
    if (k === "arrowdown" || k === "arrowup") { e.preventDefault(); S.hit = (S.hit + (k === "arrowdown" ? 1 : -1) + hits.length) % Math.max(1, hits.length); draw(); $(".finder .is-hover", app)?.scrollIntoView({ block: "nearest" }); return; }
    if (k === "enter") { e.preventDefault(); if (hits[S.hit]) return run(hits[S.hit].dataset.act, hits[S.hit]); S.draft = S.q; S.finding = false; S.view = "crew"; return draw("#chat"); }
    if (k === "tab") { e.preventDefault(); return; }
  }
  if (S.menu && ["arrowdown", "arrowup", "home", "end"].includes(k)) {
    const items = [...app.querySelectorAll("#menu .mi:not(:disabled)")]; if (!items.length) return; e.preventDefault();
    const i = items.indexOf(document.activeElement); items[k === "home" ? 0 : k === "end" ? items.length - 1 : (i + (k === "arrowdown" ? 1 : -1) + items.length) % items.length].focus(); return;
  }
  const group = e.target.closest?.('[role="radiogroup"], [role="tablist"]');
  if (group && !mod && !e.altKey && /^arrow/.test(k)) {
    const items = [...group.querySelectorAll('[role="radio"], [role="tab"]')], i = items.indexOf(e.target); if (i < 0) return; e.preventDefault();
    const rtl = document.documentElement.dir === "rtl", fwd = k === "arrowdown" || k === (rtl ? "arrowleft" : "arrowright");
    const n = items[(i + (fwd ? 1 : -1) + items.length) % items.length]; n.focus(); return run(n.dataset.act, n);
  }
  if (e.target.id === "chat" && k === "enter" && !e.shiftKey && !e.isComposing) { e.preventDefault(); if (S.draft.trim() || S.files.length) $(".chat", app).requestSubmit(); return; }
  if (k === "enter" && !mod && !e.target.closest("button") && (S.card || S.alone) && !(typing && e.shiftKey)) { const m = $("[data-main]:not(:disabled)", app); if (m && !(typing && e.target.id === "chat")) { e.preventDefault(); return run(m.dataset.act, m); } }
  if (S.alone) return;
  const go = (act, prevent = true) => { if (prevent) e.preventDefault(); run(act); };
  if (mod && !e.shiftKey && !e.altKey) {
    if (k === "k") return go("search"); if (k === "b") return go("go:board"); if (k === "j") return go("cards"); if (k === ",") return go("set:" + S.page);
    if (k === "l") { e.preventDefault(); if (!["crew", "talk"].includes(S.view)) S.view = "crew"; closeCard(); return draw("#chat"); }
    if (k === "." || k === "tab") { e.preventDefault(); const i = PROJECTS.findIndex(p => p.id === S.project); return run("project:" + PROJECTS[(i + 1) % PROJECTS.length].id); }
    if (S.card && /^[1-4]$/.test(k)) { const c = S.tasks[S.card].card; if (c?.options?.[k - 1]) return go(`answer:${S.card}|${k - 1}`); }
  }
  if (mod && e.shiftKey) { if (e.code === "BracketLeft") return go("step:-1"); if (e.code === "BracketRight") return go("step:1"); if (k === "x" && S.card) return go("aside:" + S.card); if (k === "e" && S.card) return go("toggle:big"); if (k === "f") { e.preventDefault(); S.view = "board"; return draw('[data-bind="q:board"]'); } }
  if (mod && e.altKey && k === "x") return go("asideall");
  if (e.altKey && !mod) {
    if (k === "1") return go("cardlist"); if (k === "2") return go("cards"); if (k === "3") return go("go:talk"); if (k === "m") return go("rec:here"); if (k === "b" && S.rec) return go("rec:drop");
    if (k === "arrowleft" || k === "arrowright") { const n = [...app.querySelectorAll("[data-crew]")]; if (n.length) { e.preventDefault(); const i = n.indexOf(document.activeElement); n[(i + (k === "arrowright" ? 1 : -1) + n.length) % n.length].focus(); } }
  }
  if (!mod && !e.altKey && !typing && S.view === "task" && /^[1-3]$/.test(k) && !S.card) return go("tab:" + ["info", "files", "log"][k - 1]);
  // Tab stays inside a dialog.
  if (k === "tab" && (S.card || S.pair || S.cardlist)) { const d = $(".card", app); const f = [...d.querySelectorAll('button:not(:disabled):not([tabindex="-1"]), input, textarea, [tabindex="0"]')]; if (!f.length) return; if (!d.contains(document.activeElement)) { e.preventDefault(); f[0].focus(); } else if (e.shiftKey && (document.activeElement === f[0] || document.activeElement === d)) { e.preventDefault(); f.at(-1).focus(); } else if (!e.shiftKey && document.activeElement === f.at(-1)) { e.preventDefault(); f[0].focus(); } }
});

/* The demo switch: outside the app, always in the same plain look */
function drawDemo() {
  const d = $("#demo"); if (!demo) { d.hidden = true; return; }
  const sel = (label, id, opts, v) => `<label>${label}<select data-d="${id}">${opts.map(([a, b]) => `<option value="${a}"${String(a) === String(v) ? " selected" : ""}>${b}</option>`).join("")}</select></label>`;
  const width = document.body.dataset.width || "full";
  d.innerHTML = `<button type="button" id="demobtn" aria-expanded="${demoOpen}">Demo</button>${demoOpen ? `<div class="dp"><label>Show<select data-d="scene">${Object.entries(SCENES).map(([g, o]) => `<optgroup label="${g}">${Object.entries(o).map(([a, b]) => `<option value="${a}"${a === scene.split(":")[0] ? " selected" : ""}>${b}</option>`).join("")}</optgroup>`).join("")}</select></label>
    ${sel("Theme", "theme", [["dark", "Dark"], ["light", "Light"]], S.theme)}${sel("Text size", "size", [80, 90, 100, 110, 125, 150].map(n => [n, n + "%"]), S.size)}${sel("Language", "lang", [["en", "English"], ["de", "German"], ["ar", "Arabic"]], S.lang)}${sel("Motion", "still", [["", "Normal"], ["1", "Reduced"]], S.still ? "1" : "")}${sel("Window", "width", [["full", "Whole page"], ["1000", "1000 × 700"], ["phone", "Phone, 390 × 844"]], width)}
    <p>This switch is not part of the app. German and Arabic cover the main screen and Settings, General. Data is sample data.</p></div>` : ""}`;
}
$("#demo").addEventListener("click", e => { if (e.target.id === "demobtn") { demoOpen = !demoOpen; drawDemo(); $("#demobtn").focus(); } });
$("#demo").addEventListener("change", e => {
  const id = e.target.dataset.d, v = e.target.value;
  if (id === "scene") goScene(v); else if (id === "size") S.size = +v; else if (id === "still") S.still = !!v; else if (id === "width") document.body.dataset.width = v; else S[id] = v;
  if (id === "theme") S.themeSet = "";
  draw(); $(`#demo [data-d="${id}"]`)?.focus();
});
addEventListener("resize", () => draw());

const getToken = (th, n) => { const e = document.createElement("i"); e.dataset.theme = th; document.body.append(e); const v = getComputedStyle(e).getPropertyValue("--" + n).trim(); e.remove(); return v; };
function start() {
  const p = new URLSearchParams(location.hash.slice(1));
  S.theme = p.get("theme") || "dark"; S.size = +p.get("size") || 100; S.lang = p.get("lang") || "en"; S.still = p.get("still") === "1";
  if (p.get("width")) document.body.dataset.width = p.get("width");
  demo = p.get("demo") !== "0"; sent = 0; nextKey = 35;
  measure(); goScene(p.get("show") || "needs"); document.activeElement?.blur?.(); draw(S.card ? ".card" : null);
}
addEventListener("hashchange", start);
start();
document.fonts?.ready.then(() => draw());
