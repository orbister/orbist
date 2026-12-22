/* Writes everything that is derived from flows.json and the prototype:
     flows.data.js (the same data as a script, because file:// cannot fetch JSON),
     flows/<area>.svg (readable on GitHub), flows/<area>.webp (thumbnails), captures/*.png.
     node design/_shared/tools/render.mjs [design ...] [--data] [--check]
   --data writes only the data and SVG files. --check fails if they are out of date. */
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { launch } from './browser.mjs';
import { root, DESIGNS } from './check.mjs';
import { png8 } from './png8.mjs';
import '../flow.js';

const args = process.argv.slice(2); const want = args.filter(a => !a.startsWith('--')); const dataOnly = args.includes('--data') || args.includes('--check'); const checkOnly = args.includes('--check');
const CAPS = [['01-workspace', '#/?scene=busy'], ['02-calm', '#/?scene=calm'], ['03-permission', '#/card/a1?scene=busy'], ['04-question', '#/card/q1?scene=busy'], ['05-merge', '#/card/m1?scene=busy'], ['06-proof', '#/review/FER-31?scene=busy'], ['07-task', '#/task/TID-14?scene=busy'], ['08-everything-at-once', '#/?scene=many'], ['09-settings', '#/set/general?scene=busy'], ['10-limits', '#/set/limits?scene=busy'], ['11-accounts', '#/set/accounts?scene=busy'], ['12-project', '#/set/projects/fern?scene=busy'], ['13-first-start', '#/?scene=first'], ['14-saved-data', '#/?scene=store']];
const EXTRA = [['20-workspace-german', '#/?scene=busy&lang=de&theme=light'], ['21-workspace-arabic', '#/?scene=busy&lang=ar&theme=light'], ['22-workspace-longest-text', '#/?scene=busy&lang=long&theme=light'], ['23-workspace-150', '#/?scene=busy&scale=150&theme=light'], ['24-narrow', '#/?scene=busy&size=narrow&theme=light', 620, 860]];
const PHONE = [['30-phone', '#/?scene=busy&size=phone&theme=light'], ['31-phone-request', '#/card/a1?scene=busy&size=phone&theme=light'], ['32-phone-offline', '#/?scene=busy&size=phone&theme=dark&fail=offline']];
const DARK = ['01-workspace', '03-permission', '06-proof', '09-settings', '11-accounts'];
let bad = 0;
const put = (file, text) => { const old = fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : null; if (old === text) return; if (checkOnly) { console.log('out of date: ' + path.relative(root, file)); bad++; return; } fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, text); };

const browser = dataOnly ? null : await launch();
for (const id of want.length ? want : DESIGNS) {
  const dir = path.join(root, id); const f = JSON.parse(fs.readFileSync(path.join(dir, 'flows.json'))); const areas = f.areas.filter(a => Object.values(f.nodes).some(n => n.area === a.id)); const sprites = {}; const CW = 320, CH = 200, COLS = 5;
  for (const a of areas) { const list = Object.keys(f.nodes).filter(k => f.nodes[k].area === a.id && !['if', 'start'].includes(f.nodes[k].kind)); const rows = Math.ceil(list.length / COLS); list.forEach((k, i) => (sprites[k] = { src: `flows/${a.id}.webp`, x: (i % COLS) * CW, y: Math.floor(i / COLS) * CH, w: CW, h: CH, W: COLS * CW, H: rows * CH })); }
  put(path.join(dir, 'flows.data.js'), `/* Made from flows.json by design/_shared/tools/render.mjs. Do not edit. */\nwindow.FLOWS = ${JSON.stringify(f)};\nwindow.SPRITES = ${JSON.stringify(sprites)};\n`); areas.forEach(a => put(path.join(dir, 'flows', `${a.id}.svg`), globalThis.FLOW.file(f, a.id)));
  if (dataOnly) { console.log(`${id}: data ${checkOnly ? 'checked' : 'written'}`); continue; }
  const page = await browser.page(1440, 900); await page.goto(pathToFileURL(path.join(dir, 'index.html')).href + '?bare=1&still=1#/?scene=busy&theme=light'); fs.mkdirSync(path.join(dir, 'captures'), { recursive: true });
  const show = (at, steps) => page.run(`(async()=>{RT.auto=false;await RT.open(${JSON.stringify(at)});for(const s of ${JSON.stringify(steps || [])})await RT.step(s);await new Promise(r=>setTimeout(r,16))})()`);
  for (const a of areas) {
    const list = Object.keys(sprites).filter(k => f.nodes[k].area === a.id); if (!list.length) continue; const rows = Math.ceil(list.length / COLS);
    await page.run(`window.cv=Object.assign(document.createElement('canvas'),{width:${CW * COLS},height:${rows * CH}});window.cx=cv.getContext('2d');cx.fillStyle='#8b8d90';cx.fillRect(0,0,cv.width,cv.height);1`);
    for (const k of list) { const n = f.nodes[k]; const ph = n.at.includes('size=phone'); await page.size(ph ? 390 : 1440, ph ? 780 : 900); await show(n.at + (/theme=/.test(n.at) ? '' : '&theme=light'), n.do); const b = await page.shot({ format: 'jpeg', quality: 88 }); const s = sprites[k]; await page.run(`new Promise(r=>{const i=new Image();i.onload=()=>{cx.imageSmoothingQuality='high';if(${ph})cx.drawImage(i,${s.x}+110,${s.y},100,200);else cx.drawImage(i,${s.x},${s.y},${CW},${CH});r(1)};i.src='data:image/jpeg;base64,${b.toString('base64')}'})`); }
    const data = await page.run(`cv.toDataURL('image/webp',.55)`); fs.writeFileSync(path.join(dir, 'flows', `${a.id}.webp`), Buffer.from(data.split(',')[1], 'base64'));
  }
  const cap = async (name, at, w = 1440, h = 900, steps) => { await page.size(w, h); await show(at, steps); fs.writeFileSync(path.join(dir, 'captures', name + '.png'), png8(await page.shot())); };
  for (const [n, at] of CAPS) { await cap(`${n}-light`, at + '&theme=light'); if (DARK.includes(n)) await cap(`${n}-dark`, at + '&theme=dark'); } for (const [n, at, w, h] of EXTRA) await cap(n, at, w, h); for (const [n, at] of PHONE) await cap(n, at, 390, 780);
  if (page.errors.length) { console.log(page.errors.slice(0, 5)); bad++; }
  const kb = ['captures', 'flows'].reduce((s, d) => s + fs.readdirSync(path.join(dir, d)).filter(x => !x.endsWith('.svg')).reduce((q, x) => q + fs.statSync(path.join(dir, d, x)).size, 0), 0); console.log(`${id}: ${Math.round(kb / 1024)} KB of images`);
}
if (browser) await browser.close(); process.exit(bad ? 1 : 0);
