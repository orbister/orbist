/* Renders a design from its templates, routes, keeps focus, handles keys, and draws the demo bar.
   Rules every design inherits: something that arrives never takes focus or Enter; single-letter keys
   never fire while someone types; a held Enter never answers a card; every control has a handler. */
(function () {
  const M = window.MOCK, G = window.SETTINGS;
  let D = null, tick = null; const $ = (s, r) => (r || document).querySelector(s);
  const blank = () => ({ route: '', stack: [], project: 'all', q: '', draft: {}, place: 'auto', review: false, attach: null, dev: 'studio', confirm: null, toast: null, help: false, errors: {}, focus: null, claim: null, file: 0, tab: 'main', layout: {}, busy: null, own: {}, menu: null, to: 'all' });
  let desk = blank(), phone = blank(), cur = desk; let env = {}; let playing = false; let epoch = 0;

  /* ---------- text ---------- */
  const esc = s => String(s === undefined || s === null ? '' : s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  const lang = () => M.get('lang');
  const t = s => { if (s === undefined || s === null) return ''; s = String(s); const l = lang(); if (l === 'en') return s; if (l === 'long') return window.I18N.stretch(s); return window.I18N.get(l, s); };
  const x = s => esc(t(s));
  const icon = (n, size) => `<svg class="i" width="${size || 16}" height="${size || 16}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${window.ICONS[n] || ''}</svg>`;

  /* ---------- controls ---------- */
  const key = a => (a.go !== undefined ? `go(${a.go})` : a.ui ? `ui(${a.ui})` : `${a.act}(${(a.args || []).join(',')})`);
  const attrs = a => { let s = `data-k="${esc(key(a))}"`; if (a.go !== undefined) s += ` data-go="${esc(a.go)}"`; if (a.ui) s += ` data-ui="${esc(a.ui)}"`; if (a.act) s += ` data-act="${esc(a.act)}" data-args="${esc(JSON.stringify(a.args || []))}"`; if (a.then) s += ` data-then="${esc(a.then)}"`; if (a.confirm) s += ` data-confirm="${esc(JSON.stringify(a.confirm))}"`; if (a.focus) s += ` data-find="${esc(a.focus)}"`; if (a.cov) s += ` data-cov="${esc(a.cov)}"`; return s; };
  /* A control that cannot work is replaced by its reason, never drawn as a dead button. */
  const btn = (a, o = {}) => {
    if (a.why) return `<span class="why ${o.cls || ''}" ${a.cov ? `data-cov="${a.cov}"` : ''}><b>${x(a.label)}:</b> <span>${x(a.why)}</span></span>`;
    const role = a.role || 'plain'; const busy = cur.busy === key(a); if (busy) a = Object.assign({}, a, { cov: `${a.cov || ''} sys.slow`.trim() });
    return `<button type="button" class="b b-${role} ${o.cls || ''}" ${attrs(a)} ${o.attr || ''} ${busy ? 'aria-busy="true"' : ''}>${a.icon && o.icon !== false ? icon(a.icon, o.size) : ''}<span>${busy ? x('Sending…') : o.html || x(o.label || a.label)}</span>${o.key && a.key && single() ? `<kbd>${keyOf(a.key)}</kbd>` : ''}</button>`;
  };
  const link = (to, html, o = {}) => `<button type="button" class="${o.cls || 'lnk'}" ${attrs(Object.assign({ go: to }, o.a || {}))} ${o.attr || ''}>${html}</button>`;
  const ui = (name, label, o = {}) => `<button type="button" class="b ${o.cls || 'b-plain'}" ${attrs({ ui: name, cov: o.cov })} ${o.attr || ''} ${o.aria ? `aria-label="${x(o.aria)}" title="${x(o.aria)}"` : ''}>${o.icon ? icon(o.icon, o.size) : ''}${label ? `<span>${o.raw ? label : x(label)}</span>` : ''}${o.kbd ? `<kbd>${esc(keyOf(o.kbd))}</kbd>` : ''}</button>`;
  const single = () => M.get('keys.single') === 'on';
  const input = (id, o = {}) => { const v = cur.draft[id] || ''; const base = `class="in ${o.cls || ''}" data-in="${esc(id)}" data-key="in-${esc(id)}" ${o.enter ? `data-enter="${esc(o.enter)}"` : ''} aria-label="${x(o.label || '')}" placeholder="${o.ph ? x(o.ph) : ''}" ${o.attr || ''}`; return o.area ? `<textarea rows="${o.rows || 1}" ${base}>${esc(v)}</textarea>` : `<input type="${o.secret ? 'password' : 'text'}" autocomplete="off" spellcheck="false" value="${esc(v)}" ${base}>`; };
  const errorOf = id => (cur.errors[id] ? `<p class="err" role="alert">${icon('triangle-exclamation-point', 14)}<span>${x(cur.errors[id])}</span></p>` : '');
  const form = b => `<form class="form" data-form="${esc(b.id)}" data-act="${b.act}" data-args="${esc(JSON.stringify(b.pre || []))}" data-fields="${b.fields.map(f => f.id).join()}" ${b.cov ? `data-cov="${b.cov}"` : ''}>${b.fields.map(f => `<label class="fld"><span>${x(f.label)}</span>${input(`${b.id}.${f.id}`, { ph: f.ph, label: f.label, secret: f.secret })}</label>`).join('')}<button type="submit" class="b b-plain" data-k="submit(${esc(b.id)})" data-submit="${esc(b.id)}"><span>${x(b.submit)}</span></button>${b.note ? `<small class="note">${x(b.note)}</small>` : ''}${errorOf(b.id)}</form>`;
  const setAct = (r, v) => (r.project ? { act: 'setProject', args: [r.project, r.key, v] } : { act: 'set', args: r.scope === 'shared' || !r.dev ? [r.key, v] : [r.key, v, r.dev], cov: r.dev && r.dev !== 'studio' ? 'set.other' : r.key === 'proj' ? '' : '' });
  /* Default setting control. Designs may replace it with their own. */
  const control = r => {
    if (r.why) return `<span class="why">${x(r.word === 'Off' ? 'Not available' : r.word)}</span>`;
    if (r.type === 'toggle') { const on = r.value === 'on'; return `<button type="button" role="switch" aria-checked="${on}" class="sw" ${attrs(setAct(r, on ? 'off' : 'on'))} aria-label="${x(r.label)}"><i></i><span>${x(on ? 'On' : 'Off')}</span></button>`; }
    if (r.type === 'number') return `<span class="num" role="group" aria-label="${x(r.label)}"><button type="button" class="b b-plain" ${r.value > r.min ? attrs(setAct(r, r.value - 1)) : attrs({ ui: 'edge:min' })} aria-label="${x('Fewer')}">${icon('minus', 14)}</button><b>${r.value}</b><button type="button" class="b b-plain" ${r.value < r.max ? attrs(setAct(r, r.value + 1)) : attrs({ ui: 'edge:max' })} aria-label="${x('More')}">${icon('plus', 14)}</button></span>`;
    return `<span class="seg" role="radiogroup" aria-label="${x(r.label)}">${r.options.map(o => `<button type="button" role="radio" aria-checked="${String(r.value) === o[0]}" ${attrs(setAct(r, o[0]))}>${x(o[1])}</button>`).join('')}</span>`;
  };

  /* ---------- drawing ---------- */
  const same = (a, b) => a.nodeType === b.nodeType && a.nodeName === b.nodeName && (a.nodeType !== 1 || ((a.getAttribute('data-key') || '') === (b.getAttribute('data-key') || '')));
  const morph = (old, next) => {
    if (old.nodeType === 3) { if (old.nodeValue !== next.nodeValue) old.nodeValue = next.nodeValue; return; } if (old.nodeType !== 1) return;
    if (old.nodeName === 'svg' || old.nodeName === 'SVG') { if (old.outerHTML !== next.outerHTML) old.replaceWith(next.cloneNode(true)); return; }
    for (const at of [...old.attributes]) if (!next.hasAttribute(at.name) && at.name !== 'data-hold' && !(at.name === 'open' && old.nodeName === 'DETAILS')) old.removeAttribute(at.name);
    for (const at of [...next.attributes]) if (old.getAttribute(at.name) !== at.value) old.setAttribute(at.name, at.value);
    if (old.nodeName === 'INPUT' || old.nodeName === 'TEXTAREA') { const v = next.nodeName === 'INPUT' ? next.getAttribute('value') || '' : next.textContent; if (old.value !== v) old.value = v; return; }
    const want = [...next.childNodes]; const keyed = new Map([...old.children].filter(c => c.dataset && c.dataset.key).map(c => [c.dataset.key, c])); let at = old.firstChild;
    for (const n of want) { const k = n.nodeType === 1 && n.dataset ? n.dataset.key : null; let hit = k ? keyed.get(k) : null; if (hit && hit.nodeName === n.nodeName) { if (hit !== at) old.insertBefore(hit, at); else at = at.nextSibling; keyed.delete(k); morph(hit, n); continue; } if (!k && at && !same(at, n) && n.nodeType === 1) { let c = at; let far = 0; while (c && !same(c, n) && far < 5 && !(c.dataset && c.dataset.key)) { c = c.nextSibling; far++; } if (c && same(c, n)) while (at !== c) { const g = at; at = at.nextSibling; g.remove(); } } if (!k && at && same(at, n)) { const c = at; at = at.nextSibling; morph(c, n); } else old.insertBefore(n.cloneNode(true), at); }
    while (at) { const g = at; at = at.nextSibling; g.remove(); }
  };
  const put = (el, html) => { const tpl = document.createElement(el.nodeName); tpl.innerHTML = html; [...el.attributes].forEach(a => tpl.setAttribute(a.name, a.value)); morph(el, tpl); };

  const size = () => { const el = $('#desk'); if (!el) return 'wide'; const w = (env.size === 'narrow' ? 620 : $('#stage').clientWidth - (env.size === 'both' ? 440 : 0)) / (Number(M.get('scale')) / 100); return w < 720 ? 'narrow' : w < 1120 ? 'mid' : 'wide'; };
  const theme = () => { const v = M.get('theme'); return v === 'system' ? env.theme || (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light') : v; };
  const ctx = U => ({ S: M.S, U, m: window.MODEL, size: U === phone ? 'phone' : size() });
  let drawing = false;
  const draw = () => {
    if (!D || drawing) return; drawing = true;
    const root = document.documentElement; root.dataset.theme = theme(); root.lang = lang() === 'long' ? 'en' : lang(); root.dir = lang() === 'ar' ? 'rtl' : 'ltr'; root.dataset.still = M.get('motion') === 'less' ? '1' : '0'; root.dataset.show = env.size || 'desktop';
    $('#stage').style.setProperty('--zoom', Number(M.get('scale')) / 100);
    for (const [el, U] of [[$('#desk'), desk], [$('#phone'), phone]]) {
      if ((el.id === 'phone') !== ['phone', 'both'].includes(env.size) && !(el.id === 'desk' && env.size !== 'phone')) { if (el.innerHTML) el.innerHTML = ''; continue; }
      cur = U; const focused = el.contains(document.activeElement) ? document.activeElement : null; el.dataset.size = U === phone ? 'phone' : size(); el.dataset.route = U.route; el.dataset.cov = [lang() === 'ar' && 'sys.rtl', lang() === 'long' && 'sys.long', M.get('scale') === '150' && 'sys.big', theme() === 'dark' && 'sys.dark', M.get('motion') === 'less' && 'sys.still'].filter(Boolean).join(' ');
      put(el, (U === phone ? D.phone(ctx(U)) : D.desktop(ctx(U))) + live(U)); if (focused && !document.contains(focused) && U.route === (el.dataset.last || '')) { const r = $('[data-focus]', el); if (r) r.focus({ preventScroll: true }); } el.dataset.last = U.route;
      if (U.wantFocus) { const w = U.wantFocus; U.wantFocus = null; const f = !typing() && $(w, el); if (f) f.focus({ preventScroll: false }); }
    }
    cur = env.size === 'phone' ? phone : desk; bar(); drawing = false;
  };
  const live = U => `<div class="sr" role="status" aria-live="polite">${x((U.toast && U.toast.text) || U.said || '')}</div>`;

  /* ---------- movement ---------- */
  const typing = () => { const e = document.activeElement; return e && (e.nodeName === 'TEXTAREA' || e.nodeName === 'INPUT') && !e.closest('#bar'); };
  const base = r => String(r).split('?')[0];
  const go = (to, o = {}) => {
    const U = cur; const from = document.activeElement && document.activeElement.dataset ? document.activeElement.dataset.k : null; if (!o.replace && U.route !== to) U.stack.push({ route: U.route, k: from }); U.route = to; U.menu = null; U.tab = 'main'; U.errors = {}; U.file = 0; U.claim = null; U.t = undefined; if (o.find) U.focus = o.find; else U.focus = null; U.toastKeep = true;
    if (D.enter) D.enter(ctx(U), to); hash(); draw(); if (!o.quiet) land();
  };
  const land = () => { const el = cur === phone ? $('#phone') : $('#desk'); const f = cur.focus ? $(`[data-row="${cur.focus}"]`, el) : $('[data-focus]', el); if (f) { f.focus({ preventScroll: !cur.focus }); if (cur.focus) f.scrollIntoView({ block: 'center' }); } };
  const back = () => { const U = cur; if (U.confirm) { U.confirm = null; draw(); refocus(U.opener); return true; } if (U.menu) { U.menu = null; draw(); refocus(U.opener); return true; } if (U.help) { U.help = false; draw(); refocus(U.opener); return true; } if (U.route === '') return false; const s = U.stack.pop(); U.route = s ? s.route : D.up ? D.up(U.route) : ''; U.errors = {}; U.focus = null; hash(); draw(); if (s && s.k) refocus(s.k); else land(); return true; };
  const refocus = k => { if (!k) return; const el = cur === phone ? $('#phone') : $('#desk'); const f = [...el.querySelectorAll('[data-k]')].find(e => e.dataset.k === k); if (f) f.focus(); };

  /* ---------- doing ---------- */
  const flash = r => { if (r.say) { cur.toast = { text: r.say, ok: r.ok, undo: !!r.undo && M.canUndo() }; clearTimeout(flash.t); if (!env.still) flash.t = setTimeout(() => { cur.toast = null; draw(); }, 7000); } };
  const perform = (a, id) => {
    const U = cur; if (U.busy) return; const run = () => { U.busy = null; cur = U; const before = U.route; const r = M.act(a.act, ...(a.args || [])); if (!r.ok && id) { U.errors[id] = r.say; } else { if (id) { U.errors[id] = null; } flash(r); } if (r.ok && a.then && a.then !== 'none') { go(a.then === '/' ? '' : a.then.replace('$id', r.id || '')); flash(r); draw(); } else if (r.go) { go(r.go); flash(r); draw(); } else { if (D.after) D.after(ctx(U), a, r, before); draw(); } return r; };
    if (M.S.fail.slow) { U.busy = key(a); draw(); const e = epoch; setTimeout(() => { if (e === epoch) run(); }, env.still ? 300 : 1600); return; } return run();
  };
  const read = el => ({ act: el.dataset.act, args: JSON.parse(el.dataset.args || '[]'), then: el.dataset.then, confirm: el.dataset.confirm ? JSON.parse(el.dataset.confirm) : null });
  const UI = {
    confirmYes() { const c = cur.confirm; cur.confirm = null; if (c.ui) return UI[c.ui](); perform({ act: c.act, args: c.args, then: c.then }); },
    back, close: back, project(v) { cur.project = v; draw(); }, to(v) { cur.to = v; draw(); }, place(v) { cur.place = v; cur.menu = null; draw(); }, review() { cur.review = !cur.review; draw(); }, attach() { cur.attach = cur.attach ? null : 'sketch.png'; draw(); }, dev(v) { cur.dev = v; draw(); }, tab(v) { cur.tab = v; draw(); }, file(v) { cur.file = Number(v); draw(); }, claim(v) { cur.claim = v; draw(); }, menu(v) { cur.opener = document.activeElement && document.activeElement.dataset ? document.activeElement.dataset.k : null; cur.menu = cur.menu === v ? null : v; draw(); const f = $('[data-menufocus]'); if (cur.menu && f) f.focus(); },
    own(v) { cur.own[v] = !cur.own[v]; draw(); const f = $(`[data-in="own.${v}"]`); if (cur.own[v] && f) f.focus(); }, help() { cur.opener = document.activeElement && document.activeElement.dataset ? document.activeElement.dataset.k : null; cur.help = !cur.help; draw(); const f = $('[data-helpfocus]'); if (cur.help && f) f.focus(); },
    compose() { if (cur.route && !(D.keepRoute && D.keepRoute(cur.route))) go('', { quiet: true }); const f = $('[data-in="ask"]', cur === phone ? $('#phone') : $('#desk')); if (f) f.focus(); }, find() { go('find'); const f = $('[data-in="q"]', cur === phone ? $('#phone') : $('#desk')); if (f) f.focus(); },
    stopAll() { const n = Object.values(M.S.tasks).filter(k => ['working', 'asking'].includes(k.state)).length; if (!n) { flash({ ok: false, say: 'Nothing is running' }); return draw(); } cur.opener = document.activeElement && document.activeElement.dataset ? document.activeElement.dataset.k : null; cur.confirm = { act: 'stopAll', args: [], title: n === 1 ? 'Stop 1 task?' : `Stop ${n} tasks?`, text: 'Work so far is kept. You can continue each one.', label: 'Stop all' }; draw(); const f = $('[data-confirmfocus]'); if (f) f.focus(); },
    undo() { const r = M.act('undo'); flash(r); draw(); }, untoast() { cur.toast = null; draw(); }, clearRecovery() { M.S.recovery = null; draw(); land(); }, clearAway() { M.S.away = null; draw(); }, edge() { flash({ ok: false, say: 'That is the limit' }); draw(); }, phone() { perform({ act: 'invite', args: [], then: 'set/devices/phone' }); }, play() { cur.playing = !cur.playing; draw(); }, seek(v) { cur.t = Number(v); draw(); }, layout(v) { const [k, o] = v.split('='); cur.layout[k] = o; draw(); }, rebind(v) { cur.rebind = cur.rebind === v ? null : v; draw(); }, bigger() { draw(); }, sendAsk() { ask(); }, sendQueued() { perform({ act: 'sendQueued', args: [] }); }, clearMany() { perform({ act: 'acceptMany', args: [window.MODEL.routine(window.MODEL.queue())] }); },
  };
  const ask = () => { const text = cur.draft.ask || ''; const project = cur.to !== 'all' ? cur.to : cur.project; const r = M.act('ask', text, { project, place: cur.place, review: cur.review, attach: cur.attach }); if (r.ok) { cur.draft.ask = ''; cur.errors.ask = null; cur.attach = null; cur.review = false; cur.toast = null; flash(r); if (r.id) cur.lastNew = r.id; if (D.asked) D.asked(ctx(cur), r); } else cur.errors.ask = r.say; draw(); return r; };
  const submit = f => { const id = f.dataset.form; const pre = JSON.parse(f.dataset.args || '[]'); const vals = f.dataset.fields.split(',').map(k => cur.draft[`${id}.${k}`] || ''); const r = M.act(f.dataset.act, ...pre, ...vals); if (r.ok) { f.dataset.fields.split(',').forEach(k => (cur.draft[`${id}.${k}`] = '')); cur.errors[id] = null; flash(r); } else cur.errors[id] = r.say; draw(); };

  const side = el => { const p = el.closest && el.closest('#phone'); cur = p ? phone : env.size === 'phone' ? phone : desk; };
  document.addEventListener('click', e => {
    const el = e.target.closest('[data-act],[data-go],[data-ui],[data-bar]'); if (!el || el.nodeName === 'FORM') return; if (el.dataset.bar) return BAR[el.dataset.bar](el, el.dataset.v); if (!el.closest('#stage')) return; side(el);
    if (el.dataset.ui) { const [n, ...v] = el.dataset.ui.split(':'); const f = (D.ui && D.ui[n]) || UI[n]; return f(v.join(':'), ctx(cur), el); }
    if (el.dataset.go !== undefined) return go(el.dataset.go, { find: el.dataset.find });
    const a = read(el); if (a.confirm) { cur.opener = el.dataset.k; cur.confirm = Object.assign({ act: a.act, args: a.args, then: a.then }, a.confirm); draw(); const f = $('[data-confirmfocus]', el.closest('#desk,#phone') || document); if (f) f.focus(); return; } perform(a);
  });
  document.addEventListener('submit', e => { e.preventDefault(); side(e.target); submit(e.target); });
  document.addEventListener('input', e => { const el = e.target.closest('[data-in]'); if (!el) return; side(el); cur.draft[el.dataset.in] = el.value; if (el.dataset.in === 'ask') cur.errors.ask = null; if (el.dataset.in === 'q' || el.dataset.in === 'setq' || el.dataset.in === 'ask' || (D.liveInput && D.liveInput(el.dataset.in))) draw(); });
  document.addEventListener('focusin', e => { if (e.target.closest('#stage')) side(e.target); });

  /* ---------- keys ---------- */
  const combo = e => { const k = e.key.length === 1 ? e.key.toLowerCase() : e.key; return `${e.ctrlKey || e.metaKey ? 'Ctrl+' : ''}${e.altKey ? 'Alt+' : ''}${e.shiftKey && e.key.length > 1 ? 'Shift+' : ''}${k}`; };
  const keyMap = () => Object.fromEntries(D.keys.map(k => [M.S.keys[k.id] || k.key, k.id]));
  const keyOf = id => { const k = D && D.keys.find(q => q.id === id || q.key === id); const v = k ? M.S.keys[k.id] || k.key : id; return v.replace('Arrow', '').replace('Escape', 'Esc').replace(/^[a-z]$/, c => c.toUpperCase()).replace(/\+([a-z])$/, (_, c) => '+' + c.toUpperCase()); };
  document.addEventListener('keydown', e => {
    if (!D || e.target.closest('#bar')) return; const c = combo(e);
    if (cur.rebind && c !== 'Shift' && !['Control', 'Alt', 'Meta'].includes(e.key)) { e.preventDefault(); if (c !== 'Escape') { const r = M.act('setKey', cur.rebind, c); flash(r); } cur.rebind = null; return draw(); }
    if (e.key === 'Enter' && e.repeat && e.target.closest('[data-act],[data-ui]')) return e.preventDefault();
    const el = e.target; const text = typing();
    if (text && e.key === 'Enter' && !e.shiftKey && el.dataset.enter) { e.preventDefault(); const [n, ...v] = el.dataset.enter.split(':'); if (n === 'ask') return ask(); if (n === 'find') { const f = window.MODEL.search(cur.draft.q)[0]; return f ? pick(f) : null; } if (n === 'reply') return own(v[0], el.dataset.in); const f = (D.ui && D.ui[n]) || UI[n]; return f && f(v.join(':'), ctx(cur), el); }
    if (e.key === 'Escape') { e.preventDefault(); if (text && el.dataset.in !== 'q' && !cur.menu && !cur.confirm) { el.blur(); return; } return back(); }
    if (cur.confirm && !['Tab', 'Enter', ' '].includes(e.key)) return;
    const id = keyMap()[c]; if (!id) return; const k = D.keys.find(q => q.id === id); const plain = c.length === 1 || /^Arrow|^Home|^End/.test(c); if (plain && text) { if (!(k.inText && el.dataset.in === 'q')) return; } if (c.length === 1 && !single()) return; if (k.when && !k.when(ctx(cur))) return; e.preventDefault(); k.run(ctx(cur));
  });
  const own = (id, field) => { const v = cur.draft[field] || ''; const c = M.S.cards[id]; const r = c.kind === 'question' ? M.act('reply', id, v) : M.act('sendBack', id, v.trim()); if (r.ok) { cur.draft[field] = ''; cur.own[id] = false; flash(r); if (D.after) D.after(ctx(cur), { act: c.kind === 'question' ? 'answer' : 'sendBack', args: [id] }, r, cur.route); } else cur.errors[field] = r.say; draw(); };
  UI.reply = v => own(v, 'own.' + v); UI.steer = v => { const f = 'steer.' + v; const r = M.act('steer', v, cur.draft[f]); if (r.ok) { cur.draft[f] = ''; cur.errors[f] = null; flash(r); } else cur.errors[f] = r.say; draw(); }; UI.comment = v => { const f = 'comment.' + v; const r = M.act('comment', v, cur.claim || `file ${cur.file + 1}`, cur.draft[f]); if (r.ok) { cur.draft[f] = ''; cur.errors[f] = null; flash(r); } else cur.errors[f] = r.say; draw(); };
  const pick = f => { if (f.go !== undefined) go(f.go, { find: f.focus }); else { cur.route = ''; cur.stack = []; UI[f.ui] ? UI[f.ui]() : D.ui[f.ui](); } }; UI.pick = v => { const f = window.MODEL.search(cur.draft.q)[Number(v)]; if (f) pick(f); };
  UI.voice = () => { const v = M.S.voice; if (v.state === 'recording') { const r = M.act('voiceDone'); if (r.text) { cur.draft.ask = r.text; flash(r); draw(); const f = $('[data-in="ask"]', cur === phone ? $('#phone') : $('#desk')); if (f) f.focus(); return; } } else M.act('voiceStart'); cur.toast = null; draw(); };
  UI.voiceDrop = () => { M.act('voiceDrop'); draw(); }; UI.voiceModel = () => { flash(M.act('voiceModel')); draw(); };
  /* The next request after one is answered: designs call this from after(). */
  const typingIn = () => typing();

  /* ---------- address: #/route?scene=&fail=&theme=&lang=&scale=&size=&do= ---------- */
  const enc = encodeURIComponent; let mine = '';
  const hash = () => { const p = [`scene=${M.scene}`]; if (env.size && env.size !== 'desktop') p.push(`size=${env.size}`); if (env.bare) p.push('bare=1'); const r = env.size === 'phone' ? phone.route : desk.route; mine = `#/${r}?${p.join('&')}`; if (location.hash !== mine) location.hash = mine; };
  const open = h => {
    epoch++;
    const [path, qs] = h.replace(/^#\/?/, '').split('?'); const q = Object.fromEntries(new URLSearchParams(qs || '')); M.load(q.scene || 'busy'); const keep = desk.layout; desk = blank(); phone = blank(); 
    env = Object.assign({}, env, { size: q.size || 'desktop', bare: q.bare === '1' || env.bare, still: q.still === '1' || env.still, theme: q.theme || env.theme }); desk.layout = Object.assign({}, D.layoutDefault, env.still ? {} : keep); phone.layout = desk.layout; if (q.lang) M.S.settings.lang = q.lang, (M.S.perDevice['lang@studio'] = q.lang); if (q.theme) M.S.perDevice['theme@studio'] = q.theme; if (q.scale) M.S.perDevice['scale@studio'] = q.scale; if (q.motion) M.S.perDevice['motion@studio'] = q.motion;
    (q.fail || '').split(',').filter(Boolean).forEach(f => M.act('failure', f, true)); document.documentElement.dataset.bare = env.bare ? '1' : '0'; cur = env.size === 'phone' ? phone : desk; cur.route = decodeURIComponent(path || ''); if (D.enter) D.enter(ctx(cur), cur.route); if (q.set) q.set.split(';').forEach(s => { const [k, v] = s.split('='); M.act('set', k, v); }); run.at = null; draw(); if (!q.quiet) land();
    if (q.do) { const list = JSON.parse(q.do); return list.reduce((p, o) => p.then(() => step(o)), Promise.resolve()); } return Promise.resolve();
  };
  window.addEventListener('hashchange', () => { if (location.hash === mine) return; const s = new URLSearchParams(location.hash.split('?')[1] || ''); if (!s.has('do') && !s.has('fail') && !s.has('lang') && !s.has('theme') && !s.has('scale') && s.get('scene') === M.scene && (s.get('size') || 'desktop') === (env.size || 'desktop')) { cur.route = decodeURIComponent(location.hash.replace(/^#\/?/, '').split('?')[0]); cur.stack.pop(); mine = location.hash; draw(); land(); } else { mine = location.hash; open(location.hash); } });

  /* ---------- scripted steps, shared by the script panel and the checks ---------- */
  const seen = el => { if (!el) return false; const r = el.getBoundingClientRect(); if (r.width < 2 || r.height < 2) return false; const s = getComputedStyle(el); return s.visibility !== 'hidden' && s.display !== 'none' && Number(s.opacity) > 0.05; };
  const box = () => (cur === phone ? $('#phone') : $('#desk'));
  const findK = k => [...box().querySelectorAll('[data-k]')].filter(e => e.dataset.k === k && seen(e))[0];
  const pause = ms => new Promise(r => setTimeout(r, ms));
  const step = async (op, slow) => {
    const [verb, ...rest] = op.split(' '); const arg = rest.join(' '); cur = env.size === 'phone' ? phone : desk;
    const spot = async el => { if (!slow || !el) return; el.scrollIntoView({ block: 'nearest' }); const r = el.getBoundingClientRect(); const h = $('#ring'); h.style.cssText = `display:block;left:${r.left - 5}px;top:${r.top - 5}px;width:${r.width + 10}px;height:${r.height + 10}px`; await pause(650); h.style.display = 'none'; };
    if (verb === 'click') { const el = findK(arg); if (!el) throw new Error(`Nothing to click: ${arg}`); await spot(el); el.scrollIntoView({ block: 'nearest' }); if (!slow) { const r = el.getBoundingClientRect(); const top = document.elementFromPoint(Math.min(innerWidth - 2, Math.max(1, r.left + r.width / 2)), Math.min(innerHeight - 2, Math.max(1, r.top + r.height / 2))); if (top && !el.contains(top) && !top.contains(el)) throw new Error(`Covered: ${arg} by ${top.className || top.nodeName}`); } el.focus({ preventScroll: true }); el.click(); }
    else if (verb === 'type') { const f = document.activeElement; if (!typing()) throw new Error('Nothing to type into'); if (slow) for (const c of arg) { f.value += c; f.dispatchEvent(new Event('input', { bubbles: true })); await pause(28); } else { f.value += arg; f.dispatchEvent(new Event('input', { bubbles: true })); } }
    else if (verb === 'focus') { const f = $(`[data-in="${arg}"]`, box()); if (!f || !seen(f)) throw new Error(`No field ${arg}`); await spot(f); f.focus(); }
    else if (verb === 'key') { const m = arg.split('+'); const k = m.pop(); const tg = document.activeElement && document.activeElement !== document.body ? document.activeElement : box(); const ok = tg.dispatchEvent(new KeyboardEvent('keydown', { key: k, ctrlKey: m.includes('Ctrl'), altKey: m.includes('Alt'), shiftKey: m.includes('Shift'), bubbles: true, cancelable: true })); if (ok && (k === 'Enter' || k === ' ') && tg.nodeName === 'BUTTON') tg.click(); else if (ok && k === 'Enter' && tg.form) tg.form.requestSubmit(); if (slow) await pause(350); }
    else if (verb === 'time') { M.act('advance', Number(arg)); draw(); } else if (verb === 'arrive') { M.act('arrive', arg); draw(); } else if (verb === 'fail') { const [n, v] = arg.split(' '); M.act('failure', n, v !== 'off'); draw(); } else if (verb === 'wake') { M.act('wake', arg); draw(); } else if (verb === 'go') go(arg); else if (verb === 'wait') await pause(Number(arg)); else throw new Error('Unknown step ' + op);
    await pause(slow ? 250 : 0);
  };
  const check = expr => { const S = M.S, U = cur; const at = r => U.route === r; const cov = id => [box(), ...box().querySelectorAll('[data-cov]')].some(e => e.dataset.cov.split(' ').includes(id) && seen(e)); const text = s => box().innerText.replace(/\s+/g, ' ').includes(s); const has = k => !!findK(k); const focus = k => (document.activeElement && (document.activeElement.dataset.k === k || document.activeElement.dataset.in === k)); const toast = s => (U.toast ? U.toast.text : '').includes(s); return !!new Function('S', 'U', 'M', 'at', 'cov', 'text', 'has', 'focus', 'toast', `return (${expr})`)(S, U, M, at, cov, text, has, focus, toast); };

  /* ---------- demo bar ---------- */
  const run = { at: null, list: null, i: 0, said: null };
  const arrivals = [['a3', 'A permission request'], ['a2', 'A request for a secret'], ['c1', 'A cloud request with a time limit'], ['t1', 'Allowance used up'], ['m2', 'A merge with no reviewer'], ['k1', 'An unknown card'], ['w1', 'What’s new']];
  const opt = (list, v) => list.map(o => `<option value="${o[0]}" ${o[0] === v ? 'selected' : ''}>${esc(o[1])}</option>`).join('');
  const bar = () => {
    const el = $('#bar'); if (!el) return; if (env.bare) { el.innerHTML = ''; return; } const f = M.S.fail; const sc = window.FLOWS ? window.FLOWS.scenarios : []; const s = run.at ? sc.find(q => q.id === run.at) : null; const st = s ? s.steps[run.i] : null;
    const others = window.DESIGNS.map(d => [d[0], d[1]]);
    put(el, `${s ? `<section class="scriptbox" aria-label="Script"><header><b>${esc(s.title)}</b><button data-bar="scriptClose" aria-label="Close script">×</button></header><ol>${s.steps.map((q, i) => `<li class="${i === run.i ? 'on' : i < run.i ? 'ok' : ''}"><b>${esc(q.say)}</b>${i <= run.i ? `<span>Expect: ${esc(q.expect)}</span>` : ''}${q.res ? `<em class="${q.res.ok ? '' : 'bad'}">${q.res.ok ? '✓' : '✗'} ${esc(q.res.text)}</em>` : ''}</li>`).join('')}</ol><footer><button data-bar="scriptStep" ${st ? '' : 'disabled'}>${st ? 'Next step' : 'Finished'}</button><button data-bar="scriptPlay">${playing ? 'Pause' : 'Play all'}</button><button data-bar="scriptAgain">Restart</button></footer></section>` : ''}
    <div class="row"><select data-sel="design" aria-label="Design">${opt(others, D.id)}</select><a href="flows.html" target="orbist-flows">Flow tree</a><span class="gap"></span>
    <label>Script <select data-sel="script"><option value="">Choose…</option>${opt(sc.map(q => [q.id, q.title]), run.at)}</select></label><label>Scene <select data-sel="scene">${opt(Object.entries(M.scenes).map(([k, v]) => [k, v[0]]), M.scene)}</select></label><button data-bar="reset">Reset</button><span class="gap"></span>
    <span class="clk">${M.clock(M.S.now)}</span><button data-bar="time" data-v="1" title="One minute passes">+1 min</button><button data-bar="time" data-v="10" title="Ten minutes pass">+10</button><button data-bar="auto" aria-pressed="${!!tick}">${tick ? 'Pause time' : 'Run time'}</button><select data-sel="arrive" aria-label="Make something arrive"><option value="">Arrives…</option>${opt(arrivals)}</select><span class="gap"></span>
    ${[['offline', 'Offline'], ['slow', 'Slow'], ['refused', 'Refused'], ['expired', 'Code expires']].map(([k, l]) => `<button data-bar="fail" data-v="${k}" aria-pressed="${f[k]}">${l}</button>`).join('')}<span class="gap"></span>
    <select data-sel="size" aria-label="Device">${opt([['desktop', 'Desktop'], ['narrow', 'Narrow window'], ['phone', 'Phone'], ['both', 'Desktop and phone']], env.size)}</select><select data-sel="theme" aria-label="Theme">${opt([['light', 'Light'], ['dark', 'Dark']], theme())}</select><select data-sel="lang" aria-label="Language">${opt([['en', 'English'], ['de', 'Deutsch'], ['ar', 'العربية'], ['long', 'Longest text']], lang())}</select><select data-sel="scale" aria-label="Size">${opt([['100', '100%'], ['125', '125%'], ['150', '150%']], M.get('scale'))}</select></div>`);
  };
  const BAR = {
    reset() { run.at = null; open(`#/?scene=${M.scene}&size=${env.size || 'desktop'}`); hash(); }, time(_, v) { M.act('advance', Number(v)); draw(); }, auto() { if (tick) { clearInterval(tick); tick = null; } else tick = setInterval(() => { M.act('advance', 1); draw(); }, 2500); draw(); }, fail(_, v) { M.act('failure', v, !M.S.fail[v]); draw(); },
    scriptClose() { run.at = null; playing = false; bar(); }, async scriptStep() { const s = window.FLOWS.scenarios.find(q => q.id === run.at); const q = s && s.steps[run.i]; if (!q) return; const n = M.S.log.length; try { for (const o of q.do) await step(o, true); const ok = !q.check || check(q.check); const ch = M.S.log.slice(n).map(l => l.text).join('. '); q.res = { ok, text: ok ? ch || 'As expected' : 'Not as expected' }; } catch (e) { q.res = { ok: false, text: e.message }; } run.i++; bar(); }, async scriptPlay() { playing = !playing; bar(); const id = run.at; while (playing && run.at === id) { const s = window.FLOWS.scenarios.find(q => q.id === run.at); if (!s.steps[run.i]) break; await BAR.scriptStep(); await pause(1100); } playing = false; bar(); }, scriptAgain() { SEL.script(run.at); },
  };
  const SEL = {
    design(v) { location.href = `../${v}/index.html${location.hash}`; }, scene(v) { run.at = null; open(`#/?scene=${v}&size=${env.size || 'desktop'}`); hash(); }, script(v) { const s = window.FLOWS.scenarios.find(q => q.id === v); if (!s) { run.at = null; return bar(); } s.steps.forEach(q => (q.res = null)); open(s.at || '#/?scene=busy').then(() => { run.at = v; run.i = 0; playing = false; bar(); }); }, arrive(v) { if (v) { M.act('arrive', v); draw(); const e = $('[data-sel=arrive]'); if (e) e.value = ''; } }, size(v) { env.size = v; desk.route = desk.route || ''; hash(); draw(); }, theme(v) { M.S.perDevice['theme@studio'] = v; draw(); }, lang(v) { M.S.perDevice['lang@studio'] = v; draw(); }, scale(v) { M.S.perDevice['scale@studio'] = v; draw(); },
  };
  document.addEventListener('change', e => { const s = e.target.dataset && e.target.dataset.sel; if (s) SEL[s](e.target.value); });
  addEventListener('resize', () => draw());

  const mount = design => {
    D = design; D.keys = D.keys || []; document.title = `${D.name}, a design for Orbist`; document.body.insertAdjacentHTML('beforeend', `<div id="stage"><div id="desk" class="app"></div><div id="phonebox"><div id="phone" class="app"></div></div></div><div id="bar"></div><div id="ring"></div>`);
    env = { size: 'desktop' }; const q = new URLSearchParams(location.search); if (q.get('bare')) env.bare = true; if (q.get('still')) env.still = true; open(location.hash || '#/?scene=busy').then(() => hash()); if (window.FLOWS) bar();
  };
  window.DESIGNS = [['strip-bay', 'Strip Bay'], ['lights-out', 'Lights Out'], ['workbench', 'Workbench'], ['contact-sheet', 'Contact Sheet'], ['mixing-desk', 'Mixing Desk']];
  window.H = { esc, t, x, icon, btn, link, ui, input, form, control, errorOf, attrs, setAct, key: keyOf, single };
  window.RT = { mount, draw, go, back, perform, flash, typing: typingIn, keyMap, UI, open, step, check, run, get U() { return cur; }, get D() { return D; }, set auto(v) { if (!v && tick) { clearInterval(tick); tick = null; } }, refocus, land };
})();
