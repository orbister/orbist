/* Pictures of the fictional projects' own screens, drawn from the fixture. They stand in for real
   captures; a design may frame them but never invents one where a card carries none. */
(function () {
  const svg = (w, h, body, bg) => `<svg viewBox="0 0 ${w} ${h}" preserveAspectRatio="xMidYMid slice" xmlns="http://www.w3.org/2000/svg" aria-hidden="true"><rect width="${w}" height="${h}" fill="${bg}"/>${body}</svg>`;
  const tide = i => 78 + Math.sin(i / 3.6) * 26 + Math.sin(i / 1.9) * 5;
  const curve = (w, base) => { let d = ''; for (let i = 0; i <= 24; i++) d += `${i ? 'L' : 'M'}${(i / 24 * w).toFixed(1)} ${(base + tide(i)).toFixed(1)}`; return d; };
  const text = (x, y, s, t, f, a, w) => `<text x="${x}" y="${y}" font-size="${s}" fill="${f}" text-anchor="${a || 'start'}" font-weight="${w || 500}" font-family="system-ui,sans-serif">${t}</text>`;

  const chart = (o) => {
    const w = 320, h = 200; let b = `<path d="${curve(w, 12)}L${w} ${h}L0 ${h}Z" fill="#2f7f93"/><path d="${curve(w, 12)}" fill="none" stroke="#0f4a5b" stroke-width="3"/>`;
    b += text(16, 30, 15, 'Tides today', '#12333d', 'start', 700) + text(304, 30, 11, 'Metres', '#486872', 'end');
    if (o.labels === 'bad') for (let i = 0; i < 24; i++) b += text(8 + i * 13, 190, 10, `${String(i).padStart(2, '0')}:00`, '#fff', 'start', 600);
    if (o.labels === 'good') for (let i = 0; i < 24; i += 3) b += text(8 + i * 13, 190, 10, `${String(i).padStart(2, '0')}:00`, '#fff', 'start', 600);
    if (o.labels === 'bad') b += `<rect x="4" y="176" width="312" height="20" fill="none" stroke="#c8321f" stroke-width="2"/>`;
    if (o.wind) { const n = Math.round(24 * o.wind / 100); for (let i = 1; i < 24; i += 2) { const on = i < n; const x = i / 24 * w, y = 54 + (i % 4) * 2; b += `<g transform="translate(${x} ${y}) rotate(${20 + i * 9})" stroke="${on ? '#12333d' : '#9fb9c0'}" stroke-width="2" fill="none"${on ? '' : ' stroke-dasharray="2 3"'}><path d="M-7 0H7M3-4 7 0 3 4"/></g>`; } }
    if (o.surge) b += `<path d="M130 92C160 10 190 10 220 96" fill="none" stroke="#c8321f" stroke-width="3" stroke-dasharray="5 5"/>${text(175, 24, 11, 'Surge', '#c8321f', 'middle', 700)}`;
    return svg(w, h, b, '#dcebee');
  };
  const leaf = (x, y, s, c, k) => `<g transform="translate(${x} ${y}) scale(${s})"><path d="M0 26C-3 10-2 4 0-2" stroke="#3a5a34" stroke-width="2.4" fill="none"/>${k % 3 === 0 ? `<path d="M0 10C-18 8-20-10-16-20-4-16 1-4 0 10Z" fill="${c}"/><path d="M0 4C16 0 20-14 14-24 3-18-1-8 0 4Z" fill="${c}"/>` : k % 3 === 1 ? `<path d="M0 12C-22 2-14-24 0-28 14-24 22 2 0 12Z" fill="${c}"/><path d="M0 12V-20" stroke="#ffffff66" stroke-width="1.5"/>` : `<path d="M0 12C-24 10-26-4-22-10-10-10-2 0 0 12ZM0 12C24 10 26-4 22-10 10-10 2 0 0 12ZM0 6C-8-6-6-22 0-28 6-22 8-6 0 6Z" fill="${c}"/>`}<path d="M-9 26H9L7 40H-7Z" fill="#b5654a"/></g>`;
  const greens = ['#4d7d45', '#6c9a4c', '#2f6650', '#83a85a', '#55825f', '#3f7440'];
  const gallery = o => {
    const w = 320, h = 200; let b = text(14, 22, 13, 'Fernbank', '#26392a', 'start', 700) + text(306, 22, 11, o.clock || (o.v === 'before' ? '3.4 s' : '0.8 s'), o.v === 'before' ? '#a33421' : '#2f6b3a', 'end', 700); const from = o.scroll || 0;
    for (let i = 0; i < 8; i++) { const x = 14 + (i % 4) * 74, y = 34 + Math.floor(i / 4) * 80; const shown = o.shown !== undefined ? i < o.shown : o.v === 'before' ? i < 2 : true; b += `<rect x="${x}" y="${y}" width="68" height="72" fill="${shown ? '#e6ebdc' : '#d5d9d0'}"/>`; if (shown) b += leaf(x + 34, y + 34, 0.86, greens[(i + from) % 6], i + from); else b += `<path d="M${x + 26} ${y + 36}h16" stroke="#a9b0a4" stroke-width="3"/>`; }
    return svg(w, h, b, '#f6f7f2');
  };
  const days = o => {
    const w = 320, h = 200, n = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun']; const on = o.pick === 'week' ? 5 : o.pick === 'sat' ? 6 : o.pick === 'any' ? 7 : 0; let b = text(16, 40, 15, 'Delivery day', '#26392a', 'start', 700);
    n.forEach((d, i) => { const x = 14 + i * 42, ok = i < on; b += `<rect x="${x}" y="64" width="38" height="66" fill="${ok ? '#2f6650' : '#e3e7db'}"/>${text(x + 19, 86, 11, d, ok ? '#fff' : '#66735f', 'middle', 600)}${text(x + 19, 114, 17, 8 + i, ok ? '#fff' : '#66735f', 'middle', 700)}`; if (on && i >= 5 && ok) b += text(x + 19, 146, 10, i === 5 ? 'new van' : 'late', '#a33421', 'middle', 600); });
    if (!on) b += text(160, 170, 12, 'Which of these?', '#66735f', 'middle', 600); return svg(w, h, b, '#f6f7f2');
  };
  const invoice = () => { const b = `<rect x="86" y="14" width="148" height="186" fill="#fff"/>${text(98, 38, 12, 'Invoice 2041', '#222', 'start', 700)}${text(98, 60, 9, 'Harbour & Moor Boat Restoration Cooperative of', '#222')}${text(98, 72, 9, 'the Northern Isles', '#222')}<path d="M98 90H222M98 108H222M98 126H222" stroke="#c9ccd1" stroke-width="5"/>${text(98, 196, 10, 'Total', '#222', 'start', 700)}<rect x="80" y="180" width="172" height="26" fill="none" stroke="#c8321f" stroke-width="2.5"/>${text(258, 190, 10, 'cut off', '#c8321f', 'start', 700)}`; return svg(320, 200, b, '#dfe2e6'); };
  const mail = () => svg(320, 200, `<path d="M90 60H230V148H90ZM90 60 160 112 230 60" fill="none" stroke="#8b958a" stroke-width="3" stroke-dasharray="6 5"/>`, '#e9ece6');
  const lines = { 'TID-15': ['$ npm test', 'offline tables', '  saves 14 days        ok', '  opens with no signal ok', '  refreshes when back  ok', '  old feed ignored     ...', '52 of 64'], 'LED-08': ['$ npm test -- rounding', 'totals', '  sum of lines         ok', '  one cent case        ok', '  refunds              ok', '18 of 18 passed', 'next: update staging'], def: ['$ npm test', '  all suites           ok', 'passed'], new: ['reading the project', '  12 files', '  looking for the place', '  to make the change'] };
  const term = id => { const l = lines[id] || (String(id).match(/LED-07/) ? lines.def : lines.new); return svg(320, 200, l.map((s, i) => `<text x="18" y="${34 + i * 23}" font-size="13" fill="${/ok$/.test(s) ? '#a9c7a4' : i === l.length - 1 ? '#fff' : '#c9c6bf'}" font-family="ui-monospace,Menlo,monospace" xml:space="preserve">${s}</text>`).join(''), '#22211f'); };

  window.ART = {
    chart, gallery, days, invoice, mail, term,
    task(t, v) {
      const k = t.art; if (k === 'labels') return chart({ labels: v === 'before' ? 'bad' : 'good' }); if (k === 'wind') return chart({ wind: t.pct || 10, labels: 'good' }); if (k === 'surge') return chart({ surge: true });
      if (k === 'gallery') return gallery({ v: v || 'after' }); if (k === 'days') return days({ pick: t.pick }); if (k === 'failed') return invoice(); if (k === 'mail') return mail(); return term(t.id);
    },
    frame(taskId, sec) { if (taskId === 'FER-31') return sec < 14 ? gallery({ v: 'after', shown: Math.min(8, Math.round(sec / 1.4)), clock: `${Math.min(0.8, sec / 11).toFixed(1)} s` }) : sec < 29 ? gallery({ v: 'after', scroll: 1 + Math.floor((sec - 14) / 3), clock: `${Math.min(36, 8 + Math.round((sec - 14) * 2))} of 36` }) : gallery({ v: 'after', scroll: 5, shown: Math.min(8, 3 + Math.floor((sec - 29) / 2)), clock: 'Desktop only' }); if (taskId === 'TID-12') return chart({ labels: 'good' }); return term(taskId); },
  };
})();
