/* Proves that a design's flow tree is complete and true.
     node design/_shared/tools/check.mjs [design ...]
   Fails when a flows.json lacks a coverage entry, has an edge to a missing node, a view nobody can
   reach, a dead end, a condition with fewer than two branches, an edge whose step or outcome does not
   work in the prototype, or when any drawn control has no handler. */
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { launch } from './browser.mjs';

export const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
export const DESIGNS = ['strip-bay', 'lights-out', 'workbench', 'contact-sheet', 'mixing-desk'];
const want = process.argv.slice(2).filter(a => !a.startsWith('-')); const only = (process.argv.find(a => a.startsWith('--only=')) || '').slice(7);
const coverage = JSON.parse(fs.readFileSync(path.join(root, '_shared/coverage.json')));
const patch = (at, set = {}) => { const [r, q] = at.split('?'); const p = new URLSearchParams(q); Object.entries(set).forEach(([k, v]) => p.set(k, v)); return `${r}?${p}`; };
const routeOf = at => decodeURIComponent(at.replace(/^#\/?/, '').split('?')[0]);

function shape(f) {
  const bad = []; const N = f.nodes; const out = {};
  f.edges.forEach(e => { if (!N[e.from]) bad.push(`edge ${e.id}: no node ${e.from}`); if (!N[e.to]) bad.push(`edge ${e.id}: no node ${e.to}`); (out[e.from] ||= []).push(e); });
  const ids = new Set(); f.edges.forEach(e => { if (ids.has(e.id)) bad.push(`edge id used twice: ${e.id}`); ids.add(e.id); if (N[e.from]?.kind === 'if' ? !e.when : !e.on || !e.result) bad.push(`edge ${e.id}: no label or result`); });
  const seen = new Set(); const go = id => { if (seen.has(id) || !N[id]) return; seen.add(id); (out[id] || []).forEach(e => go(e.to)); }; Object.entries(N).filter(([, n]) => n.kind === 'start').forEach(([id]) => go(id));
  Object.entries(N).forEach(([id, n]) => {
    if (!seen.has(id)) bad.push(`nobody can reach ${id}`);
    if (n.kind === 'if') { if ((out[id] || []).length < 2) bad.push(`condition ${id} has fewer than two branches`); return; }
    if (n.same && !N[n.same]) bad.push(`${id}: same as a missing view ${n.same}`);
    if (!(out[id] || []).length && !n.same) bad.push(`${id} is a dead end`);
    if (!n.at || !n.at.startsWith('#/')) bad.push(`${id} has no address`);
  });
  const got = new Set([...Object.values(N).flatMap(n => n.covers || []), ...f.edges.flatMap(e => e.covers || [])]); const known = new Set(coverage.map(c => c.id));
  coverage.filter(c => !got.has(c.id)).forEach(c => bad.push(`missing coverage: ${c.id} (${c.what})`)); got.forEach(c => { if (!known.has(c)) bad.push(`unknown coverage id: ${c}`); });
  coverage.filter(c => c.kind === 'interaction').forEach(c => { if (got.has(c.id) && !f.edges.some(e => (e.covers || []).includes(c.id))) bad.push(`${c.id} is an interaction and needs an edge`); });
  return bad;
}

const inPage = `window.CHECK = {
  dead() { const known = r => { const [a, b, c] = r.split('?')[0].split('/'); if (a === '') return true; if (a === 'card') return !!MOCK.S.cards[b]; if (a === 'task' || a === 'review') return !!MOCK.S.tasks[b]; if (a === 'set') return !b || (SETTINGS.pages.some(p => p.key === b) && (!c || !!MODEL.detail(b, c))) || !!(DESIGN.known && DESIGN.known(r)); return ['find', 'history', 'know'].includes(a) || !!(DESIGN.known && DESIGN.known(r)); };
    const out = []; document.querySelectorAll('#stage button, #stage a, #stage input, #stage select, #stage textarea, #stage [role=button], #stage [role=switch], #stage [role=radio], #stage [role=tab], #stage [role=slider]').forEach(e => { const d = e.dataset; let ok = false; if (d.act) ok = MOCK.has(d.act); else if (d.go !== undefined) ok = known(d.go); else if (d.ui) { const n = d.ui.split(':')[0]; ok = !!((DESIGN.ui && DESIGN.ui[n]) || RT.UI[n]); } else if (d.in) ok = true; else if (d.submit) ok = !!e.closest('form[data-act]'); if (!ok) out.push((e.textContent || e.getAttribute('aria-label') || e.nodeName).trim().slice(0, 40) + ' ' + (d.k || '')); if (!(e.textContent.trim() || e.getAttribute('aria-label'))) out.push('no name: ' + (d.k || e.nodeName)); }); return out; },
  async at(url, steps) { RT.auto = false; await RT.open(url); for (const s of steps || []) await RT.step(s); return true; },
  async run(url, steps, expect, covers, route) { try { await this.at(url, steps); } catch (e) { return 'step failed: ' + e.message; } if (expect) { try { if (!RT.check(expect)) return 'check failed: ' + expect; } catch (e) { return 'check error: ' + e.message; } } const miss = (covers || []).filter(c => !RT.check('cov(' + JSON.stringify(c) + ')')); if (miss.length) return 'not on screen: ' + miss.join(', '); if (route !== null && route !== undefined && RT.U.route !== route) return 'went to "' + RT.U.route + '", expected "' + route + '"'; return ''; }
};1`;

async function live(f, page) {
  const bad = []; const N = f.nodes; const kind = Object.fromEntries(coverage.map(c => [c.id, c.kind])); const seeable = n => (n.covers || []).filter(c => kind[c] !== 'interaction'); let ran = 0; const dead = new Map();
  const verify = async (label, url, steps, to) => { const n = N[to]; ran++; const r = await page.run(`CHECK.run(${JSON.stringify(url)}, ${JSON.stringify(steps)}, ${JSON.stringify(n.check || '')}, ${JSON.stringify(seeable(n))}, ${JSON.stringify(n.check || n.same ? null : routeOf(n.at))})`); if (r) bad.push(`${label}: ${r}`); };
  for (const [id, n] of Object.entries(N)) { if (n.kind === 'if' || n.kind === 'start' || (only && !id.startsWith(only))) continue; await verify(`node ${id}`, n.at, n.do || [], id); for (const d of await page.run('CHECK.dead()')) dead.set(d, id); if (page.errors.length) bad.push(`node ${id}: ${page.errors.splice(0).join(' | ').slice(0, 300)}`); }
  const out = {}; f.edges.forEach(e => (out[e.from] ||= []).push(e));
  const follow = async (label, url, steps, to) => { if (N[to].kind !== 'if') return verify(label, url, steps, to); for (const b of out[to] || []) { if (b.jump) { await verify(`${label} > ${b.when}`, N[b.to].at, N[b.to].do || [], b.to); continue; } await follow(`${label} > ${b.when}`, patch(url, b.set), [...steps, ...(b.do || [])], b.to); } };
  for (const e of f.edges) { const from = N[e.from]; if (from.kind === 'if' || (only && !e.id.startsWith(only))) continue; if (e.event || e.set) { await verify(`edge ${e.id}`, N[e.to].at, N[e.to].do || [], e.to); continue; } await follow(`edge ${e.id}`, from.at, [...(from.do || []), ...(e.do || [])], e.to); if (page.errors.length) bad.push(`edge ${e.id}: ${page.errors.splice(0).join(' | ').slice(0, 300)}`); }
  for (const s of f.scenarios) { if (only) break; try { await page.run(`CHECK.at(${JSON.stringify(s.at)}, [])`); for (const [i, q] of s.steps.entries()) { ran++; const r = await page.run(`(async()=>{try{for(const o of ${JSON.stringify(q.do)})await RT.step(o);return RT.check(${JSON.stringify(q.check || 'true')})?'':'check failed'}catch(e){return e.message}})()`); if (r) { bad.push(`scenario ${s.id} step ${i + 1}: ${r}`); break; } } } catch (e) { bad.push(`scenario ${s.id}: ${e.message}`); } }
  dead.forEach((id, d) => bad.push(`control without a handler on ${id}: ${d}`)); return { bad, ran };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  let fail = 0; const browser = await launch();
  for (const id of want.length ? want : DESIGNS) {
    const file = path.join(root, id, 'flows.json'); if (!fs.existsSync(file)) { console.log(`${id}: no flows.json`); fail++; continue; }
    const f = JSON.parse(fs.readFileSync(file)); const bad = shape(f); const page = await browser.page(1440, 900); await page.goto(pathToFileURL(path.join(root, id, 'index.html')).href + '?bare=1&still=1#/?scene=busy&theme=light'); await page.run(inPage); const r = await live(f, page); bad.push(...r.bad);
    const v = Object.values(f.nodes); console.log(`${id}: ${v.filter(n => n.kind !== 'if').length} views and states, ${v.filter(n => n.kind === 'if').length} conditions, ${f.edges.length} edges, ${f.scenarios.length} scripts, ${coverage.length} coverage entries, ${r.ran} runs, ${bad.length} problems`); bad.forEach(b => console.log('  - ' + b)); fail += bad.length;
  }
  await browser.close(); process.exit(fail ? 1 : 0);
}
