/* Fixture data shared by every design. All names, computers, accounts and paths are invented. */
(function () {
  const min = (h, m) => h * 60 + m;

  const projects = {
    tide: { id: 'tide', name: 'Tidepool', about: 'Tide forecast app', key: 'TID', folder: '~/work/tidepool', repos: ['tidepool'], hue: 'a',
      rigor: 'default', autonomy: 'own', delivery: 'pr', tools: false, cap: 'app', spec: true, proof: 'app',
      grants: { pr: true, check: true, review: true, merge: true, deploy: false }, spent: 4.1 },
    fern: { id: 'fern', name: 'Fernbank', about: 'Plant shop website', key: 'FER', folder: '~/work/fernbank', repos: ['fernbank-web'], hue: 'b',
      rigor: 'careful', autonomy: 'app', delivery: 'pr', tools: false, cap: '20', spec: true, proof: 'before',
      grants: { pr: true, check: true, review: true, merge: false, deploy: false }, spent: 11.6 },
    ledger: { id: 'ledger', name: 'Ledgerline', about: 'Invoice service', key: 'LED', folder: '~/work/ledgerline', repos: ['ledger-api', 'ledger-pdf'], hue: 'c',
      rigor: 'default', autonomy: 'ask', delivery: 'batch', tools: true, cap: 'app', spec: false, proof: 'app',
      grants: { pr: true, check: true, review: false, merge: false, deploy: false }, spent: 2.3 },
  };

  const devices = {
    studio: { id: 'studio', name: 'Studio', kind: 'computer', icon: 'monitor', role: 'Home computer', online: true, seen: 'Now', slots: 4, load: 46, mem: [9, 16], battery: null, version: '0.9.4',
      print: 'moss-lantern-42', prints: ['moss', 'lantern', '42'], accounts: ['claude1', 'codex1'], preset: 'balanced', addr: 'This computer' },
    attic: { id: 'attic', name: 'Attic', kind: 'computer', icon: 'server', role: 'Worker, always on', online: true, seen: 'Now', slots: 3, load: 71, mem: [20, 32], battery: null, version: '0.9.4',
      print: 'river-copper-17', accounts: ['codex1', 'router'], preset: 'dedicated', addr: 'On your network' },
    laptop: { id: 'laptop', name: 'Laptop', kind: 'computer', icon: 'laptop', role: 'Worker', online: false, seen: '2 h ago', slots: 2, load: null, mem: null, battery: 34, version: '0.9.3',
      print: 'plum-harbour-08', accounts: ['claude2'], preset: 'background', addr: 'Last seen on your network' },
    pocket: { id: 'pocket', name: 'Pocket phone', kind: 'phone', icon: 'smartphone', role: 'Phone', online: true, seen: '4 min ago', approves: true, version: '0.9.4', print: 'amber-kite-63', accounts: [] },
  };

  const accounts = {
    claude1: { id: 'claude1', vendor: 'Claude', name: 'Personal', holder: 'studio', how: 'Signed in on Studio', state: 'ok', five: { used: 38, reset: '16:05' }, week: { used: 61, reset: 'Fri 09:00' }, reserve: false, cap: 3, projects: 'all', read: '1 min ago', cli: '2.1.337' },
    claude2: { id: 'claude2', vendor: 'Claude', name: 'Side work', holder: 'laptop', how: 'Signed in on Laptop', state: 'stale', five: { used: 12, reset: 'Unknown' }, week: { used: 30, reset: 'Sun 09:00' }, reserve: false, cap: 2, projects: 'all', read: '2 h ago', cli: '2.1.330' },
    codex1: { id: 'codex1', vendor: 'Codex', name: 'Main', holder: 'attic', how: 'Signed in on Attic', state: 'ok', five: { used: 74, reset: '15:20' }, week: { used: 48, reset: 'Mon 09:00' }, reserve: true, cap: 3, projects: 'all', read: '1 min ago', cli: '0.177.4' },
    anti1: { id: 'anti1', vendor: 'Antigravity', name: 'Trial', holder: 'studio', how: 'Sign-in expired', state: 'expired', five: { used: null, reset: null }, week: { used: null, reset: null }, reserve: false, cap: 1, projects: 'tide', read: 'Never', cli: '1.4.0' },
    router: { id: 'router', vendor: 'OpenRouter', name: 'Key ending 7Q2', holder: 'attic', how: 'Key in Attic’s vault', state: 'ok', five: { used: null, reset: null }, week: { used: null, reset: null }, spend: { used: 6.4, cap: 20 }, reserve: false, cap: 2, projects: 'all', read: '5 min ago', cli: 'Pi 1.22' },
  };

  const T = (id, project, title, state, more) => Object.assign({ id, project, title, state, agent: 'claude1', on: 'studio', started: null, ended: null, plan: [], now: '', checks: null, files: 0, add: 0, del: 0, needs: null, art: 'terminal', branch: null, notes: [], tokens: null, pct: 0 }, more);
  const step = (label, state) => ({ label, state });

  const tasks = [
    T('TID-14', 'tide', 'Show wind on the tide chart', 'working', { agent: 'claude1', on: 'studio', started: min(13, 52), pct: 58, now: 'Drawing wind arrows', art: 'wind', files: 5, add: 142, del: 18, branch: 'wind-chart', tokens: 184000,
      plan: [step('Read wind forecast', 'done'), step('Line up wind with tide hours', 'done'), step('Draw arrows on the chart', 'now'), step('Test small screens', 'todo'), step('Open a pull request', 'todo')],
      criteria: 'Wind shows for each hour, in knots, on phone and desktop' }),
    T('TID-15', 'tide', 'Keep tide tables offline', 'working', { agent: 'codex1', on: 'attic', started: min(14, 1), pct: 81, now: 'Running 64 tests', art: 'terminal', files: 7, add: 203, del: 61, branch: 'offline-tables', tokens: 96000,
      plan: [step('Save tables on the device', 'done'), step('Refresh when online', 'done'), step('Run tests', 'now'), step('Ask another account to review', 'todo')],
      criteria: 'The next 14 days work without a connection' }),
    T('TID-12', 'tide', 'Fix chart labels on phones', 'done', { agent: 'claude1', on: 'studio', started: min(12, 40), ended: min(13, 58), pct: 100, now: 'Finished', art: 'labels', files: 3, add: 48, del: 31, checks: [22, 22], branch: 'phone-labels', tokens: 71000,
      plan: [step('Reproduce the overlap', 'done'), step('Space the labels', 'done'), step('Compare both screens', 'done')], criteria: 'No label overlaps at 360 px wide' }),
    T('TID-16', 'tide', 'Warn before storm surges', 'blocked', { agent: null, on: null, needs: 'TID-14', now: 'Starts after TID-14', art: 'surge', plan: [step('Read surge alerts', 'todo'), step('Send a notice', 'todo')], criteria: 'A notice arrives 6 hours before a surge' }),
    T('FER-31', 'fern', 'Speed up the plant gallery', 'review', { agent: 'claude1', on: 'studio', started: min(11, 20), ended: min(14, 3), pct: 100, now: 'Ready to merge', art: 'gallery', files: 4, add: 86, del: 23, checks: [14, 14], branch: 'gallery-speed', tokens: 122000, reviewer: 'codex1',
      plan: [step('Measure the slow page', 'done'), step('Load photos as you scroll', 'done'), step('Measure again', 'done'), step('Review by another account', 'done')], criteria: 'The gallery opens in under 1 second' }),
    T('FER-32', 'fern', 'Let buyers pick a delivery day', 'asking', { agent: 'codex1', on: 'attic', started: min(13, 30), pct: 35, now: 'Waiting for your answer', art: 'days', files: 2, add: 40, del: 2, branch: 'delivery-day', tokens: 38000,
      plan: [step('Read the checkout page', 'done'), step('Choose which days to offer', 'now'), step('Build the day picker', 'todo')], criteria: 'Buyers can pick a day at checkout' }),
    T('FER-33', 'fern', 'Send back-in-stock emails', 'held', { agent: null, on: null, now: 'In the backlog', art: 'mail', plan: [], criteria: null }),
    T('LED-08', 'ledger', 'Round totals to the cent', 'asking', { agent: 'codex1', on: 'attic', started: min(13, 41), pct: 70, now: 'Waiting for permission', art: 'terminal', files: 2, add: 19, del: 7, branch: 'rounding-fix', tokens: 44000,
      plan: [step('Find the rounding error', 'done'), step('Fix and test', 'done'), step('Update the staging database', 'now')], criteria: 'Totals match the sum of their lines' }),
    T('LED-09', 'ledger', 'Export invoices as PDF', 'failed', { agent: 'claude1', on: 'studio', started: min(12, 55), ended: min(13, 36), pct: 64, now: '3 of 41 tests failed', art: 'failed', files: 9, add: 310, del: 12, checks: [38, 41], branch: 'pdf-export', tokens: 210000,
      plan: [step('Lay out the invoice', 'done'), step('Export the file', 'done'), step('Run tests', 'failed'), step('Open a pull request', 'todo')], criteria: 'A PDF matches the invoice on screen', why: 'Long customer names push the total off the page.', saved: '13:31' }),
    T('LED-07', 'ledger', 'Update the payment library', 'landed', { agent: 'codex1', on: 'attic', started: min(9, 10), ended: min(10, 2), pct: 100, now: 'Merged', art: 'terminal', files: 2, add: 9, del: 9, checks: [41, 41], branch: 'payment-lib', tokens: 25000, plan: [step('Update', 'done'), step('Run tests', 'done')], criteria: 'All tests pass' }),
    T('FER-30', 'fern', 'Replace blurry product photos', 'landed', { agent: 'claude1', on: 'studio', started: min(9, 40), ended: min(10, 31), pct: 100, now: 'Merged', art: 'gallery', files: 12, add: 12, del: 12, checks: [14, 14], branch: 'photos', tokens: 31000, plan: [step('Find blurry photos', 'done'), step('Replace them', 'done')], criteria: 'Every photo is at least 1200 px wide' }),
  ];

  const cards = [
    { id: 'a1', kind: 'approval', task: 'LED-08', at: min(14, 12), urgent: true, title: 'Update the staging database?', who: 'codex1', on: 'attic', folder: '~/work/ledgerline/ledger-api',
      command: 'npm run migrate -- --target staging\ngit push origin rounding-fix', risk: ['network', 'writes'], effect: 'Changes the staging database and pushes one branch', reach: ['Staging database', 'Branch rounding-fix'], undoable: false, always: false },
    { id: 's1', kind: 'signin', account: 'anti1', at: min(14, 5), urgent: true, title: 'Sign in to Antigravity again', lead: 'The sign-in expired. No task is waiting for it.' },
    { id: 'q1', kind: 'question', task: 'FER-32', at: min(13, 44), title: 'Which days can buyers choose?', who: 'codex1', lead: 'Your courier collects Monday to Friday.',
      options: [{ id: 'week', label: 'Weekdays only', why: 'Matches the courier', pick: true, cost: 1, reach: 2 }, { id: 'sat', label: 'Weekdays and Saturday', why: 'Needs a second courier', cost: 2, reach: 3 }, { id: 'any', label: 'Any day', why: 'Sunday orders would be late', cost: 3, reach: 3 }] },
    { id: 'm1', kind: 'merge', task: 'FER-31', at: min(14, 3), title: 'Merge “Speed up the plant gallery”?', who: 'claude1', lead: 'The gallery opens in 0.8 s, down from 3.4 s.', target: 'main', rev: 'c41d9e2', reviewer: 'codex1', images: ['gallery', 'gallery'], risk: null },
    { id: 'r1', kind: 'result', task: 'TID-12', at: min(13, 58), title: 'Chart labels no longer overlap', who: 'claude1', lead: 'Checked at 360, 390 and 768 px.', images: ['labels', 'labels'] },
    { id: 'e1', kind: 'error', task: 'LED-09', at: min(13, 36), title: 'PDF export stopped: 3 tests failed', who: 'claude1', lead: 'Long customer names push the total off the page.', saved: '13:31' },
    { id: 'g1', kind: 'guide', at: min(9, 0), title: 'Add your phone', lead: 'Answer from anywhere.', steps: [{ label: 'Install Orbist on the phone', done: true }, { label: 'Scan the code', done: false }, { label: 'Check that both names match', done: false }] },
    { id: 'n1', kind: 'note', at: min(12, 0), title: '4 routine things happened', items: ['LED-07 merged', 'FER-30 merged', 'Moved TID-15 to Attic, Studio was busy', 'Switched Codex account once'] },
  ];

  /* Cards that only some scenes bring in. */
  const extra = {
    a2: { id: 'a2', kind: 'approval', task: 'LED-08', at: min(14, 22), urgent: true, title: 'Let this task use a secret?', who: 'codex1', on: 'attic', folder: '~/work/ledgerline/ledger-api', command: 'node check-totals.js --key $PAYMENT_TEST_KEY', risk: ['secrets', 'network'], effect: 'Reads PAYMENT_TEST_KEY for this one command', reach: ['PAYMENT_TEST_KEY', 'Payment test service'], undoable: false, always: false },
    a3: { id: 'a3', kind: 'approval', task: 'TID-14', at: min(14, 24), urgent: true, title: 'Run this command?', who: 'claude1', on: 'studio', folder: '~/work/tidepool', command: 'npm install wind-barbs@2.1.0', risk: ['writes'], effect: 'Adds one package to this task’s copy', reach: ['This task’s copy'], undoable: true, always: true },
    a4: { id: 'a4', kind: 'approval', task: 'TID-15', at: min(14, 25), urgent: true, title: 'Run this command?', who: 'codex1', on: 'attic', folder: '~/work/tidepool', command: null, risk: [], effect: null, reach: [], undoable: false, always: false },
    c1: { id: 'c1', kind: 'approval', task: 'TID-15', at: min(14, 26), urgent: true, title: 'Let the cloud run fetch tide data?', who: 'claude1', on: 'cloud', folder: 'Claude cloud', command: 'curl https://tides.example/v1/week', risk: ['network'], effect: 'Reads one public address', reach: ['tides.example'], undoable: true, always: false, expires: min(14, 31) },
    d1: { id: 'd1', kind: 'deploy', task: 'FER-31', at: min(14, 30), urgent: true, title: 'Release Fernbank to buyers?', who: 'claude1', lead: 'Merged and checked. Not live yet.', rev: 'c41d9e2', target: 'fernbank.example', reach: ['fernbank.example'] },
    m2: { id: 'm2', kind: 'merge', task: 'TID-15', at: min(14, 26), title: 'Merge “Keep tide tables offline”?', who: 'codex1', lead: 'Tables for 14 days now open without a connection.', target: 'main', rev: '9be07aa', reviewer: null, images: null, risk: null, hold: 'No other account is free to review' },
    w1: { id: 'w1', kind: 'news', at: min(8, 0), title: 'Orbist 0.9.4 is installed', lead: 'Three things changed.', items: ['Stop now ends a cloud run too', 'Search opens every setting', 'German and Arabic fit every button'] },
    k1: { id: 'k1', kind: 'unknown', at: min(14, 18), title: 'Note from a newer Orbist', lead: 'Attic sent something this version cannot show. Update Studio to read it.' },
    t1: { id: 't1', kind: 'limit', task: 'TID-14', at: min(14, 28), urgent: true, title: 'Claude has no allowance left', who: 'claude1', lead: '2 tasks wait. It resets at 16:05.', account: 'claude1', other: 'codex1' },
  };

  const proof = {
    'FER-31': { by: 'codex1', length: 42, claims: [
      { id: 'c1', text: 'The gallery opens in under 1 second', state: 'match', at: 0, to: 14, found: '0.8 s on a slow connection' },
      { id: 'c2', text: 'Photos appear before you reach them', state: 'match', at: 14, to: 29, found: '36 of 36 photos in time' },
      { id: 'c3', text: 'Nothing moves while photos load', state: 'unproven', at: 29, to: 42, found: 'Not measured on a phone' } ] },
    'TID-12': { by: 'codex1', length: 24, claims: [
      { id: 'c1', text: 'No label overlaps at 360 px', state: 'match', at: 0, to: 12, found: '0 overlaps in 24 hours of labels' },
      { id: 'c2', text: 'Desktop looks the same', state: 'match', at: 12, to: 24, found: 'No difference found' } ] },
  };

  const diffs = {
    'FER-31': [
      { file: 'web/gallery/PhotoGrid.tsx', add: 41, del: 12, why: 'Loads photos as they come into view', lines: [[' ', 'export function PhotoGrid({ plants }) {'], ['-', '  return plants.map(p => <img src={p.photo} />)'], ['+', '  const seen = useNearView({ margin: 600 })'], ['+', '  return plants.map(p => ('], ['+', '    <Photo key={p.id} src={seen(p) ? p.photo : null}'], ['+', '      width={p.w} height={p.h} />'], ['+', '  ))'], [' ', '}']] },
      { file: 'web/gallery/useNearView.ts', add: 28, del: 0, why: 'New helper', lines: [['+', 'export function useNearView({ margin }) {'], ['+', '  const [near, setNear] = useState(new Set())'], ['+', '  // observe each photo, 600 px early'], ['+', '  return p => near.has(p.id)'], ['+', '}']] },
      { file: 'web/gallery/gallery.css', add: 9, del: 3, why: 'Keeps the space for each photo', lines: [['-', '.photo { width: 100% }'], ['+', '.photo { width: 100%; aspect-ratio: var(--shape) }']] },
      { file: 'web/gallery/PhotoGrid.test.tsx', add: 8, del: 8, why: 'Checks the first 12 photos', lines: [['-', "expect(photos()).toHaveLength(36)"], ['+', "expect(photos({ loaded: true })).toHaveLength(12)"]] } ],
    'TID-12': [
      { file: 'app/chart/HourLabels.tsx', add: 30, del: 22, why: 'Shows every third hour on phones', lines: [['-', 'const every = 1'], ['+', 'const every = width < 420 ? 3 : 1'], [' ', 'return hours.filter((_, i) => i % every === 0)']] },
      { file: 'app/chart/HourLabels.test.tsx', add: 14, del: 7, why: 'Checks three widths', lines: [['+', 'for (const w of [360, 390, 768])'], ['+', '  expect(overlaps(render(w))).toBe(0)']] },
      { file: 'app/chart/chart.css', add: 4, del: 2, why: 'Wider label column', lines: [['-', '.hour { width: 24px }'], ['+', '.hour { width: 40px }']] } ],
  };

  const talk = [
    { who: 'you', at: '14:02', text: 'How is Fernbank doing?', project: 'all' },
    { who: 'mate', at: '14:03', text: 'One change is ready to merge. The delivery picker needs one answer from you.', project: 'fern' },
  ];

  const knowledge = [
    { id: 'k1', project: 'fern', title: 'The courier collects Monday to Friday', from: 'You, 3 Dec', used: 2, body: 'Told while planning delivery. Used by FER-32.', on: true },
    { id: 'k2', project: 'tide', title: 'Show wind in knots, never km/h', from: 'You, 18 Nov', used: 5, body: 'Applies to the app, the emails and the widgets.', on: true },
    { id: 'k3', project: 'ledger', title: 'Round each line, then add up', from: 'LED-08, today', used: 1, body: 'Learned from the rounding fix. Adding first gave totals that were 1 cent off.', on: true },
    { id: 'k4', project: 'tide', title: 'The old tide feed is closed', from: 'TID-15, today', used: 1, body: 'Use the 14-day table instead. The previous address returns nothing.', on: true },
  ];

  const history = [
    { day: 'Today', items: [['14:03', 'FER-31', 'Ready to merge'], ['13:58', 'TID-12', 'Finished'], ['13:36', 'LED-09', 'Stopped: 3 tests failed'], ['10:31', 'FER-30', 'Merged'], ['10:02', 'LED-07', 'Merged']] },
    { day: 'Yesterday', items: [['17:20', 'TID-11', 'Merged', 'Remember the last harbour'], ['15:02', 'FER-29', 'Stopped by you', 'Try a darker header'], ['11:47', 'LED-06', 'Merged', 'Sort invoices by date']] },
  ];

  const automations = {
    deps: { id: 'deps', name: 'Update libraries', rule: 'Every Monday at 07:00, update libraries in Fernbank and open a pull request.', project: 'fern', when: 'Mon 07:00', next: ['Mon 7:00', '4 Jan 7:00', '11 Jan 7:00'], state: 'on', last: 'Merged 1 update, 21 Dec', approved: true },
    issues: { id: 'issues', name: 'Sort new issues', rule: 'When an issue arrives in ledger-api, put it in the inbox.', project: 'ledger', when: 'On each issue', next: [], state: 'on', last: '2 issues yesterday', approved: true, inbox: [['#212 Total off by a cent', 'Accepted'], ['#213 Invoice in Welsh', 'Accepted'], ['#214 (repeated)', 'Already received']] },
    brief: { id: 'brief', name: 'Morning summary', rule: 'Every weekday at 08:30, write a summary of all projects.', project: 'all', when: 'Weekdays 08:30', next: ['Tomorrow 8:30', 'Thu 8:30', 'Fri 8:30'], state: 'draft', last: 'Never ran', approved: false },
  };

  const skills = {
    config: { id: 'config', name: 'Set up Orbist', from: 'Built in', about: 'Changes settings when you ask', on: true, fixed: true },
    a11y: { id: 'a11y', name: 'Check accessibility', from: 'Tidepool', about: 'Contrast, labels and keyboard', on: true, wins: 'Used instead of your own copy' },
    copy: { id: 'copy', name: 'Write plain copy', from: 'Personal', about: 'Short words, no hype', on: true },
    release: { id: 'release', name: 'Release checklist', from: 'Personal', about: 'Steps before a release', on: false },
  };

  const secrets = {
    pay: { id: 'pay', name: 'PAYMENT_TEST_KEY', on: 'attic', used: 'Today, LED-08', reads: 3, scope: 'Ledgerline' },
    mail: { id: 'mail', name: 'MAIL_TOKEN', on: 'studio', used: '12 Dec, FER-28', reads: 1, scope: 'Fernbank' },
  };
  const reads = [['Today 13:55', 'PAYMENT_TEST_KEY', 'LED-08', 'One command'], ['Today 13:49', 'PAYMENT_TEST_KEY', 'LED-08', 'One command'], ['12 Dec 16:20', 'MAIL_TOKEN', 'FER-28', 'One command']];

  const integrations = {
    github: { id: 'github', name: 'GitHub', icon: 'git-branch', state: 'ok', word: 'Connected', about: 'Pull requests and issues', acts: [['Read issues', 'always'], ['Open pull requests', 'always'], ['Merge', 'ask']], checked: '2 min ago' },
    calendar: { id: 'calendar', name: 'Tide feed', icon: 'plug', state: 'failed', word: 'No answer', about: 'Program on Studio', acts: [['Read tides', 'always']], checked: '1 min ago', why: 'The program closed when it started.' },
    docs: { id: 'docs', name: 'Library docs', icon: 'book-open', state: 'ok', word: 'Connected', about: 'https://docs.example', acts: [['Search docs', 'always'], ['Save a note', 'ask']], checked: '5 min ago' },
  };

  const usage = { today: { tokens: 0.62, cost: 1.9 }, days: [0.8, 1.1, 0.4, 0.9, 1.6, 1.2, 0.62], names: ['Wed', 'Thu', 'Fri', 'Sat', 'Sun', 'Mon', 'Today'], split: [['fern', 44], ['tide', 38], ['ledger', 14], [null, 4]], saved: 0.4 };

  const shortcutDefaults = {};

  window.FIX = { min, projects, devices, accounts, tasks, cards, extra, proof, diffs, talk, knowledge, history, scenes: {
    desk: { id: 'desk', name: 'At my desk', set: [['notify.when', 'done'], ['digest', 'live'], ['limit.backlog', 'off']] },
    deep: { id: 'deep', name: 'Deep work', set: [['notify.when', 'need'], ['digest', 'day'], ['quiet.hours', 'evening']] },
    away: { id: 'away', name: 'Away tonight', set: [['notify.when', 'never'], ['digest', 'day'], ['limit.backlog', 'on'], ['limit.time', '1h']] },
  }, automations, skills, secrets, reads, integrations, usage, shortcutDefaults, start: min(14, 20) };
})();
