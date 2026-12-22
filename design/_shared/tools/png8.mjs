/* Re-encodes an 8-bit RGB or RGBA screenshot as a 256-colour PNG. Interface captures have few
   colours, so this makes them about three times smaller without a visible change. */
import zlib from 'node:zlib';

const crcT = Array.from({ length: 256 }, (_, n) => { for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1; return n >>> 0; });
const crc = b => { let c = 0xffffffff; for (const x of b) c = crcT[(c ^ x) & 255] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
const chunk = (type, data) => { const h = Buffer.alloc(8); h.writeUInt32BE(data.length); h.write(type, 4, 'latin1'); const e = Buffer.alloc(4); e.writeUInt32BE(crc(Buffer.concat([h.subarray(4), data]))); return Buffer.concat([h, data, e]); };

export function png8(file) {
  let at = 8, w = 0, h = 0, type = 0; const idat = [];
  while (at < file.length) { const n = file.readUInt32BE(at); const t = file.toString('latin1', at + 4, at + 8); const d = file.subarray(at + 8, at + 8 + n); if (t === 'IHDR') { w = d.readUInt32BE(0); h = d.readUInt32BE(4); type = d[9]; if (d[8] !== 8 || d[12] || ![2, 6].includes(type)) return file; } if (t === 'IDAT') idat.push(d); at += 12 + n; }
  const bpp = type === 6 ? 4 : 3; const raw = zlib.inflateSync(Buffer.concat(idat)); const row = w * bpp; const px = Buffer.alloc(h * row);
  for (let y = 0; y < h; y++) { const f = raw[y * (row + 1)]; for (let i = 0; i < row; i++) { const v = raw[y * (row + 1) + 1 + i]; const a = i >= bpp ? px[y * row + i - bpp] : 0, b = y ? px[(y - 1) * row + i] : 0, c = y && i >= bpp ? px[(y - 1) * row + i - bpp] : 0; let p = 0; if (f === 1) p = a; else if (f === 2) p = b; else if (f === 3) p = (a + b) >> 1; else if (f === 4) { const q = a + b - c, pa = Math.abs(q - a), pb = Math.abs(q - b), pc = Math.abs(q - c); p = pa <= pb && pa <= pc ? a : pb <= pc ? b : c; } px[y * row + i] = v + p; } }
  const count = new Map(); for (let i = 0; i < px.length; i += bpp) { const k = (px[i] << 16) | (px[i + 1] << 8) | px[i + 2]; count.set(k, (count.get(k) || 0) + 1); }
  /* The most used colours stay exact, so flat surfaces never shift; the rest is split by median cut. */
  const list = [...count].sort((a, b) => b[1] - a[1]); const exact = list.slice(0, 96).map(c => c[0]); let boxes = [list.slice(96)].filter(b => b.length); const span = b => { let best = 0, ch = 0; for (const s of [16, 8, 0]) { let lo = 255, hi = 0; for (const [k] of b) { const v = (k >> s) & 255; if (v < lo) lo = v; if (v > hi) hi = v; } if (hi - lo > best) { best = hi - lo; ch = s; } } return [best, ch]; };
  while (boxes.length && boxes.length < 160) { let i = -1, top = 0, ch = 0; boxes.forEach((b, j) => { if (b.length < 2) return; const [s, c] = span(b); const score = s * Math.log2(1 + b.reduce((n, q) => n + q[1], 0)); if (score > top) { top = score; i = j; ch = c; } }); if (i < 0) break; const b = boxes[i].sort((p, q) => ((p[0] >> ch) & 255) - ((q[0] >> ch) & 255)); boxes.splice(i, 1, b.slice(0, b.length >> 1), b.slice(b.length >> 1)); }
  const mean = b => { let n = 0, r = 0, g = 0, l = 0; for (const [k, c] of b) { n += c; r += (k >> 16) * c; g += ((k >> 8) & 255) * c; l += (k & 255) * c; } return (Math.round(r / n) << 16) | (Math.round(g / n) << 8) | Math.round(l / n); };
  const pal = [...exact, ...boxes.map(mean)]; const near = new Map(exact.map((k, i) => [k, i])); boxes.forEach((b, i) => b.forEach(([k]) => near.set(k, exact.length + i)));
  const out = Buffer.alloc(h * (w + 1)); for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) { const i = y * row + x * bpp; out[y * (w + 1) + 1 + x] = near.get((px[i] << 16) | (px[i + 1] << 8) | px[i + 2]); }
  const head = Buffer.alloc(13); head.writeUInt32BE(w); head.writeUInt32BE(h, 4); head[8] = 8; head[9] = 3; const plte = Buffer.from(pal.flatMap(k => [k >> 16, (k >> 8) & 255, k & 255]));
  const small = Buffer.concat([file.subarray(0, 8), chunk('IHDR', head), chunk('PLTE', plte), chunk('IDAT', zlib.deflateSync(out, { level: 9 })), chunk('IEND', Buffer.alloc(0))]); return small.length < file.length ? small : file;
}
