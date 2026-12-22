/* The demo app: one state, render functions that return markup, and one motion loop for the stage. */
"use strict";
const $ = id => document.getElementById(id);
// Sizes and places go through data-css, so the page also works where the content policy forbids inline styles.
const dress = node => node.querySelectorAll("[data-css]").forEach(n => { n.style.cssText = n.dataset.css; n.removeAttribute("data-css"); });
const fill = (node, html) => { node.innerHTML = html; dress(node); }, append = (node, html) => { node.insertAdjacentHTML("beforeend", html); dress(node); };
const D = { scene: "needs", theme: "dark", scale: "100", motion: "on", lang: "en", pets: "lively", width: "auto", ending: "well", sheet: "96", grey: "off" };
const S = {
  project: "orbist", view: "stage", page: "appearance", record: "", card: "", cards: [], queue: 0, choice: {}, crew: [], talk: [], draft: "", place: "studio", agent: "auto",
  panel: "", menu: null, search: "", at: 0, toasts: [], bell: [], set: {}, settingsFind: "", crewOpen: false, whole: "", setup: { step: 0, accounts: [], folder: "" }, pinned: [], next: 45, wide: false
};
const hash = new URLSearchParams(location.hash.slice(1));
for (const key in D) if (hash.has(key)) D[key] = hash.get(key);
if (!hash.has("motion") && matchMedia("(prefers-reduced-motion: reduce)").matches) D.motion = "off";
if (!hash.has("theme") && matchMedia("(prefers-color-scheme: light)").matches) D.theme = "light";

const t = (words, n) => { const text = WORDS[D.lang]?.[words] ?? words; return n === undefined ? text : text.replace("{n}", n); };
const ICONS = {
  stage: '<circle cx="12" cy="12" r="3.200"/><path d="M8.200 13.500C4 15 2.300 16.800 3 18c1 1.700 6.600.500 11.500-2.500S22.200 7.500 21 6c-.800-1-3.300-.500-6.300.800"/>', cards: '<rect x="4" y="7" width="13" height="13" rx="3"/><path d="M8 4h9a3 3 0 0 1 3 3v9"/>', chat: '<path d="M4 6.500A2.500 2.500 0 0 1 6.500 4h11A2.500 2.500 0 0 1 20 6.500v7a2.500 2.500 0 0 1-2.500 2.500H11l-4.500 4v-4A2.500 2.500 0 0 1 4 13.500Z"/>',
  board: '<rect x="4" y="4" width="4.500" height="16" rx="1.500"/><rect x="10" y="4" width="4.500" height="10" rx="1.500"/><rect x="16" y="4" width="4.500" height="13" rx="1.500"/>', book: '<path d="M12 6.500C10 5 7 4.500 3.500 5v13c3.500-.500 6.500 0 8.500 1.500 2-1.500 5-2 8.500-1.500V5C17 4.500 14 5 12 6.500ZM12 6.500v13"/>', pulse: '<path d="M3 12h4l2.500-6 4 12L16 12h5"/>', gear: '<path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2"/><circle cx="9" cy="17" r="2"/>',
  search: '<circle cx="11" cy="11" r="6"/><path d="m16 16 4 4"/>', bell: '<path d="M6 10a6 6 0 0 1 12 0c0 5 2 6 2 6H4s2-1 2-6M10 19.500a2 2 0 0 0 4 0"/>', plus: '<path d="M12 5v14M5 12h14"/>', x: '<path d="m6 6 12 12M18 6 6 18"/>', up: '<path d="M12 19V5m-6 6 6-6 6 6"/>', clip: '<path d="m8 12 6-6a3 3 0 0 1 4.500 4.500l-8 8a5 5 0 0 1-7-7L11 4"/>', mic: '<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3"/>',
  save: '<path d="M12 4v11M7 10.500l5 5 5-5M5 20h14"/>', down: '<path d="m6 9 6 6 6-6"/>', next: '<path d="m9 6 6 6-6 6"/>', prev: '<path d="m15 6-6 6 6 6"/>', laptop: '<rect x="5" y="5" width="14" height="10" rx="1.500"/><path d="M2.500 19h19"/>', server: '<rect x="4" y="4" width="16" height="7" rx="2"/><rect x="4" y="13" width="16" height="7" rx="2"/><path d="M8 7.500h.01M8 16.500h.01"/>', cloud: '<path d="M7 18a4 4 0 0 1-.5-8 5.500 5.500 0 0 1 10.500 1 3.500 3.500 0 0 1 0 7Z"/>', upload: '<path d="M12 16V4M7 9l5-5 5 5M5 20h14"/>', folder: '<path d="M4 7a2 2 0 0 1 2-2h4l2 2h6a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2Z"/>',
  alert: '<path d="M12 4 2.500 20h19ZM12 10v4.500M12 17h.01"/>', shield: '<path d="M12 3 5 6v5c0 5 3 8 7 10 4-2 7-5 7-10V6Z"/>', lock: '<rect x="5" y="11" width="14" height="9" rx="2.500"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/>', key: '<circle cx="8" cy="15" r="4"/><path d="m11 12 8-8M16 7l3 3"/>', user: '<circle cx="12" cy="8" r="4"/><path d="M4.500 20a7.500 7.500 0 0 1 15 0"/>', route: '<circle cx="6" cy="18" r="2"/><circle cx="18" cy="6" r="2"/><path d="M8 18h5a4 4 0 0 0 0-8H11a4 4 0 0 1 0-4h5"/>', leaf: '<path d="M5 19c0-9 5-14 15-14 0 10-5 14-12 14M5 21c1-5 4-8 9-10"/>',
  chart: '<path d="M5 20V11M12 20V4M19 20v-6"/>', sliders: '<path d="M6 4v9M6 17v3M12 4v3M12 11v9M18 4v11M18 19v1M4 15h4M10 9h4M16 17h4"/>', palette: '<path d="M12 3a9 9 0 1 0 0 18c1.500 0 2-1 1.500-2.500-.500-2 1-2.500 2.500-2.500h2a3 3 0 0 0 3-3c0-6-4-10-9-10M8 9h.01M12 7h.01M7 13h.01"/>', keys: '<rect x="3" y="6" width="18" height="12" rx="2.500"/><path d="M7 10h.01M11 10h.01M15 10h.01M8 14h8"/>', panel: '<rect x="4" y="5" width="16" height="14" rx="2.500"/><path d="M14.500 5v14"/>', bolt: '<path d="M13 3 5 13.500h6L10 21l8-10.500h-6Z"/>', plug: '<path d="M9 3v5M15 3v5M6 8h12v3a6 6 0 0 1-12 0ZM12 17v4"/>',
  globe: '<circle cx="12" cy="12" r="8.500"/><path d="M3.500 12h17M12 3.500c5 5 5 12 0 17-5-5-5-12 0-17"/>', chip: '<rect x="7" y="7" width="10" height="10" rx="2"/><path d="M10 3v4M14 3v4M10 17v4M14 17v4M3 10h4M3 14h4M17 10h4M17 14h4"/>', doc: '<path d="M6 3h8l4 4v14H6ZM9 11h6M9 15h6"/>', check: '<path d="m5 12 4.500 4.500L19 7"/>', clock: '<circle cx="12" cy="12" r="8.500"/><path d="M12 7v5l3 2"/>', history: '<path d="M4 12a8 8 0 1 0 2.500-5.800M4 4v4h4M12 8v4l3 2"/>', branch: '<circle cx="7" cy="5" r="2"/><circle cx="7" cy="19" r="2"/><circle cx="17" cy="8" r="2"/><path d="M7 7v10M17 10c0 4-10 2-10 6"/>', coin: '<circle cx="12" cy="12" r="8.500"/><path d="M14.500 9c-1-1.500-5-1.500-5 .800 0 2.700 5 1.300 5 4 0 2.500-4 2.500-5.300.700M12 6.500v11"/>', hand: '<path d="M8 13V6.500a1.500 1.500 0 0 1 3 0V11 5a1.500 1.500 0 0 1 3 0v6-4.500a1.500 1.500 0 0 1 3 0V15q0 6-5 6-3 0-5-3l-3-4.500q1.500-2 4 -.500"/>',
  inbox: '<path d="M4 13 6.500 5h11L20 13v6H4ZM4 13h5q0 3 3 3t3-3h5"/>', link: '<path d="M10 14a4 4 0 0 0 6 0l3-3a4 4 0 0 0-6-6l-1 1M14 10a4 4 0 0 0-6 0l-3 3a4 4 0 0 0 6 6l1-1"/>', phone: '<rect x="7" y="3" width="10" height="18" rx="2.500"/><path d="M11 18h2"/>', pause: '<path d="M9 5v14M15 5v14"/>', type: '<path d="M5 7V5h14v2M12 5v14M9 19h6"/>', code: '<path d="m8 7-5 5 5 5M16 7l5 5-5 5"/>', sound: '<path d="M4 10v4h4l5 4V6L8 10ZM17 9q2 3 0 6"/>', pet: '<ellipse cx="12" cy="16" rx="4.500" ry="3.500"/><circle cx="6" cy="11" r="1.600"/><circle cx="10" cy="7" r="1.600"/><circle cx="14" cy="7" r="1.600"/><circle cx="18" cy="11" r="1.600"/>', pin: '<path d="M9 4h6l-1 6 3 3H7l3-3ZM12 13v7"/>', crew: '<circle cx="8" cy="9" r="3.500"/><circle cx="17" cy="10" r="2.500"/><path d="M2.500 19a5.500 5.500 0 0 1 11 0M15.500 15.500a4.500 4.500 0 0 1 6 3.500"/>', you: '<circle cx="12" cy="8" r="4"/><path d="M4.500 20a7.500 7.500 0 0 1 15 0"/>'
};
const ico = name => `<svg class="ico" viewBox="0 0 24 24" aria-hidden="true">${ICONS[name] || ""}</svg>`;
const agentIcon = (id, cls = "") => `<span class="agent ${cls}" aria-hidden="true">${AGENT_SVG[id] || `<img src="icons/${id}.png" alt="">`}</span>`;
const demoSeg = (key, label, options) => `<span class="seg" role="radiogroup" aria-label="${label}">${options.map(([id, name]) => `<button role="radio" aria-checked="${D[key] === id}" data-act="demo" data-arg="${key}" data-value="${id}" id="d-${key}-${id}">${t(name)}</button>`).join("")}</span>`;

const task = id => S.crew.find(item => item.id === id);
const label = item => t(Pets.states[item.state].label), minutes = item => item.time ? t("{n} min", item.time) : "";
const working = () => S.crew.filter(item => ["track", "desk"].includes(Pets.states[item.state].place));
const quiet = () => D.motion === "off", scale = () => +D.scale / 100;
const tight = () => (document.body.classList.contains("framed") ? 390 : innerWidth) / scale() - (S.crewOpen ? 330 : 0) < 1180 || S.crew.length > 7;
const phone = () => document.documentElement.classList.contains("phone");

/* ---------- Stage ---------- */
const spots = new Map();
const banner = () => D.scene === "offline" ? `<div class="notice" role="status">${ico("alert")}<span class="grow">No network. Work on this computer goes on. One task in the cloud and new questions to agents wait.</span><button class="btn tight" data-act="online">Try again</button></div>` : D.scene === "stopped" && S.crew.some(i => i.state === "stopped") ? `<div class="notice" role="status">${Pets.sign("square")}<span class="grow">All work is stopped. Nothing is lost.</span><button class="btn tight go" data-act="resume-all">Resume</button></div>` : "";
function stageView() {
  const counts = [["working", working().length, "", "run"], ["ask", S.crew.filter(i => i.state === "asking").length, "ask", "hand"], ["queued", S.crew.filter(i => ["queued", "asleep"].includes(i.state)).length, "", "clock"], ["done", S.crew.filter(i => i.state === "finished").length, "", "tick"], ["bad", S.crew.filter(i => ["failed", "stopped", "blocked"].includes(i.state)).length, "bad", "cross"]];
  const words = { working: ["1 working", "{n} working"], ask: ["1 needs you", "{n} need you"], queued: ["1 waiting to start", "{n} waiting to start"], done: ["1 finished", "{n} finished"], bad: ["1 stopped or failed", "{n} stopped or failed"] };
  const lines = counts.filter(c => c[1]).map(([k, n, cls, s]) => `<button class="line ${cls}" data-act="crew" id="sum-${k}" title="${t(words[k][n === 1 ? 0 : 1], n)}">${Pets.sign(s)}<span class="long">${t(words[k][n === 1 ? 0 : 1], n)}</span><span class="short num" aria-hidden="true">${n}</span></button>`).join("");
  return `<div class="stage"${S.crewOpen && !phone() ? ' data-css="inset-inline-end:20rem"' : ""}>${banner()}<div class="field ${tight() ? "tight" : ""}" id="field"><div class="summary" id="summary">${lines && working().length + S.crew.length ? lines : `<div class="line">${t("Nobody is working")}</div>`}</div></div>
    ${phone() && S.crew.length ? `<div class="phonecrew">${S.crew.slice().sort((a, b) => (b.state === "asking") - (a.state === "asking")).map(crewRow).join("")}</div>` : ""}${dock()}</div>${S.crewOpen ? crewPanel() : ""}`;
}
const crewRow = item => `<button class="item" data-act="record" data-arg="${item.id}" id="row-${item.id}">${D.pets === "off" ? agentIcon(item.agent) : Pets.svg(item.agent, item.state, { size: 32 })}<span class="grow"><strong class="cut" data-css="display:block">${t(item.title)}</strong><span class="soft small row">${D.pets === "off" ? "" : agentIcon(item.agent)}<span class="cut">${label(item)}${item.time ? " · " + minutes(item) : ""}</span></span></span></button>`;
const crewPanel = () => `<aside class="crew" aria-label="${t("Crew")}"><div class="row"><h2 class="grow">${t("Crew")}</h2><button class="iconbtn" data-act="crew" aria-label="Close">${ico("x")}</button></div>${["asking", "failed", "blocked", "tired", "running", "arriving", "typing", "thinking", "carrying", "cloud", "remote", "queued", "asleep", "stopped", "finished"].flatMap(s => S.crew.filter(i => i.state === s)).map(crewRow).join("") || `<p class="soft" data-css="padding:1rem 0">${t("Nobody is working")}</p>`}</aside>`;

function dock(again = false) {
  const place = PLACES.find(p => p[0] === S.place);
  return `<div class="dock"><form class="composer" id="composer"><textarea id="draft" rows="1" placeholder="${t("Ask your first mate…")}" aria-label="${t("Ask your first mate…")}">${esc(S.draft)}</textarea>
    <div class="row"><button type="button" class="iconbtn hide" data-act="note" data-arg="The app would open your file picker here." aria-label="${t("Attach a file")}" title="${t("Attach a file")}">${ico("clip")}</button>
    <button type="button" class="pick" data-act="menu" data-arg="place" id="pick-place" aria-haspopup="menu">${ico(place[3])}<span class="cut"><span class="hide">${t("Runs on")}</span> <b>${t(place[1])}</b></span>${ico("down")}</button>
    <button type="button" class="pick hide" data-act="menu" data-arg="agent" id="pick-agent" aria-haspopup="menu">${S.agent === "auto" ? ico("crew") : agentIcon(S.agent)}<span class="cut">${t("Agent")} <b>${S.agent === "auto" ? t("Orbist chooses") : AGENTS[S.agent]}</b></span>${ico("down")}</button>
    <span class="grow"></span><button type="button" class="iconbtn" data-act="dictate" aria-label="${t("Dictate")}" title="${t("Dictate")}">${ico("mic")}</button><button class="send" aria-label="${t("Send")}" title="${t("Send")}">${ico("up")}</button></div></form></div>`;
}

/* Where everybody stands. Workers share one angular speed, so two pets can never run into each other. */
function layoutStage() {
  const field = $("field"); if (!field) return;
  const u = 16 * scale(), W = field.clientWidth, H = field.clientHeight, small = phone(), many = S.crew.length > 7 || working().length > 6;
  field.querySelectorAll(".spot,.track,.hub,.bubble,.bench").forEach(n => n.remove()); spots.clear();
  const workers = working(), asking = S.crew.filter(i => i.state === "asking"), bench = S.crew.filter(i => Pets.states[i.state].place === "bench"), order = ["failed", "blocked", "stopped", "finished"], back = S.crew.filter(i => order.includes(i.state)).sort((x, y) => order.indexOf(x.state) - order.indexOf(y.state));
  const front = asking.length || (back.length && !small), bubbleH = asking.length ? (small ? 6 : 4.75) * u : 0;
  let P = Math.max(2.75 * u, Math.min(7.25 * u, H * (many ? .13 : S.crew.some(i => i.state === "asking") ? .152 : .175), W * .12)), tagH = small ? 0 : many ? 1.6 * u : 2.5 * u;
  const snug = tight(), top = P * 1.05 + (snug ? (small ? 2.25 : 1.75) * u : .25 * u), floor = H - (small ? .75 * u : 0) - (front ? Math.max(bubbleH + .75 * u, small ? 0 : P * (asking.length ? 1.02 : .5)) : .5 * u) - tagH;
  const b = Math.max(P * .7, (floor - top) / 2), cy = top + b, cx = W / 2;
  const desks = workers.filter(i => Pets.states[i.state].place === "desk"), spread = W / 2 - P * .7 - 4.5 * u - (desks.length > 2 ? P : 0), roomy = !small && !many && Math.min(spread, 30 * u) - Math.min(b * 1.32, 12 * u) / 2 > 23 * u;
  const a = Math.min(W / 2 - P * .7 - (small ? 0 : 4.5 * u) - (roomy && desks.length > 2 ? P : 0), 30 * u), M = Math.min(b * 1.32, a * .62, 12 * u, small ? 99 * u : (b - tagH - .25 * u) / .52);
  if (many) P = Math.max(2.25 * u, Math.min(P, (2 * b * Math.sin(Math.PI / Math.max(4, workers.length)) - tagH) / 1.08));
  const track = document.createElement("div"); track.className = "track"; const th = (small ? 1 : 1.625) * u;
  Object.assign(track.style, { left: cx - a - th / 2 + "px", top: cy - b - th / 2 + "px", width: 2 * a + th + "px", height: 2 * b + th + "px" }); field.append(track);
  append(field, `<div class="hub" data-css="left:${cx - M / 2}px;top:${cy - M * .56}px;z-index:${Math.round(cy)}">${Pets.svg("orbist", workers.length || asking.length ? "calm" : "rest", { size: M / u * 16, label: "Orbist" })}</div>`);
  const add = (item, x, y, { size = P, tag = true, angle = null, z = y } = {}) => {
    const state = Pets.states[item.state], node = document.createElement("button"), title = `${item.id}, ${t(item.title)}, ${AGENTS[item.agent]}, ${label(item)}${item.time ? ", " + minutes(item) : ""}`;
    node.className = "spot s-" + item.state; node.dataset.act = item.state === "asking" ? "card" : "record"; node.dataset.arg = item.id; node.id = "spot-" + item.id; node.setAttribute("aria-label", title); node.title = small || many || !tag ? title : "";
    node.innerHTML = (D.pets === "off" ? `<span class="token" data-css="width:${size * .72}px;height:${size * .72}px;margin-top:${size * .34}px">${agentIcon(item.agent)}${Pets.sign(state.sign)}</span>` : Pets.svg(item.agent, item.state, { size: size / u * 16, small: size < 2.2 * u }))
      + (tag && !small ? `<span class="tag" ${many ? 'data-css="max-width:8rem"' : ""}>${many ? `<span class="row">${agentIcon(item.agent)}${Pets.sign(state.sign)}<span class="cut">${item.id}</span></span>` : `<span class="row">${agentIcon(item.agent)}<span class="cut">${t(item.title)}</span></span><span class="row state">${Pets.sign(state.sign)}<span class="cut">${label(item)}${item.time ? " · " + minutes(item) : ""}</span></span>`}</span>` : "");
    dress(node); field.append(node);
    const spot = { item, node, pet: node.querySelector("svg.pet"), x, y, size, angle, w: 0, dir: 1, seed: S.crew.indexOf(item) * .37 };
    spot.w = node.offsetWidth; node.style.zIndex = Math.round(z); spots.set(item.id, spot); place(spot, x, y);
  };
  const ring = workers.filter(i => !roomy || !desks.includes(i) || desks.indexOf(i) > 3);
  ring.forEach((item, i) => { const angle = (many ? Math.PI / ring.length : ring.length === 1 ? .32 * Math.PI : .19 * Math.PI) + i * 2 * Math.PI / ring.length; add(item, cx + a * Math.cos(angle), cy + b * Math.sin(angle), { angle }); });
  if (roomy) desks.slice(0, 4).forEach((item, i) => { const side = i % 2 ? 1 : -1, x = i < 2 ? cx + side * (M / 2 + P * .95) : cx + side * (a + P * 1.05); add(item, x, cy - .1 * u, { size: P * .9 }); });
  if (asking.length) {
    const lead = asking[0], card = CARDS[lead.id], room = !small && back.length ? (many ? 8 : 12.5) * u : 0, pets = small ? 0 : P * (Math.min(asking.length, 2) * 1.15 + .1), w = small ? W - 1.5 * u : Math.min(34 * u, W - room - pets - 1.5 * u), left = small ? cx - w / 2 : Math.max(room, cx - (w + pets * .6) / 2), word = card?.kind === "question" ? "Answer" : "Look";
    append(field, `<div class="bubble" data-css="left:${left}px;bottom:.75rem;width:${w}px"><span class="grow"><strong ${small ? "" : 'class="cut"'}>${t(card?.title || lead.title)}</strong><span class="soft small row">${agentIcon(lead.agent)}<span class="cut">${AGENTS[lead.agent]}${asking.length > 1 ? " · " + t("and {n} more", asking.length - 1) : small ? "" : " · " + t(lead.title)}</span></span></span><button class="btn honey" data-act="card" data-arg="${lead.id}" id="bubble-open">${t(word)}</button></div>`);
    if (!small) asking.slice(0, 2).forEach((item, i) => add(item, left + w + P * .62 + i * P * 1.15, H - .75 * u, { tag: false, z: 420, size: P * .85 }));
  }
  if (!small) {
    const wide = many ? 7 * u : workers.length ? 10.75 * u : Math.max(10.75 * u, Math.min(15 * u, (W - 2 * u) / back.length)), room = field.querySelector(".bubble")?.offsetLeft ?? (workers.length ? cx - a * .55 : W), shown = back.slice(0, Math.min(workers.length ? 3 : 6, Math.max(1, Math.floor((room - .75 * u) / wide))));
    shown.forEach((item, i) => add(item, 1.25 * u + wide / 2 + i * wide, H - tagH - .9 * u, { size: P * .84, z: 380 }));
    if (bench.length) {
      const s = Math.max(2.75 * u, P * .62), row = document.createElement("div"); row.className = "bench";
      fill(row, snug ? bench.slice(0, 3).map(item => `<button data-act="record" data-arg="${item.id}" id="bench-${item.id}" title="${item.id}, ${t(item.title)}, ${label(item)}" aria-label="${item.id}, ${t(item.title)}, ${AGENTS[item.agent]}, ${label(item)}">${D.pets === "off" ? agentIcon(item.agent) : Pets.svg(item.agent, item.state, { size: 36, small: true })}</button>`).join("") : bench.slice(0, 3).map(item => `<button class="row item" data-css="width:auto;padding:.25rem .375rem" data-act="record" data-arg="${item.id}" aria-label="${item.id}, ${t(item.title)}, ${AGENTS[item.agent]}, ${label(item)}"><span data-css="display:grid;justify-items:end;font-size:.8125rem;line-height:1.3"><strong>${many ? item.id : t(item.title)}</strong><span class="soft row">${agentIcon(item.agent)}${many ? "" : label(item)}</span></span>${D.pets === "off" ? "" : Pets.svg(item.agent, item.state, { size: s / u * 16, small: false })}</button>`).join("") + (bench.length > 3 ? `<button class="btn tight plain" data-act="crew">${t("and {n} more", bench.length - 3)}</button>` : ""));
      field.append(row);
    }
  }
  S.geo = { cx, cy, a, b, u, roomy };
  Pets.mount(field); step(0, true);
}
function place(spot, x, y, depth = 1) { spot.node.style.transform = `translate(${(x - spot.w / 2).toFixed(1)}px,${(y - spot.size * 128 / 120).toFixed(1)}px)`; if (depth !== 1 && spot.pet) spot.pet.style.transform = `scale(${depth.toFixed(3)})`; }

/* ---------- Motion: one loop, 30 frames per second, and only while somebody works ---------- */
let clock = 0, lap = 0, last = 0, raf = 0, moving = 0;
const travels = () => D.pets === "lively" && S.geo?.roomy;
function step(dt, force = false) {
  clock += dt;
  const held = $("field")?.querySelector(".spot:hover, .spot:focus-visible");
  if (!held && !force) lap += dt * 2 * Math.PI / 46;
  moving = 0;
  let runners = 0;
  for (const s of spots.values()) {
    const state = Pets.states[s.item.state], calm = D.pets === "calm" || S.crew.length > 7;
    if (s.angle !== null) {
      const angle = s.angle + (travels() ? lap : 0), { cx, cy, a, b } = S.geo, y = cy + b * Math.sin(angle);
      s.dir = Math.sin(angle) > 0 ? -1 : 1;
      place(s, cx + a * Math.cos(angle), y); s.node.style.zIndex = Math.round(y);
    }
    if (!s.pet || "small" in s.pet.dataset) continue;
    if (!state.moves || quiet()) { if (force) Pets.apply(s.pet, s.item.agent, Pets.rest(s.item.state), s.dir); continue; }
    if (force && !dt) { Pets.apply(s.pet, s.item.agent, Pets.rest(s.item.state), s.dir); }
    else {
      const p = Pets.pose(s.item.state, (clock + s.seed) * (calm ? .55 : 1));
      if (calm && state.place === "track") { p.y = Math.max(p.y, -1); p.rot = 0; p.legs = p.legs.map(l => [l[0] * .45, l[1] * .6]); p.arms = p.prop === "box" ? p.arms : p.arms.map(v => v * .6); }
      if (runners < 6 || state.place !== "track") Pets.apply(s.pet, s.item.agent, p, s.dir);
      if (state.place === "track") runners++;
    }
    moving += state.place === "track" ? (runners > 6 ? 0 : calm ? 4 : Pets.cost[s.item.state]) : Pets.cost[s.item.state] || 0;
  }
}
const awake = () => S.view === "stage" && !S.whole && !S.card && !S.panel && !quiet() && D.pets !== "off" && !document.hidden && [...spots.values()].some(s => Pets.states[s.item.state].moves);
function tick(now) {
  if (!awake()) { raf = 0; moving = 0; report(); return; }
  if (now - last >= 32) { step(Math.min(.1, (now - last) / 1000)); last = now; if (Math.round(clock * 30) % 30 === 0) report(); }
  raf = requestAnimationFrame(tick);
}
const wake = () => { if (!raf && awake()) { last = performance.now(); raf = requestAnimationFrame(tick); } else report(); };
const report = () => { const out = $("moving"); if (out) out.textContent = raf ? `${moving} moving sprites (limit 60)` : "Nothing moves"; };

/* ---------- Cards ---------- */
function cardView() {
  const id = S.card, c = CARDS[id], item = task(id) || { id, agent: "claude", title: c?.title, place: "" }, at = S.cards.indexOf(id), chosen = S.choice[id] ?? c.advice ?? 0;
  const nav = `<div class="cardbar"><strong class="grow">${S.cards.length > 1 ? `Card ${at + 1} of ${S.cards.length}` : "One card"}</strong>${S.cards.length > 1 ? `<button class="iconbtn" data-act="turn" data-arg="-1" aria-label="Previous card">${ico("prev")}</button><button class="iconbtn" data-act="turn" data-arg="1" aria-label="Next card">${ico("next")}</button><button class="btn tight plain" data-act="cards">All cards</button>` : ""}<button class="btn tight plain" data-act="close-card">Put aside <kbd>Esc</kbd></button></div>`;
  const chip = { question: ["ask", "hand", "Question"], approval: ["warn", "hand", "Needs your permission"], merge: ["ask", "hand", "Decision"], result: ["ok", "tick", "Finished"], limit: ["warn", "low", "Limit"], failure: ["bad", "cross", "Failed"] }[c.kind];
  // Permission, money and failure cards show the plain icon: no pet stands next to them.
  const face = ["question", "result", "merge"].includes(c.kind) && D.pets !== "off" ? Pets.svg(item.agent, c.kind === "question" ? "asking" : "finished", { size: 60 }) : agentIcon(item.agent, "big");
  const head = `<header>${face}<div class="grow"><h2 id="card-title">${c.title}</h2><div class="row wrap soft small" data-css="margin-top:.25rem">${face.startsWith("<svg") ? agentIcon(item.agent) : ""}<span>${AGENTS[item.agent]} · ${item.title}</span><code>${id}</code></div></div><span class="chip ${chip[0]}">${Pets.sign(chip[1])}${chip[2]}</span></header>`;
  const options = () => `<div class="stack" data-css="gap:.5rem" role="radiogroup" aria-labelledby="card-title">${c.options.map(([name, what], i) => `<button class="choice" role="radio" aria-checked="${chosen === i}" data-act="choose" data-arg="${i}" id="choice-${i}"><span class="mark"></span><span class="grow"><strong>${name}</strong>${c.advice === i ? ' <span class="chip ok">Orbist would take this</span>' : ""}<br><span class="soft">${what}</span></span><kbd>${i + 1}</kbd></button>`).join("")}</div>`;
  const parts = {
    question: () => [`<p>${c.why}</p>${options()}<input class="input" id="card-note" aria-label="Add a note" placeholder="Add a note, if you like">`, `<button class="btn go" data-act="decide">Answer <kbd>Enter</kbd></button><button class="btn" data-act="ask-more">Ask something first</button>`],
    approval: () => [`<div class="risk">${ico("alert")}<div><strong>${c.risk}</strong><br>${c.why}</div></div><div class="stack" data-css="gap:.375rem"><div class="row"><strong class="grow">Command, complete</strong><button class="btn tight plain" data-act="copy" data-arg="${esc(c.command)}">Copy</button></div><pre class="cmd" tabindex="0">${c.command.split(" ").map(w => `<span>${esc(w)}</span>`).join(" ")}</pre></div><dl class="facts"><dt>Folder</dt><dd><code>${c.folder}</code></dd><dt>Computer</dt><dd>${c.computer}</dd><dt>Goes to</dt><dd><code>${c.target}</code></dd></dl><p class="soft small">“Always allow” is not offered, because the command uses the network.</p>`, `<button class="btn go" data-act="allow">Allow once <kbd>Enter</kbd></button><button class="btn bad" data-act="deny">Do not allow</button>`],
    merge: () => [`<p><span class="soft">${AGENTS[item.agent]} wrote:</span> ${c.answer}</p><div class="figures"><div><b class="num">${c.files}</b>files</div><div><b class="num"><span class="plus">+${c.added}</span> <span class="minus">−${c.removed}</span></b>lines</div><div><b class="num">${c.checks[0]} of ${c.checks[1]}</b>checks passed</div><div><b>${c.into}</b>merges into</div></div><div class="box"><div class="rows">${c.changed.map(([f, p, m]) => `<div class="set" data-css="min-height:2.5rem;padding:.375rem 1rem"><div class="what"><code>${f}</code></div><div class="ctl num"><span class="plus">+${p}</span><span class="minus">−${m}</span></div></div>`).join("")}</div></div><div class="risk">${ico("alert")}<div><strong>After the merge you need to do this:</strong><br>${c.after}</div></div>`, `<button class="btn go" data-act="merge">Merge ${c.branch.split(" ")[0]} <kbd>Enter</kbd></button><button class="btn" data-act="close-card">Keep for later</button><button class="btn plain" data-act="record" data-arg="${id}">Read the changes</button>`],
    result: () => [`<p data-css="font-size:1.0625rem">${c.answer}</p><ul data-css="padding-inline-start:1.25rem;display:grid;gap:.25rem">${c.done.map(d => `<li>${d}</li>`).join("")}</ul><p><strong>Still open:</strong> ${c.left}</p><div class="figures">${c.facts.map(([k, v]) => `<div><b class="num">${v}</b>${k}</div>`).join("")}</div>`, `<button class="btn go" data-act="done-card">Done <kbd>Enter</kbd></button><button class="btn" data-act="pin" data-arg="${id}">${ico("pin")}Pin to the stage</button><button class="btn plain" data-act="record" data-arg="${id}">Open the task</button>`],
    limit: () => [`<p>${c.why}</p><div class="stack" data-css="gap:.375rem"><div class="row"><span class="grow">Used in this window</span><strong class="num">${c.used}%</strong></div><span class="meter wide high"><i data-css="width:${c.used}%"></i></span><span class="soft small">New window at ${c.resets}</span></div>${options()}`, `<button class="btn go" data-act="decide">Do this <kbd>Enter</kbd></button><button class="btn" data-act="settings" data-arg="limits">Open the limits</button>`],
    failure: () => [`<div class="risk bad">${ico("alert")}<div><strong>${c.why}</strong><br>${c.kept}</div></div><pre class="cmd" tabindex="0">${c.log}</pre>`, `<button class="btn go" data-act="retry" data-arg="${id}">Try again <kbd>Enter</kbd></button>${item.place === "Build host" ? `<button class="btn" data-act="settings" data-arg="devices">Open the build host</button>` : ""}<button class="btn plain" data-act="record" data-arg="${id}">Open the task</button>`]
  }[c.kind]();
  return `<div class="veil"><div class="cardbox"${S.wide ? ' data-css="width:min(100%,60rem)"' : ""}>${nav}<article class="card" role="dialog" aria-labelledby="card-title" tabindex="-1" id="card">${head}<div class="body">${parts[0]}</div><footer>${parts[1]}</footer></article></div></div>`;
}
const cardsView = () => page("Cards", S.cards.length ? "One decision at a time. Open a card, or go through them in order." : "", S.cards.length
  ? `<div class="stack" data-css="gap:.625rem">${S.cards.map(id => { const c = CARDS[id], item = task(id); return `<button class="ticket" data-act="card" data-arg="${id}" id="stack-${id}"><span class="row">${agentIcon(item.agent, "big")}<span class="grow"><strong>${c.title}</strong><br><span class="soft">${AGENTS[item.agent]} · ${item.title}</span></span><span class="chip ${{ approval: "warn", limit: "warn", failure: "bad", result: "ok" }[c.kind] || "ask"}">${{ question: "Question", approval: "Permission", merge: "Decision", result: "Finished", limit: "Limit", failure: "Failed" }[c.kind]}</span></span></button>`; }).join("")}</div>` : nothing("No cards are waiting", "Questions, permissions and results land here. You can close this.", `<button class="btn" data-act="view" data-arg="stage">Back to the stage</button>`));

/* ---------- Pages ---------- */
const page = (title, lede, body, more = "") => `<div class="page"><div class="inner"><div class="row wrap"><div class="grow"><h1>${title}</h1>${lede ? `<p class="soft">${lede}</p>` : ""}</div>${more}</div>${body}</div></div>`;
const nothing = (title, text, button = "", who = "other") => `<div class="empty">${D.pets === "off" ? ico("inbox") : Pets.svg(who, "asleep", { size: 88 })}<h2>${title}</h2><p>${text}</p>${button}</div>`;
function talkView() {
  const lines = S.talk.map(m => m[0] === "crew"
    ? `<button class="crewline" data-act="${CARDS[m[3]] && S.cards.includes(m[3]) ? "card" : "record"}" data-arg="${m[3]}">${D.pets === "off" ? agentIcon(m[1]) : Pets.svg(m[1], m[2], { size: 40, small: true })}<span class="grow"><strong>${AGENTS[m[1]]}</strong> · ${esc(m[4])}</span><code class="soft">${m[3]}</code><time class="soft small num">${m[5]}</time></button>`
    : `<div class="say ${m[0]}">${m[0] === "mate" ? Pets.svg("orbist", "calm", { size: 44, label: "Orbist" }) : ""}<div class="words">${esc(m[1])}</div><time class="num">${m[2]}</time></div>`).join("");
  return `<div class="stage"><div class="page" data-css="position:static;flex:1;min-height:0" id="talk"><div class="inner talk"><div><h1>Conversation</h1><p class="soft">${PROJECTS.find(p => p.id === S.project).name} · everything you and Orbist said</p></div><div class="stack" data-css="gap:.875rem">${lines || nothing("Nothing said yet", "Write below what you want to get done. Orbist picks the crew.")}</div></div></div>${dock()}</div>`;
}
function boardView() {
  const groups = [["Waiting on you", "hand", ["asking"]], ["Working", "run", ["running", "arriving", "typing", "thinking", "carrying", "cloud", "remote", "tired"]], ["Waiting to start", "clock", ["queued", "asleep"]], ["Stopped or failed", "cross", ["failed", "stopped", "blocked"]], ["Done, 7 days", "tick", ["finished"]]];
  return page("Task board", "Every task of this project.", S.crew.length ? `<div class="columns">${groups.map(([name, sign, states]) => { const list = S.crew.filter(i => states.includes(i.state)); return `<section class="col"><h2>${Pets.sign(sign)}<span class="grow">${name}</span><span class="soft num">${list.length}</span></h2>${list.map(i => `<button class="ticket" data-act="${i.state === "asking" ? "card" : "record"}" data-arg="${i.id}"><span><code class="soft small">${i.id}</code><br><strong>${i.title}</strong></span><span class="row small soft">${agentIcon(i.agent)}<span class="cut">${AGENTS[i.agent]}</span></span><span class="row small">${Pets.sign(Pets.states[i.state].sign)}<span>${label(i)}${i.time ? " · " + i.time + " min" : ""}</span></span></button>`).join("") || '<p class="soft small" data-css="padding:.375rem">Nothing here</p>'}</section>`; }).join("")}</div>` : nothing("The board is empty", "Tasks appear here as soon as you ask for something.", `<button class="btn go" data-act="view" data-arg="stage">Ask for something</button>`));
}
const knowledgeView = () => page("Knowledge", "What you decided and what the crew learned. Agents read this before they start.", S.crew.length ? ["Direction", "Learned", "Document"].map(kind => box({ Direction: "Your directions", Learned: "Learned by the crew", Document: "Documents" }[kind], ...KNOWLEDGE.filter(k => k[0] === kind).map(k => line({ Direction: "hand", Learned: "leaf", Document: "doc" }[kind], k[1], k[2], `<span class="chip">${k[3]}</span>` + (kind === "Learned" ? doit("Forget", `Forgotten: ${k[1]}.`) : ""))))).join("") : nothing("Nothing written down yet", "Tell Orbist a rule once, like “never publish without asking”. It is kept here."));
const activityView = () => page("Activity", "Today, newest first.", S.crew.length ? box("", ...ACTIVITY.map(([time, sign, text, id]) => `<div class="set" data-css="min-height:3rem"><span class="soft num">${time}</span>${sign === "you" ? ico("you") : Pets.sign(sign)}<div class="what">${text}</div><div class="ctl">${task(id) ? `<button class="btn tight" data-act="record" data-arg="${id}">${id}</button>` : `<span class="soft small">${id}</span>`}</div></div>`)) : nothing("Nothing happened today", "Starts, questions, permissions and results are listed here."));
function recordView() {
  const item = task(S.record); if (!item) return page("Task", "", nothing("This task is gone", "Its record was deleted."));
  const busy = Pets.states[item.state].moves && item.state !== "asking", steps = ["Read the task", "Made a plan", "Changing files", "Running checks", "Writing the result"], done = { queued: 0, arriving: 0, thinking: 1, typing: 2, running: 3, asking: 2, finished: 5 }[item.state] ?? 2;
  const c = CARDS[item.id];
  return page(item.title, `<span class="row wrap">${agentIcon(item.agent)}${AGENTS[item.agent]} · ${item.place === "Studio" ? "Studio (this computer)" : item.place} <code>${item.id}</code></span>`,
    `${box("", `<div class="set" data-css="gap:1.25rem">${D.pets === "off" ? agentIcon(item.agent, "big") : Pets.svg(item.agent, item.state, { size: 80, label: label(item) })}<div class="what"><strong class="row">${Pets.sign(Pets.states[item.state].sign)}${label(item)}${item.time ? ` · ${item.time} min` : ""}</strong><small>${item.note || "No news from the agent yet."}</small></div><div class="ctl">${c && S.cards.includes(item.id) ? `<button class="btn go" data-act="card" data-arg="${item.id}">Open the card</button>` : ""}${busy ? `<button class="btn bad" data-act="stop" data-arg="${item.id}">Stop</button>` : ""}${item.state === "stopped" ? `<button class="btn go" data-act="resume" data-arg="${item.id}">Resume</button>` : ""}${item.state === "failed" ? `<button class="btn go" data-act="retry" data-arg="${item.id}">Try again</button>` : ""}</div></div>`)}
    ${box("Steps", ...steps.map((s, i) => `<div class="set" data-css="min-height:2.75rem">${i < done ? Pets.sign("tick") : i === done && busy ? Pets.sign("run") : Pets.sign("clock")}<div class="what ${i > done ? "soft" : ""}">${s}</div><span class="soft small">${i < done ? "Done" : i === done ? (busy ? "Now" : label(item)) : "Next"}</span></div>`))}
    ${busy ? `<form class="row" id="steer"><input class="input grow" id="steer-text" aria-label="Message to ${AGENTS[item.agent]}" placeholder="Tell ${AGENTS[item.agent]} something about this task" required><button class="btn">Send</button></form>` : ""}
    ${box("Details", line("folder", "Folder", `<code>~/work/orbist/.worktrees/${item.id.toLowerCase()}</code>`), line("doc", "Files", item.files ? `${item.files} changed` : "None changed"), line("history", "Tries", "First try · started by you", doit("Show the full text", "The app would open the terminal text of this try.")))}`,
    `<button class="btn" data-act="view" data-arg="board">${ico("board")}Task board</button>`);
}
const errorView = () => `<div class="whole" data-css="background:var(--ground)"><div class="sheet" role="alert"><div class="row top"><span data-css="color:var(--brick)">${ico("alert")}</span><div class="grow stack" data-css="gap:.5rem"><h1>Your saved data cannot be opened</h1><p>Orbist found the file, but its last page is damaged. Nothing was changed or deleted. No agent runs until this is solved.</p></div></div>
  <dl class="facts"><dt>File</dt><dd><code>~/Orbist/state/orbist.db</code></dd><dt>Error</dt><dd><code>database disk image is malformed (11)</code></dd><dt>Last good copy</dt><dd>Today, 14:10. Work after that is missing in the copy.</dd></dl>
  <div class="row wrap"><button class="btn go" data-act="restore">Open the copy from 14:10</button><button class="btn" data-act="note" data-arg="Tried again. The file still cannot be opened.">Try again</button><button class="btn plain" data-act="note" data-arg="The app would show the file in its folder.">Show the file</button></div><p class="soft small">The damaged file is kept next to the copy, so it can still be repaired.</p></div></div>`;
function firstRun() {
  const s = S.setup, names = [["claude", "Claude"], ["codex", "Codex"], ["antigravity", "Antigravity"], ["gemini", "Gemini"], ["muse", "Muse"], ["opencode", "OpenCode"]];
  const body = [
    () => `<div><h1>Hello, I am Orbist.</h1><p class="soft">You tell me what you want. I give the work to coding agents, watch over them and come back with results and questions.</p></div><h2>Where should the work run?</h2><div class="stack" data-css="gap:.5rem" role="radiogroup" aria-label="Where should the work run?">${[["laptop", "On this computer", "Your files stay here."], ["server", "On another computer of mine", "This window becomes its remote control."]].map(([i, a, b], n) => `<button class="choice" role="radio" aria-checked="${(s.where || 0) === n}" data-act="where" data-arg="${n}" id="where-${n}"><span class="mark"></span>${ico(i)}<span class="grow"><strong>${a}</strong><br><span class="soft">${b}</span></span></button>`).join("")}</div>${s.where === 1 ? `<div class="stack" data-css="gap:.375rem"><p>Run this on the other computer, then paste its link:</p><pre class="cmd">orbist pair --allow-desktop</pre><input class="input" aria-label="Link" placeholder="https://studio.example.com/pair/…" data-css="width:100%"></div>` : ""}`,
    () => `<div><h1>Who should help you?</h1><p class="soft">Sign in with the agents you already use. One is enough, you can add more later.</p></div><div class="box"><div class="rows">${names.map(([id, n]) => line(id, n, "", s.accounts.includes(id) ? `<span class="chip ok">${Pets.sign("tick")}Signed in</span>` : `<button class="btn tight" data-act="signin" data-arg="${id}" id="signin-${id}">Sign in</button>`)).join("")}</div></div>`,
    () => `<div><h1>What are you working on?</h1><p class="soft">Pick a folder. With Git, Orbist can also open pull requests.</p></div><div class="stack" data-css="gap:.5rem" role="radiogroup" aria-label="Folder">${["~/work/orbist", "~/work/fieldnotes"].map((f, n) => `<button class="choice" role="radio" aria-checked="${s.folder === f}" data-act="folder" data-arg="${f}" id="folder-${n}"><span class="mark"></span>${ico("folder")}<span class="grow"><code>${f}</code><br><span class="soft">${n ? "A folder without Git" : "Git repository, branch main"}</span></span></button>`).join("")}</div>`
  ][s.step]();
  const can = [true, s.accounts.length > 0, !!s.folder][s.step];
  return `<div class="whole"><div class="stack" data-css="width:min(100%,44rem);gap:.25rem"><div class="lineup" aria-hidden="true">${Pets.svg("orbist", "calm", { size: 128 })}${D.pets === "off" ? s.accounts.map(id => agentIcon(id, "big")).join("") : s.accounts.map(id => `<span data-css="margin-inline-start:-.25rem">${Pets.svg(id, "calm", { size: 76 })}</span>`).join("")}</div>
    <div class="sheet"><div class="steps" role="img" aria-label="Step ${s.step + 1} of 3">${[0, 1, 2].map(i => `<i class="${i <= s.step ? "on" : ""}"></i>`).join("")}</div>${body}<div class="row wrap">${s.step ? `<button class="btn" data-act="setup" data-arg="-1">Back</button>` : ""}<span class="grow"></span><button class="btn plain" data-act="setup-skip">Skip, look around first</button><button class="btn go" data-act="setup" data-arg="1" id="setup-next"${can ? "" : " disabled"}>${s.step === 2 ? "Start" : "Go on"}</button></div></div></div></div>`;
}
function sheetView() {
  const size = +D.sheet, ids = Object.keys(Pets.pets).filter(id => id !== "orbist"), states = Object.keys(Pets.states), c = Pets.pets.codex, layer = (what, body) => `<figure><svg class="pet" viewBox="0 -8 120 128" data-css="width:6rem;height:6.4rem">${body}</svg>${what}</figure>`;
  const use = (id, color) => `<use href="#p-codex-${id}" fill="${color}" color="${color}"/>`;
  return `<div class="page sheetpage ${D.grey === "on" ? "grey" : ""}" data-css="background:var(--lawn)"><div class="stack"><div class="row wrap"><div class="grow"><h1>Character sheet</h1><p class="soft">Part of the demo, not of the app. All pets in all states, as the still pictures used with reduced motion.</p></div>${demoSeg("sheet", "Size", [["96", "96"], ["48", "48"], ["24", "24"]])}${demoSeg("grey", "Color", [["off", "Color"], ["on", "Grey"]])}</div>
    <div data-css="overflow:auto"><table><thead><tr><th></th>${states.map(s => `<th scope="col" data-css="width:${size / 16 + .5}rem">${Pets.sign(Pets.states[s].sign)}<br>${label({ state: s })}</th>`).join("")}</tr></thead><tbody>${ids.map(id => `<tr><th scope="row"><span class="row">${AGENTS[id] ? agentIcon(id) : ico("pet")}<span>${Pets.pets[id].name}<br><span class="soft small">${Pets.pets[id].trait}</span></span></span></th>${states.map(s => `<td>${Pets.svg(id, s, { size, label: `${Pets.pets[id].name}: ${label({ state: s })}` })}</td>`).join("")}</tr>`).join("")}</tbody></table></div>
    <h2>How one pet is built</h2><div class="layers">${layer("1 dark coat", use("shade", c.color.shade))}${layer("2 light coat", use("main", c.color.main))}${layer("3 face", use("light", c.color.light))}${layer("4 eyes and mouth", `<rect x="28" y="35" width="64" height="46" rx="12" fill="${c.color.light}"/><g transform="translate(60 59)">${use("open", c.color.ink)}</g>`)}${layer("5 to 8 limbs", `<use href="#p-arm" x="30" y="30" fill="${c.color.limb}"/><use href="#p-arm" x="90" y="30" fill="${c.color.limb}"/><use href="#p-leg" x="50" y="75" fill="${c.color.limb}"/><use href="#p-leg" x="72" y="75" fill="${c.color.limb}"/>`)}${`<figure>${Pets.svg("codex", "running", { size: 96 })}all of them</figure>`}${`<figure>${Pets.svg("orbist", "calm", { size: 110 })}Orbist</figure>`}${`<figure>${Pets.svg("orbist", "rest", { size: 110 })}Orbist at rest</figure>`}</div></div></div>`;
}

/* ---------- Search and notices ---------- */
function findings() {
  const q = S.search.toLowerCase(), hit = s => s.toLowerCase().includes(q), idle = !working().length;
  const groups = [
    ["Do", [["stage", "Go to the stage", "view", "stage"], ["board", "Open the task board", "view", "board", "Ctrl+B"], ["plus", "Add a project", "settings", "projects"], ["pause", "Stop all work", "stop-all", "", "", idle ? "Nobody is working" : ""], ["phone", "Pair a phone", "settings", "pair"]]],
    ["Cards", S.cards.map(id => ["cards", CARDS[id].title, "card", id])], ["Tasks", S.crew.map(i => ["doc", `${i.title} · ${i.id}`, "record", i.id])],
    ["Settings", PAGES.flatMap(([, l]) => l.map(([id, n, i]) => [i, n, "settings", id]))]
  ];
  return groups.map(([g, l]) => [g, l.filter(r => hit(r[1])).slice(0, q ? 6 : g === "Settings" ? 3 : 4)]).filter(([, l]) => l.length);
}
function searchView() {
  const groups = findings(), flat = groups.flatMap(g => g[1]); S.at = Math.max(0, Math.min(S.at, flat.length - 1)); let n = -1;
  return `<div class="veil" data-css="place-items:start center"><div class="sheet" data-css="padding:.75rem;gap:.5rem;width:min(100%,40rem);margin-top:2rem;box-shadow:var(--shadow)" role="dialog" aria-label="Search"><div class="row" data-css="padding:.25rem .5rem">${ico("search")}<input id="search" class="grow" data-css="background:none;border:0;outline:0;font-size:1.125rem;min-width:0;padding:.375rem 0" placeholder="Search tasks, cards and settings" aria-label="Search" value="${esc(S.search)}" role="combobox" aria-expanded="true" aria-controls="found" autocomplete="off"><button class="btn tight plain" data-act="close-panel"><kbd>Esc</kbd></button></div>
    <div id="found" role="listbox" data-css="max-height:26rem;overflow:auto">${groups.map(([g, l]) => `<h3 class="soft small" data-css="padding:.5rem .75rem .25rem">${g}</h3>${l.map(r => { n++; return `<button class="item" role="option" aria-selected="${n === S.at}" ${n === S.at ? 'data-css="background:var(--lawn)"' : ""} data-act="found" data-arg="${n}"${r[5] ? ' aria-disabled="true"' : ""}>${ico(r[0])}<span class="grow ${r[5] ? "soft" : ""}">${esc(r[1])}</span>${r[5] ? `<span class="soft small">${r[5]}</span>` : r[4] ? `<kbd>${r[4]}</kbd>` : ""}</button>`; }).join("")}`).join("") || `<div class="empty"><h2>Nothing found for “${esc(S.search)}”</h2><p>Try fewer letters, or a task number like ORB-26.</p></div>`}</div></div></div>`;
}
const bellView = () => `<div class="veil" data-css="place-items:start end"><div class="sheet" data-css="width:min(100%,26rem);padding:1rem;gap:.5rem;box-shadow:var(--shadow)" role="dialog" aria-label="Notices"><div class="row"><h2 class="grow">Notices</h2><button class="iconbtn" data-act="close-panel" aria-label="Close">${ico("x")}</button></div>${S.bell.length ? `<p class="soft small">You missed ${S.bell.length === 1 ? "one notice" : S.bell.length + " notices"} while you were away.</p>${S.bell.map(b => `<button class="item" data-act="${b.act}" data-arg="${b.arg}">${agentIcon(b.agent)}<span class="grow">${esc(b.text)}<br><span class="soft small">${b.when}</span></span>${Pets.sign(b.sign)}</button>`).join("")}<button class="btn" data-act="clear-bell">Mark all as read</button>` : `<p class="soft" data-css="padding:1rem 0">No new notices.</p>`}</div></div>`;
let toastId = 0;
function toast(text, { agent = "", sign = "", act = "", arg = "", word = "" } = {}) { const item = { id: ++toastId, text, agent, sign, act, arg, word }; S.toasts.push(item); drawToasts(); if (!act) setTimeout(() => { S.toasts = S.toasts.filter(x => x !== item); drawToasts(); }, 5200); }
function drawToasts() {
  const shown = S.toasts.slice(-3).reverse(), rest = S.toasts.length - shown.length;
  fill($("toasts"), shown.map(x => `<div class="toast">${x.agent ? agentIcon(x.agent) : ""}${x.sign ? Pets.sign(x.sign) : ""}<span class="grow">${esc(x.text)}</span>${x.act ? `<button class="btn tight" data-act="${x.act}" data-arg="${x.arg}" data-toast="${x.id}">${x.word || "Open"}</button>` : ""}<button class="iconbtn" data-act="untoast" data-arg="${x.id}" aria-label="Close">${ico("x")}</button></div>`).join("") + (rest ? `<button class="btn tight" data-act="toasts-away">${rest} more. Put all aside</button>` : ""));
}

/* ---------- Frame ---------- */
const NAV = [["stage", "Stage", "stage"], ["cards", "Cards", "cards"], ["chat", "Chat", "chat"], ["board", "Board", "board"], ["knowledge", "Knowledge", "book", 1], ["activity", "Activity", "pulse", 1], ["settings", "Settings", "gear", 0, 1]];
function render() {
  const root = document.documentElement, keep = document.activeElement?.id, caret = document.activeElement?.selectionStart, scroll = document.querySelector("#content,.page")?.scrollTop;
  root.lang = D.lang; root.dir = D.lang === "ar" ? "rtl" : "ltr"; root.dataset.theme = D.theme; root.dataset.motion = quiet() || D.motion === "off" ? "off" : "on"; root.style.setProperty("--scale", scale());
  root.style.setProperty("--mate", PROJECTS.find(p => p.id === S.project).color);
  const framed = D.width === "phone" && innerWidth > 480; document.body.classList.toggle("framed", framed); $("device").className = framed ? "phoneframe" : ""; $("device").style.cssText = framed ? "transform:translateZ(0)" : "height:100%";
  const width = (framed ? 390 : innerWidth) / scale(); root.classList.toggle("phone", width < 560); root.classList.toggle("narrow", width < 1080);
  if (S.whole === "error") fill($("app"), `<div data-css="grid-column:1/-1;grid-row:1/-1;position:relative">${errorView()}</div>`);
  else if (S.whole === "first") fill($("app"), `<div data-css="grid-column:1/-1;grid-row:1/-1;position:relative">${firstRun()}</div>`);
  else {
    const view = { stage: stageView, cards: cardsView, chat: talkView, board: boardView, knowledge: knowledgeView, activity: activityView, record: recordView, settings: () => settingsView(S.page), sheet: sheetView }[S.view]();
    const at = S.view === "record" ? "board" : S.view;
    $("app").innerHTML = `<header class="bar"><div class="brand hide">${Pets.svg("orbist", "calm", { size: 34 })}<span>Orbist</span></div><div class="tabs" role="tablist" aria-label="${t("Projects")}">${PROJECTS.map(p => `<button class="tab" role="tab" aria-selected="${p.id === S.project}" data-act="project" data-arg="${p.id}" id="tab-${p.id}" data-css="--c:${p.color}"><span class="dot"></span><span class="cut">${t(p.name)}</span>${p.id !== S.project && p.id === "orbist" && S.cards.length ? `<span class="count">${S.cards.length}</span>` : ""}</button>`).join("")}<button class="iconbtn hide" data-act="settings" data-arg="projects" aria-label="${t("Add project")}" title="${t("Add project")}">${ico("plus")}</button></div>
      <button class="iconbtn" data-act="search" id="open-search" aria-label="${t("Search")}" title="${t("Search")} · Ctrl+K">${ico("search")}</button><button class="iconbtn" data-act="bell" id="open-bell" aria-label="${t("Notices")}" title="${t("Notices")}">${ico("bell")}${S.bell.length ? `<span class="count" data-css="position:absolute;top:-.125rem;inset-inline-end:-.125rem">${S.bell.length}</span>` : ""}</button><button class="iconbtn" data-act="crew" id="open-crew" aria-label="${t("Crew")}" title="${t("Crew")}" aria-pressed="${S.crewOpen}">${ico("crew")}</button></header>
      <nav class="rail" aria-label="Orbist">${NAV.map(([id, name, i, extra, push]) => `<button class="${extra ? "extra" : ""} ${push ? "push" : ""}" data-act="view" data-arg="${id}" id="nav-${id}"${at === id ? ' aria-current="page"' : ""}>${ico(i)}<span lang="${D.lang}">${t(name)}</span>${id === "cards" && S.cards.length ? `<span class="count">${S.cards.length}</span>` : ""}</button>`).join("")}</nav>
      <main class="main ${S.view === "stage" ? "on-lawn" : ""}" id="main">${view}${S.card ? cardView() : ""}${S.panel === "search" ? searchView() : S.panel === "bell" ? bellView() : ""}</main>
      <footer class="foot"><span class="row">${ico("laptop")}${t("Studio · connected")}</span>${S.project !== "orbist" ? "" : `<span class="row hide">${ico("branch")}<span class="mono">main</span></span>`}<span class="grow"></span>${[["claude", 75], ["codex", 31], ["gemini", 12]].map(([id, n]) => `<button class="row" data-act="settings" data-arg="accounts" aria-label="${AGENTS[id]}, ${t("{n}% used", n)}">${agentIcon(id)}<span class="hide">${t("{n}% used", n)}</span><span class="meter ${n > 84 ? "high" : ""}"><i data-css="width:${n}%"></i></span></button>`).join("")}</footer>`;
  }
  dress($("app")); Pets.mount($("app")); if (S.view === "stage" && !S.whole) layoutStage(); else spots.clear();
  drawMenu(); drawToasts(); drawDemo();
  const back = keep && $(keep); if (back) { back.focus({ preventScroll: true }); if (caret != null && back.setSelectionRange && back.type !== "time") try { back.setSelectionRange(caret, caret); } catch {} }
  const pane = document.querySelector("#content,.page"); if (pane && scroll && S.samePage) pane.scrollTop = scroll; S.samePage = false;
  if (S.view === "chat") { const talk = $("talk"); talk.scrollTop = talk.scrollHeight; }
  wake();
}
function drawMenu() {
  const m = S.menu; if (!m) { fill($("float"), ""); return; }
  const from = $("pick-" + m)?.getBoundingClientRect(), host = $("device").getBoundingClientRect(), x = from ? from.left - host.left : 100, rows = m === "place"
    ? PLACES.map(([id, name, hint, i]) => [id, t(name), hint, ico(i), S.place === id]) : [["auto", t("Orbist chooses"), "By task, limits and past results", ico("crew"), S.agent === "auto"], ...["claude", "codex", "antigravity", "muse", "gemini", "opencode"].map(id => [id, AGENTS[id], "", agentIcon(id), S.agent === id])];
  fill($("float"), `<div class="menu" role="menu" data-css="left:${Math.max(8, Math.min(x, host.width - 300 * scale()))}px;bottom:${host.bottom - (from ? from.top : 0) + 6}px">${rows.map(([id, name, hint, i, on], n) => `<button role="menuitemradio" aria-checked="${on}" data-act="take" data-arg="${id}" id="menu-${n}">${i}<span class="grow">${name}${hint && D.lang === "en" ? `<small>${hint}</small>` : ""}</span>${on ? ico("check") : ""}</button>`).join("")}</div>`);
}
function drawDemo() {
  const sel = (key, name, options) => `<label>${name}<select data-demo="${key}" id="demo-${key}">${options.map(([v, n]) => `<option value="${v}"${D[key] === v ? " selected" : ""}>${n}</option>`).join("")}</select></label>`;
  fill($("demo"), `${S.demoOpen ? `<form dir="ltr"><strong>Controls of this demo, not of the app</strong>${sel("scene", "Scene", [["calm", "Calm: one agent"], ["busy", "Six agents"], ["needs", "Something needs you"], ["crowd", "20 agents"], ["states", "Every state"], ["empty", "Nobody works"], ["first", "First run"], ["offline", "Offline"], ["stopped", "Stopped"], ["error", "Saved data damaged"], ["toasts", "Several notices"]])}${sel("theme", "Theme", [["dark", "Dark"], ["light", "Light"], ["tokyo", "Tokyo Night"], ["dracula", "Dracula"], ["mocha", "Catppuccin Mocha"]])}${sel("scale", "Text size", [80, 90, 100, 110, 125, 150].map(n => [String(n), n + "%"]))}${sel("motion", "Motion", [["on", "On"], ["off", "Reduced"]])}${sel("pets", "Pets", [["lively", "Lively"], ["calm", "Calm"], ["off", "Off"]])}${sel("lang", "Language", [["en", "English"], ["de", "Deutsch"], ["ar", "العربية"]])}${sel("width", "Window", [["auto", "This window"], ["phone", "Phone, 390 px"]])}${sel("ending", "New tasks", [["well", "Ask, then finish"], ["badly", "Fail"]])}<button type="button" data-act="sheet" data-css="border:1px solid #aaa;padding:8px;text-align:center;font-weight:700">Open the character sheet</button><output id="moving"></output></form>` : ""}<button type="button" data-act="demo-open" id="demo-open" aria-expanded="${!!S.demoOpen}">${S.demoOpen ? "Close demo controls" : "Demo"}</button>`);
  report();
}

/* ---------- A task from start to end ---------- */
const now = () => new Date().toTimeString().slice(0, 5);
const change = (id, patch) => { const item = task(id); if (!item) return; Object.assign(item, patch); refresh(); };
function refresh() { if (!S.menu) { S.samePage = true; render(); } }
function send(text) {
  const agent = S.agent === "auto" ? ["muse", "claude", "codex", "gemini"][S.next % 4] : S.agent, id = "ORB-" + S.next++, place = PLACES.find(p => p[0] === S.place), away = S.place.startsWith("cloud"), title = text.length > 34 ? text.slice(0, 33).trimEnd() + "…" : text;
  if (S.project === "fieldnotes" && away) return toast("Fieldnotes has no Git repository, so it cannot run in the cloud.", { sign: "bar" });
  S.talk.push(["you", text, now()], ["mate", `${AGENTS[agent]} takes this, on ${place[1] === "This computer" ? "this computer" : place[1]}. The task is ${id}.`, now()]);
  S.crew.push({ id, agent, title, state: "queued", time: 0, place: place[0] === "studio" ? "Studio" : place[1], files: 0, note: "Starts in a moment." }); S.draft = ""; render();
  const say = (state, words) => S.talk.push(["crew", agent, state, id, words, now()]), alive = f => () => { const i = task(id); if (i && i.state !== "stopped") f(); };
  setTimeout(alive(() => change(id, { state: "arriving", time: 0, note: "Reading the project." })), 1600);
  setTimeout(alive(() => change(id, { state: "thinking", time: 1, note: "Making a plan." })), 4600);
  setTimeout(alive(() => change(id, { state: away ? "cloud" : S.place === "build" ? "remote" : "running", time: 2, files: 2, note: "Changing files." })), 8200);
  if (D.ending === "badly") return setTimeout(alive(() => {
    CARDS[id] = { kind: "failure", title: `${AGENTS[agent]} could not finish`, why: "The connection to the package server was lost three times.", log: "error: failed to fetch https://packages.example.com/index (timeout)", kept: "The changes so far are saved. Nothing was published." };
    say("failed", "Could not finish: no connection."); S.cards.push(id); change(id, { state: "failed", time: 4, note: CARDS[id].why }); toast(`${id} failed`, { agent, sign: "cross", act: "card", arg: id, word: "Look" });
  }), 13000);
  setTimeout(alive(() => {
    CARDS[id] = { kind: "question", title: "May I change the saved file format too?", why: "The task works without it. With it, old files are converted when they are opened.", options: [["Leave the format alone", "Smaller change. Two code paths stay."], ["Change it", "Old files are converted once. A copy is kept."]], advice: 0, live: true };
    say("asking", "Has a question."); S.cards.push(id); change(id, { state: "asking", time: 3, note: "Waits for your answer." }); toast(`${AGENTS[agent]} has a question`, { agent, sign: "hand", act: "card", arg: id, word: "Answer" });
  }), 13000);
}
function goOn(id) {
  const item = task(id); if (!item) return; const agent = item.agent;
  setTimeout(() => change(id, { state: "typing", time: item.time + 1, files: item.files + 1, note: "Going on with your answer." }), 600);
  setTimeout(() => {
    if (!task(id) || item.state === "stopped") return;
    CARDS[id] = { kind: "result", title: "Done, with your answer", answer: "The change is ready on its own branch.", done: ["Followed your answer.", "Ran the tests of the changed files."], left: "Nothing.", facts: [["Time", `${item.time + 2} min`], ["Files", String(item.files)], ["Checks", "All passed"]] };
    S.talk.push(["crew", agent, "finished", id, "Finished.", now()]); S.cards.push(id); change(id, { state: "finished", time: item.time + 2, note: "Ready to read." }); toast(`${AGENTS[agent]} is done`, { agent, sign: "tick", act: "card", arg: id, word: "Read" });
  }, 7000);
}
function leave(id) { const at = S.cards.indexOf(id); S.cards = S.cards.filter(c => c !== id); S.card = ""; S.toasts = S.toasts.filter(x => x.arg !== id); return at; }

function scene(name) {
  D.scene = name; Object.assign(S, { crew: [], cards: [], talk: [], card: "", panel: "", menu: null, toasts: [], bell: [], whole: "", view: "stage", crewOpen: false, record: "", project: "orbist" });
  const copy = list => list.map(item => ({ ...item })), kind = { empty: "", first: "", error: "", toasts: "needs", offline: "busy", stopped: "busy" }[name] ?? name;
  if (kind) { S.crew = copy(CREW[kind]); S.talk = TALK.slice(kind === "calm" ? 0 : 0, kind === "calm" ? 3 : 6); }
  if (kind === "needs") S.cards = ["ORB-24", "ORB-27", "ORB-26", "ORB-28"]; if (kind === "crowd") S.cards = ["ORB-24", "ORB-38", "ORB-43", "ORB-28"];
  if (name === "needs") S.bell = [{ agent: "muse", text: "Muse finished the empty board", when: "14:21", sign: "tick", act: "card", arg: "ORB-28" }, { agent: "antigravity", text: "Antigravity needs a decision", when: "14:24", sign: "hand", act: "card", arg: "ORB-24" }];
  if (name === "offline") Object.assign(S.crew.find(i => i.id === "ORB-29"), { state: "blocked", note: "Waits for the network." });
  if (name === "stopped") S.crew.forEach(i => { if (i.state !== "queued") Object.assign(i, { state: "stopped", note: "You stopped it at 14:25. The files are kept." }); });
  if (name === "first") { S.whole = "first"; S.setup = { step: 0, accounts: [], folder: "" }; } if (name === "error") S.whole = "error";
  if (name === "toasts") [["Muse is done", "muse", "tick", "ORB-28", "Read"], ["Codex wants to merge", "codex", "hand", "ORB-26", "Look"], ["Claude asks for permission", "claude", "hand", "ORB-27", "Look"], ["Antigravity has a question", "antigravity", "hand", "ORB-24", "Answer"]].forEach(([a, b, c, d, e]) => S.toasts.push({ id: ++toastId, text: a, agent: b, sign: c, act: "card", arg: d, word: e }));
}
const go = (view, more = {}) => { Object.assign(S, { view, card: "", panel: "", menu: null, crewOpen: false, ...more }); render(); };

const ACT = {
  view: a => a === "settings" ? go("settings", { page: S.page }) : go(a), settings: a => go("settings", { page: a, recording: "" }), record: a => task(a) ? go("record", { record: a }) : toast("This task is not part of the scene."), sheet: () => { S.whole = ""; go("sheet"); },
  project: a => { S.project = a; const own = a === "orbist"; if (own && !S.crew.length && S.kept) Object.assign(S, S.kept); else if (!own && S.crew.some(i => i.id.startsWith("ORB"))) { S.kept = { crew: S.crew, cards: S.cards, talk: S.talk }; Object.assign(S, a === "global" ? {} : { crew: [], cards: [], talk: [] }); } go(S.view === "record" ? "stage" : S.view); },
  card: a => { S.toasts = S.toasts.filter(x => x.arg !== a); S.bell = S.bell.filter(x => x.arg !== a); if (!CARDS[a]) return ACT.record(a); if (!S.cards.includes(a)) S.cards.unshift(a); if (S.view === "settings" || S.view === "sheet") S.view = "stage"; Object.assign(S, { card: a, panel: "", crewOpen: false }); render(); $("card")?.focus(); },
  cards: () => go("cards"), turn: a => { const n = S.cards.length; S.card = S.cards[(S.cards.indexOf(S.card) + +a + n) % n]; render(); $("card")?.focus(); }, "close-card": () => { const id = S.card; S.card = ""; render(); ($("bubble-open") || $("nav-cards"))?.focus(); if (S.view === "stage" && id) toast("The card waits under Cards."); },
  choose: a => { S.choice[S.card] = +a; S.samePage = true; render(); },
  decide: () => { const id = S.card, c = CARDS[id], pickAt = S.choice[id] ?? c.advice; leave(id); S.talk.push(["you", c.options[pickAt][0], now()]); toast(`Sent to ${AGENTS[task(id).agent]}: ${c.options[pickAt][0]}`, { sign: "tick" }); Object.assign(task(id), { state: "thinking", note: "Reading your answer." }); render(); if (c.kind === "question") goOn(id); },
  "ask-more": () => { S.draft = `About ${S.card}: `; S.card = ""; go("chat"); const d = $("draft"); d.focus(); d.setSelectionRange(99, 99); },
  allow: () => { const id = S.card; leave(id); toast("Allowed once. Claude publishes the branch.", { sign: "tick" }); change(id, { state: "carrying", note: "Publishing the branch." }); }, deny: () => { const id = S.card; leave(id); toast("Not allowed. Claude goes on without publishing.", { sign: "bar" }); change(id, { state: "typing", note: "Going on without publishing." }); },
  merge: () => { const id = S.card; leave(id); toast("Merged into main. Now restart Orbist once on every computer.", { sign: "tick" }); change(id, { state: "finished", note: "Merged into main." }); },
  "done-card": () => { const id = S.card; leave(id); S.crew = S.crew.filter(i => i.id !== id); render(); }, pin: a => { leave(a); toast("Pinned. The result stays on the stage.", { sign: "tick" }); render(); },
  retry: a => { leave(a); toast("Trying again.", { sign: "run" }); if (S.view === "record") S.view = "stage"; change(a, { state: "arriving", note: "Second try." }); setTimeout(() => change(a, { state: "running", note: "Second try." }), 3000); },
  stop: a => { change(a, { state: "stopped", note: "You stopped it. The files are kept." }); toast("Stopped. The files are kept.", { sign: "square" }); }, resume: a => { change(a, { state: "running", note: "Goes on where it stopped." }); }, "resume-all": () => { D.scene = "busy"; S.crew.forEach(i => { if (i.state === "stopped") Object.assign(i, { state: CREW.busy.find(b => b.id === i.id)?.state || "running", note: "Goes on where it stopped." }); }); render(); },
  "stop-all": () => { S.panel = ""; D.scene = "stopped"; S.crew.forEach(i => { if (!["finished", "failed", "queued"].includes(i.state)) i.state = "stopped"; }); go("stage"); }, online: () => { D.scene = "busy"; scene("busy"); toast("Connected again. The waiting work goes on.", { sign: "tick" }); render(); }, restore: () => { scene("busy"); toast("Opened the copy from 14:10.", { sign: "tick" }); render(); },
  crew: () => { S.crewOpen = !S.crewOpen; if (S.view !== "stage") S.view = "stage"; S.card = ""; S.panel = ""; render(); }, search: () => { S.panel = S.panel === "search" ? "" : "search"; S.search = ""; S.at = 0; S.card = ""; render(); $("search")?.focus(); }, bell: () => { S.panel = S.panel === "bell" ? "" : "bell"; S.card = ""; render(); }, "clear-bell": () => { S.bell = []; render(); }, "close-panel": () => { S.panel = ""; render(); },
  found: a => { const r = findings().flatMap(g => g[1])[+a]; if (!r || r[5]) return; S.panel = ""; ACT[r[2]](r[3]); }, menu: a => { S.menu = S.menu === a ? null : a; drawMenu(); $("menu-0")?.focus(); }, take: a => { const m = S.menu; S[m] = a; S.menu = null; render(); $("pick-" + m)?.focus(); if (m === "place" && a.startsWith("cloud")) toast("The cloud works on the last pushed state of your branch, in a sandbox.", { sign: "cloud" }); },
  dictate: () => { S.draft = (S.draft ? S.draft + " " : "") + "Check the export with an empty list"; render(); $("draft").focus(); toast("Sample text. The demo does not record."); }, note: a => toast(a), copy: a => { navigator.clipboard?.writeText(a).then(() => toast("Copied."), () => toast("Copying is not allowed here.")) ?? toast("Copying is not allowed here."); }, confirmed: (a, el) => { S.set["open-" + a] = false; S.set["gone-" + a] = true; toast(el.dataset.say.replace(/<[^>]+>/g, "")); S.samePage = true; render(); },
  untoast: a => { S.toasts = S.toasts.filter(x => x.id !== +a); drawToasts(); }, "toasts-away": () => { S.bell = [...S.toasts.map(x => ({ agent: x.agent || "claude", text: x.text, when: "Just now", sign: x.sign || "dots", act: x.act || "view", arg: x.arg || "stage" })), ...S.bell]; S.toasts = []; render(); },
  demo: (a, el) => { if (["theme", "pets", "scale", "motion"].includes(a)) S.lookBefore = { theme: D.theme, pets: D.pets, scale: D.scale, motion: D.motion }; D[a] = el.dataset.value; S.samePage = true; render(); }, "demo-open": () => { S.demoOpen = !S.demoOpen; drawDemo(); $("demo-open").focus(); }, "undo-look": () => { Object.assign(D, S.lookBefore); S.lookBefore = null; S.samePage = true; render(); }, "reset-look": () => { S.lookBefore = { theme: D.theme, pets: D.pets, scale: D.scale, motion: D.motion }; Object.assign(D, { theme: "dark", pets: "lively", scale: "100", motion: "on" }); S.samePage = true; render(); },
  "record-key": a => { S.recording = S.recording === a ? "" : a; S.samePage = true; render(); }, "test-keys": () => { S.testKeys = !S.testKeys; S.testResult = ""; S.samePage = true; render(); }, "reset-keys": a => { a.split(",").forEach(p => Object.keys(S.set).forEach(k => k.startsWith(p) && delete S.set[k])); render(); }, pair: a => { S.paired = a; render(); },
  where: a => { S.setup.where = +a; render(); }, signin: a => { S.setup.accounts.push(a); render(); ($("signin-codex") || $("setup-next"))?.focus(); }, folder: a => { S.setup.folder = a; render(); }, setup: a => { S.setup.step += +a; if (S.setup.step > 2) { scene("empty"); toast("Ready. Write what you want to get done.", { sign: "tick" }); render(); $("draft")?.focus(); } else render(); }, "setup-skip": () => { scene("empty"); render(); }
};

document.addEventListener("click", event => {
  const el = event.target.closest("[data-act],[data-set]");
  if (S.menu && !event.target.closest(".menu") && el?.dataset.act !== "menu") { S.menu = null; drawMenu(); }
  if (!el || el.disabled) { if (event.target.classList.contains("veil")) S.panel ? ACT["close-panel"]() : S.card && ACT["close-card"](); return; }
  if (el.dataset.set && el.tagName === "BUTTON") {
    const v = el.dataset.value; S.set[el.dataset.set] = v === "true" ? true : v === "false" ? false : v;
    if (el.dataset.set === "system" && v === "true") D.theme = matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";
    S.samePage = true; render();
  } else if (el.dataset.act) { if (el.dataset.toast) S.toasts = S.toasts.filter(x => x.id !== +el.dataset.toast); ACT[el.dataset.act](el.dataset.arg, el); }
});
document.addEventListener("change", event => {
  const el = event.target;
  if (el.dataset.demo) { if (el.dataset.demo === "scene") scene(el.value); else D[el.dataset.demo] = el.value; S.samePage = true; render(); }
  else if (el.id === "pagepick") ACT.settings(el.value);
  else if (el.dataset.set && el.tagName !== "BUTTON") { S.set[el.dataset.set] = el.value; S.samePage = true; render(); }
});
document.addEventListener("input", event => {
  const el = event.target;
  if (el.id === "draft") { S.draft = el.value; el.style.height = "auto"; el.style.height = Math.max(44 * scale(), el.scrollHeight) + "px"; }
  if (el.id === "search") { S.search = el.value; S.at = 0; render(); } if (el.id === "settings-find") { S.settingsFind = el.value; S.samePage = true; render(); }
  if ("live" in el.dataset) { S.set[el.dataset.set] = el.value; S.samePage = true; render(); }
});
document.addEventListener("submit", event => {
  event.preventDefault();
  if (event.target.id === "composer") { const text = $("draft").value.trim(); if (text) send(text); $("draft")?.focus(); }
  if (event.target.id === "steer") { const item = task(S.record); toast(`Sent to ${AGENTS[item.agent]}: ${$("steer-text").value}`, { agent: item.agent }); $("steer-text").value = ""; }
});
document.addEventListener("keydown", event => {
  const key = event.key, mod = event.ctrlKey || event.metaKey, typing = /INPUT|TEXTAREA|SELECT/.test(event.target.tagName), combo = [event.ctrlKey || event.metaKey ? "Ctrl" : "", event.altKey ? "Alt" : "", event.shiftKey ? "Shift" : "", key.length === 1 ? key.toUpperCase() : key].filter(Boolean).join("+");
  if (S.recording && !["Control", "Shift", "Alt", "Meta"].includes(key)) { event.preventDefault(); if (key !== "Escape") { const used = SHORTCUTS.flatMap(g => g[1]).find(([n, k]) => n !== S.recording && val("key-" + n, k) === combo); if (used) toast(`${combo} already opens “${used[0]}”. Change that one first.`); else S.set["key-" + S.recording] = combo; } S.recording = ""; S.samePage = true; return render(); }
  if (S.testKeys && mod && key.length === 1) { event.preventDefault(); const found = SHORTCUTS.flatMap(g => g[1]).find(([n, k]) => val("key-" + n, k) === combo); S.testResult = found ? `${combo} is “${found[0]}”.` : `${combo} does nothing.`; S.testKeys = false; S.samePage = true; return render(); }
  if (mod && !event.altKey) { const run = { k: () => ACT.search(), j: () => S.cards.length ? ACT.card(S.cards[0]) : go("cards"), b: () => go("board"), ",": () => ACT.view("settings"), l: () => { if (!$("draft")) go("stage"); $("draft").focus(); }, ".": () => ACT.project(S.project === "orbist" ? "global" : "orbist") }[key.toLowerCase()]; if (run && !event.shiftKey) { event.preventDefault(); return run(); } }
  if (mod && event.shiftKey && S.card) { if (key === "[" || key === "{") { event.preventDefault(); return ACT.turn(-1); } if (key === "]" || key === "}") { event.preventDefault(); return ACT.turn(1); } if (key.toLowerCase() === "x") { event.preventDefault(); return ACT["close-card"](); } if (key.toLowerCase() === "e") { event.preventDefault(); S.wide = !S.wide; return render(); } }
  if (key === "Escape") { if (S.menu) { const m = S.menu; S.menu = null; drawMenu(); return $("pick-" + m)?.focus(); } if (S.panel) return ACT["close-panel"](); if (S.card) return ACT["close-card"](); if (S.crewOpen) return ACT.crew(); if (S.view === "settings") { const up = { project: "projects", rule: "automation", pair: "devices" }[S.page]; return up ? ACT.settings(up) : go("stage"); } if (S.view === "record") return go("board"); if (S.view !== "stage") return go("stage"); }
  if (S.panel === "search" && ["ArrowDown", "ArrowUp", "Enter"].includes(key)) { event.preventDefault(); if (key === "Enter") return ACT.found(S.at); S.at += key === "ArrowDown" ? 1 : -1; render(); document.querySelector('#found [aria-selected="true"]')?.scrollIntoView({ block: "nearest" }); return; }
  if (event.target.id === "draft" && key === "Enter" && !event.shiftKey) { event.preventDefault(); return $("composer").requestSubmit(); }
  if (S.menu && ["ArrowDown", "ArrowUp"].includes(key)) { event.preventDefault(); const list = [...document.querySelectorAll(".menu button")]; return list[(list.indexOf(document.activeElement) + (key === "ArrowDown" ? 1 : -1) + list.length) % list.length].focus(); }
  if (event.target.getAttribute?.("role") === "radio" && /^Arrow/.test(key)) { event.preventDefault(); const list = [...event.target.closest('[role="radiogroup"]').querySelectorAll('[role="radio"]')], to = list[(list.indexOf(event.target) + (key === "ArrowDown" || key === (document.dir === "rtl" ? "ArrowLeft" : "ArrowRight") ? 1 : -1) + list.length) % list.length], id = to.id; to.click(); $(id)?.focus(); return; }
  if (S.card && !typing) { const c = CARDS[S.card]; if (c.options && /^[1-9]$/.test(key) && c.options[key - 1]) return ACT.choose(key - 1); if (key === "Enter" && ["card", "BODY"].includes(event.target.id || event.target.tagName) || key === "Enter" && event.target.classList.contains("choice")) { event.preventDefault(); $("card").querySelector("footer .go").click(); } }
  if (S.card && event.target.id === "card-note" && key === "Enter") $("card").querySelector("footer .go").click();
  if (S.view === "stage" && event.altKey && /^Arrow(Left|Right)$/.test(key) && spots.size) { event.preventDefault(); const list = [...spots.values()].map(s => s.node), at = list.indexOf(document.activeElement); list[(at + (key === "ArrowRight" ? 1 : -1) + list.length) % list.length].focus(); }
});
let settle; addEventListener("resize", () => { clearTimeout(settle); settle = setTimeout(() => { S.samePage = true; render(); }, 80); });
document.addEventListener("visibilitychange", wake);
document.addEventListener("focusin", event => { if (event.target.closest?.(".spot")) event.target.style.zIndex = 440; });

Pets.atlas(); scene(D.scene);
if (hash.has("view")) { const [v, p] = hash.get("view").split("/"); if (v === "card") { S.card = p; if (!S.cards.includes(p)) S.cards.push(p); } else if (v === "record") Object.assign(S, { view: v, record: p }); else if (v === "search" || v === "bell") S.panel = v; else if (v === "crew") S.crewOpen = true; else { S.view = v; if (p) S.page = p; } }
if (hash.has("step")) S.setup = { step: +hash.get("step"), accounts: ["claude", "codex", "muse"], folder: "" };
render(); document.fonts?.ready.then(() => { if (S.view === "stage") layoutStage(); });
