/* One in-browser mock for all five designs. It holds the demo state, answers every action and
   lets time pass. Actions change real state, so a result in one view shows up in every other. */
(function () {
  const F = window.FIX, G = window.SETTINGS;
  const copy = v => JSON.parse(JSON.stringify(v));
  const by = list => Object.fromEntries(list.map(x => [x.id, x]));
  const clock = m => `${String(Math.floor(m / 60) % 24).padStart(2, '0')}:${String(Math.floor(m) % 60).padStart(2, '0')}`;
  let S, undo = null, listeners = [], scene = 'busy';

  const fresh = () => ({
    now: F.start, online: true, scene: 'busy',
    projects: copy(F.projects), devices: copy(F.devices), accounts: copy(F.accounts),
    tasks: by(copy(F.tasks)), cards: by(copy(F.cards).map(c => Object.assign(c, { status: 'waiting' }))),
    settings: Object.fromEntries(G.rows.map(r => [r.key, r.value])),
    perDevice: { 'limit.slots@studio': 3, 'limit.slots@attic': 3, 'limit.slots@laptop': 2, 'limit.preset@attic': 'dedicated', 'limit.preset@laptop': 'background', 'perm.tools@laptop': 'on', 'route.explicit@laptop': 'on' },
    pending: {}, conflict: null, keys: {}, talk: copy(F.talk), knowledge: copy(F.knowledge), history: copy(F.history),
    automations: copy(F.automations), pausedAll: false, skills: copy(F.skills), secrets: copy(F.secrets), reads: copy(F.reads), vault: 'open',
    integrations: copy(F.integrations), usage: copy(F.usage), grants: [{ id: 'g1', what: 'Run npm install', where: 'Tidepool', on: true }],
    invite: null, join: null, queued: [], notices: [], update: { state: 'none', version: '0.9.5' }, signin: null, first: null,
    cloud: { who: null, provider: 'local', last: null, kit: false }, voice: { state: 'idle', model: true, text: '' },
    recovery: null, standby: { ready: true, lag: '4 s' }, comments: [], waived: {}, move: null, exported: false,
    fail: { offline: false, slow: false, refused: false, expired: false }, busy: null, log: [], schedule: [], nextTask: { tide: 17, fern: 34, ledger: 10 }, muted: false,
  });

  /* ---------- helpers ---------- */
  const say = (text, more) => Object.assign({ ok: true, say: text }, more);
  const no = (text, more) => Object.assign({ ok: false, say: text }, more);
  const log = text => S.log.push({ at: clock(S.now), text });
  const name = id => (S.accounts[id] ? S.accounts[id].vendor : S.devices[id] ? S.devices[id].name : id);
  const live = () => Object.values(S.tasks).filter(t => ['working', 'stopping'].includes(t.state));
  const card = id => S.cards[id];
  const settle = (id, outcome) => { const c = S.cards[id]; c.status = 'done'; c.outcome = outcome; c.ended = S.now; log(`${c.title.replace(/[?]$/, '')}: ${outcome}`); };
  const bring = (c, over) => { const x = Object.assign(copy(c), { status: 'waiting', fresh: true }, over); if (x.at > S.now || over) x.at = S.now; S.cards[x.id] = x; S.notices.unshift({ id: x.id, title: x.title, at: S.now, read: false }); log(`Arrived: ${x.title}`); return x; };
  const record = (id, text) => S.history[0].items.unshift([clock(S.now), id, text]);
  const land = t => { t.state = 'landed'; t.now = 'Merged'; t.ended = S.now; record(t.id, 'Merged'); Object.values(S.tasks).filter(x => x.needs === t.id && x.state === 'blocked').forEach(x => start(x)); };
  const start = (t, where) => { t.state = 'working'; t.on = where || t.on || 'studio'; t.agent = t.agent || 'claude1'; t.started = S.now; t.now = t.plan.length ? t.plan.find(p => p.state !== 'done')?.label || 'Working' : 'Reading the project'; if (!t.plan.length) t.plan = [{ label: 'Read the project', state: 'now' }, { label: 'Make the change', state: 'todo' }, { label: 'Check it', state: 'todo' }]; const s = t.plan.find(p => p.state === 'todo' || p.state === 'failed'); if (s && !t.plan.some(p => p.state === 'now')) s.state = 'now'; };
  const walk = t => { const n = t.plan.length; if (!n) return; const k = Math.min(n - 1, Math.floor((t.pct / 100) * n)); t.plan.forEach((p, i) => { p.state = i < k ? 'done' : i === k ? 'now' : 'todo'; }); t.now = t.plan[k].label; };

  const finish = t => {
    t.pct = 100; t.plan.forEach(p => (p.state = 'done')); t.ended = S.now; t.checks = t.checks && t.checks[0] === t.checks[1] ? t.checks : [t.id === 'TID-15' ? 64 : 24, t.id === 'TID-15' ? 64 : 24];
    const p = S.projects[t.project];
    if (p.autonomy === 'own' && !t.ask) { t.reviewer = 'codex1'; land(t); log(`${t.title}: merged by itself`); if (S.cards.n1 && S.cards.n1.status !== 'done') S.cards.n1.items.unshift(`${t.id} merged`); return; }
    t.state = 'review'; t.now = 'Ready to merge';
    bring({ id: 'm-' + t.id, kind: 'merge', task: t.id, title: `Merge “${t.title}”?`, who: t.agent, lead: 'Every check passed.', target: 'main', rev: '7ad20f4', reviewer: S.settings['route.other'] === 'on' ? 'codex1' : null, images: null, risk: null }, {});
  };

  const minute = () => {
    S.now += 1; S.loading = false;
    if (!S.fail.offline) live().forEach(t => {
      if (t.state === 'stopping') { t.state = 'stopped'; t.now = 'Stopped by you'; t.saved = clock(S.now - 1); record(t.id, 'Stopped by you'); log(`${t.title}: stopped`); return; }
      t.pct = Math.min(100, t.pct + (t.id === 'TID-14' ? 3 : t.id === 'TID-15' ? 4 : 9)); if (t.pct >= 100) finish(t); else walk(t);
    });
    Object.values(S.cards).filter(c => c.expires && c.status === 'waiting' && S.now >= c.expires).forEach(c => { c.status = 'expired'; c.outcome = 'Time ran out, so it was refused'; log(`${c.title}: time ran out`); });
    S.schedule.filter(e => e.at <= S.now && !e.done).forEach(e => { e.done = true; e.run(); });
    if (S.invite && S.invite.state === 'open') { S.invite.left -= 1; if (S.invite.left <= 0) S.invite.state = 'ended'; }
    if (S.move && S.move.step < 6) { S.move.step += 1; if (S.move.step === 6) { S.tasks[S.move.task].on = S.move.to; log(`${S.move.task} moved to ${name(S.move.to)}`); } }
    if (S.update.state === 'loading') S.update.state = 'ready';
  };

  /* ---------- actions ---------- */
  const reach = () => (S.fail.refused ? no('Not allowed from here. Nothing changed.') : null);
  const A = {
    /* asking */
    ask(text, o = {}) {
      text = (text || '').trim(); if (!text) return no('Write what you want first');
      if (S.fail.refused) return no('The first mate did not accept this. Your text is still here.');
      const project = o.project && o.project !== 'all' ? o.project : 'tide';
      if (!Object.keys(S.projects).length) return no('Add a project first');
      if (S.fail.offline) { S.queued.push({ id: 'k' + (S.queued.length + 1), text, project }); log(`Waiting to send: ${text}`); return say('Saved. It sends when you’re back online'); }
      if (/\?$/.test(text)) { S.talk.push({ who: 'you', at: clock(S.now), text, project: o.project || 'all' }, { who: 'mate', at: clock(S.now), text: `${live().length} tasks are working and ${queue().length} things need you. Fernbank is closest to done.`, project }); log('First mate replied'); return say('Answered', { reply: true }); }
      if (project === 'fern' && S.projects.fern && +S.projects.fern.cap <= S.projects.fern.spent) return no('Fernbank reached its monthly cap');
      const id = `${S.projects[project].key}-${S.nextTask[project] = (S.nextTask[project] || 1) + 1}`;
      const where = o.place && o.place !== 'auto' ? o.place : 'studio';
      const t = { id, project, title: text.length > 60 ? text.slice(0, 58) + '…' : text[0].toUpperCase() + text.slice(1), state: 'working', agent: where === 'cloud' ? 'claude1' : 'claude1', on: where, started: S.now, ended: null, plan: [], now: 'Reading the project', checks: null, files: 0, add: 0, del: 0, needs: null, art: 'terminal', branch: null, notes: [], tokens: 1200, pct: 2, criteria: null, ask: !!o.review, attach: o.attach || null, isNew: true };
      start(t); S.tasks[id] = t; S.talk.push({ who: 'you', at: clock(S.now), text, project }, { who: 'mate', at: clock(S.now), text: `Started ${id} on ${where === 'cloud' ? 'Claude cloud' : name(where)}.`, project });
      log(`Started ${id} on ${where === 'cloud' ? 'Claude cloud' : name(where)}`); return say(`Started ${id}`, { id });
    },
    sendQueued() { const q = S.queued; S.queued = []; q.forEach(x => A.ask(x.text, { project: x.project })); return say(q.length === 1 ? 'Sent' : `Sent ${q.length}`); },
    dropQueued(id) { snap(); S.queued = S.queued.filter(x => x.id !== id); return say('Removed', { undo: true }); },
    steer(id, text) { text = (text || '').trim(); if (!text) return no('Write a message first'); const t = S.tasks[id]; if (t.state === 'landed') return no('This task has finished'); t.notes.push({ at: clock(S.now), text, state: S.fail.offline ? 'waiting' : 'delivered' }); log(`Told ${id}: ${text}`); return say(S.fail.offline ? 'Saved until you’re online' : 'Delivered'); },
    stop(id) { const t = S.tasks[id]; if (!live().includes(t) && t.state !== 'asking') return no('It is not running'); t.state = 'stopping'; t.now = 'Stopping'; Object.values(S.cards).filter(c => c.task === id && c.status === 'waiting' && c.kind !== 'result').forEach(c => { c.status = 'done'; c.outcome = 'Task stopped'; }); log(`Asked ${id} to stop`); return say(`Stopping ${id}. Work so far is kept`); },
    stopAll() { const l = Object.values(S.tasks).filter(t => ['working', 'asking'].includes(t.state)); if (!l.length) return no('Nothing is running'); l.forEach(t => A.stop(t.id)); return say(`Stopping ${l.length} tasks. Work so far is kept`); },
    resume(id) { const t = S.tasks[id]; start(t); t.pct = Math.min(t.pct || 0, 90); log(`${id} continues from ${t.saved || 'the start'}`); return say(`Continues from ${t.saved || 'the start'}`); },
    retry(id) { if (S.fail.refused) return no('No account is free. Try again after 15:20'); const t = S.tasks[id]; start(t); t.pct = 64; t.checks = null; Object.values(S.cards).filter(c => c.task === id && c.kind === 'error').forEach(c => settle(c.id, 'Tried again')); return say(`Trying again from ${t.saved || 'the start'}`); },
    release(id) { snap(); const t = S.tasks[id]; start(t); t.pct = 2; log(`${id} started`); return say(`Started ${id}`, { undo: true }); },
    hold(id) { snap(); const t = S.tasks[id]; t.state = 'held'; t.now = 'In the backlog'; return say('Moved to the backlog', { undo: true }); },
    moveTask(id, to) { if (!S.devices[to].online) return no(`${name(to)} is offline`); S.move = { task: id, to, step: 1 }; log(`Moving ${id} to ${name(to)}`); return say(`Moving to ${name(to)}. It keeps its work`); },

    /* decisions */
    allow(id) { const bad = gate(id) || reach(); if (bad) return bad; const c = card(id); settle(id, 'Allowed once'); go(c, 'Running'); return say('Allowed once'); },
    always(id) { const bad = gate(id) || reach(); if (bad) return bad; const c = card(id); settle(id, 'Always allowed here'); S.grants.push({ id: 'g' + (S.grants.length + 1), what: c.command.split('\n')[0], where: S.projects[S.tasks[c.task].project].name, on: true }); go(c, 'Running'); return say('Always allowed in this project'); },
    deny(id) { const bad = gate(id); if (bad) return bad; snap(); const c = card(id); settle(id, 'Denied'); const t = S.tasks[c.task]; if (t) { t.state = 'working'; t.now = 'Looking for another way'; } return say('Denied. It looks for another way', { undo: true }); },
    answer(id, opt) { const bad = gate(id); if (bad) return bad; snap(); const c = card(id); const o = c.options.find(x => x.id === opt); settle(id, o ? o.label : `“${opt}”`); go(c, 'Choose which days to offer'); return say(`Answered: ${o ? o.label : opt}`, { undo: true }); },
    reply(id, text) { text = (text || '').trim(); if (!text) return no('Write an answer first'); return A.answer(id, text); },
    accept(id) { const bad = gate(id); if (bad) return bad; snap(); const c = card(id); settle(id, 'Accepted'); const t = S.tasks[c.task]; if (t) land(t); return say('Accepted', { undo: true }); },
    sendBack(id, text) { const bad = gate(id); if (bad) return bad; snap(); const c = card(id); settle(id, text ? `Sent back: ${text}` : 'Sent back'); const t = S.tasks[c.task]; t.pct = 60; start(t); t.plan.forEach((p, i) => (p.state = i < t.plan.length - 1 ? 'done' : 'now')); t.now = 'Reading your note'; if (text) t.notes.push({ at: clock(S.now), text, state: 'delivered' }); return say('Sent back', { undo: true }); },
    merge(id) { const bad = gate(id) || reach(); if (bad) return bad; const c = card(id); if (c.hold && !S.waived[id]) return no(c.hold); settle(id, 'Merged'); const t = S.tasks[c.task]; land(t); if (!S.projects[t.project].grants.deploy && t.project === 'fern') S.schedule.push({ at: S.now + 1, run: () => bring(F.extra.d1, {}) }); return say(`Merged into ${c.target}`); },
    waive(id) { S.waived[id] = true; log('Merged without a second review: your choice'); return A.merge(id); },
    deploy(id) { const bad = gate(id) || reach(); if (bad) return bad; settle(id, 'Release started'); record(card(id).task, 'Release started'); return say('Release started'); },
    aside(id) { snap(); card(id).status = 'aside'; log(`Later: ${card(id).title}`); return say('Put aside', { undo: true }); },
    back(id) { card(id).status = 'waiting'; return say('Back in line'); },
    done(id) { const bad = gate(id); if (bad) return bad; snap(); settle(id, 'Read'); return say('Cleared', { undo: true }); },
    askAgain(id) { const c = card(id); c.status = 'waiting'; c.expires = S.now + 5; return say('Asked again'); },
    acceptMany(ids) { snap(); let n = 0; ids.forEach(id => { const c = card(id); if (c && ['note', 'news', 'result', 'unknown'].includes(c.kind) && c.status === 'waiting') { settle(id, 'Read'); if (c.kind === 'result') land(S.tasks[c.task]); n++; } }); return say(`Cleared ${n}`, { undo: true }); },
    switchAccount(id) { const c = card(id); const o = S.accounts[c.other]; settle(id, `Switched to ${o.vendor}`); Object.values(S.tasks).filter(t => t.state === 'waiting').forEach(t => { t.agent = c.other; t.state = 'working'; t.now = 'Continuing'; }); return say(`Now using ${o.vendor}`); },
    waitReset(id) { settle(id, 'Waiting until 16:05'); return say('Both tasks start again at 16:05'); },
    guideStep(id, i) { const c = card(id); c.steps[i].done = !c.steps[i].done; if (c.steps.every(s => s.done)) settle(id, 'Finished'); return say(c.steps[i].done ? 'Step done' : 'Step open again'); },

    /* proof and review */
    dispute(task, claim) { const x = S.proof ? S.proof : (S.proof = copy(F.proof)); const c = x[task].claims.find(k => k.id === claim); snap(); c.state = 'checking'; c.found = 'Checking again'; log(`Disputed: ${c.text}`); return say('Checking this claim again', { undo: true }); },
    prove(task) { S.proof = S.proof || copy(F.proof); S.tasks[task].proving = true; log(`Proof requested for ${task}`); return say('Another account is checking it'); },
    comment(task, at, text) { text = (text || '').trim(); if (!text) return no('Write a comment first'); S.comments.push({ task, at, text, when: clock(S.now) }); log(`Comment on ${task}: ${text}`); return say('Comment sent'); },

    /* settings */
    set(key, value, dev) {
      if (S.fail.refused) return no('This is set by your organisation');
      snap(); const r = G.rows.find(x => x.key === key); const d = dev || 'studio'; const off = dev && !S.devices[dev].online;
      if (key === 's1.on' && value === 'on' && !S.secrets.s1) { S.needKey = true; return no('Add a key for the small model first', { go: 'set/secrets' }); }
      if (r.scope === 'computer') S.perDevice[`${key}@${d}`] = value; else if (r.scope === 'both' && dev) S.perDevice[`${key}@${dev}`] = value; else S.settings[key] = value;
      if (off) { S.pending[`${key}@${dev}`] = true; log(`${r.label}: waits for ${name(dev)}`); return say(`Saved. Applies when ${name(dev)} reconnects`, { undo: true }); }
      log(`${r.label} changed`); return say('Saved', { undo: true });
    },
    applyScene(id) { if (S.fail.refused) return no('This is set by your organisation'); snap(); const c = F.scenes[id]; c.set.forEach(([k, v]) => (S.settings[k] = v)); S.deskScene = id; log(`${c.name}: ${c.set.length} settings changed`); return say(`${c.name} is on`, { undo: true }); },
    unset(key, dev) { snap(); delete S.perDevice[`${key}@${dev}`]; delete S.pending[`${key}@${dev}`]; return say('Same as your other computers', { undo: true }); },
    restorePage(page) { snap(); G.rows.filter(r => r.page === page).forEach(r => { S.settings[r.key] = r.value; Object.keys(S.perDevice).filter(k => k.startsWith(r.key + '@')).forEach(k => delete S.perDevice[k]); }); return say('Defaults restored', { undo: true }); },
    resolve(which) { const c = S.conflict; if (which === 'theirs') S.settings[c.key] = c.theirs; else S.settings[c.key] = c.mine; S.conflict = null; log('Conflict settled'); return say('Saved everywhere'); },
    setProject(id, key, value) { snap(); const p = S.projects[id]; if (key === 'deploy') p.grants.deploy = value === 'on'; else p[key] = value === 'on' ? true : value === 'off' ? false : value; if (key === 'autonomy') p.grants.merge = value === 'own'; log(`${p.name}: ${G.project.find(x => x.key === key).label} changed`); return say('Saved', { undo: true }); },
    setKey(act, combo) { snap(); const taken = Object.entries(window.RT.keyMap()).find(([k, v]) => k === combo && v !== act); if (taken) return no(`${combo} is taken`); S.keys[act] = combo; return say('Shortcut saved', { undo: true }); },
    resetKeys() { snap(); S.keys = {}; return say('Shortcuts restored', { undo: true }); },
    revokeGrant(id) { snap(); S.grants.find(g => g.id === id).on = false; return say('Ended. It asks next time', { undo: true }); },

    /* accounts */
    signin(id) { S.signin = { id, state: 'code', code: 'KITE-4821', vendor: S.accounts[id] ? S.accounts[id].vendor : id }; log(`Sign-in started: ${S.signin.vendor}`); return say('Enter the code in your browser'); },
    useAccount(vendor) { const f = Object.values(F.accounts).find(k => k.vendor === vendor); S.accounts[f.id] = Object.assign(copy(f), { holder: 'studio', how: 'Signed in on Studio', state: 'ok' }); if (S.first) S.first = 'project'; log(`Using ${vendor}`); return say(`Using ${vendor}`); },
    signinDone() { if (S.fail.expired || S.fail.offline) { S.signin.state = 'failed'; return no('The code ran out'); } const a = S.accounts[S.signin.id]; if (a) { Object.assign(a, { state: 'ok', how: 'Signed in on Studio', read: 'Just now', five: { used: 3, reset: '18:40' }, week: { used: 9, reset: 'Tue 09:00' } }); Object.values(S.cards).filter(c => c.kind === 'signin' && c.account === a.id && c.status === 'waiting').forEach(c => settle(c.id, 'Signed in')); } S.signin.state = 'done'; if (S.first) S.first = 'project'; log('Signed in'); return say('Signed in'); },
    signinCancel() { S.signin = null; return say('Cancelled. Nothing was saved'); },
    addAccount(vendor) { const id = vendor.toLowerCase() + '9'; S.accounts[id] = { id, vendor, name: 'New', holder: 'studio', how: 'Not signed in', state: 'expired', five: { used: null, reset: null }, week: { used: null, reset: null }, reserve: false, cap: 1, projects: 'all', read: 'Never', cli: '' }; return A.signin(id); },
    setAccount(id, key, value) { snap(); S.accounts[id][key] = value; log(`${S.accounts[id].vendor}: saved`); return say('Saved', { undo: true }); },
    refreshAccount(id) { if (S.fail.offline || !S.devices[S.accounts[id].holder].online) return no(`${name(S.accounts[id].holder)} did not answer. Showing the last reading`); S.accounts[id].read = 'Just now'; return say('Up to date'); },
    removeAccount(id) { snap(); delete S.accounts[id]; return say('Account removed from Orbist', { undo: true }); },

    /* devices */
    invite() { if (S.fail.offline) return no('You’re offline. A phone cannot join now'); S.invite = { state: 'open', left: 10, code: '7KD2-MOSS' }; return say('Code ready'); },
    revokeInvite() { S.invite = null; return say('The code no longer works'); },
    phoneJoin() { S.invite.state = 'used'; S.join = { id: 'j1', name: 'Travel phone', kind: 'phone', print: 'coral-stamp-19' }; return say('A phone wants to join'); },
    requestJoin() { S.join = { id: 'j1', name: 'Shed', kind: 'computer', print: 'cedar-violet-88', role: 'Worker' }; log('Shed wants to join'); return say('A computer wants to join'); },
    admit() { const j = S.join; S.devices.shed = { id: 'shed', name: j.name, kind: j.kind, icon: j.kind === 'phone' ? 'smartphone' : 'server', role: j.kind === 'phone' ? 'Phone' : 'Worker', online: true, seen: 'Now', slots: 1, load: 4, mem: [2, 16], battery: null, version: '0.9.4', print: j.print, accounts: [], preset: 'balanced', approves: true, addr: 'On your network' }; S.join = null; S.invite = null; if (S.cards.g1 && j.kind === 'phone' && S.cards.g1.status === 'waiting') { S.cards.g1.steps.forEach(s => (s.done = true)); settle('g1', 'Finished'); } log(`${j.name} joined`); return say(`${j.name} joined. It has no accounts yet`); },
    refuse() { const n = S.join.name; S.join = null; log(`${n} refused`); return say('Refused. It cannot connect'); },
    rename(id, text) { text = (text || '').trim(); if (!text) return no('Give it a name'); snap(); S.devices[id].name = text; return say('Renamed', { undo: true }); },
    removeDevice(id) { const n = name(id); delete S.devices[id]; log(`${n} removed`); return say(`${n} can no longer connect`); },
    checkDevice(id) { return S.devices[id].online ? say(`${name(id)} answered`) : no(`${name(id)} did not answer. Last seen ${S.devices[id].seen}`); },
    wake(id) { S.devices[id].online = true; S.devices[id].seen = 'Now'; S.devices[id].load = 8; S.devices[id].mem = [4, 16]; Object.keys(S.pending).filter(k => k.endsWith('@' + id)).forEach(k => delete S.pending[k]); log(`${name(id)} is back`); return say(`${name(id)} is back`); },
    takeOver() { if (!S.standby.ready) return no('Attic is missing the last 3 minutes. Wait until it catches up'); S.recovery = null; Object.values(S.devices).forEach(d => (d.role = d.role.replace('Home computer', 'Worker'))); S.devices.attic.role = 'Home computer'; S.devices.studio.role = 'Follows Attic'; log('Attic is now the home computer'); return say('Attic is now the home computer'); },

    /* cloud */
    cloudProvider(p) { snap(); S.cloud.provider = p; if (p !== 'local') S.cloud.last = clock(S.now); return say(p === 'local' ? 'Everything stays on your computers' : 'Saved', { undo: true }); },
    cloudSignin(who) { if (S.fail.offline) return no('You’re offline. Start on this computer and sign in later'); if (who === 'Google') return no('Google sign-in is not in this build'); S.cloud.who = who; S.cloud.last = clock(S.now); if (S.first) S.first = 'agent'; log(`Signed in with ${who}`); return say(`Signed in with ${who}`); },
    cloudSignout() { S.cloud.who = null; return say('Signed out. Your work stays here'); },
    syncNow() { if (S.fail.offline) return no('You’re offline. The last copy is from ' + (S.cloud.last || 'today')); S.cloud.last = clock(S.now); return say('Synced'); },
    saveKit() { S.cloud.kit = true; return say('Recovery kit saved'); },

    /* projects, automation, skills */
    addProject(folder) { folder = (folder || '').trim(); if (!folder) return no('Choose a folder'); if (/missing|nope/.test(folder)) return no('That folder does not exist on Studio'); const n = folder.split('/').filter(Boolean).pop(); const id = n.toLowerCase().replace(/[^a-z0-9]/g, ''); S.projects[id] = { id, name: n[0].toUpperCase() + n.slice(1), about: 'New project', key: n.slice(0, 3).toUpperCase(), folder, repos: [], hue: 'd', rigor: 'default', autonomy: 'app', delivery: 'pr', tools: false, cap: 'app', spec: false, proof: 'app', grants: { pr: false, check: true, review: true, merge: false, deploy: false }, spent: 0 }; S.nextTask[id] = 0; if (S.first) S.first = null; log(`Added ${S.projects[id].name}`); return say(`Added ${S.projects[id].name}`, { id }); },
    removeProject(id) { snap(); const n = S.projects[id].name; delete S.projects[id]; Object.values(S.tasks).filter(t => t.project === id).forEach(t => delete S.tasks[t.id]); Object.values(S.cards).filter(c => c.task && !S.tasks[c.task]).forEach(c => delete S.cards[c.id]); return say(`${n} removed. Its folder is untouched`, { undo: true }); },
    pauseAll() { S.pausedAll = !S.pausedAll; return say(S.pausedAll ? 'Automation paused' : 'Automation is on again'); },
    pauseRule(id) { const a = S.automations[id]; a.state = a.state === 'on' ? 'paused' : 'on'; return say(a.state === 'on' ? 'On again' : 'Paused'); },
    approveRule(id) { const a = S.automations[id]; a.approved = true; a.state = 'on'; log(`${a.name} approved`); return say('Approved. Next run: ' + a.next[0].toLowerCase()); },
    editRule(id, text) { text = (text || '').trim(); if (!text) return no('Describe what should happen'); snap(); const a = S.automations[id]; a.rule = text; a.approved = false; a.state = 'draft'; return say('Saved as a draft. Approve it to run', { undo: true }); },
    addRule(text) { text = (text || '').trim(); if (!text) return no('Describe what should happen'); S.automations.mine = { id: 'mine', name: text.slice(0, 32), rule: text, project: 'tide', when: 'Weekdays 09:00', next: ['Tomorrow 9:00', 'Thu 9:00', 'Fri 9:00'], state: 'draft', last: 'Never ran', approved: false }; return say('Draft saved. Approve it to run', { id: 'mine' }); },
    removeRule(id) { snap(); delete S.automations[id]; return say('Automation removed', { undo: true }); },
    toggleSkill(id) { snap(); const s = S.skills[id]; if (s.fixed) return no('Always on, so you can repair settings'); s.on = !s.on; return say(s.on ? 'On' : 'Off', { undo: true }); },
    addSkill(text) { text = (text || '').trim(); if (!text) return no('Name the skill'); S.skills.mine = { id: 'mine', name: text, from: 'Personal', about: 'Added by you', on: true }; return say('Skill added', { id: 'mine' }); },

    /* secrets and integrations */
    addSecret(n, value) { n = (n || '').trim(); if (S.vault === 'locked') return no('Unlock the vault first. Your text is still here'); if (!n || !value) return no('Enter a name and a value'); const id = n.toLowerCase(); S.secrets[id] = { id, name: n.toUpperCase(), on: 'studio', used: 'Not used yet', reads: 0, scope: 'Every project' }; if (S.needKey) { S.secrets.s1 = S.secrets[id]; S.needKey = false; } return say('Stored on Studio'); },
    removeSecret(id) { const n = S.secrets[id].name; delete S.secrets[id]; return say(`${n} removed`); },
    unlock() { S.vault = 'open'; return say('Vault open'); },
    exportReads() { S.exported = true; return say('Saved to Downloads. Names and times only'); },
    clearReads() { S.reads = []; return say('History cleared'); },
    checkIntegration(id) { const x = S.integrations[id]; if (x.state === 'failed') { x.checked = 'Just now'; return no('Still no answer. The program closed when it started'); } x.checked = 'Just now'; return say(`${x.name} answered`); },
    fixIntegration(id) { const x = S.integrations[id]; x.state = 'ok'; x.word = 'Connected'; x.checked = 'Just now'; return say(`${x.name} is back`); },
    connect(url) { url = (url || '').trim(); if (!/^(https:|\/|http:\/\/localhost)/.test(url)) return no('Use an https address or a program on this computer'); if (S.fail.offline) return no('You’re offline'); S.integrations.mine = { id: 'mine', name: url.replace(/^https?:\/\//, '').split('/')[0], icon: 'plug', state: 'ok', word: 'Connected', about: url, acts: [['Read', 'always'], ['Write', 'ask']], checked: 'Just now' }; return say('Connected', { id: 'mine' }); },
    setAct(id, i, value) { snap(); S.integrations[id].acts[i][1] = value; return say('Saved', { undo: true }); },
    removeIntegration(id) { snap(); const n = S.integrations[id].name; delete S.integrations[id]; return say(`${n} disconnected`, { undo: true }); },
    forget(id) { snap(); S.knowledge = S.knowledge.filter(k => k.id !== id); return say('Forgotten', { undo: true }); },

    /* voice */
    voiceStart() { if (S.fail.refused) { S.voice = { state: 'denied', model: S.voice.model }; return no('Orbist may not use the microphone'); } if (!S.voice.model) { S.voice.state = 'needs'; return no('The speech model is not installed'); } S.voice = { state: 'recording', model: true }; return say('Listening'); },
    voiceModel() { S.voice = { state: 'idle', model: true }; return say('Speech model installed'); },
    voiceDone() { if (S.scene === 'silent') { S.voice.state = 'silent'; return no('No speech was heard'); } S.voice = { state: 'idle', model: true }; return say('Check the text, then send', { text: 'Add a night mode to the tide chart' }); },
    voiceDrop() { S.voice = { state: 'idle', model: S.voice.model }; return say('Recording discarded'); },

    /* updates, data and recovery */
    updateNow() { S.update.state = 'loading'; return say('Downloading 0.9.5'); },
    updateLater() { S.update.state = 'none'; return say('Hidden until the next version'); },
    updateRestart() { S.update = { state: 'none', version: '0.9.5', installed: true }; bring(F.extra.w1, { title: 'Orbist 0.9.5 is installed' }); return say('Updated. Every task continued'); },
    updateCheck() { if (S.fail.offline) return no('You’re offline'); S.update.state = 'found'; return say('0.9.5 is available'); },
    reconcile(did) { S.recovery = null; const t = S.tasks['LED-08']; t.state = did ? 'landed' : 'working'; t.now = did ? 'Merged' : 'Pushing the branch'; log(did ? 'Push confirmed by you' : 'Push will run once'); return say(did ? 'Recorded. It will not push again' : 'It pushes once now'); },
    storeRetry() { S.recovery.tries = (S.recovery.tries || 0) + 1; if (S.recovery.tries >= 2) { S.recovery = null; return say('Your data opened. Work continues'); } return no('Still busy. Another Orbist is using the file'); },
    storeRestore() { S.recovery = null; log('Restored the copy from 14:05'); return say('Restored the copy from 14:05. The old file is kept'); },
    exportAll() { S.exported = true; return say('Saved to Downloads'); },
    resetAll() { load('empty'); return say('Orbist is empty. Your project folders are untouched'); },
    importPreview() { S.importing = true; return say('Nothing is copied yet'); },
    importRun() { S.importing = false; log('Settings imported'); return say('Imported 12 settings. Secrets were left out'); },

    /* first run */
    firstStart() { S.first = 'agent'; return say('Working on this computer'); },
    firstOther() { S.first = 'other'; return say('Compare the names on both computers'); },
    firstBack() { S.first = 'welcome'; return say(''); },
    firstSkipAgent() { S.first = 'project'; return say('Connect one later in Accounts'); },

    /* demo controls: nothing in a design calls these */
    undo() { if (!undo) return no('Nothing to undo'); const keep = S.log; S = undo; S.log = keep; undo = null; log('Undone'); return say('Undone'); },
    arrive(id) { bring(F.extra[id] || F.cards.find(c => c.id === id), {}); if (id === 't1') { S.accounts.claude1.five.used = 100; live().filter(t => t.agent === 'claude1').forEach(t => { t.state = 'waiting'; t.now = 'Waits for allowance'; }); } if (F.extra[id] && F.extra[id].kind === 'approval') { const t = S.tasks[F.extra[id].task]; t.state = 'asking'; t.now = 'Waiting for permission'; } return say(''); },
    advance(n) { for (let i = 0; i < n; i++) minute(); return say(''); },
    failure(k, on) { S.fail[k] = on; if (k === 'offline') { S.online = !on; log(on ? 'You went offline' : 'You are back online'); if (!on && S.queued.length) A.sendQueued(); } return say(''); },
  };

  const gate = id => { const c = card(id); if (!c) return no('This is gone'); if (c.status === 'expired') return no('Time ran out. Ask again first'); if (c.status === 'done') return no(`Already settled: ${c.outcome}`); if (S.fail.offline && ['approval', 'merge', 'deploy'].includes(c.kind)) return no('You’re offline. Nothing was sent'); return null; };
  const go = (c, now) => { const t = S.tasks[c.task]; if (!t) return; t.state = 'working'; t.now = c.kind === 'approval' ? (c.risk.includes('network') ? 'Updating staging' : now) : 'Building the day picker'; };
  const snap = () => { undo = copy({ ...S, schedule: [] }); undo.schedule = S.schedule; };
  const RANK = { approval: 0, deploy: 0, limit: 1, signin: 1, question: 2, merge: 3, error: 3, result: 4, guide: 5, note: 6, news: 6, unknown: 6 };
  const queue = () => Object.values(S.cards).filter(c => c.status === 'waiting' || c.status === 'expired').sort((a, b) => (RANK[a.kind] - RANK[b.kind]) || a.at - b.at || a.id.localeCompare(b.id));

  /* ---------- scenes ---------- */
  const only = (...ids) => Object.keys(S.cards).forEach(id => { if (!ids.includes(id)) delete S.cards[id]; });
  const scenes = {
    busy: ['A normal afternoon', () => { S.schedule.push({ at: S.now + 6, run: () => A.arrive('a3') }); }],
    calm: ['Nothing needs you', () => { S.talk = [{ who: 'mate', at: '14:18', text: 'All quiet. The wind chart is next to finish.', project: 'tide' }]; only('n1'); S.cards.n1.status = 'done'; ['FER-32', 'LED-08'].forEach(i => { S.tasks[i].state = 'working'; S.tasks[i].now = 'Building'; }); ['TID-12', 'FER-31'].forEach(i => { S.tasks[i].state = 'landed'; S.tasks[i].now = 'Merged'; }); S.tasks['LED-09'].state = 'working'; S.tasks['LED-09'].now = 'Running tests'; S.accounts.anti1.state = 'ok'; S.accounts.anti1.how = 'Signed in on Studio'; Object.assign(S.accounts.anti1, { five: { used: 5, reset: '17:10' }, week: { used: 8, reset: 'Tue 09:00' } }); Object.assign(S.automations.brief, { state: 'on', approved: true }); Object.assign(S.integrations.calendar, { state: 'ok', word: 'Connected' }); }],
    one: ['One request', () => { scenes.calm[1](); S.cards.a1 = Object.assign(copy(F.cards[0]), { status: 'waiting' }); S.tasks['LED-08'].state = 'asking'; S.tasks['LED-08'].now = 'Waiting for permission'; }],
    many: ['Everything at once', () => { ['a2', 'a3', 'a4', 'c1', 'm2', 'w1', 'k1'].forEach(k => { S.cards[k] = Object.assign(copy(F.extra[k]), { status: 'waiting' }); }); S.tasks['TID-15'].state = 'review'; S.tasks['TID-15'].now = 'Ready to merge'; S.tasks['TID-14'].state = 'asking'; S.tasks['TID-14'].now = 'Waiting for permission'; }],
    empty: ['No projects yet', () => { S.tasks = {}; S.cards = {}; S.projects = {}; S.talk = []; S.knowledge = []; S.history = [{ day: 'Today', items: [] }]; S.automations = {}; S.integrations = {}; S.secrets = {}; S.reads = []; S.usage.days = [0, 0, 0, 0, 0, 0, 0]; S.usage.today = { tokens: 0, cost: 0 }; S.usage.split = []; }],
    first: ['First start', () => { scenes.empty[1](); S.first = 'welcome'; S.accounts = {}; S.devices = { studio: S.devices.studio }; S.grants = []; }],
    away: ['Back after two hours', () => { S.away = { from: F.min(12, 10), to: S.now }; }],
    allowance: ['Allowance used up', () => { only('a1', 'q1'); S.tasks['LED-09'].state = 'working'; S.tasks['LED-09'].now = 'Running tests'; A.arrive('t1'); }],
    laptop: ['Laptop is offline', () => {}],
    conflict: ['Two computers disagree', () => { S.conflict = { key: 'files.keep', mine: '30', theirs: '7', from: 'Laptop' }; }],
    locked: ['Vault is locked', () => { S.vault = 'locked'; S.tasks['LED-08'].now = 'Waits for the vault'; }],
    join: ['A computer wants to join', () => { A.requestJoin(); }],
    invite: ['Phone code open', () => { A.invite(); }],
    cloud: ['Signed in to sync', () => { S.cloud = { who: 'GitHub', provider: 'managed', last: '14:19', kit: false, used: { devices: [3, 10], storage: [41, 100] } }; }],
    crashed: ['After a crash', () => { S.recovery = { kind: 'crash', saved: '14:16', tasks: ['TID-14', 'TID-15'] }; }],
    unsure: ['Unsure if a push happened', () => { S.recovery = { kind: 'effect', task: 'LED-08', what: 'Push rounding-fix' }; S.tasks['LED-08'].state = 'blocked'; S.tasks['LED-08'].now = 'Held until this is clear'; only('q1', 'm1'); }],
    store: ['Saved data will not open', () => { S.recovery = { kind: 'store', saved: '14:05' }; }],
    homeless: ['Home computer is gone', () => { S.recovery = { kind: 'home', lost: 'studio', standby: 'attic' }; S.devices.studio.online = false; S.devices.studio.seen = '6 min ago'; }],
    update: ['Update available', () => { S.update.state = 'found'; }],
    rollback: ['Update failed', () => { S.update.state = 'failed'; }],
    silent: ['Silent microphone', () => {}],
    novoice: ['No speech model', () => { S.voice.model = false; }],
    loading: ['Still loading', () => { S.loading = true; }],
    moving: ['Moving a task', () => { S.move = { task: 'TID-14', to: 'attic', step: 3 }; }],
    slowtask: ['A task near its time limit', () => { S.tasks['TID-14'].warn = 'Stops at 15:52, after 2 hours'; S.tasks['TID-14'].pct = 58; }],
  };

  const load = nameOf => { scene = scenes[nameOf] ? nameOf : 'busy'; S = fresh(); S.scene = scene; undo = null; scenes[scene][1](); S.log = []; S.notices = []; };

  const act = (nameOf, ...args) => {
    if (!A[nameOf]) throw new Error('No handler for ' + nameOf);
    const before = S.log.length; const r = A[nameOf](...args) || say('');
    r.changed = S.log.slice(before).map(l => l.text); listeners.forEach(f => f(nameOf, r)); return r;
  };
  const get = (key, dev) => { const r = G.rows.find(x => x.key === key); if (r.scope === 'computer') { const v = S.perDevice[`${key}@${dev || 'studio'}`]; return v === undefined ? S.settings[key] : v; } if (r.scope === 'both' && dev && S.perDevice[`${key}@${dev}`] !== undefined) return S.perDevice[`${key}@${dev}`]; return S.settings[key]; };
  const over = (key, dev) => S.perDevice[`${key}@${dev}`] !== undefined;

  window.MOCK = { get S() { return S; }, act, has: n => !!A[n], actions: Object.keys(A), get, over, queue, live, clock, load, scenes, name, canUndo: () => !!undo, on: f => listeners.push(f), get scene() { return scene; } };
  load('busy');
})();
