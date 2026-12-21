/* Turns mock state into plain facts and actions: what a card says, what a page lists, what each
   control does. It holds words and rules, never layout. Each design decides how to draw it.
   An action is { act, args, label, role, icon, confirm, why }. "why" replaces a control that cannot work. */
(function () {
  const M = window.MOCK, G = window.SETTINGS;
  const S = () => M.S;
  const a = (act, args, label, more) => Object.assign({ act, args, label, role: 'plain' }, more);
  const go = (to, label, more) => Object.assign({ go: to, label, role: 'plain' }, more);

  const STATE = { working: ['Working', 'live'], stopping: ['Stopping', 'live'], done: ['Finished', 'you'], review: ['Ready to merge', 'you'], asking: ['Needs you', 'you'], blocked: ['Waiting', 'wait'], waiting: ['Waiting', 'wait'], held: ['Backlog', 'wait'], failed: ['Failed', 'bad'], stopped: ['Stopped', 'wait'], landed: ['Merged', 'ok'] };
  const RISK = { reads: ['Reads only', 'plain', 'eye'], writes: ['Writes files', 'plain', 'file-text'], network: ['Uses the network', 'hot', 'globe'], secrets: ['Reads a secret', 'hot', 'key-round'] };
  const place = d => (!d ? '' : d === 'cloud' ? 'Claude cloud' : S().devices[d] ? S().devices[d].name : d);
  const vendor = id => (S().accounts[id] ? S().accounts[id].vendor : '');
  const dur = m => (m < 60 ? `${Math.max(0, Math.round(m))} min` : `${Math.floor(m / 60)} h ${Math.round(m % 60)} min`);
  const project = id => S().projects[id];

  const task = t => {
    const [word, tone] = STATE[t.state] || STATE.working; const cov = [];
    if (t.state === 'blocked') cov.push('work.blocked'); if (t.state === 'failed') cov.push('work.failed'); if (t.warn) cov.push('work.warn'); if (t.state === 'waiting') cov.push('work.allowance'); if (t.state === 'stopped') cov.push('stop.kept');
    const cardFor = Object.values(S().cards).find(c => c.task === t.id && ['waiting', 'aside', 'expired'].includes(c.status));
    const line = t.state === 'stopped' ? `Kept from ${t.saved}` : t.state === 'waiting' ? 'Waits for allowance' : t.warn || t.now;
    const acts = [];
    if (['working', 'asking'].includes(t.state)) acts.push(a('stop', [t.id], 'Stop', { icon: 'square', cov: 'stop.one' }));
    if (t.state === 'stopped') acts.push(a('resume', [t.id], 'Continue', { icon: 'play' }));
    if (t.state === 'failed') acts.push(a('retry', [t.id], 'Try again', { icon: 'rotate-ccw', cov: 'task.retry' }));
    if (t.state === 'held') acts.push(a('release', [t.id], 'Start', { icon: 'play', cov: 'board.release' }));
    return { id: t.id, raw: t, title: t.title, project: t.project, projectName: project(t.project)?.name || '', word, tone, line, who: vendor(t.agent), where: place(t.on), pct: t.pct, live: ['working', 'stopping'].includes(t.state), card: cardFor, acts, cov: cov.join(' '), since: t.started ? dur((t.ended || S().now) - t.started) : '', move: S().move && S().move.task === t.id && S().move.step < 6 ? S().move : null };
  };
  const tasks = filter => Object.values(S().tasks).filter(t => !filter || filter === 'all' || t.project === filter).map(task);

  const KIND = { approval: 'Permission', question: 'Question', merge: 'Merge', deploy: 'Release', result: 'Finished', error: 'Failed', signin: 'Sign-in', guide: 'Guide', note: 'Routine', news: 'What’s new', unknown: 'Unknown', limit: 'Allowance' };
  const card = c => {
    if (!c) return null; const t = c.task ? S().tasks[c.task] : null; const p = t ? project(t.project) : null; const dead = c.status === 'done';
    const o = { id: c.id, raw: c, kind: c.kind, word: KIND[c.kind], title: c.title, lead: c.lead, urgent: !!c.urgent, status: c.status, task: t ? task(t) : null, project: p, at: M.clock(c.at), age: dur(Math.max(0, S().now - c.at)), facts: [], acts: [], cov: `card.${{ merge: '-', deploy: '-', news: 'note' }[c.kind] || c.kind}`, risk: [], expires: c.expires && c.status === 'waiting' ? c.expires - S().now : null };
    if (c.kind === 'merge') o.cov = 'review.merge'; if (c.kind === 'deploy') o.cov = 'review.release';
    const later = a('aside', [c.id], 'Later', { icon: 'clock', cov: 'card.aside', key: 'l' });
    if (c.kind === 'approval') {
      o.command = c.command; o.unknown = !c.command; o.risk = c.risk.map(r => ({ word: RISK[r][0], tone: RISK[r][1], icon: RISK[r][2] })); if (!o.risk.length) o.risk = [{ word: 'Risk unknown', tone: 'hot', icon: 'triangle-exclamation-point' }];
      if (o.unknown) o.cov += ' card.unknown-command';
      o.effect = c.effect || 'The agent did not say what this does'; o.reach = c.reach; o.facts = [['Computer', place(c.on)], ['Folder', c.folder]]; o.who = vendor(c.who);
      if (c.status === 'expired') { o.cov += ' card.expired'; o.lead = 'Time ran out, so it was refused.'; o.acts = [a('askAgain', [c.id], 'Ask again', { role: 'main' }), a('done', [c.id], 'Leave it')]; }
      else { o.acts = [a('allow', [c.id], 'Allow once', { role: 'main', cov: 'card.allow', key: 'a' }), a('deny', [c.id], 'Deny', { role: 'no', cov: 'card.deny', key: 'd' })]; if (c.always) o.acts.splice(1, 0, a('always', [c.id], 'Always in this project', { cov: 'card.always' })); else o.noAlways = c.command ? 'Secrets and the network ask every time' : 'Without a command, it asks every time'; o.acts.push(later); }
    }
    if (c.kind === 'question') { o.options = c.options.map(x => Object.assign({}, x, { action: a('answer', [c.id, x.id], x.label, { cov: 'card.answer' }) })); o.own = true; o.acts = [later]; }
    if (c.kind === 'merge') {
      const nr = v => (v === null || v === undefined || v === '' ? null : v); const hold = c.hold && !S().waived[c.id];
      o.facts = [['Files', t.files, 'num'], ['Lines', `+${t.add} −${t.del}`], ['Checks', t.checks ? `${t.checks[0]} of ${t.checks[1]} passed` : null, 'review.checks'], ['Reviewed by', c.reviewer ? `${vendor(c.reviewer)}, another account` : null], ['Risk', nr(c.risk)], ['Into', `${c.target} at ${c.rev}`]].map(f => [f[0], f[1] === null || f[1] === undefined ? 'Not reported' : f[1], f[1] === null || f[1] === undefined ? 'review.missing' : f[2]]);
      if (hold) { o.hold = c.hold; o.acts = [a('waive', [c.id], 'Merge without it', { cov: 'review.waive', confirm: { title: 'Merge without a second review?', text: 'The record will say this was your choice.', label: 'Merge' } })]; } else o.acts = [a('merge', [c.id], 'Merge', { role: 'main', icon: 'git-merge', cov: 'review.merge-do', key: 'a' })];
      o.back = true; o.acts.push(later); o.images = c.images; o.review = `review/${t.id}`;
    }
    if (c.kind === 'deploy') { o.facts = [['Version', c.rev], ['Goes to', c.target], ['Checks', `${t.checks[0]} of ${t.checks[1]} passed`]]; o.reach = c.reach; o.acts = [a('deploy', [c.id], 'Release', { role: 'main', icon: 'upload', key: 'a' }), later]; }
    if (c.kind === 'result') { o.facts = [['Checks', t.checks ? `${t.checks[0]} of ${t.checks[1]} passed` : 'Not reported', 'review.checks'], ['Files', t.files], ['Lines', `+${t.add} −${t.del}`]]; o.images = c.images; o.review = `review/${t.id}`; o.back = true; o.acts = [a('accept', [c.id], 'Accept', { role: 'main', icon: 'check', cov: 'card.accept', key: 'a' }), later]; }
    if (c.kind === 'error') { o.facts = [['Checks', t.checks ? `${t.checks[0]} of ${t.checks[1]} passed` : 'Not reported'], ['Safe up to', c.saved]]; o.back = true; o.acts = [a('retry', [c.task], 'Try again', { role: 'main', icon: 'rotate-ccw', key: 'a' }), later]; }
    if (c.kind === 'signin') o.acts = [a('signin', [c.account], 'Sign in', { role: 'main', key: 'a' }), later];
    if (c.kind === 'limit') { o.cov = 'card.limit'; const n = Object.values(S().tasks).filter(q => q.state === 'waiting').length; o.lead = `${n === 1 ? '1 task waits' : `${n} tasks wait`}. It resets at 16:05.`; o.acts = [a('switchAccount', [c.id], `Use ${vendor(c.other)}`, { role: 'main', cov: 'acct.switch', key: 'a' }), a('waitReset', [c.id], 'Wait until 16:05')]; o.facts = [['Claude', '100% used, resets 16:05'], [vendor(c.other), `${S().accounts[c.other].five.used}% used, resets ${S().accounts[c.other].five.reset}`]]; }
    if (c.kind === 'guide') { o.steps = c.steps.map((s, i) => Object.assign({}, s, { action: i === 1 ? a('invite', [], s.label, { then: 'set/devices/phone' }) : a('guideStep', [c.id, i], s.label) })); o.acts = [a('invite', [], 'Show the code', { role: 'main', then: 'set/devices/phone', key: 'a' }), a('done', [c.id], 'Not now')]; }
    if (['note', 'news', 'unknown'].includes(c.kind)) { o.items = c.items; o.acts = [a('done', [c.id], 'Clear', { role: 'main', icon: 'check', key: 'a' })]; if (c.kind === 'unknown') o.acts.unshift(a('updateCheck', [], 'Check for updates', { then: 'set/updates' })); }
    if (dead) { o.acts = []; o.outcome = c.outcome; }
    return o;
  };
  const queue = filter => M.queue().map(card).filter(c => !filter || filter === 'all' || (c.project && c.project.id === filter) || !c.project);
  const aside = () => Object.values(S().cards).filter(c => c.status === 'aside').map(card);
  const routine = list => list.filter(c => ['note', 'news', 'result', 'unknown'].includes(c.kind) && c.status === 'waiting').map(c => c.id);

  const status = () => { const w = M.live().length, n = M.queue().filter(c => !['note', 'news', 'guide', 'unknown'].includes(c.kind)).length; return { working: w, need: n, workWord: w === 1 ? '1 task working' : `${w} tasks working`, needWord: n === 0 ? 'Nothing needs you' : n === 1 ? '1 needs you' : `${n} need you` }; };

  /* ---------- settings and pages ---------- */
  const setting = (key, dev) => {
    const r = G.rows.find(x => x.key === key); const value = M.get(key, dev); const exc = r.scope === 'both' ? Object.keys(S().perDevice).filter(k => k.startsWith(key + '@')).map(k => k.split('@')[1]).filter(d => S().devices[d]) : [];
    const word = r.type === 'number' ? String(value) : (r.options.find(o => o[0] === String(value)) || ['', String(value)])[1]; const cov = [];
    if (r.why) cov.push('set.locked'); if (r.scope === 'shared') cov.push('set.shared'); if (r.scope === 'computer') cov.push('set.computer'); if (exc.length) cov.push('set.override'); if (dev && S().pending[`${key}@${dev}`]) cov.push('set.pending');
    if (key === 'quiet.hours') cov.push('note.quiet');
    return Object.assign({}, r, { value, word, exceptions: exc, dev, own: !!(dev && M.over(key, dev)), pending: !!(dev && S().pending[`${key}@${dev}`]), changed: String(value) !== String(r.value) && r.scope !== 'computer', cov: cov.join(' '), where: r.scope === 'shared' ? 'All computers' : r.scope === 'computer' ? place(dev || 'studio') : exc.length ? `All but ${exc.map(place).join(', ')}` : 'All computers' });
  };
  const rowsFor = page => G.rows.filter(r => r.page === page && r.page !== '-');
  const reading = (w, label) => (w.used === null ? { pct: null, label, text: 'Not known', reset: null, cov: 'acct.unknown' } : { pct: w.used, label, text: `${w.used}% used`, reset: w.reset === 'Unknown' ? 'Reset time not known' : `Resets ${w.reset}` });

  const item = {
    account(x) {
      const on = x.state === 'ok'; const meters = x.spend ? [{ pct: Math.round(x.spend.used / x.spend.cap * 100), label: 'Month', text: `$${x.spend.used.toFixed(2)} of $${x.spend.cap}`, reset: null }] : x.state === 'expired' ? [] : [reading(x.five, '5 hours'), reading(x.week, 'Week')];
      const cov = x.state === 'expired' ? 'acct.unknown' : x.state === 'stale' ? 'acct.stale' : ''; const acts = [];
      if (x.state === 'expired') acts.push(a('signin', [x.id], 'Sign in', { role: 'main' })); else acts.push(a('refreshAccount', [x.id], 'Check now', { icon: 'refresh-cw' }));
      acts.push(a('setAccount', [x.id, 'reserve', !x.reserve], x.reserve ? 'Let tasks use it' : 'Keep for me', { cov: 'acct.reserve' }));
      return { id: x.id, title: `${x.vendor} · ${x.name}`, sub: x.state === 'stale' ? `Read ${x.read}. ${place(x.holder)} is offline` : x.how, word: x.state === 'expired' ? 'Signed out' : x.state === 'stale' ? 'Old reading' : x.reserve ? 'Kept for you' : 'Ready', tone: x.state === 'expired' ? 'you' : x.state === 'stale' ? 'wait' : 'ok', meters, note: x.state === 'expired' ? 'Allowance not known' : null, acts, extra: [a('removeAccount', [x.id], 'Remove', { icon: 'trash', role: 'no', confirm: { title: `Remove ${x.vendor}?`, text: 'Orbist signs out. The account itself stays.', label: 'Remove' } })], cov, icon: 'users', facts: [['Signed in on', place(x.holder)], ['Tasks at once', x.cap], ['Used for', x.projects === 'all' ? 'Every project' : project(x.projects)?.name || 'One project'], ['Version', x.cli || 'Not known']] };
    },
    device(d) {
      const n = Object.values(S().tasks).filter(t => t.on === d.id && ['working', 'asking'].includes(t.state)).length; const paused = M.get('limit.preset', d.id) === 'paused';
      return { id: d.id, title: d.name, sub: d.kind === 'phone' ? (d.approves ? 'May answer requests' : 'Read only') : `${d.role}${d.battery ? `, battery ${d.battery}%` : ''}`, word: !d.online ? `Offline, seen ${d.seen}` : paused ? 'No new work' : d.kind === 'phone' ? `Seen ${d.seen.toLowerCase()}` : n ? `${n} running` : 'Ready', tone: !d.online ? 'wait' : 'ok', icon: d.icon, go: `set/devices/${d.id}`, acts: d.kind === 'phone' ? [] : [a('set', ['limit.preset', paused ? 'balanced' : 'paused', d.id], paused ? 'Give it work' : 'No new work', { cov: 'dev.pause' })], cov: d.online ? '' : 'dev.offline', meters: d.load === null || d.load === undefined ? [] : [{ pct: d.load, label: 'Processor', text: `${d.load}%`, reset: null }, { pct: Math.round(d.mem[0] / d.mem[1] * 100), label: 'Memory', text: `${d.mem[0]} of ${d.mem[1]} GB`, reset: null }] };
    },
    project(p) { const n = Object.values(S().tasks).filter(t => t.project === p.id); return { id: p.id, title: p.name, sub: p.about, word: `${n.filter(t => t.state === 'working').length} working`, tone: 'ok', icon: 'folder', go: `set/projects/${p.id}`, acts: [] }; },
    rule(x) { return { id: x.id, title: x.name, sub: x.rule, word: S().pausedAll ? 'All paused' : x.state === 'draft' ? 'Draft, not running' : x.state === 'paused' ? 'Paused' : x.next[0] ? `Next ${x.next[0]}` : x.when, tone: x.state === 'draft' ? 'you' : x.state === 'on' && !S().pausedAll ? 'ok' : 'wait', icon: 'calendar-clock', go: `set/automation/${x.id}`, acts: x.state === 'draft' ? [a('approveRule', [x.id], 'Approve', { role: 'main', cov: 'auto.approve' })] : [a('pauseRule', [x.id], x.state === 'on' ? 'Pause' : 'Turn on')], extra: [a('removeRule', [x.id], 'Remove', { icon: 'trash', role: 'no' })] }; },
    skill(x) { return { id: x.id, title: x.name, sub: x.wins || x.about, word: x.from, tone: x.on ? 'ok' : 'wait', icon: 'book-open', on: x.on, toggle: x.fixed ? null : a('toggleSkill', [x.id], x.name, { cov: 'skill.toggle' }), why: x.fixed ? 'Always on, so you can repair settings' : null, acts: [], cov: x.fixed ? 'skill.fixed' : '' }; },
    secret(x) { return { id: x.id, title: x.name, sub: `Used ${x.used[0].toLowerCase()}${x.used.slice(1)}`, word: place(x.on), tone: 'ok', icon: 'key-round', acts: [a('removeSecret', [x.id], 'Remove', { icon: 'trash', role: 'no', confirm: { title: `Remove ${x.name}?`, text: `${x.scope} can no longer use it. This cannot be undone.`, label: 'Remove' } })], facts: [['For', x.scope]] }; },
    integration(x) { return { id: x.id, title: x.name, sub: x.state === 'failed' ? x.why : x.about, word: x.word, tone: x.state === 'ok' ? 'ok' : 'bad', icon: x.icon, cov: x.state === 'failed' ? 'int.failed' : '', acts: x.state === 'failed' ? [a('fixIntegration', [x.id], 'Restart it', { role: 'main' }), a('checkIntegration', [x.id], 'Check now')] : [a('checkIntegration', [x.id], 'Check now')], perms: x.acts.map((p, i) => ({ label: p[0], value: p[1], act: v => a('setAct', [x.id, i, v], v === 'ask' ? 'Ask' : 'Always', { cov: 'int.ask' }) })), extra: [a('removeIntegration', [x.id], 'Disconnect', { icon: 'trash', role: 'no' })], checked: `Checked ${x.checked[0].toLowerCase()}${x.checked.slice(1)}` }; },
    memory(k) { return { id: k.id, title: k.title, sub: k.body, word: k.from, tone: 'ok', icon: 'book-open', meta: `${project(k.project)?.name || ''}, used ${k.used}×`, acts: [a('forget', [k.id], 'Forget', { cov: 'know.forget' })] }; },
  };

  const page = (key, dev) => {
    dev = dev || 'studio'; const meta = G.pages.find(p => p.key === key); const rows = rowsFor(key); const B = [];
    const shared = rows.filter(r => r.scope !== 'computer').map(r => setting(r.key)); const own = rows.filter(r => r.scope !== 'shared').map(r => setting(r.key, dev));
    const list = (title, items, more) => B.push(Object.assign({ k: 'list', title, items }, more)); const O = Object.values;
    if (key === 'accounts') { list('Your accounts', O(S().accounts).map(item.account), { cov: 'acct.list', empty: 'No agent account yet' }); B.push({ k: 'acts', title: 'Add another', acts: ['Claude', 'Codex', 'Antigravity'].map(v => a('addAccount', [v], v, { icon: 'plus', cov: 'acct.add' })) }); }
    if (key === 'usage') B.push({ k: 'usage', cov: 'set.usage' });
    if (key === 'projects') { list('Your projects', O(S().projects).map(item.project), { cov: 'proj.list', empty: 'No projects yet' }); B.push({ k: 'form', id: 'addProject', title: 'Add a project', act: 'addProject', fields: [{ id: 'folder', label: 'Folder', ph: '~/work/…' }], submit: 'Add project', cov: 'proj.add' }); }
    if (key === 'automation') { list('Automations', O(S().automations).map(item.rule), { cov: 'auto.list', empty: 'Nothing runs by itself yet' }); if (O(S().automations).length) B.push({ k: 'acts', title: 'All automations', acts: [a('pauseAll', [], S().pausedAll ? 'Turn all on' : 'Pause all', { icon: S().pausedAll ? 'play' : 'pause', cov: 'auto.pause' })] }); B.push({ k: 'form', id: 'addRule', title: 'New automation', act: 'addRule', fields: [{ id: 'rule', label: 'What should happen, and when', ph: 'Every weekday at 09:00, …' }], submit: 'Save draft', cov: 'auto.add' }); }
    if (key === 'skills') { list('Skills', O(S().skills).map(item.skill), { cov: 'skill.list' }); B.push({ k: 'form', id: 'addSkill', title: 'Add a skill', act: 'addSkill', fields: [{ id: 'skill', label: 'Name or folder', ph: 'Write release notes' }], submit: 'Add skill' }); }
    if (key === 'devices') { list('Computers and phones', O(S().devices).map(item.device), { cov: 'dev.list' }); B.push({ k: 'acts', title: 'Add a device', acts: [a('invite', [], 'Add a phone', { icon: 'smartphone', then: 'set/devices/phone' }), a('requestJoin', [], 'Add a computer', { icon: 'monitor', then: 'set/devices/join' })] }); }
    if (key === 'cloud') {
      const c = S().cloud; const names = { local: 'Only my computers', managed: 'Orbist', cloudflare: 'My Cloudflare account', docker: 'My own server' };
      B.push({ k: 'choice', title: 'Where the encrypted copy lives', cov: c.who ? '' : 'cloud.local', value: c.provider, options: Object.entries(names).map(([v, l]) => ({ value: v, label: l, action: a('cloudProvider', [v], l) })) });
      if (c.who) { B.push({ k: 'facts', cov: 'cloud.on', title: `Signed in with ${c.who}`, facts: [['Last sync', c.last], ['Devices', c.used ? `${c.used.devices[0]} of ${c.used.devices[1]}` : `${O(S().devices).length} of 10`], ['Storage', c.used ? `${c.used.storage[0]} of ${c.used.storage[1]} MB` : '2 of 100 MB'], ['Recovery kit', c.kit ? 'Saved' : 'Not saved']], acts: [a('syncNow', [], 'Sync now', { icon: 'refresh-cw' }), a('saveKit', [], 'Save recovery kit', { icon: 'download', cov: 'cloud.kit' }), a('cloudSignout', [], 'Sign out')] }); }
      else B.push({ k: 'acts', title: 'Find your work on a new computer', acts: [a('cloudSignin', ['GitHub'], 'Continue with GitHub', { cov: 'cloud.signin' }), { why: 'Google sign-in is not in this build', label: 'Google' }] });
    }
    if (key === 'integrations') { list('Connected tools', O(S().integrations).map(item.integration), { cov: 'int.list', empty: 'Nothing connected yet' }); B.push({ k: 'form', id: 'connect', title: 'Connect a tool', act: 'connect', fields: [{ id: 'url', label: 'Address or program', ph: 'https://' }], submit: 'Connect', cov: 'int.connect' }); }
    if (key === 'secrets') {
      if (S().vault === 'locked') B.push({ k: 'notice', tone: 'you', cov: 'sec.locked', text: 'The vault on Studio is locked. Tasks that need a secret wait.', acts: [a('unlock', [], 'Unlock', { role: 'main', icon: 'key-round' })] });
      list('Stored secrets', O(S().secrets).map(item.secret), { cov: 'sec.list', empty: 'No secrets stored' });
      B.push({ k: 'form', id: 'addSecret', title: 'Store a secret', act: 'addSecret', fields: [{ id: 'name', label: 'Name', ph: 'MAP_KEY' }, { id: 'value', label: 'Value', ph: '', secret: true }], submit: 'Store', note: 'Stays on Studio. No agent sees it', cov: 'sec.add' });
      B.push({ k: 'table', title: 'Last 14 days of reads', cov: 'sec.reads', head: ['When', 'Secret', 'Task', 'For'], rows: S().reads, empty: 'Nothing was read', acts: [a('exportReads', [], 'Save as file', { icon: 'download' }), a('clearReads', [], 'Clear', { confirm: { title: 'Clear this history?', text: 'You cannot get it back.', label: 'Clear' } })] });
    }
    if (key === 'permissions') { B.push({ k: 'grants', title: 'Always allowed', cov: 'set.revoke', items: S().grants.map(g => ({ title: g.what, sub: g.where, on: g.on, act: a('revokeGrant', [g.id], 'End', { cov: 'set.revoke' }) })), empty: 'Nothing. Each request asks' }); }
    if (key === 'keyboard') B.push({ k: 'keys', title: 'Shortcuts', cov: 'set.keyboard' });
    if (key === 'layout') B.push({ k: 'layout', title: 'Your layout', cov: 'set.layout' });
    if (key === 'updates') { const u = S().update; B.push({ k: 'notice', tone: u.state === 'failed' ? 'bad' : u.state === 'none' ? 'ok' : 'you', cov: u.state === 'failed' ? 'rec.rollback' : u.state === 'none' ? '' : 'rec.update', text: { none: u.installed ? 'Orbist 0.9.5 is installed' : 'Orbist 0.9.4 is the version you have', found: 'Orbist 0.9.5 is ready to install', loading: 'Downloading 0.9.5', ready: 'Restart to use 0.9.5. Tasks continue', failed: '0.9.5 did not start, so 0.9.4 is back. No task was lost' }[u.state], acts: { none: [a('updateCheck', [], 'Check now')], found: [a('updateNow', [], 'Update now', { role: 'main' }), a('updateLater', [], 'Later')], loading: [], ready: [a('updateRestart', [], 'Restart', { role: 'main', cov: 'rec.updated' })], failed: [a('updateLater', [], 'Skip this version', { role: 'main' }), a('updateNow', [], 'Try again')] }[u.state] }); }
    if (key === 'reset') {
      B.push({ k: 'acts', title: 'Take your data', cov: 'set.reset', acts: [a('exportAll', [], 'Export everything', { icon: 'download' }), a('importPreview', [], 'Import settings', { icon: 'upload' })] });
      if (S().importing) B.push({ k: 'notice', tone: 'you', text: '12 settings, 3 skills. 2 files may hold secrets and are left out.', acts: [a('importRun', [], 'Import', { role: 'main' })] });
      B.push({ k: 'acts', title: 'Start over', acts: [a('resetAll', [], 'Delete all Orbist data', { icon: 'trash', role: 'no', confirm: { title: 'Delete all Orbist data?', text: 'Tasks, settings and history go. Project folders stay.', label: 'Delete everything' }, then: '/' })] });
    }
    if (shared.length) B.push({ k: 'set', scope: 'shared', title: 'All computers', rows: shared, cov: `set.${key}` });
    if (own.length) B.push({ k: 'set', scope: 'computer', title: `On ${place(dev)}`, dev, rows: own, cov: `set.${key}` });
    const c = S().conflict; if (c && rows.some(r => r.key === c.key)) { const r = G.rows.find(x => x.key === c.key); const w = v => r.options.find(o => o[0] === v)[1]; B.unshift({ k: 'notice', tone: 'you', cov: 'set.conflict', text: `${r.label}: you chose “${w(c.mine)}”, ${c.from} chose “${w(c.theirs)}”`, acts: [a('resolve', ['mine'], `Keep ${w(c.mine)}`, { role: 'main' }), a('resolve', ['theirs'], `Use ${w(c.theirs)}`)] }); }
    return { key, title: meta.title, group: meta.group, icon: meta.icon, blocks: B, dev, restorable: rows.length > 0, perDevice: own.length > 0 };
  };

  const detail = (key, id) => {
    const B = []; const D = S().devices[id];
    if (key === 'devices' && id === 'phone') { const v = S().invite; return { title: 'Add a phone', blocks: [v ? { k: 'invite', cov: v.state === 'open' ? 'dev.phone' : v.state === 'ended' ? 'dev.phone-ended' : 'dev.phone', invite: v, acts: v.state === 'open' ? [a('phoneJoin', [], 'Pretend the phone scans it', { demo: true, then: 'set/devices/join' }), a('revokeInvite', [], 'Cancel the code')] : [a('invite', [], 'New code', { role: 'main' })] } : { k: 'notice', tone: 'ok', text: 'A phone reads and answers. It never runs tasks.', acts: [a('invite', [], 'Show a code', { role: 'main', icon: 'qr-code' })] }] }; }
    if (key === 'devices' && id === 'join') { const j = S().join; return { title: j ? `${j.name} wants to join` : 'Add a computer', blocks: [j ? { k: 'join', cov: 'dev.join', join: j, acts: [a('admit', [], 'Names match, let it join', { role: 'main', cov: 'dev.admit', then: 'set/devices' }), a('refuse', [], 'Refuse', { role: 'no', cov: 'dev.refuse', then: 'set/devices' })] } : { k: 'notice', tone: 'ok', text: 'Nothing is asking to join. Install Orbist on the other computer first.', acts: [] }] }; }
    if (key === 'devices' && D) {
      const t = tasks().filter(x => x.raw.on === id && x.live); const i = item.device(D);
      B.push({ k: 'facts', title: i.word, cov: 'dev.detail' + (D.online ? '' : ' dev.offline'), meters: i.meters, facts: [['Role', D.role], ['Address', D.addr], ['Version', D.version], ['Name to compare', D.print]], acts: [a('checkDevice', [id], 'Check now', { icon: 'refresh-cw' })].concat(!D.online && D.kind === 'computer' ? [] : []) });
      if (D.kind === 'computer') { if (t.length) B.push({ k: 'tasks', title: 'Running here', tasks: t }); B.push({ k: 'set', scope: 'computer', title: `On ${D.name}`, dev: id, rows: G.rows.filter(r => r.page === 'limits' && r.scope === 'computer').map(r => setting(r.key, id)).concat(G.rows.filter(r => r.scope === 'both').map(r => setting(r.key, id))) }); }
      B.push({ k: 'form', id: 'rename-' + id, title: 'Name', act: 'rename', pre: [id], fields: [{ id: 'name', label: 'Name', ph: D.name }], submit: 'Rename' });
      if (D.id !== 'studio') B.push({ k: 'acts', title: 'Leave', acts: [a('removeDevice', [id], `Remove ${D.name}`, { icon: 'trash', role: 'no', cov: 'dev.remove', then: 'set/devices', confirm: { title: `Remove ${D.name}?`, text: 'It can no longer connect. Its files stay on it.', label: 'Remove' } })] });
      return { title: D.name, blocks: B };
    }
    if (key === 'projects' && project(id)) {
      const p = project(id); const val = r => (r.key === 'deploy' ? (p.grants.deploy ? 'on' : 'off') : typeof p[r.key] === 'boolean' ? (p[r.key] ? 'on' : 'off') : p[r.key]);
      B.push({ k: 'project', cov: 'proj.detail', project: p, rows: G.project.map(r => Object.assign({}, r, { value: val(r), word: r.options.find(o => o[0] === val(r))[1], project: id, scope: 'shared', where: p.name, exceptions: [], cov: r.key === 'autonomy' ? 'proj.autonomy' : '' })) });
      B.push({ k: 'facts', title: 'Folder', facts: [['Folder', p.folder], ['Repositories', p.repos.join(', ') || 'None yet'], ['Task names', `${p.key}-1, ${p.key}-2`], ['Spent this month', `$${p.spent.toFixed(2)}`]], acts: [] });
      B.push({ k: 'acts', title: 'Leave', acts: [a('removeProject', [id], `Remove ${p.name}`, { icon: 'trash', role: 'no', cov: 'proj.remove', then: 'set/projects', confirm: { title: `Remove ${p.name}?`, text: 'Its tasks go. The folder stays.', label: 'Remove' } })] });
      return { title: p.name, blocks: B };
    }
    if (key === 'automation' && S().automations[id]) {
      const x = S().automations[id]; const i = item.rule(x);
      B.push({ k: 'notice', tone: x.approved ? 'ok' : 'you', text: x.rule, quote: true, acts: i.acts }); B.push({ k: 'facts', title: 'Runs', facts: [['Next', x.next.join(', ') || x.when], ['Last', x.last], ['Project', x.project === 'all' ? 'Every project' : project(x.project)?.name || '']], acts: [] });
      if (x.inbox) B.push({ k: 'table', title: 'Came in', cov: 'auto.inbox', head: ['Issue', 'Result'], rows: x.inbox, acts: [] });
      B.push({ k: 'form', id: 'editRule-' + id, title: 'Change the rule', act: 'editRule', pre: [id], fields: [{ id: 'rule', label: 'Rule', ph: x.rule }], submit: 'Save draft', note: 'A change needs your approval again' });
      return { title: x.name, blocks: B };
    }
    return null;
  };

  const search = q => {
    q = (q || '').trim().toLowerCase(); const out = []; const hit = s => s.toLowerCase().includes(q);
    const push = (group, title, sub, x) => out.push(Object.assign({ group, title, sub }, x));
    if (!q) { push('Commands', 'Stop everything', 'Work so far is kept', { icon: 'square', ui: 'stopAll' }); push('Commands', 'Write a task', '', { icon: 'pencil', ui: 'compose' }); queue().slice(0, 3).forEach(c => push('Needs you', c.title, c.task ? c.task.title : c.word, { icon: 'hand', go: `card/${c.id}` })); return out; }
    queue().filter(c => hit(c.title)).forEach(c => push('Needs you', c.title, c.task ? c.task.title : c.word, { icon: 'hand', go: `card/${c.id}` }));
    tasks().filter(t => hit(t.title) || hit(t.id)).forEach(t => push('Tasks', t.title, `${t.projectName}, ${t.word.toLowerCase()}`, { icon: 'list', go: `task/${t.id}` }));
    Object.values(S().projects).filter(p => hit(p.name)).forEach(p => push('Projects', p.name, p.about, { icon: 'folder', go: `set/projects/${p.id}` }));
    G.pages.filter(p => hit(p.title) || p.words.split(' ').some(w => w.startsWith(q))).forEach(p => push('Settings', p.title, p.group, { icon: p.icon, go: `set/${p.key}` }));
    G.rows.filter(r => hit(r.label) || (r.hint && hit(r.hint))).forEach(r => { const s = setting(r.key); push('Settings', r.label, `${s.word}, ${s.where}`, { icon: 'settings', go: `set/${r.page}`, focus: r.key }); });
    [['Stop everything', 'square', 'stopAll'], ['Write a task', 'pencil', 'compose'], ['Add a phone', 'smartphone', 'phone'], ['Keyboard shortcuts', 'keyboard', 'help']].filter(x => hit(x[0])).forEach(x => push('Commands', x[0], '', { icon: x[1], ui: x[2] }));
    S().knowledge.filter(k => hit(k.title)).forEach(k => push('Remembered', k.title, k.from, { icon: 'book-open', go: 'know' }));
    return out;
  };

  const recovery = () => {
    const r = S().recovery; if (!r) return null;
    if (r.kind === 'crash') return { kind: 'crash', cov: 'rec.crash', tone: 'ok', title: 'Orbist restarted. Work continued', text: `2 tasks picked up from ${r.saved}. Nothing ran twice.`, acts: [{ ui: 'clearRecovery', label: 'Fine', role: 'main' }] };
    if (r.kind === 'effect') return { kind: 'effect', cov: 'rec.unsure', tone: 'you', title: 'Did this push happen?', text: 'The connection dropped while pushing rounding-fix. Orbist will not guess.', facts: [['Look for', 'branch rounding-fix on ledger-api'], ['Until then', 'LED-08 waits']], acts: [a('reconcile', [true], 'Yes, it is there', { role: 'main' }), a('reconcile', [false], 'No, push it once')] };
    if (r.kind === 'store') return { kind: 'store', cov: 'rec.store', tone: 'bad', full: true, title: 'Your saved data did not open', text: 'Nothing is lost and nothing is running. The file is untouched.', facts: [['Reason', 'Another Orbist is using it'], ['Last good copy', `Today ${r.saved}`]], acts: [a('storeRetry', [], 'Try again', { role: 'main' }), a('storeRestore', [], `Use the copy from ${r.saved}`, { confirm: { title: `Use the copy from ${r.saved}?`, text: 'Changes after that are kept in a separate file.', label: 'Use the copy' } })] };
    if (r.kind === 'home') return { kind: 'home', cov: 'rec.home', tone: 'bad', title: 'Studio stopped answering 6 minutes ago', text: S().standby.ready ? 'Attic has everything up to 14:16 and can take over.' : 'Attic is still catching up.', facts: [['Attic is behind by', S().standby.lag], ['When Studio returns', 'It follows Attic']], acts: [a('takeOver', [], 'Let Attic take over', { role: 'main', cov: 'rec.takeover', confirm: { title: 'Let Attic take over?', text: 'Studio may not run tasks again until it follows Attic.', label: 'Take over' } }), { ui: 'clearRecovery', label: 'Wait for Studio' }] };
    return null;
  };

  const first = () => {
    const f = S().first; if (!f) return null;
    if (f === 'welcome') return { step: 'welcome', cov: 'first.welcome', title: 'Give work to agents. Review what comes back', text: 'Works on this computer. Nothing leaves it.', main: a('firstStart', [], 'Start on this computer', { role: 'main' }), more: [a('cloudSignin', ['GitHub'], 'Continue with GitHub'), { why: 'Not in this build', label: 'Google', cov: 'first.signin-off' }, a('firstOther', [], 'Join another computer')] };
    if (f === 'agent') return { step: 'agent', cov: 'first.agent', title: 'Who does the work?', text: 'Found on this computer:', choices: [['Claude', 'Signed in already'], ['Codex', 'Signed in already'], ['Antigravity', 'Not signed in']].map(([v, s]) => ({ title: v, sub: s, action: s === 'Signed in already' ? a('useAccount', [v], `Use ${v}`) : a('addAccount', [v], `Sign in to ${v}`) })), more: [a('firstSkipAgent', [], 'Skip for now')] };
    if (f === 'other') return { step: 'other', cov: 'first.other', title: 'Compare the names', text: 'On your other computer, open Devices. Allow this one if the name is the same.', print: 'moss-lantern-42', more: [a('firstBack', [], 'Back')] };
    if (f === 'project') return { step: 'project', cov: 'first.project', title: 'What do you work on?', text: 'Orbist works in copies. Your folder stays as it is.', form: { id: 'addProject', act: 'addProject', fields: [{ id: 'folder', label: 'Folder', ph: '~/work/…' }], submit: 'Add project' }, more: [] };
    return null;
  };

  window.MODEL = { a, go, task, tasks, card, queue, aside, routine, status, setting, page, detail, search, recovery, first, item, place, vendor, dur, project, KIND, STATE };
})();
