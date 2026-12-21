/* Every setting in one registry. scope follows ADR 0019:
   shared   = one value for every computer
   computer = a value that lives on one computer
   both     = shared value that one computer may override
   Designs choose how to group and draw these; none of them may drop one. */
(function () {
  const yn = [['on', 'On'], ['off', 'Off']];
  const c = (...o) => o.map(x => (Array.isArray(x) ? x : [x, x]));
  const R = [];
  const add = (page, key, label, scope, type, value, more) => R.push(Object.assign({ page, key, label, scope, type, value, options: type === 'toggle' ? yn : null }, more));

  add('general', 'notify.when', 'Notify me', 'shared', 'choice', 'need', { options: c(['need', 'When I’m needed'], ['done', 'Also when work finishes'], ['never', 'Never']) });
  add('general', 'digest', 'Routine news', 'shared', 'choice', 'day', { options: c(['day', 'One note a day'], ['live', 'As it happens'], ['never', 'Never']) });
  add('general', 'quiet.hours', 'Quiet hours', 'shared', 'choice', 'night', { options: c(['off', 'Off'], ['night', '22:00 to 08:00'], ['evening', '18:00 to 09:00']), hint: 'Urgent requests still arrive' });
  add('general', 'review.reminder', 'Remind me about waiting results', 'shared', 'choice', '4h', { options: c(['4h', 'After 4 hours'], ['1d', 'After a day'], ['never', 'Never']) });
  add('general', 'proof.mode', 'Prove finished work', 'shared', 'choice', 'ask', { options: c(['ask', 'When I ask'], ['always', 'Always'], ['before', 'Before each merge']), hint: 'Another account checks each claim' });
  add('general', 'files.keep', 'Keep finished working copies', 'shared', 'choice', 'forever', { options: c(['forever', 'Forever'], ['30', '30 days'], ['7', '7 days'], ['1', '1 day']), hint: 'Only clean, merged copies are removed' });
  add('general', 'learn', 'Learn my preferences', 'shared', 'toggle', 'off', { hint: 'Asks before it keeps one. Uses tokens' });
  add('general', 'notify.sound', 'Sound', 'computer', 'toggle', 'on');
  add('general', 'start.login', 'Start at login', 'computer', 'toggle', 'on');
  add('general', 'show.dock', 'Show in the Dock', 'computer', 'toggle', 'off', { why: 'Only on macOS' });
  add('general', 'voice.engine', 'Turn speech into text', 'computer', 'choice', 'here', { options: c(['here', 'On this computer'], ['mine', 'With my own service']), hint: 'Audio stays on this computer' });

  add('updates', 'update.channel', 'Updates', 'computer', 'choice', 'stable', { options: c(['stable', 'Stable'], ['nightly', 'Nightly']) });
  add('updates', 'update.auto', 'Install updates by themselves', 'computer', 'toggle', 'off', { hint: 'Waits until no task is running' });

  add('appearance', 'theme', 'Theme', 'computer', 'choice', 'system', { options: c(['system', 'Follow system'], ['light', 'Light'], ['dark', 'Dark']) });
  add('appearance', 'scale', 'Size', 'computer', 'choice', '100', { options: c(['100', '100%'], ['125', '125%'], ['150', '150%']) });
  add('appearance', 'motion', 'Motion', 'computer', 'choice', 'system', { options: c(['system', 'Follow system'], ['less', 'Reduced']) });
  add('appearance', 'lang', 'Language', 'computer', 'choice', 'en', { options: c(['en', 'English'], ['de', 'Deutsch'], ['ar', 'العربية'], ['long', 'Longest text (test)']) });

  add('keyboard', 'keys.single', 'Single-letter shortcuts', 'computer', 'toggle', 'on', { hint: 'Never while you type' });

  add('routing', 'route.mode', 'Choose the model for me', 'shared', 'choice', 'active', { options: c(['active', 'Yes'], ['preview', 'Only show its choice'], ['off', 'No']) });
  add('routing', 'route.goal', 'Prefer', 'shared', 'choice', 'best', { options: c(['best', 'Best result'], ['even', 'Balance'], ['save', 'Save allowance']) });
  add('routing', 'route.spread', 'Several accounts at one provider', 'shared', 'choice', 'spread', { options: c(['spread', 'Share the work'], ['one', 'One at a time']) });
  add('routing', 'route.other', 'Review with another account', 'shared', 'toggle', 'on');
  add('routing', 'route.cloud', 'Allow provider cloud', 'shared', 'toggle', 'on', { hint: 'Uses the same allowance' });
  add('routing', 'route.explicit', 'Only run what I send here', 'both', 'toggle', 'off');

  add('tokens', 's1.on', 'Save tokens', 'both', 'toggle', 'off', { hint: 'A small model trims what agents read', needs: 'Needs a key first' });
  add('tokens', 's1.output', 'Shorten command output', 'both', 'toggle', 'on', { under: 's1.on', hint: 'Errors stay complete' });
  add('tokens', 's1.tools', 'Hide unused tools', 'both', 'toggle', 'on', { under: 's1.on' });
  add('tokens', 's1.terse', 'Ask for short answers', 'both', 'toggle', 'off', { under: 's1.on' });

  add('limits', 'cap.month', 'Monthly spending cap', 'shared', 'choice', '50', { options: c(['none', 'None'], ['20', '$20'], ['50', '$50'], ['100', '$100']), hint: 'New work waits at the cap' });
  add('limits', 'limit.time', 'Stop a task after', 'shared', 'choice', '2h', { options: c(['30m', '30 minutes'], ['1h', '1 hour'], ['2h', '2 hours'], ['none', 'No limit']) });
  add('limits', 'limit.backlog', 'Work through the backlog when idle', 'shared', 'toggle', 'off', { hint: 'Leaves allowance for you' });
  add('limits', 'limit.preset', 'How hard to work', 'computer', 'choice', 'balanced', { options: c(['dedicated', 'All it can'], ['balanced', 'Balanced'], ['background', 'In the background'], ['paused', 'Paused']) });
  add('limits', 'limit.slots', 'Tasks at once', 'computer', 'number', 3, { min: 1, max: 6 });
  add('limits', 'limit.memory', 'Memory per command', 'computer', 'choice', '8', { options: c(['4', '4 GB'], ['8', '8 GB'], ['16', '16 GB']) });
  add('limits', 'limit.battery', 'Pause on battery below', 'computer', 'choice', '20', { options: c(['off', 'Never'], ['20', '20%'], ['40', '40%']) });

  add('permissions', 'perm.tools', 'Ask before each tool', 'both', 'toggle', 'off', { hint: 'More interruptions' });
  add('permissions', 'perm.push', 'Push to a shared branch', 'shared', 'choice', 'ask', { options: c(['ask', 'Ask me'], ['allow', 'Allow'], ['never', 'Never']) });
  add('permissions', 'perm.spend', 'Spend money', 'shared', 'choice', 'ask', { options: c(['ask', 'Ask me'], ['never', 'Never']) });
  add('permissions', 'perm.secret', 'Use a secret', 'shared', 'choice', 'ask', { options: c(['ask', 'Ask me']), why: 'Always asks' });
  add('permissions', 'diag.share', 'Share problem reports', 'shared', 'toggle', 'off', { hint: 'You see each one first' });
  add('permissions', 'privacy.offline', 'Strict offline mode', 'computer', 'toggle', 'off', { hint: 'No network at all' });

  add('integrations', 'mcp.access', 'Use connected tools in new runs', 'both', 'toggle', 'on');

  add('cloud', 'sync.on', 'Sync between my computers', 'shared', 'toggle', 'on', { hint: 'Encrypted before it leaves' });
  add('cloud', 'sync.secrets', 'Sync secrets too', 'shared', 'toggle', 'off');
  add('cloud', 'sync.wip', 'Back up unfinished work', 'shared', 'toggle', 'off');
  add('cloud', 'sync.relay', 'Use the relay when no direct path works', 'shared', 'toggle', 'on');

  add('reset', 'trace.health', 'Record computer health', 'computer', 'toggle', 'off', { hint: 'Stays on this computer' });

  /* Per project. "app" follows the app-wide value. */
  const P = [];
  const p = (key, label, type, more) => P.push(Object.assign({ key, label, type, options: type === 'toggle' ? yn : null }, more));
  p('autonomy', 'How far work goes by itself', 'choice', { options: c(['ask', 'Asks at each step'], ['app', 'Up to the merge'], ['own', 'Merges by itself']), hint: 'Release is separate' });
  p('rigor', 'Checking', 'choice', { options: c(['quick', 'Quick'], ['default', 'Second account'], ['careful', 'And my approval']) });
  p('delivery', 'Deliver as', 'choice', { options: c(['pr', 'Pull request'], ['local', 'Local merge'], ['batch', 'Grouped pull request']) });
  p('deploy', 'Release by itself', 'toggle', { grant: 'deploy' });
  p('cap', 'Monthly cap', 'choice', { options: c(['app', 'Same as the app'], ['20', '$20'], ['50', '$50'], ['none', 'No cap']) });
  p('proof', 'Prove finished work', 'choice', { options: c(['app', 'Same as the app'], ['always', 'Always'], ['before', 'Before each merge']) });
  p('spec', 'Keep the spec up to date', 'toggle');
  p('tools', 'Ask before each tool', 'toggle');

  const pages = [
    ['accounts', 'Accounts', 'Intelligence', 'users', 'agents claude codex sign in subscription login allowance quota'],
    ['routing', 'Choosing models', 'Intelligence', 'split', 'routing model provider cloud automatic'],
    ['tokens', 'Saving tokens', 'Intelligence', 'scissors', 'token optimization system 1 compress'],
    ['usage', 'Usage', 'Intelligence', 'gauge', 'cost spend tokens money'],
    ['limits', 'Limits', 'Intelligence', 'sliders-horizontal', 'capacity slots cap battery memory safeguards'],
    ['general', 'General', 'Personal', 'settings', 'notifications sound quiet hours files dictation voice'],
    ['appearance', 'Appearance', 'Personal', 'sun', 'theme dark light size language motion'],
    ['keyboard', 'Keyboard', 'Personal', 'keyboard', 'shortcuts keys'],
    ['layout', 'Layout', 'Personal', 'grid-3x3', 'panels customize arrange'],
    ['projects', 'Projects', 'Work', 'folder', 'repository autonomy rigor merge'],
    ['automation', 'Automation', 'Work', 'calendar-clock', 'schedule rules triggers'],
    ['skills', 'Skills', 'Work', 'book-open', 'instructions runbooks'],
    ['permissions', 'Permissions', 'Work', 'shield', 'approvals consent privacy grants'],
    ['devices', 'Devices', 'Connections', 'monitor', 'computers phone pair worker'],
    ['cloud', 'Personal cloud', 'Connections', 'cloud', 'sync backup relay recovery kit'],
    ['integrations', 'Integrations', 'Connections', 'plug', 'mcp github tools'],
    ['secrets', 'Secrets', 'Connections', 'key-round', 'vault keyring password token'],
    ['updates', 'Updates', 'This app', 'download', 'version channel release'],
    ['reset', 'Data and reset', 'This app', 'rotate-ccw', 'delete uninstall start over data import'],
  ].map(([key, title, group, icon, words]) => ({ key, title, group, icon, words }));

  window.SETTINGS = { rows: R, project: P, pages };
})();
