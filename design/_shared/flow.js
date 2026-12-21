/* Draws a flow tree from flows.json: views as boxes, interactions as labelled arrows, conditions as
   diamonds. A link to something already drawn ends in a small tag, so the picture stays a tree.
   The browser page and the static SVG files use this same code. */
(function (G) {
  const W = { view: 200, state: 200, if: 176, ref: 190, start: 120 }; const GAP = 236, PAD = 24;
  const esc = s => String(s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  const wrap = (s, n) => { const out = ['']; String(s).split(' ').forEach(w => { const l = out[out.length - 1]; if ((l + ' ' + w).trim().length > n) out.push(w); else out[out.length - 1] = (l + ' ' + w).trim(); }); return out.filter(Boolean); };
  const plan = (f, area, thumbs) => {
    const N = f.nodes; const out = {}; f.edges.forEach(e => (out[e.from] ||= []).push(e)); const mine = Object.keys(N).filter(k => N[k].area === area); const inside = new Set(mine); const fromIn = new Set(f.edges.filter(e => inside.has(e.from) && inside.has(e.to) && !/>back$/.test(e.id)).map(e => e.to));
    const H = k => (k === 'if' ? 70 : k === 'ref' ? 30 : k === 'start' ? 46 : thumbs ? 166 : 54); const done = new Set(); const rows = [];
    const roots = mine.filter(k => !fromIn.has(k)); if (!roots.length) roots.push(mine[0]);
    const grow = (id, depth) => { done.add(id); const n = N[id]; const node = { id, depth, kind: n.kind, h: H(n.kind), kids: [] }; for (const e of out[id] || []) node.kids.push({ e }); return node; };
    /* breadth first, so a node hangs from its nearest parent */
    const forest = []; const walk = start => { const root = grow(start, 0); const q = [root]; while (q.length) { const at = q.shift(); for (const k of at.kids) { if (inside.has(k.e.to) && !done.has(k.e.to)) { k.node = grow(k.e.to, at.depth + 1); q.push(k.node); } else k.node = { id: k.e.to, depth: at.depth + 1, kind: 'ref', h: H('ref'), kids: [] }; } } forest.push(root); };
    roots.forEach(r => { if (!done.has(r)) walk(r); }); mine.forEach(k => { if (!done.has(k)) walk(k); });
    let y = PAD; const gapY = 18; const place = n => { if (!n.kids.length) { n.y = y; y += n.h + gapY; } else { const top = y; n.kids.forEach(k => place(k.node)); const a = n.kids[0].node, b = n.kids[n.kids.length - 1].node; n.y = (a.y + a.h / 2 + b.y + b.h / 2) / 2 - n.h / 2; if (n.y < top) n.y = top; if (n.y + n.h + gapY > y) y = n.y + n.h + gapY; } n.x = PAD + n.depth * (200 + GAP); rows.push(n); };
    forest.forEach(r => { place(r); y += 14; }); const w = Math.max(...rows.map(r => r.x + (W[r.kind] || 200))) + PAD; return { rows, w, h: y + PAD };
  };
  const svg = (f, area, o = {}) => {
    const p = plan(f, area, !!o.sprite); const N = f.nodes; const names = Object.fromEntries(f.areas.map(a => [a.id, a.title])); let lines = '', boxes = '';
    const text = (x, y, s, c, more) => `<text x="${x}" y="${y}" class="${c}" ${more || ''}>${esc(s)}</text>`;
    for (const n of p.rows) {
      const w = W[n.kind] || 200; const cy = n.y + n.h / 2; const d = N[n.id];
      for (const k of n.kids) {
        const m = k.node; const x1 = n.x + w, x2 = m.x, y2 = m.y + m.h / 2, mx = x1 + 22; const e = k.e;
        lines += `<g class="edge${e.event ? ' ev' : ''}" data-e="${esc(e.id)}"><path d="M${x1} ${cy}H${mx}${Math.abs(y2 - cy) < 1 ? '' : `V${y2}`}H${x2 - 2}"/><path class="tip" d="M${x2 - 9} ${y2 - 4}L${x2 - 1} ${y2}L${x2 - 9} ${y2 + 4}"/>`;
        const lab = e.when ? [e.when] : wrap(`${e.event ? 'By itself: ' : ''}${e.on}`, 34).slice(0, 2); lab.forEach((s, i) => { lines += text(mx + 8, y2 - 6 - (lab.length - 1 - i) * 14, s, e.when ? 'when' : 'on'); });
        if (!e.when) wrap(e.result, 36).slice(0, 2).forEach((s, i) => { lines += text(mx + 8, y2 + 14 + i * 12, s, 'res'); }); lines += '</g>';
      }
      if (n.kind === 'ref') { const lbl = `${d.area === area ? '' : names[d.area] + ': '}${d.title}`; boxes += `<g class="ref" data-n="${esc(n.id)}" tabindex="0" role="link"><rect x="${n.x}" y="${n.y}" width="${w}" height="${n.h}" rx="15"/>${text(n.x + 14, n.y + 19, '↪ ' + (lbl.length > 27 ? lbl.slice(0, 26) + '…' : lbl), 'rt')}</g>`; continue; }
      if (n.kind === 'if') { const L = wrap(d.title, 21); boxes += `<g class="if" data-n="${esc(n.id)}" tabindex="0" role="button" aria-label="${esc(d.title)}"><path d="M${n.x} ${cy}L${n.x + w / 2} ${n.y - 6}L${n.x + w} ${cy}L${n.x + w / 2} ${n.y + n.h + 6}Z"/>${L.map((s, i) => text(n.x + w / 2, cy + 4 + (i - (L.length - 1) / 2) * 14, s, 'ct', 'text-anchor="middle"')).join('')}</g>`; continue; }
      const L = wrap(d.title, 27).slice(0, 2); let pic = ''; const sp = o.sprite && o.sprite[n.id]; if (sp) pic = `<svg x="${n.x + 1}" y="${n.y + 1}" width="198" height="123.75" viewBox="${sp.x} ${sp.y} ${sp.w} ${sp.h}" preserveAspectRatio="xMidYMin slice"><image href="${sp.src}" width="${sp.W}" height="${sp.H}"/></svg>`; const ty = sp ? n.y + 140 : n.y + 22;
      boxes += `<g class="${n.kind}" data-n="${esc(n.id)}" tabindex="0" role="button" aria-label="${esc(d.title)}"><rect x="${n.x}" y="${n.y}" width="${w}" height="${n.h}" rx="5"/>${pic}${L.map((s, i) => text(n.x + 10, (L.length === 1 && !sp ? ty + 9 : ty) + i * 15, s, 'nt')).join('')}</g>`;
    }
    return { w: Math.ceil(p.w), h: Math.ceil(p.h), body: lines + boxes };
  };
  const css = '.edge path{fill:none;stroke:#6d7276;stroke-width:1.4}.edge .tip{stroke-width:1.6}.edge.ev path{stroke-dasharray:5 4}.edge.ev .tip{stroke-dasharray:none}text{font:500 12px system-ui,-apple-system,"Segoe UI",sans-serif;fill:#1d2022}text.on{font-weight:600}text.res{fill:#565c60;font-size:11px;font-weight:400}text.when{fill:#8a3b00;font-weight:700}.view rect,.state rect,.start rect{fill:#fff;stroke:#30353a;stroke-width:1.4}.state rect{stroke:#9aa1a6}.start rect{fill:#1d2022}.start text.nt{fill:#fff}.if path{fill:#ffedc9;stroke:#b26a00;stroke-width:1.4}.ref rect{fill:#e6e9eb;stroke:none}text.rt{font-size:11.5px;fill:#30353a}text.nt{font-weight:600}';
  const file = (f, area) => { const r = svg(f, area); return `<svg xmlns="http://www.w3.org/2000/svg" width="${r.w}" height="${r.h}" viewBox="0 0 ${r.w} ${r.h}" role="img" aria-label="${esc(f.name)}: ${esc(f.areas.find(a => a.id === area).title)}"><style>${css}</style><rect width="100%" height="100%" fill="#f7f8f8"/>${r.body.replace(/ (data-n|data-e|tabindex|role|aria-label)="[^"]*"/g, '')}</svg>\n`; };

  const mount = f => {
    const S = window.SPRITES || {}; const D = document; const q = s => D.querySelector(s); D.title = `${f.name}: flow tree`; let zoom = 0.8, area = null, found = [], at = -1; const count = k => Object.values(f.nodes).filter(n => n.kind === k).length;
    D.body.innerHTML = `<header><b>${esc(f.name)}</b><span>${count('view')} views, ${count('state')} states, ${count('if')} conditions, ${f.edges.length} arrows</span><label>Find <input id="q" type="search" placeholder="A view, a step, a result"></label><output id="n"></output><span class="z"><button id="out" aria-label="Smaller">−</button><button id="fit">Fit</button><button id="in" aria-label="Larger">+</button></span><a href="index.html" target="orbist-demo">Open the demo</a></header><nav>${f.areas.map(a => `<button data-a="${a.id}">${esc(a.title)}</button>`).join('')}<p><i class="k v"></i>View <i class="k s"></i>State <i class="k c"></i>Condition <i class="k r"></i>Shown elsewhere. Dashed: happens by itself.</p></nav><main tabindex="0"><div id="c"></div></main><aside hidden><header><b id="t"></b><button id="x" aria-label="Close">×</button></header><p id="i"></p><iframe title="The demo at this view"></iframe><footer><a id="o" target="orbist-demo">Open full size</a></footer></aside>`;
    const m = q('main'), c = q('#c'); const apply = () => { const s = c.firstChild; if (s) { s.setAttribute('width', s.viewBox.baseVal.width * zoom); s.setAttribute('height', s.viewBox.baseVal.height * zoom); } };
    const show = a => { area = a; const r = svg(f, a, { sprite: S }); c.innerHTML = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${r.w} ${r.h}"><style>${css}</style>${r.body}</svg>`; D.querySelectorAll('nav button').forEach(b => b.setAttribute('aria-current', b.dataset.a === a)); apply(); m.scrollTo(0, 0); };
    const address = id => { const n = f.nodes[id]; const d = n.do && n.do.length ? `&do=${encodeURIComponent(JSON.stringify(n.do))}` : ''; return n.at + d; };
    const openNode = id => {
      const n = f.nodes[id]; if (n.area !== area) show(n.area); const g = [...c.querySelectorAll('[data-n]')].find(e => e.dataset.n === id && !e.classList.contains('ref')); D.querySelectorAll('.sel').forEach(e => e.classList.remove('sel')); if (g) g.classList.add('sel');
      const A = q('aside'); q('#t').textContent = n.title; const ins = f.edges.filter(e => e.to === id), outs = f.edges.filter(e => e.from === id); A.hidden = false; A.classList.toggle('cond', n.kind === 'if'); if (location.hash !== '#' + id) history.replaceState(null, '', '#' + id); if (g) g.scrollIntoView({ block: 'center', inline: 'center' });
      if (n.kind === 'if') { q('#i').textContent = outs.map(e => `${e.when}: ${f.nodes[e.to].title}`).join('. '); return; }
      q('#i').textContent = ins.length ? `Reached by: ${[...new Set(ins.map(e => e.on || `${f.nodes[e.from].title} ${e.when}`))].slice(0, 3).join('; ')}` : 'Where it starts'; const u = address(id); q('#o').href = 'index.html' + u; const fr = q('iframe'); fr.src = 'about:blank'; setTimeout(() => (fr.src = 'index.html?bare=1' + u), 30);
    };
    c.addEventListener('click', e => { const g = e.target.closest('[data-n]'); if (g) openNode(g.dataset.n); }); c.addEventListener('keydown', e => { const g = e.target.closest('[data-n]'); if (g && (e.key === 'Enter' || e.key === ' ')) { e.preventDefault(); openNode(g.dataset.n); } }); q('nav').addEventListener('click', e => { if (e.target.dataset.a) show(e.target.dataset.a); }); q('#x').onclick = () => { q('aside').hidden = true; m.focus(); };
    const z = v => { const k = v / zoom; const x = (m.scrollLeft + m.clientWidth / 2) * k - m.clientWidth / 2, y = (m.scrollTop + m.clientHeight / 2) * k - m.clientHeight / 2; zoom = v; apply(); m.scrollTo(x, y); }; q('#in').onclick = () => z(Math.min(2, zoom * 1.25)); q('#out').onclick = () => z(Math.max(0.15, zoom / 1.25)); q('#fit').onclick = () => { const v = c.firstChild.viewBox.baseVal; z(Math.max(0.15, Math.min(m.clientWidth / v.width, m.clientHeight / v.height, 1))); };
    m.addEventListener('wheel', e => { if (e.ctrlKey || e.metaKey) { e.preventDefault(); z(Math.max(0.15, Math.min(2, zoom * (e.deltaY < 0 ? 1.1 : 0.9)))); } }, { passive: false });
    let drag = null; m.addEventListener('pointerdown', e => { if (!e.target.closest('[data-n]') && e.button === 0) { drag = [e.clientX, e.clientY, m.scrollLeft, m.scrollTop]; m.setPointerCapture(e.pointerId); } }); m.addEventListener('pointermove', e => { if (drag) m.scrollTo(drag[2] - e.clientX + drag[0], drag[3] - e.clientY + drag[1]); }); m.addEventListener('pointerup', () => (drag = null));
    const seek = step => { const v = q('#q').value.trim().toLowerCase(); if (!step) { found = v ? [...new Set([...Object.keys(f.nodes).filter(k => f.nodes[k].title.toLowerCase().includes(v) || (f.nodes[k].covers || []).some(x => x.includes(v))), ...f.edges.filter(e => (e.on || '').toLowerCase().includes(v) || (e.result || '').toLowerCase().includes(v)).map(e => e.to)])] : []; at = -1; } q('#n').textContent = v ? (found.length ? `${found.length} found, Enter for the next` : 'Nothing found') : ''; if (step && found.length) { at = (at + 1) % found.length; openNode(found[at]); q('#n').textContent = `${at + 1} of ${found.length}`; q('#q').focus(); } };
    q('#q').addEventListener('input', () => seek(0)); q('#q').addEventListener('keydown', e => { if (e.key === 'Enter') seek(1); });
    show(f.areas[0].id); const h = decodeURIComponent(location.hash.slice(1)); if (f.nodes[h]) openNode(h);
  };
  G.FLOW = { svg, file, css, mount };
})(typeof window === 'undefined' ? globalThis : window);
