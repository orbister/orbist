// Views. Each one is an arrangement of the components in ui.js.
const crew = () => Object.keys(S.tasks).filter(k => S.project === "global" || (S.tasks[k].project || "orbist") === S.project);
const by = (...st) => crew().filter(k => st.includes(S.tasks[k].state));
const cards = () => S.order.filter(k => S.tasks[k]?.card && ["need", "failed", "done"].includes(S.tasks[k].state) && !S.aside.includes(k) && crew().includes(k));
const waiting = () => crew().filter(k => ["need", "failed"].includes(S.tasks[k].state));
const mins = n => t("{n} min", { n });
const LINES = x => (x.files || []).reduce((a, f) => [a[0] + f[1], a[1] + f[2]], [0, 0]);
const lines = (a, r) => `<span class="num mono" dir="ltr">${a ? `<span class="add">+${a}</span>` : ""}${a && r ? " " : ""}${r ? `<span class="del">−${r}</span>` : ""}</span>`;

/* Shell */
function topbar() {
  if (S.w === "phone") {
    const p = PROJECTS.find(x => x.id === S.project);
    return `<header class="top"><button type="button" class="btn quiet" data-act="menu:project" aria-haspopup="menu">${ic(p.icon)}<span class="cut">${T(p.name)}</span>${ic("chevron-down", "s")}</button><span class="grow"></span>${bell()}${ibtn("search", "Search", "search")}${ibtn("settings", "Settings", "set:" + S.page)}</header>`;
  }
  const wide = S.em > 70;
  const nav = (icon, label, act, on, n) => `<button type="button" class="btn quiet${on ? " on" : ""}${wide ? "" : " icon"}" data-act="${act}" ${on ? 'aria-current="page"' : ""} aria-label="${T(label)}${n ? `, ${n}` : ""}" ${wide ? "" : `data-tip="${T(label)}"`}>${ic(icon)}${wide ? `<span>${T(label)}</span>` : ""}${n ? `<span class="count">${n}</span>` : ""}</button>`;
  const n = cards().filter(k => S.tasks[k].state !== "done").length;
  return `<header class="top">
    <button type="button" class="btn quiet icon brand" data-act="go:crew" aria-label="Orbist">${agent("orbist", 1.375)}</button>
    <nav class="projects" aria-label="${T("Projects")}">${PROJECTS.map(p => `<button type="button" class="btn quiet${S.project === p.id ? " on" : ""}" data-act="project:${p.id}" ${S.project === p.id ? 'aria-current="true"' : ""}>${ic(p.icon)}<span class="cut">${T(p.name)}</span></button>`).join("")}${ibtn("plus", "Add project", "set:projects")}</nav>
    <span class="grow"></span>
    <nav class="views" aria-label="${T("Views")}">
      ${nav("message-square", "Cards", "cards", false, n)}${nav("list-checks", "Tasks", "go:board", S.view === "board" || S.view === "task")}${nav("book-open", "Knowledge", "go:knowledge", S.view === "knowledge")}${nav("activity", "Activity", "go:activity", S.view === "activity")}
      <span class="sep"></span>${bell()}${ibtn("search", "Search", "search")}${ibtn("settings", "Settings", "set:" + S.page)}
    </nav></header>`;
}
const bell = () => `<button type="button" class="btn quiet icon" data-act="menu:bell" aria-haspopup="menu" aria-label="${T("Notifications")}${S.missed.length ? `, ${S.missed.length}` : ""}" data-tip="${T("Notifications")}">${ic("bell")}${S.missed.length ? '<span class="dot"></span>' : ""}</button>`;
function bottomnav() {
  const n = (icon, label, act, on) => `<button type="button" class="${on ? "on" : ""}" data-act="${act}" ${on ? 'aria-current="page"' : ""}>${ic(icon)}<span class="small">${T(label)}</span></button>`;
  return `<nav class="bottom" aria-label="${T("Views")}">${n("house", "Home", "go:crew", ["crew", "talk"].includes(S.view))}${n("list-checks", "Tasks", "go:board", ["board", "task"].includes(S.view))}${n("activity", "Activity", "go:activity", S.view === "activity")}</nav>`;
}
function notice() {
  const N = {
    offline: ["wifi-off", "need", "No connection to home-server since 14:02. Work there goes on. What you see of it is from 14:02.", btn("Try again", "retry")],
    trying: ["loader-circle", "working", "Connecting to home-server…", ""],
    stopped: ["pause", "need", "Orbist was stopped while 3 tasks were working. Nothing is lost. They continue from their last checkpoint.", btn("Resume", "resume", { kind: "primary" })],
    unsent: ["circle-alert", "failed", "Not sent. Your message is kept.", btn("Copy", "copy") + btn("Discard", "unsent:drop", { kind: "quiet" }) + btn("Try again", "unsent:retry")]
  }[S.notice];
  return N ? `<div class="notice${S.w === "phone" ? " wrap" : ""}" role="status"><span class="state ${N[1]}">${ic(N[0], N[0] === "loader-circle" ? "spin" : "")}</span><span class="grow">${T(N[2])}</span>${N[3]}</div>` : "";
}

/* Main screen */
const switcher = () => `<div class="switcher"><span class="seg" role="tablist" aria-label="${T("Main view")}">${[["crew", "Crew"], ["talk", "Conversation"]].map(([v, l]) => `<button type="button" role="tab" aria-selected="${S.view === v}" data-act="go:${v}">${T(l)}</button>`).join("")}</span></div>`;

function crewView() {
  const attention = [...by("need"), ...by("failed"), ...by("stopped"), ...by("done")].filter(k => !S.seenDone.includes(k));
  const max = S.w === "phone" ? 4 : 3;
  return `<section class="stage" aria-label="${T("Crew")}">
    ${switcher()}
    <div class="orbit" id="orbit">${orbitHtml()}</div>
    ${attention.length ? `<div class="waits" role="list">${attention.slice(0, max).map(waitChip).join("")}${attention.length > max ? `<span role="listitem">${btn(t("{n} more", { n: attention.length - max }), "go:board", { kind: "quiet" })}</span>` : ""}</div>` : ""}
    <div class="dock">${chat()}</div></section>`;
}
function waitChip(k) {
  const x = S.tasks[k];
  const words = x.state === "need" ? `${t("Needs you")}: ${S.lang === "en" ? t(x.card.ask).toLowerCase() : t(x.card.ask)}` : t(STATE[x.state][0]);
  return `<span role="listitem"><button type="button" class="wait surface" data-act="card:${k}">${disc(x.agent, x.state, 2.25)}<span class="grow"><span class="cut strong" data-css="display:block">${T(x.title)}</span><span class="small state ${STATE[x.state][1]}" data-css="display:block;white-space:normal">${esc(words)}</span></span></button></span>`;
}
function crewWords() {
  const w = by("starting", "working").length, q = by("queued").length;
  const words = [w && t("{n} working", { n: w }), q && t("{n} queued", { n: q })].filter(Boolean).join(" · ") || t(by("need").length ? "Waiting for you" : "Nothing is running");
  return words;
}
const centreWords = () => `<span class="muted">${esc(crewWords())}</span>`;
const centre = () => `<div class="centre"><span class="core">${mark()}</span>${centreWords()}</div>`;
const node = (k, left) => { const x = S.tasks[k]; return `<button type="button" class="node${left ? " left" : ""}" data-act="menu:crew:${k}" data-crew="${k}" aria-haspopup="dialog" aria-label="${T(x.title)}, ${esc(AGENTS[x.agent].name)}, ${T(STATE[x.state][0])}">${disc(x.agent, x.state)}<span class="tag"><span class="strong">${T(x.title)}</span><span class="cut small muted">${x.state === "working" ? esc(stepText(k)) : T(STATE[x.state][0])}</span></span></button>`; };
// Agents stand on the left and right of the ring, so every name has room outside it.
function orbitHtml() {
  const on = by("starting", "working", "queued");
  const { ow: w, oh: h } = S;
  const shown = on.slice(0, 8);
  const ry = Math.min((h - 4.5) / 2, 14);
  const rx = Math.min(w / 2 - 14, ry * 1.9, 27);
  if (S.w !== "phone" && h < 11) return `<div class="spot" data-css="left:${w / 2}rem;top:${h / 2 + .5}rem;white-space:nowrap">${centreWords()}</div>`;
  if (S.w === "phone" || (shown.length && ry < 6) || rx < 9) {
    return `<div class="crewlist">${centre()}${on.length ? `<div class="surface list">${on.map(k => { const x = S.tasks[k]; return `<button type="button" class="item inset" data-act="open:${k}" data-crew="${k}">${disc(x.agent, x.state, 2.25)}<span class="grow"><span class="cut strong" data-css="display:block">${T(x.title)}</span><span class="small muted">${esc(AGENTS[x.agent].name)} · ${T(place(x.place).name)}</span></span><span class="small">${state(x.state, x.state === "working" && S.w !== "phone" ? stepText(k) : null)}</span></button>`; }).join("")}</div>` : ""}</div>`;
  }
  const cx = w / 2, cy = h / 2;
  const right = Math.ceil(shown.length / 2);
  const spread = n => n === 1 ? [0] : n === 2 ? [-32, 32] : n === 3 ? [-48, 0, 48] : [-60, -20, 20, 60];
  const angles = [...spread(right), ...spread(shown.length - right).slice(0, shown.length - right).map(a => 180 - a)];
  return `<svg class="ring" viewBox="0 0 ${w} ${h}" aria-hidden="true"><ellipse cx="${cx}" cy="${cy}" rx="${rx}" ry="${ry}"/></svg>
    <div class="spot" data-css="left:${cx}rem;top:${cy}rem">${centre()}</div>
    ${shown.map((k, i) => { const a = angles[i] * Math.PI / 180, x = cx + rx * Math.cos(a), y = cy + ry * Math.sin(a), left = i >= right; return `<div class="spot n${left ? " left" : ""}" data-css="left:${x.toFixed(2)}rem;top:${y.toFixed(2)}rem">${node(k, left)}</div>`; }).join("")}
    ${on.length > 8 ? `<div class="spot" data-css="left:${cx}rem;top:${cy + ry - 1.5}rem">${btn(t("{n} more", { n: on.length - 8 }), "go:board", { kind: "quiet" })}</div>` : ""}`;
}

/* Conversation */
function talkView() {
  return `<section class="stage talk" aria-label="${T("Conversation")}">${switcher()}
    <div class="scroll" data-keep="talk" data-bottom><div class="column">${S.talk.map(m => m.cards
      ? `<div class="surface list">${m.cards.filter(k => S.tasks[k]).map(rowTask).join("")}</div>`
      : m.me ? `<p class="mine">${T(m.text)}</p>` : `<div class="theirs">${agent("orbist", 1.25)}<p>${T(m.text)}</p></div>`).join("")}</div></div>
    <div class="dock">${chat()}</div></section>`;
}
function rowTask(k) {
  const x = S.tasks[k];
  return `<button type="button" class="item inset" data-act="${x.card && x.state !== "working" ? "card" : "open"}:${k}">${agent(x.agent, 1.25)}<span class="grow cut strong">${T(x.title)}</span><span class="small">${state(x.state)}</span>${ic("chevron-right", "s")}</button>`;
}

/* Cards */
function cardView() {
  const list = cards(), k = S.card;
  const i = list.indexOf(k);
  if (S.cardlist || !S.tasks[k]) return `<div class="over" data-act-self="closecard"><section class="card surface" role="dialog" aria-label="${T("Cards")}" tabindex="-1">
    <header class="cardhead"><h2 class="title grow">${T("Cards")}</h2>${ibtn("x", "Close", "closecard")}</header>
    ${list.length ? `<div class="body list flush">${list.map(k => { const x = S.tasks[k]; return `<button type="button" class="item inset" data-act="card:${k}">${agent(x.agent, 1.5)}<span class="grow"><span class="cut strong" data-css="display:block">${T(x.title)}</span><span class="small muted">${x.state === "need" ? T(x.card.ask) : k}</span></span><span class="small">${state(x.state)}</span></button>`; }).join("")}</div>`
      : `<div class="body"><p class="muted">${T("No cards. Orbist puts one here when something needs you or is finished.")}</p></div>`}</section></div>`;
  const x = S.tasks[k], c = x.card, phone = S.w === "phone";
  const kinds = { question: cardQuestion, approval: cardApproval, merge: cardMerge, note: cardNote, failed: cardFailed };
  const [title, body, foot] = kinds[c.kind](k, x, c, phone);
  return `<div class="over" data-act-self="closecard"><section class="card surface${c.kind === "merge" ? " big" : ""}" role="dialog" aria-labelledby="cardtitle" tabindex="-1" data-card="${k}">
    <header class="cardhead">${agent(x.agent, 1.75)}<div class="grow"><h2 class="title" id="cardtitle">${title}</h2><p class="small muted">${esc(k)} · ${esc(AGENTS[x.agent].name)} · ${T(place(x.place).name)} · ${esc(mins(x.min))}</p></div>
      ${list.length > 1 && i >= 0 ? `<span class="pager">${ibtn("chevron-left", "Previous card", "step:-1", { disabled: i === 0 })}<button type="button" class="btn quiet num" data-act="cardlist" aria-label="${T("Show all cards")}">${esc(t("{a} of {b}", { a: i + 1, b: list.length }))}</button>${ibtn("chevron-right", "Next card", "step:1", { disabled: i === list.length - 1 })}</span>` : ""}
      ${ibtn("ellipsis", "More", "menu:card", { "aria-haspopup": "menu" })}${ibtn("x", "Close", "closecard")}</header>
    <div class="body" data-keep="card">${body}</div>
    <footer class="foot">${foot}</footer></section></div>`;
}
const facts = rows => `<dl class="facts">${rows.map(([a, b]) => `<dt class="muted">${T(a)}</dt><dd>${b}</dd>`).join("")}</dl>`;
const path = p => `<code dir="ltr">${esc(p)}</code>`;

function cardQuestion(k, x, c) {
  const a = S.answers[k];
  const own = S.set["own:" + k] || "";
  return [T(c.question),
    `<div class="stack" data-css="gap:.5rem" role="radiogroup" aria-label="${T(c.question)}">${c.options.map(([title, text, rec], i) => choice(k, i, title, text, a === i)).join("")}</div>
     <label class="ask"><span class="small muted">${T("Or answer in your own words")}</span><textarea class="field" rows="1" data-bind="own:${k}">${esc(own)}</textarea></label>`,
    `<span class="grow"></span>${btn("Answer", "reply:" + k, { kind: "primary", key: "↵", off: a === undefined && !own.trim(), "data-main": true })}`];
}
function cardApproval(k, x, c, phone) {
  const info = facts([["Folder", path(c.folder)], ["Computer", T(place(x.place).name)], ["Reason", `${T(c.why)} ${byAgent(x)}`]]);
  return [T("{name} wants to run a command", { name: AGENTS[x.agent].name }),
    `<pre class="code">${esc(c.command)}</pre>${info}${phone ? `<div class="rule row" data-css="align-items:flex-start"><span class="state need" data-css="padding-top:.1rem">${ic("monitor")}</span><p>${T("Only a computer can allow a command. Open this card in Orbist on one of your computers.")}</p></div>` : `<p class="small muted">${T("Always covers this exact command in this project, until you end it in Settings, General.")}</p>`}`,
    phone ? `<span class="grow"></span>${btn("Stop task", "stop:" + k)}${btn("Put aside", "aside:" + k, { kind: "primary", "data-main": true })}`
      : `${btn("Deny", "deny:" + k)}<span class="grow"></span>${btn("Always for this project", "allow:" + k + "|always")}${btn("Allow once", "allow:" + k, { kind: "primary", key: "↵", "data-main": true })}`];
}
const figures = rows => `<div class="figures">${rows.map(([l, v]) => `<div><span class="small muted">${T(l)}</span><span class="strong num">${v}</span></div>`).join("")}</div>`;
function fileList(k, x) {
  return `<div class="filelist surface list">${x.files.map(([f, a, r], i) => `<div><button type="button" class="item inset" data-act="difft:${k}|${i}" aria-expanded="${S.diff === k + i}">${ic(S.diff === k + i ? "chevron-down" : "chevron-right", "s")}<code class="grow cut" dir="ltr">${esc(f)}</code>${lines(a, r)}</button>${S.diff === k + i ? diff(f) : ""}</div>`).join("")}</div>`;
}
const diff = f => `<div class="diff" role="region" aria-label="${T("Changes")}" tabindex="0"><div class="muted">${esc(f)}: ${T("first changed lines")}</div><div>  search_root=$(dirname "$0")/..</div><div class="r">- paths="$search_root/build"</div><div class="a">+ paths="$search_root/build $search_root/build/PlugIns"</div><div class="a">+ for path in $paths; do embed "$path"; done</div></div>`;
const byAgent = x => `<span class="muted">${T("Written by {name}.", { name: AGENTS[x.agent].name })}</span>`;
const noteOf = x => `<p>${T(x.note)}${x.note === x.wrote ? " " + byAgent(x) : ""}</p>`;
const checksOf = x => !x.checks ? T("Not reported") : esc(x.checks[0] === x.checks[1] ? t("{n} passed", { n: x.checks[0] }) : t("{a} of {b} passed", { a: x.checks[0], b: x.checks[1] }));
function cardMerge(k, x, c) {
  const [a, r] = LINES(x);
  return [esc(t("Merge \"{title}\" into {target}?", { title: t(x.title), target: "main" })),
    `${figures([["Files", x.files.length], ["Lines", lines(a, r)], ["Checks", checksOf(x)], ["Target", path("main")]])}
     <ul class="recorded">${c.facts.map(w => `<li><span class="state done">${ic("check")}</span>${T(w)}</li>`).join("")}</ul>
     ${noteOf(x)}
     <div class="rule"><h3>${T("After merging, you need to")}</h3>${c.you.map(([w, cmd]) => `<div class="row wrap"><span class="state need">${ic("circle-alert")}</span><span class="grow" data-css="min-width:12rem">${T(w)}</span><code dir="ltr">${esc(cmd)}</code>${btn("Copy", "copy", { icon: "copy" })}</div>`).join("")}<p class="small">${byAgent(x)}</p></div>
     <p class="muted">${T("Then the crew starts")}: ${c.crew.map(w => T(w)).join(", ")}.</p>
     ${fileList(k, x)}`,
    `<span class="small muted grow">${path(x.branch)} → ${path("main")}</span>${btn("Keep for later", "aside:" + k)}${btn("Merge", "merge:" + k, { kind: "primary", key: "↵", "data-main": true })}`];
}
function cardNote(k, x) {
  const [a, r] = LINES(x);
  return [T("Finished") + ": " + T(x.title),
    `${noteOf(x)}${x.files.length ? figures([["Files", x.files.length], ["Lines", lines(a, r)], ["Checks", checksOf(x)]]) + fileList(k, x) : ""}`,
    `<span class="grow"></span>${btn("Open task", "open:" + k)}${btn("Got it", "gotit:" + k, { kind: "primary", key: "↵", "data-main": true })}`];
}
function cardFailed(k, x, c) {
  return [T("Failed") + ": " + T(x.title),
    `${noteOf(x)}<pre class="code">${esc(c.log)}</pre>`,
    `${btn("Stop task", "stop:" + k)}<span class="grow"></span>${c.move === false ? "" : btn("Move to this computer", "move:" + k)}${btn("Try again", "again:" + k, { kind: "primary", key: "↵", "data-main": true })}`];
}

/* Task record */
function taskView() {
  const k = S.open, x = S.tasks[k];
  const tabs = [["info", "Info"], ["files", "Files"], ["log", "Activity"]];
  const main = x.card && ["need", "failed", "done"].includes(x.state) ? btn("Open card", "card:" + k, { kind: "primary" }) : x.state === "stopped" ? btn("Resume", "again:" + k, { kind: "primary" }) : btn("Stop task", "stop:" + k, { icon: "square" });
  const f = [["State", state(x.state)], ["Agent", `<span class="row">${agent(x.agent, 1)}${esc(AGENTS[x.agent].name)} · ${T(AGENTS[x.agent].model)}</span>`], ["Runs on", T(place(x.place).name)], ["Time", esc(mins(x.min))], ["Tokens", x.tokens || "0"], ["Size", T(x.size || "Small")], x.branch ? ["Branch", path(x.branch)] : null, x.branch ? ["Goes into", path("main")] : null].filter(Boolean);
  const plan = `<ol class="plan">${x.steps.map((s, i) => { const st = i < x.at ? "done" : i === x.at ? (x.state === "working" || x.state === "starting" ? "working" : x.state === "done" ? "done" : x.state) : "queued"; return `<li class="${i === x.at ? "now" : ""}"><span class="state ${STATE[st][1]}">${i > x.at ? ic("circle") : ic(STATE_ICON[STATE[st][1]], st === "working" ? "spin" : "")}</span><span class="${i > x.at ? "muted" : i === x.at ? "strong" : ""}">${T(s)}</span></li>`; }).join("")}</ol>`;
  const body = {
    info: `<div class="two"><div class="stack">${noteOf(x)}<div class="surface pad"><h2>${T("Plan")} <span class="muted num" data-css="font-weight:400">${esc(t("{a} of {b} done", { a: Math.min(x.at, x.steps.length), b: x.steps.length }))}</span></h2>${plan}</div></div><div class="surface pad">${facts(f)}</div></div>`,
    files: x.files?.length ? fileList(k, x) : `<p class="muted">${T("No files changed yet.")}</p>`,
    log: `<div class="surface list">${(x.steer || []).map(m => ["14:33", "you", t("You: {text}", { text: m }), null]).reverse().concat(ACTIVITY.filter(a => a[3] === k), [["13:50", "orbist", "Orbist started this task", k]]).map(activityRow).join("")}</div>`
  }[S.tab];
  return `<section class="page" aria-labelledby="pt"><header class="pagehead">${ibtn("arrow-left", "Back", "back")}${agent(x.agent, 2.5)}<div class="grow"><h1 class="title" id="pt">${T(x.title)}</h1><p class="small muted">${esc(k)}</p></div>${main}${ibtn("ellipsis", "More", "menu:task", { "aria-haspopup": "menu" })}</header>
    <div class="tabs" role="tablist">${tabs.map(([id, l]) => `<button type="button" role="tab" aria-selected="${S.tab === id}" data-act="tab:${id}">${T(l)}${id === "files" && x.files?.length ? ` <span class="num">${x.files.length}</span>` : ""}</button>`).join("")}</div>
    <div class="scroll" data-keep="task">${body}</div>
    ${["working", "need", "stopped", "failed"].includes(x.state) ? `<div class="dock steer"><form class="chat row" data-form="steer:${k}"><input name="steer" autocomplete="off" aria-label="${T("Tell this crewmate something")}" placeholder="${T("Tell this crewmate something")}"><button type="submit" class="btn icon send" aria-label="${T("Send")}" data-tip="${T("Send")}">${ic("arrow-up")}</button></form>${x.steer ? `<p class="small muted" role="status">${T("Delivered. The crewmate reads it after this step.")}</p>` : ""}</div>` : ""}</section>`;
}

/* Board */
function boardView() {
  const q = (S.set["q:board"] || "").toLowerCase(), who = val("board:agent", "Any agent");
  const all = crew().filter(k => { const x = S.tasks[k]; return (t(x.title) + k + AGENTS[x.agent].name).toLowerCase().includes(q) && (who === "Any agent" || AGENTS[x.agent].name === who); });
  const cols = [["Needs you", ["need", "failed"]], ["Working", ["working", "starting"]], ["Queued", ["queued", "stopped"]], ["Done, 7 days", ["done"]]];
  const names = ["Any agent", ...new Set(crew().map(k => AGENTS[S.tasks[k].agent].name))];
  return `<section class="page" aria-labelledby="pt"><header class="pagehead"><h1 class="title grow" id="pt">${T("Tasks")}</h1><span class="tools">${search("q:board", "Find a task")}${pick("board:agent", names, "Any agent", "Agent")}</span></header>
    <div class="scroll" data-keep="board"><div class="board">${cols.map(([name, st]) => { const ks = all.filter(k => st.includes(S.tasks[k].state)); const old = name === "Done, 7 days" && !q && who === "Any agent" && S.project !== "fieldnotes" ? EARLIER : [];
    return `<section class="col"><h2>${T(name)} <span class="muted num" data-css="font-weight:400">${ks.length + old.length}</span></h2>${ks.map(k => { const x = S.tasks[k]; return `<button type="button" class="tile surface" data-act="open:${k}">${agent(x.agent, 1.5)}<span class="grow"><span class="strong">${T(x.title)}</span><span class="small muted">${esc(k)} · ${T(place(x.place).name)}</span>${["done", "queued"].includes(x.state) ? "" : `<span class="small">${state(x.state, x.state === "working" ? stepText(k) : x.state === "need" ? t(x.card.ask) : null)}</span>`}</span></button>`; }).join("")}${old.map(o => `<div class="tile surface">${agent(o[2], 1.5)}<span class="grow"><span class="strong">${T(o[1])}</span><span class="small muted">${o[0]} · ${T(o[3])}</span></span></div>`).join("")}${ks.length + old.length ? "" : `<p class="muted none">${T(q || who !== "Any agent" ? "No match" : "Nothing here")}</p>`}</section>`; }).join("")}</div></div></section>`;
}

/* Knowledge */
function knowledgeView() {
  const kind = val("know:kind", "All"), q = (S.set["q:know"] || "").toLowerCase();
  const list = KNOWLEDGE.filter(n => (kind === "All" || n.kind + "s" === kind) && (n.title + n.text).toLowerCase().includes(q));
  const cur = list.includes(KNOWLEDGE[S.know]) ? KNOWLEDGE[S.know] : list[0];
  const graph = S.set["know:graph"];
  const detail = cur ? `<aside class="surface pad stack detail"><div><p class="small muted">${T(cur.kind)}</p><h2 class="title">${T(cur.title)}</h2></div><p>${T(cur.text)}</p>${facts([["Comes from", T(cur.from)], ["Added", T(cur.when)], ["Used in", cur.used.map(k => `<button type="button" class="link" data-act="open:${k}">${T(TASKS[k].title)}</button>`).join("<br>")]])}<div class="row wrap">${btn("Ask about this", "askabout", { kind: "primary" })}${btn("Forget", "forget", { kind: "quiet" })}</div></aside>` : "";
  return `<section class="page" aria-labelledby="pt"><header class="pagehead"><h1 class="title grow" id="pt">${T("Knowledge")}</h1><span class="tools">${search("q:know", "Find in knowledge")}${seg("know:kind", ["All", "Directions", "Concepts", "Findings"], "All", "Kind")}${btn(graph ? "Show as list" : "Show as graph", "toggle:know:graph")}</span></header>
    <div class="scroll" data-keep="know">${list.length ? `<div class="split">${graph ? graphView(list, cur) : `<div class="surface list">${list.map(n => `<button type="button" class="item inset" data-act="know:${KNOWLEDGE.indexOf(n)}" ${n === cur ? 'aria-current="true"' : ""}><span class="grow strong">${T(n.title)}</span><span class="small muted">${T(n.kind)}</span></button>`).join("")}</div>`}${detail}</div>` : `<p class="muted">${T("No match")}</p>`}</div></section>`;
}
function graphView(list, cur) {
  const tasks = [...new Set(list.flatMap(n => n.used))];
  const y = i => 40 + i * 62, ty = i => 40 + i * (62 * Math.max(1, list.length - 1) / Math.max(1, tasks.length - 1));
  const h = 80 + 62 * (list.length - 1);
  return `<div class="surface graph" data-css="height:${h / 16}rem"><svg viewBox="0 0 100 ${h}" preserveAspectRatio="none" aria-hidden="true">${list.flatMap((n, i) => n.used.map(k => `<line x1="54" y1="${y(i)}" x2="70" y2="${ty(tasks.indexOf(k))}" class="${n === cur ? "on" : ""}" vector-effect="non-scaling-stroke"/>`)).join("")}</svg>
    ${list.map((n, i) => `<button type="button" class="gn" data-css="top:${y(i) / 16}rem;inset-inline-start:0;width:54%" data-act="know:${KNOWLEDGE.indexOf(n)}" ${n === cur ? 'aria-current="true"' : ""}>${T(n.title)}</button>`).join("")}
    ${tasks.map((k, i) => `<button type="button" class="gn t" data-css="top:${ty(i) / 16}rem;inset-inline-start:70%;width:30%" data-act="open:${k}">${agent(TASKS[k].agent, 1)}<span class="cut">${T(TASKS[k].title)}</span></button>`).join("")}</div>`;
}

/* Activity */
const activityRow = ([time, who, text, k]) => { const inner = `<span class="muted num small">${time}</span>${agent(who, 1.25)}<span class="grow">${T(text)}</span>`; return k && S.view !== "task" && S.tasks[k] ? `<button type="button" class="item inset" data-act="open:${k}">${inner}${ic("chevron-right", "s")}</button>` : `<div class="item">${inner}</div>`; };
function activityView() {
  const f = val("act:who", "All");
  const rows = ACTIVITY.filter(a => f === "All" || (f === "You" ? a[1] === "you" : a[1] !== "you"));
  return `<section class="page" aria-labelledby="pt"><header class="pagehead"><h1 class="title grow" id="pt">${T("Activity")}</h1>${seg("act:who", ["All", "You", "Crew"], "All", "Who")}</header><div class="scroll" data-keep="act"><div class="column wide"><p class="muted" data-css="margin-bottom:.5rem">${T("Today")}</p><div class="surface list">${S.empty ? `<p class="item muted">${T("Nothing has happened yet.")}</p>` : rows.map(activityRow).join("")}</div></div></div></section>`;
}

/* Empty project */
function emptyView() {
  const go = [["folder", "Open a folder", "Use what is already there", "set:projects"], ["file", "Write a brief", "A few lines about the goal. Orbist proposes the first tasks.", "brief"], ["message-square", "Just ask", "Type below. Orbist picks an agent.", "focus"]];
  return `<section class="stage"><div class="scroll mid"><div class="column"><div class="intro"><span class="core">${mark()}</span><h1 class="title">${T("What should the crew do first?")}</h1></div><div class="surface list">${go.map(([i, a, b, act]) => `<button type="button" class="item inset" data-act="${act}">${ic(i)}<span class="grow"><span class="strong">${T(a)}</span><br><span class="small muted">${T(b)}</span></span>${ic("chevron-right", "s")}</button>`).join("")}</div></div></div><div class="dock">${chat()}</div></section>`;
}

/* First run */
function firstView() {
  const n = S.first;
  const steps = [
    ["Where should Orbist run?", "Pick a computer that stays on as much as possible. You can move it later in Settings, Devices.",
      `<div class="stack" data-css="gap:.5rem" role="radiogroup">${[["This computer", "Orbist and its crew work here."], ["Another computer", "It runs there and you control it from here."], ["One already running", "Connect to an Orbist you set up before."]].map(([a, b], i) => choice("first:0", i, a, b, (S.answers["first:0"] ?? 0) === i)).join("")}</div>${S.answers["first:0"] ? `<div class="stack" data-css="gap:.5rem;margin-top:1rem"><p>${T("Run this on the other computer, then paste the link it prints.")}</p><pre class="code">orbist --headless request-desktop KEY</pre>${field("first:link", "", "Link", { placeholder: "orbist://join?…", dir: "ltr" })}</div>` : ""}`],
    ["Which agents do you use?", "Orbist works with the subscriptions you already have. One is enough to start.",
      `<div class="surface list">${[["claude", "Signed in"], ["codex", "Signed in"], ["antigravity", ""], ["cursor", ""], ["pi", ""], ["grok", ""]].map(([a, s]) => { const done = s || S.set["in:" + a]; return `<div class="item">${agent(a, 1.5)}<span class="grow strong">${AGENTS[a].name}</span>${done ? `<span class="small">${state("done", t("Signed in"))}</span>` : btn("Sign in", "signin:" + a)}</div>`; }).join("")}</div>`],
    ["Keep a copy in the cloud?", "An Orbist account syncs your work encrypted and lets you recover it on a new computer. Agent sign-ins stay separate.",
      `<div class="stack" data-css="gap:.5rem" role="radiogroup">${[["No, keep everything local", "Work stays on your paired computers. There is no cloud recovery."], ["Sign in with GitHub", "Opens your browser."], ["Sign in with Google", "Opens your browser."]].map(([a, b], i) => choice("first:2", i, a, b, (S.answers["first:2"] ?? 0) === i)).join("")}</div>`]
  ];
  const [h, p, b] = steps[n];
  const off = n === 0 && S.answers["first:0"] && !(S.set["first:link"] || "").trim();
  return `<div class="alone"><main class="solo"><header class="row"><span class="ag" data-css="--sz:1.75rem">${mark()}</span><span class="strong grow">Orbist</span><span class="muted num">${esc(t("Step {a} of {b}", { a: n + 1, b: 3 }))}</span></header><div><h1 class="title">${T(h)}</h1><p class="muted">${T(p)}</p></div>${b}<footer class="row">${n ? btn("Back", "firststep:-1", { kind: "quiet" }) : ""}<span class="grow"></span>${btn(n === 2 ? "Start" : "Continue", "firststep:1", { kind: "primary", key: "↵", off, "data-main": true })}</footer></main></div>`;
}

/* Saved data that can't be opened */
function damagedView() {
  return `<div class="alone"><main class="solo"><header class="row"><span class="ag" data-css="--sz:1.75rem">${mark()}</span><span class="strong">Orbist</span></header>
    <div><h1 class="title">${T("Saved data could not be opened")}</h1><p>${T("Your original files were left unchanged. Local and remote starts are held until recovery finishes.")}</p></div>
    <div class="surface pad">${facts([["File", path("~/.local/state/orbist/orbist.redb")], ["Reason", T("The last write did not finish.")], ["Last good copy", T("Today, 13:40, on this computer")], ["Missing from it", T("52 minutes of history. Files and branches in your projects are not affected.")]])}</div>
    ${S.set["restore"] ? `<div class="rule"><p>${T("Open the copy from 13:40? The damaged file is kept next to it.")}</p><div class="row" data-css="margin-top:.75rem"><span class="grow"></span>${btn("Cancel", "toggle:restore", { kind: "quiet" })}${btn("Open the copy", "restored", { kind: "primary", "data-main": true })}</div></div>` : `<footer class="row wrap">${btn("Show the file", "said:Opened the folder", { kind: "quiet" })}<span class="grow"></span>${btn("Try again", "said:Still can't be opened")}${btn("Open the last good copy…", "toggle:restore", { kind: "primary", "data-main": true })}</footer>`}</main></div>`;
}

/* Search */
function searchView() {
  const q = S.q.toLowerCase();
  const hit = s => t(s).toLowerCase().includes(q);
  const groups = [
    ["Tasks", crew().filter(k => hit(S.tasks[k].title) || k.toLowerCase().includes(q)).map(k => [agent(S.tasks[k].agent, 1.25), S.tasks[k].title, state(S.tasks[k].state), "open:" + k])],
    ["Go to", [["list-checks", "Tasks", "go:board", MOD + "B"], ["book-open", "Knowledge", "go:knowledge"], ["activity", "Activity", "go:activity"], ["message-square", "Cards", "cards", MOD + "J"], ["message-square", "Conversation", "go:talk", ALT + "3"]].filter(x => hit(x[1])).map(([i, l, a, k]) => [ic(i), l, k ? `<kbd>${k}</kbd>` : "", a])],
    ["Settings", PAGES.flatMap(g => g[1]).filter(p => hit(p[1]) || (q && p[3].some(w => w.includes(q)))).map(p => [ic(p[2]), p[1], p[0] === "general" ? `<kbd>${MOD},</kbd>` : "", "set:" + p[0]])],
    ["Commands", [["Stop everything", waiting().length || by("working").length ? null : "Nothing is running"], ["Check for updates", null], ["Undo the last merge", "No merge in this session"]].filter(x => q && hit(x[0])).map(([l, why]) => [ic("terminal"), l, why ? `<span class="small muted">${T(why)}</span>` : "", why ? null : "said:" + l])]
  ].filter(g => g[1].length);
  let n = -1;
  return `<div class="over top" data-act-self="closesearch"><section class="finder surface" role="dialog" aria-label="${T("Search")}"><label class="search big">${ic("search")}<input class="field" id="finder" value="${esc(S.q)}" placeholder="${T("Search tasks, views, settings and commands")}" aria-label="${T("Search")}" autocomplete="off" role="combobox" aria-expanded="true" aria-controls="hits"></label>
    <div class="hits" id="hits" role="listbox">${groups.length ? groups.map(([g, rows]) => `<p class="mh">${T(g)}</p>${(q ? rows : rows.slice(0, 6)).map(([i, l, r, a]) => { n += a ? 1 : 0; const on = a && n === S.hit; return `<button type="button" role="option" class="mi${on ? " is-hover" : ""}" aria-selected="${!!on}" ${a ? `data-act="${a}" data-hit` : "disabled"} tabindex="-1">${i}<span class="grow cut">${T(l)}</span><span class="small">${r}</span></button>`; }).join("")}`).join("") : `<p class="mh">${T("Nothing found. Press Enter to ask Orbist instead.")}</p>`}</div></section></div>`;
}

/* Menus */
function menuView() {
  const m = S.menu; if (!m) return "";
  const [id, arg] = m.id.startsWith("crew:") ? ["crew", m.id.slice(5)] : m.id.startsWith("pick:") ? ["pick", m.id.slice(5)] : [m.id];
  const mi = (icon, label, act, o = {}) => `<button type="button" role="menuitem${o.on !== undefined ? "radio" : ""}" ${o.on !== undefined ? `aria-checked="${o.on}"` : ""} class="mi ${o.cls || ""}" data-act="${esc(act)}" ${o.off ? "disabled" : ""}>${icon}<span class="grow">${T(label)}${o.note ? `<br><span class="small muted">${esc(o.note)}</span>` : ""}</span>${o.on ? ic("check", "tick") : o.key ? `<kbd>${o.key}</kbd>` : ""}</button>`;
  const body = {
    place: () => `<p class="mh">${T("Where it runs")}</p>` + PLACES.map(p => mi(ic(p.icon), p.name, "place:" + p.id, { on: S.place === p.id, note: t(p.note) })).join(""),
    agent: () => mi(ic("sparkles"), "Auto", "agent:", { on: !S.agent, note: t("Orbist picks by task, allowance and computer") }) + "<hr>" + Object.entries(AGENTS).slice(0, 9).map(([k, a]) => mi(agent(k, 1.25), a.name, "agent:" + k, { on: S.agent === k, note: `${t(a.model)}${a.left === null ? "" : ` · ${t("{n}% left", { n: a.left })}`}` })).join("") + "<hr>" + mi(ic("sparkles"), "Accounts", "set:accounts"),
    mic: () => mi(ic("mic"), "Record on this computer", "rec:here", { key: ALT + "M" }) + mi(ic("cloud"), "Record to cloud", "rec:cloud", { note: t("Audio goes to api.example.com") }),
    project: () => PROJECTS.map(p => mi(ic(p.icon), p.name, "project:" + p.id, { on: S.project === p.id })).join(""),
    card: () => mi(ic("search"), "Find in this card", "said:Find in this card", { key: MOD + "F" }) + mi(ic("message-square"), "Point at a part", "said:Point at a part") + mi(ic("panel-left"), S.set.big ? "Usual size" : "Maximize", "toggle:big") + "<hr>" + mi(ic("clock"), "Put aside", "aside:" + S.card) + mi(ic("message-square"), "Put every card aside", "asideall") + mi(ic("list-checks"), "Open task", "open:" + S.card),
    task: () => mi(ic("cpu"), "Change agent…", "said:Pick another agent") + mi(ic("server"), "Move to another computer…", "said:Pick a computer") + mi(ic("globe"), "Open its browser", "said:This task has no browser") + "<hr>" + mi(ic("trash-2"), "Drop task", "drop:" + S.open, { cls: "danger" }),
    bell: () => `<div class="row mh"><span class="grow">${T(S.missed.length ? "While you were away" : "Notifications")}</span>${S.missed.length ? btn("Clear all", "clearmissed", { kind: "quiet" }) : ""}</div>${S.missed.length ? S.missed.map(n => `<button type="button" role="menuitem" class="mi top" data-act="${n.act}"><span class="state ${n.tone}">${ic(n.icon)}</span><span class="grow"><span class="strong">${T(n.title)}</span><br><span class="small muted">${T(n.text)}</span></span><span class="small muted num">${n.time}</span></button>`).join("") : `<p class="mh">${T("Nothing new")}</p>`}`,
    acc: () => mi(ic("pause"), "Pause", "said:Paused") + mi(ic("refresh-cw"), "Sign in again", "said:Opened your browser") + mi(ic("cpu"), "Models", "said:3 models checked") + mi(ic("sliders-horizontal"), "Use on, limits and budget…", "said:Opened the account") + "<hr>" + mi(ic("x"), "Disconnect", "said:Disconnected", { cls: "danger" }),
    crew: () => { const x = S.tasks[arg]; return `<div class="sum"><div class="row">${agent(x.agent, 1.5)}<div class="grow"><p class="strong">${T(x.title)}</p><p class="small muted">${esc(AGENTS[x.agent].name)} · ${T(place(x.place).name)} · ${esc(mins(x.min))}</p></div></div><p>${T(x.note)}</p>${x.state === "working" ? `<div>${meter(x.at / x.steps.length * 100, stepText(arg))}<p class="small muted" data-css="margin-top:.375rem">${esc(stepText(arg))}: ${T(x.steps[x.at])}</p></div>` : `<p class="small">${state(x.state)}</p>`}<div class="row">${btn("Stop task", "stop:" + arg)}<span class="grow"></span>${btn("Open", "open:" + arg, { kind: "primary" })}</div></div>`; },
    pick: () => PICKS[arg].map(o => mi("", o, `choose:${arg}|${o}`, { on: S.set[arg] === o })).join("")
  }[id];
  return `<div class="menu m-${id}" id="menu" role="${id === "crew" ? "dialog" : "menu"}" tabindex="-1">${body()}</div>`;
}

/* Components page, part of the demo */
function componentsView() {
  const tok = [["frame", "Top bar, settings navigation", "--shell-frame", "--worktree-sidebar-accent"], ["canvas", "Background of every view, field fill", "--card", "--muted"], ["surface", "Cards, chat box, menus, rows", "--secondary", "--card"], ["raised", "Quiet button, current row", "--worktree-sidebar-accent", "same"], ["fill", "Hover, chosen segment", "--accent", "--worktree-sidebar-section-divider"], ["tab", "Current tab on the frame", "--accent", "--card"], ["fg", "Text", "--foreground", "same"], ["muted", "Second line, idle icon", "--muted-foreground", "same"], ["line-strong", "Edge of a surface, line between rows", "--worktree-sidebar-section-divider", "same"], ["edge", "Edge of a control, 3:1", "--split-divider", "same"], ["ring", "Focus", "--chat-focus-ring, mix 60% for 3:1 on fill", "same"], ["primary", "The one main action", "--primary", "same"], ["need", "Needs you", "--agent-question-text", "same"], ["fail", "Failed, erase", "--destructive", "mixed 88% with --foreground"], ["ok", "Done", "--status-success", "same"], ["added", "Lines added", "--chat-diff-added", "same"], ["removed", "Lines removed", "--chat-diff-removed", "same"]];
  const hex = (th, n) => getToken(th, n);
  const b = (l, cls, extra = "") => `<button type="button" class="btn ${cls}" ${extra} tabindex="-1">${l}</button>`;
  const sheet = th => `<div class="sheet" data-theme="${th}"><h2 class="title">${th === "dark" ? "Dark" : "Light"}</h2>
    <div class="cgrid">
    <h3>Button</h3><div class="surface pad"><table class="states"><tr><td></td>${["Rest", "Hover", "Focus", "Off"].map(x => `<td class="small muted">${x}</td>`).join("")}</tr>${[["Main", "primary", "Allow once"], ["Second", "", "Deny"], ["Quiet", "quiet", "Back"], ["Erase", "danger", "Delete"]].map(([n, c, l]) => `<tr><td class="small muted">${n}</td><td>${b(l, c)}</td><td>${b(l, c + " is-hover")}</td><td>${b(l, c + " is-focus")}</td><td>${b(l, c + " is-off")}</td></tr>`).join("")}</table></div>
    <h3>Form controls</h3><div class="surface pad cflow"><span class="switch" role="img" aria-label="Off"></span><span class="switch" aria-checked="true" role="img" aria-label="On"></span><span class="switch is-focus" aria-checked="true" role="img" aria-label="Focus"></span><span class="switch is-off" role="img" aria-label="Disabled"></span><span class="seg"><button tabindex="-1" aria-checked="true" role="radio">Stable</button><button tabindex="-1" role="radio" aria-checked="false">Nightly</button></span><span class="pick"><span>7 days</span>${ic("chevron-down", "s")}</span><span class="pick is-hover"><span>7 days</span>${ic("chevron-down", "s")}</span><span class="pick is-focus"><span>7 days</span>${ic("chevron-down", "s")}</span>
      <span data-css="width:11rem"><input class="field" tabindex="-1" aria-label="Rest" placeholder="Find a setting"></span><span data-css="width:11rem"><input class="field is-focus" tabindex="-1" aria-label="Focus" value="whisper-1"></span><span data-css="width:11rem;align-self:start"><input class="field" tabindex="-1" aria-label="Error" aria-invalid="true" value="ftp://example.com"><span class="fielderr">${ic("circle-alert", "s")}Use an https address</span></span></div>
    <h3>Agent and state</h3><div class="surface pad"><div class="cflow">${Object.keys(STATE).filter(s => s !== "starting").map(s => `<span class="dstate">${disc("claude", s)}<span class="small">${state(s)}</span></span>`).join("")}</div></div>
    <h3>Agent icons, 16 to 40</h3><div class="surface pad"><div class="icons">${Object.keys(AGENTS).map(a => `<div><span class="row" data-css="align-items:end">${[1, 1.25, 1.5, 2.5].map(s => agent(a, s)).join("")}</span><span class="small muted">${AGENTS[a].name}</span></div>`).join("")}</div></div>
    <h3>Rows</h3><div class="surface list"><div class="item">${agent("codex")}<span class="grow">Rest</span>${state("working", "Step 5 of 6")}</div><div class="item is-hover">${agent("gemini")}<span class="grow">Hover, current</span><span class="count">2</span></div><div class="item is-focus inset">${agent("muse")}<span class="grow">Focus</span><span class="badge">Draft</span></div></div>
    <h3>Choice</h3><div class="stack" data-css="gap:.5rem"><div class="choice" aria-checked="true" role="img" aria-label="Chosen"><span class="n">${ic("check")}</span><span><span class="strong">Later, from Settings</span><br><span class="small muted">First run stays at three steps.</span></span></div><div class="choice" role="img" aria-label="Not chosen"><span class="n">${ic("check")}</span><span class="strong">During first run</span></div></div>
    <h3>Chat box</h3><div class="stack">${chat({ id: "x1" + th, text: "", files: [], phone: true })}${chat({ id: "x2" + th, cls: "is-focus", phone: true, text: "Move the release checks to this computer.\nThe key is in the keychain.\n\nTell me when the package is signed.", rows: 4, files: ["release-log.txt", "error.png"] })}</div>
    <h3>Toast, menu</h3><div class="cflow" data-css="align-items:start">${toast({ ...MISSED[0], act: "noop" }, 0, true)}<div class="menu" data-css="position:static;max-width:15rem;z-index:0"><div class="mi is-hover">${ic("laptop")}<span class="grow">This computer</span>${ic("check", "tick")}</div><div class="mi">${ic("server")}<span class="grow">home-server</span></div><div class="mi">${ic("cloud")}<span class="grow">Cloud · Claude</span></div></div></div>
    <h3>Meter, key, code</h3><div class="surface pad stack">${meter(48, "48% used")}${meter(87, "87% used", true)}<div class="row"><kbd>${MOD}K</kbd><kbd>↵</kbd><span class="grow"></span>${lines(136, 16)}</div><pre class="code">npm test -- --run grants</pre></div>
    </div></div>`;
  return `<section class="page comp"><header class="pagehead"><h1 class="title grow">Components</h1><span class="muted">Part of the demo, not of the app</span></header><div class="scroll" data-keep="comp"><div class="sheets">${sheet("dark")}${sheet("light")}</div>
    <h2 class="title" data-css="margin:2rem 0 .75rem">Tokens</h2><div class="surface tokwrap"><table class="tokens"><thead><tr><th>Token</th><th>Used for</th><th>Dark</th><th>From Orca, dark</th><th>Light</th><th>From Orca, light</th></tr></thead><tbody>${tok.map(([n, u, d, l]) => `<tr><td><code>${n}</code></td><td>${u}</td>${["dark", "light"].map(th => `<td><span class="row"><i class="swatch" data-css="background:${hex(th, n)}"></i><code>${esc(hex(th, n))}</code></span></td><td><code>${th === "dark" ? d : l === "same" ? d.split(",")[0] : l}</code></td>`).join("")}</tr>`).join("")}
      <tr><td><code>title</code></td><td>One per view, 20 px, 600</td><td colspan="4">Tailwind <code>text-xl</code>, Geist</td></tr><tr><td><code>body</code></td><td>Everything you read, 14 px</td><td colspan="4"><code>text-sm</code>, settings row labels in Orca</td></tr><tr><td><code>small</code></td><td>Second line and code, 12.5 px</td><td colspan="4"><code>--text-settings-detail</code></td></tr>
      <tr><td><code>r-control</code></td><td>Controls, 8 px</td><td colspan="4"><code>--radius-md</code></td></tr><tr><td><code>r-box</code></td><td>Surfaces and chat box, 14 px</td><td colspan="4"><code>--radius-xl</code></td></tr></tbody></table></div></div></section>`;
}
