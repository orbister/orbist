/* Looks at every view and state of a design in several conditions and reports what people would trip over:
   text under WCAG AA contrast, text or controls outside the window, covered or tiny controls, and
   controls the Tab key never reaches.
     node design/_shared/tools/audit.mjs [design ...] [--quick] */
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { launch } from './browser.mjs';
import { root, DESIGNS } from './check.mjs';

const want = process.argv.slice(2).filter(a => !a.startsWith('-')); const quick = process.argv.includes('--quick');
const LOOK = `window.LOOK = () => { const out = []; const box = document.querySelector(document.documentElement.dataset.show === 'phone' ? '#phone' : '#desk'); const B = box.getBoundingClientRect(); const zoom = MOCK.get('scale') / 100;
  const cv = document.createElement('canvas').getContext('2d', { willReadFrequently: true }); const parse = c => { cv.clearRect(0, 0, 1, 1); cv.fillStyle = '#000'; cv.fillStyle = c; cv.fillRect(0, 0, 1, 1); const d = cv.getImageData(0, 0, 1, 1).data; return [d[0], d[1], d[2], d[3] / 255]; };
  const mix = (a, b) => [0, 1, 2].map(i => a[i] * a[3] + b[i] * (1 - a[3])); const lum = c => { const f = c.map(v => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }); return 0.2126 * f[0] + 0.7152 * f[1] + 0.0722 * f[2]; }; const ratio = (a, b) => { const x = lum(a), y = lum(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); };
  const bgOf = e => { const stack = []; for (let n = e; n; n = n.parentElement) { const s = getComputedStyle(n); const c = parse(s.backgroundColor); if (s.backgroundImage !== 'none' && c[3] < 1 && !stack.length) return null; if (c[3] > 0) { stack.push(c); if (c[3] === 1) break; } } let b = [255, 255, 255]; stack.reverse().forEach(c => (b = mix(c, b))); return b; };
  const scrolls = (e, axis) => { for (let n = e.parentElement; n && n !== box; n = n.parentElement) { const s = getComputedStyle(n)['overflow' + axis]; if (s === 'auto' || s === 'scroll') return n; } return null; };
  const name = e => (e.innerText || e.getAttribute('aria-label') || '').trim().replace(/\\s+/g, ' ').slice(0, 36) + ' <' + e.className.toString().slice(0, 24) + '>';
  const walk = document.createTreeWalker(box, NodeFilter.SHOW_TEXT); const seen = new Set();
  while (walk.nextNode()) { const t = walk.currentNode; if (!t.nodeValue.trim()) continue; const e = t.parentElement; if (e.closest('svg, .sr, [aria-hidden=true]') || seen.has(e)) continue; const s = getComputedStyle(e); if (s.visibility === 'hidden') continue; const r = document.createRange(); r.selectNodeContents(t); const q = r.getBoundingClientRect(); if (q.width < 1 || q.height < 1) continue; seen.add(e);
    let op = 1; for (let n = e; n && n !== box; n = n.parentElement) op *= Number(getComputedStyle(n).opacity); const bg = bgOf(e); if (bg) { const f = parse(s.color); f[3] *= op; const k = ratio(mix(f, bg), bg); const px = parseFloat(s.fontSize); const big = px >= 24 || (px >= 18.66 && Number(s.fontWeight) >= 700); if (k < (big ? 3 : 4.5) - 0.02) out.push('contrast ' + k.toFixed(2) + ': ' + name(e)); }
    if (!scrolls(e, 'X') && (q.right > B.right + 1.5 || q.left < B.left - 1.5)) out.push('outside window: ' + name(e)); let c = e; for (let i = 0; i < 4 && c && c !== box; i++, c = c.parentElement) { const cs = getComputedStyle(c); if (cs.overflowX === 'hidden' && cs.textOverflow !== 'ellipsis' && c.scrollWidth > c.clientWidth + 2) { out.push('cut off: ' + name(e)); break; } } if (parseFloat(s.fontSize) < 11) out.push('tiny text: ' + name(e)); }
  box.querySelectorAll('button, input, textarea, [role=slider]').forEach(e => { const r = e.getBoundingClientRect(); if (r.width < 1) return; if ((r.width < 24 * 0.99 || r.height < 24 * 0.99) && e.type !== 'range') out.push('small target ' + Math.round(r.width) + 'x' + Math.round(r.height) + ': ' + name(e)); if (e.nodeName === 'BUTTON' && e.scrollWidth > e.clientWidth + 3 && getComputedStyle(e).overflow !== 'visible') out.push('label cut: ' + name(e)); const cx = r.left + r.width / 2, cy = r.top + r.height / 2; if (cx < B.left || cx > B.right) out.push('control outside window: ' + name(e)); if (e.tabIndex < 0) out.push('not in tab order: ' + name(e)); });
  return [...new Set(out)]; };1`;
const modes = quick ? [['light', 'theme=light', 1440, 900], ['dark', 'theme=dark', 1440, 900]] : [['light', 'theme=light', 1440, 900], ['dark', 'theme=dark', 1440, 900], ['smallest window', 'theme=light', 1000, 700], ['150%', 'theme=light&scale=150', 1440, 900], ['narrow', 'theme=light&size=narrow', 1000, 800], ['German', 'theme=light&lang=de', 1440, 900], ['Arabic', 'theme=light&lang=ar', 1440, 900], ['longest text', 'theme=light&lang=long', 1440, 900], ['longest text 150%', 'theme=dark&lang=long&scale=150', 1440, 900]];

let fail = 0; const browser = await launch();
for (const id of want.length ? want : DESIGNS) {
  const f = JSON.parse(fs.readFileSync(path.join(root, id, 'flows.json'))); const page = await browser.page(); await page.goto(pathToFileURL(path.join(root, id, 'index.html')).href + '?bare=1&still=1#/?scene=busy'); await page.run(LOOK); const found = new Map(); let looks = 0;
  for (const [mode, q, w, h] of modes) for (const [nid, n] of Object.entries(f.nodes)) {
    if (!n.at) continue; const phone = n.at.includes('size=phone'); if (phone && ['narrow', 'smallest window', '150%', 'longest text 150%'].includes(mode)) continue; if (/theme=|lang=|scale=/.test(n.at) && mode !== 'light') continue; await page.size(phone ? 390 : w, phone ? 844 : h); looks++;
    const r = await page.run(`(async()=>{RT.auto=false;await RT.open(${JSON.stringify(n.at + '&' + (phone ? q.replace(/size=\w+/, '') : q))});try{for(const s of ${JSON.stringify(n.do || [])})await RT.step(s)}catch(e){return ['step failed in ${mode}: '+e.message]}return LOOK()})()`); r.forEach(x => { const k = `${mode} · ${x}`; if (!found.has(k)) found.set(k, []); found.get(k).push(nid); }); if (page.errors.length) found.set('error · ' + page.errors.splice(0).join(' ').slice(0, 200), [nid]);
  }
  /* Tab through the main screens with real key presses: every visible control must be reached. */
  await page.size(1440, 900); const lost = [];
  for (const nid of ['home', 'card.approval', 'review.proof', 'set.home', 'set.limits', 'acct.list', 'find.open', 'task.record']) { const n = f.nodes[nid]; await page.run(`RT.open(${JSON.stringify(n.at)}).then(()=>1)`); const all = await page.run(`(()=>{document.activeElement.blur();const l=[...document.querySelectorAll('#desk button,#desk input,#desk textarea')].filter(e=>e.getClientRects().length&&!e.disabled);l.forEach((e,i)=>e.setAttribute('data-hold',i));window.HIT=new Set();return l.length})()`); for (let i = 0; i < all + 14; i++) { await page.key('Tab'); await page.run(`(()=>{const e=document.activeElement;if(e&&e.dataset.hold)HIT.add(e.dataset.hold)})()`); } const miss = await page.run(`[...document.querySelectorAll('#desk [data-hold]')].filter(e=>!HIT.has(e.dataset.hold)).map(e=>(e.dataset.k||e.dataset.in||'').slice(0,40))`); miss.forEach(m => lost.push(`${nid}: ${m}`)); }
  const n = found.size + lost.length; fail += n; console.log(`${id}: ${looks} looks, ${found.size} findings, ${lost.length} controls Tab misses`); [...found].sort((a, b) => b[1].length - a[1].length).slice(0, 60).forEach(([k, v]) => console.log(`  - ${k}  (${v.length}: ${v.slice(0, 3).join(', ')})`)); lost.slice(0, 20).forEach(l => console.log('  - Tab misses ' + l));
}
await browser.close(); process.exit(fail ? 1 : 0);
