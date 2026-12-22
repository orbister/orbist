/* Pets: the rig. Every pet is a stack of one-colour layers, so each layer is one tinted SVG sprite in GPUI.
   Box 120 x 120, ground line at y = 110. pose(state, t) returns plain numbers; the same table drives motion and stills. */
"use strict";
const Pets = (() => {
  const rand = seed => () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  const f = n => n.toFixed(1);

  // Closed Catmull-Rom curve through the control points, sampled evenly.
  function curve(points, closed = true) {
    const out = [], n = points.length;
    for (let i = 0; i < (closed ? n : n - 1); i++) {
      const at = k => closed ? points[(k + n) % n] : points[Math.max(0, Math.min(n - 1, k))];
      const [a, b, c, d] = [at(i - 1), at(i), at(i + 1), at(i + 2)];
      for (let s = 0; s < 14; s++) {
        const t = s / 14, u = t * t, v = u * t;
        out.push([0, 1].map(k => .5 * (2 * b[k] + (c[k] - a[k]) * t + (2 * a[k] - 5 * b[k] + 4 * c[k] - d[k]) * u + (3 * b[k] - a[k] - 3 * c[k] + d[k]) * v)));
      }
    }
    return out;
  }
  const circle = (x, y, r, ry = r) => Array.from({ length: 10 }, (_, i) => [x + r * Math.sin(i * Math.PI / 5), y - ry * Math.cos(i * Math.PI / 5)]);
  const mirror = half => [...half, ...half.slice().reverse().filter(([x]) => x !== 60).map(([x, y]) => [120 - x, y])];

  // Fur: walk the outline and replace each short stretch with one tuft. `fall` bends tufts toward the ground.
  function fur(points, { len = 4, step = 5, fall = .7, seed = 7, vary = .5, long } = {}) {
    const line = curve(points), next = rand(seed), stops = [line[0]];
    let walked = 0;
    for (let i = 1; i < line.length; i++) {
      walked += Math.hypot(line[i][0] - line[i - 1][0], line[i][1] - line[i - 1][1]);
      if (walked >= step) { stops.push(line[i]); walked = 0; }
    }
    if (Math.hypot(stops.at(-1)[0] - stops[0][0], stops.at(-1)[1] - stops[0][1]) < step * .6) stops.pop();
    let path = `M${f(stops[0][0])} ${f(stops[0][1])}`;
    stops.forEach((a, i) => {
      const b = stops[(i + 1) % stops.length], dx = b[0] - a[0], dy = b[1] - a[1], d = Math.hypot(dx, dy) || 1;
      const nx = dy / d, ny = -dx / d, l = (long ? long(i, stops.length) : len) * (1 - vary / 2 + vary * next());
      let vx = nx, vy = ny + fall; const v = Math.hypot(vx, vy) || 1; vx /= v; vy /= v;
      const tip = [(a[0] + b[0]) / 2 + vx * l, (a[1] + b[1]) / 2 + vy * l];
      const side = (vx * dx + vy * dy) >= 0;
      const c1 = side ? [a[0] + nx * l * .8 + dx * .2, a[1] + ny * l * .8 + dy * .2] : [a[0] + nx * l * .2, a[1] + ny * l * .2];
      const c2 = side ? [b[0] + nx * l * .2, b[1] + ny * l * .2] : [b[0] + nx * l * .8 - dx * .2, b[1] + ny * l * .8 - dy * .2];
      path += `Q${f(c1[0])} ${f(c1[1])} ${f(tip[0])} ${f(tip[1])}Q${f(c2[0])} ${f(c2[1])} ${f(b[0])} ${f(b[1])}`;
    });
    return path + "Z";
  }
  // Small cuts in the coat that let the shade layer show through.
  const tufts = list => list.map(([x, y, s = 1]) => `M${x - 4 * s} ${y - 2 * s}q${s} ${4 * s} ${3 * s} ${5 * s}q0 ${-3 * s} ${s} ${-4 * s}q${s} ${3 * s} ${3 * s} ${4 * s}q${s} ${-2 * s} ${s} ${-5 * s}q${-1.5 * s} ${2 * s} ${-3 * s} ${s}q${-2 * s} ${1.5 * s} ${-5 * s} ${-s}Z`).join("");
  const curl = (x, y, r, turn = 1) => `M${x - r * turn} ${y + r * .4}A${r} ${r} 0 1 ${turn > 0 ? 1 : 0} ${x + r * .6 * turn} ${y + r * .7}A${r * .6} ${r * .6} 0 0 ${turn > 0 ? 1 : 0} ${x - r * .2 * turn} ${y + r * .1}`;

  const sheepLobes = [[60, 33], [81, 46], [81, 72], [60, 84], [39, 72], [39, 46]];
  const lobes = (r, grow, o) => sheepLobes.map(([x, y], i) => fur(circle(x, y, r + grow), { seed: 11 + i, ...o })).join("") + fur(circle(60, 59, 24), { len: 0, step: 8 });

  /* shade: full coat, main: lit coat, light: face and belly patch, cut: gaps in the coat, eyes: [x, y, half gap, size] */
  const pets = {
    claude: {
      name: "Claude", trait: "sun mane", color: { shade: "#a8482a", main: "#e8925f", light: "#fbdcbc", ink: "#34180d", limb: "#bb5a37" },
      shade: () => fur(circle(60, 61, 31), { step: 8.3, fall: .05, vary: .15, seed: 5, long: i => i % 2 ? 9 : 17 }),
      main: () => fur(circle(60, 62, 29, 28), { len: 5, step: 5.5, fall: .5 }),
      light: () => fur(mirror([[60, 51], [70, 46], [79, 54], [78, 68], [70, 79], [60, 82]]), { len: 3, step: 4.5, seed: 9 }),
      cut: () => tufts([[44, 44, .9], [60, 38, 1], [76, 44, .9]]),
      eyes: [60, 62, 9, 1], shoulder: [34, 66], hip: [49, 85]
    },
    codex: {
      name: "Codex", trait: "six curls", color: { shade: "#7d918d", main: "#f3f5ee", light: "#2b383d", ink: "#f3f5ee", limb: "#5d737b" },
      shade: () => lobes(17, 1.5, { len: 3.5, step: 6 }), main: () => lobes(15.5, 0, { len: 2.5, step: 5 }),
      light: () => fur(mirror([[60, 44], [73, 46], [78, 56], [73, 70], [60, 76]]), { len: 2, step: 4, seed: 4 }),
      curls: () => curl(60, 31, 6) + curl(83, 44, 6, -1) + curl(84, 74, 6, -1) + curl(36, 74, 6) + curl(37, 44, 6) + curl(60, 86, 5),
      eyes: [60, 59, 8, .95], shoulder: [34, 66], hip: [49, 85]
    },
    antigravity: {
      name: "Antigravity", trait: "floats, bright peak", hover: 9, color: { shade: "#2f78ab", main: "#86cbf4", light: "#ff9d6b", ink: "#0f2c42", limb: "#3c86b9" },
      shade: () => fur(mirror([[60, 5], [68, 11], [75, 34], [81, 62], [93, 87], [93, 97], [82, 98], [74, 90], [60, 83]]), { len: 5, step: 6 }),
      main: () => fur(mirror([[60, 8], [66, 14], [72, 36], [77, 62], [88, 86], [88, 92], [82, 93], [74, 85], [60, 78]]), { len: 3.5, step: 5 }),
      light: () => fur(mirror([[60, 7], [65, 11], [68, 20], [64, 23], [60, 21]]), { len: 6, step: 4, fall: 1.6, seed: 3 }),
      cut: () => tufts([[37, 80, .9], [83, 80, .9]]),
      eyes: [60, 53, 8, 1], shoulder: [38, 62], hip: [47, 86]
    },
    muse: {
      name: "Muse", trait: "loop ears", color: { shade: "#1f479f", main: "#4d86ee", light: "#d6e5ff", ink: "#0e2250", limb: "#2f5fce" },
      shade: () => fur(circle(60, 69, 27, 25), { len: 5, step: 6 }) + loop(37, 34, 24, 16, 24, 4) + loop(83, 34, 24, 16, -24, 6),
      main: () => fur(circle(60, 68, 25, 23), { len: 4, step: 5 }) + loop(37, 34, 21.5, 13.5, 24, 5, 3) + loop(83, 34, 21.5, 13.5, -24, 8, 3),
      light: () => fur(mirror([[60, 60], [70, 57], [77, 65], [74, 77], [60, 83]]), { len: 3, step: 4.5 }) + loop(35, 33, 12, 6, 24, 3, 1.6) + loop(85, 33, 12, 6, -24, 3, 1.6),
      cut: () => tufts([[60, 50, .9]]),
      eyes: [60, 68, 9, 1], shoulder: [37, 72], hip: [50, 85]
    },
    gemini: {
      name: "Gemini", trait: "four points", color: { shade: "#5442ad", main: "#a18df5", light: "#eae3ff", ink: "#221751", limb: "#6a55cc" },
      shade: () => fur(mirror([[60, 3], [65, 20], [74, 37], [95, 46], [114, 51], [95, 62], [83, 76], [76, 93], [60, 97]]), { len: 4.5, step: 6, fall: .4 }),
      main: () => fur(mirror([[60, 9], [64, 25], [73, 41], [92, 49], [106, 52], [91, 59], [78, 73], [72, 88], [60, 92]]), { len: 3.5, step: 5, fall: .4 }),
      light: () => fur(mirror([[60, 45], [68, 52], [79, 58], [69, 67], [66, 80], [60, 84]]), { len: 3, step: 4.5, fall: .4 }),
      cut: () => tufts([[60, 34, .9]]),
      eyes: [60, 60, 8.5, .95], shoulder: [38, 68], hip: [50, 85]
    },
    opencode: {
      name: "OpenCode", trait: "square coat", color: { shade: "#4a4c47", main: "#9a9c92", light: "#f4f1e4", ink: "#23241f", limb: "#696b63" },
      shade: () => fur(square(60, 60, 33, 35), { len: 4.5, step: 6 }), main: () => fur(square(60, 59, 30.5, 32), { len: 3.5, step: 5 }),
      light: () => fur(square(60, 60, 19, 20), { len: 2.4, step: 4.5 }),
      cut: () => tufts([[42, 33, .8], [60, 31, .8], [78, 33, .8]]),
      eyes: [60, 58, 9, 1], shoulder: [33, 64], hip: [47, 85]
    },
    cursor: {
      name: "Cursor", trait: "arrow bib", color: { shade: "#7f8698", main: "#343a48", light: "#f6f4ef", ink: "#1b1f29", limb: "#59607a" },
      shade: () => fur(mirror([[60, 15], [74, 22], [90, 33], [93, 48], [92, 74], [84, 84], [70, 92], [60, 96]]), { len: 5, step: 6 }),
      main: () => fur(mirror([[60, 19], [73, 26], [87, 35], [89, 48], [88, 72], [81, 80], [69, 88], [60, 91]]), { len: 3.5, step: 5 }),
      light: () => fur([[34, 47], [47, 45], [60, 46], [73, 45], [86, 47], [81, 60], [72, 73], [61, 88], [58, 74], [46, 66], [37, 57]], { len: 2.4, step: 4.5, fall: .5 }),
      cut: () => "",
      eyes: [60, 56, 10, 1], shoulder: [34, 66], hip: [49, 85]
    },
    other: {
      name: "Other agent", trait: "sprout", color: { shade: "#7d5c30", main: "#cfae7c", light: "#f7ebd2", ink: "#33230d", limb: "#94703f" },
      shade: () => fur(mirror([[60, 28], [74, 31], [83, 45], [89, 64], [88, 82], [76, 93], [60, 95]]), { len: 5.5, step: 6 }) + "M58 32C57 22 54 17 46 14C44 24 50 28 57 29ZM61 32C61 19 66 11 77 9C79 21 72 27 62 29Z",
      main: () => fur(mirror([[60, 31], [72, 34], [81, 48], [85, 65], [83, 80], [73, 89], [60, 90]]), { len: 4, step: 5 }),
      light: () => fur(mirror([[60, 50], [72, 49], [78, 62], [74, 78], [60, 84]]), { len: 3, step: 4.5 }),
      cut: () => tufts([[48, 42, .8], [72, 42, .8]]),
      eyes: [60, 62, 9, 1], shoulder: [36, 68], hip: [49, 85]
    },
    orbist: {
      name: "Orbist", trait: "calm, one ring", color: { shade: "#a08a5f", main: "#f3e9d0", light: "#fffaf0", ink: "#3a2f1c", limb: "#d9c79e" },
      shade: () => fur(circle(60, 62, 46, 44), { len: 6, step: 6.5 }), main: () => fur(circle(60, 61, 43.5, 41), { len: 5, step: 5.5 }),
      light: () => fur(circle(60, 60, 28, 25), { len: 3.5, step: 5 }),
      cut: () => tufts([[34, 34, 1], [52, 25, 1], [72, 26, 1], [88, 38, 1], [26, 52, 1], [94, 56, 1]]),
      eyes: [60, 57, 11, 1.15], shoulder: [30, 80], hip: [46, 100]
    }
  };
  function loop(x, y, rx, ry, tilt, seed, len = 4) {
    const a = tilt * Math.PI / 180;
    return fur(circle(0, 0, rx, ry).map(([u, v]) => [x + u * Math.cos(a) - v * Math.sin(a), y + u * Math.sin(a) + v * Math.cos(a)]), { len, step: 5, seed });
  }
  function square(x, y, rx, ry) {
    return [[0, -1], [.62, -.98], [.94, -.86], [1, -.5], [1, .5], [.94, .86], [.62, .98], [0, 1], [-.62, .98], [-.94, .86], [-1, .5], [-1, -.5], [-.94, -.86], [-.62, -.98]].map(([u, v]) => [x + u * rx, y + v * ry]);
  }

  const leg = fur([[-5, -8], [5, -8], [5.5, 4], [5.5, 15], [9.5, 19], [9, 24], [2, 25.5], [-6, 24.5], [-6.5, 18], [-5, 6]], { len: 2, step: 5, vary: .8 });
  const arm = fur([[-4.5, -5], [4.5, -5], [5, 6], [5.2, 13], [7.6, 18], [6.4, 24], [0, 26.500], [-6.4, 24], [-7.6, 18], [-5.2, 13], [-5, 6]], { len: 2, step: 5, vary: .8 });

  const faces = {
    open: s => `M${-2.9 * s} 0a${2.9 * s} ${3.7 * s} 0 1 0 ${5.8 * s} 0a${2.9 * s} ${3.7 * s} 0 1 0 ${-5.8 * s} 0ZM${-.4 * s} ${-1.5 * s}a${1.1 * s} ${1.1 * s} 0 1 1 ${2.2 * s} 0a${1.1 * s} ${1.1 * s} 0 1 1 ${-2.2 * s} 0Z`,
    half: s => `M${-3.6 * s} ${-.6 * s}h${7.2 * s}v${1.2 * s}h${-.7 * s}a${2.9 * s} ${3 * s} 0 0 1 ${-5.8 * s} 0h${-.7 * s}Z`,
    closed: s => `M${-3.8 * s} ${-.6 * s}q${3.8 * s} ${4.6 * s} ${7.6 * s} 0l${-.9 * s} ${-.9 * s}q${-2.9 * s} ${3 * s} ${-5.8 * s} 0Z`,
    glad: s => `M${-3.8 * s} ${1.4 * s}q${3.8 * s} ${-6 * s} ${7.6 * s} 0l${-1.2 * s} ${.7 * s}q${-2.6 * s} ${-3.4 * s} ${-5.2 * s} 0Z`
  };
  const mouths = {
    calm: "M-2.6 0Q0 2.8 2.6 0L1.9-.7Q0 1.2-1.9-.7Z", flat: "M-2.6-.6h5.2v1.2h-5.2Z", sad: "M-2.8 1.4Q0-2.2 2.8 1.4L2 2Q0-.6-2 2Z",
    open: "M-2.6-.4a2.6 3 0 0 0 5.2 0Z", smile: "M-4-.8Q0 4 4-.8L3.1-1.5Q0 2-3.1-1.5Z"
  };

  /* The state language. `sign` is the glyph on the tag, `place` is where the pet stands, `label` is the text everyone gets. */
  const states = {
    queued: { label: "Waiting to start", sign: "clock", place: "bench" },
    arriving: { label: "Walking in", sign: "in", place: "track", moves: true },
    running: { label: "Working", sign: "run", place: "track", moves: true },
    thinking: { label: "Thinking", sign: "dots", place: "desk", moves: true },
    typing: { label: "Writing", sign: "type", place: "desk", moves: true },
    carrying: { label: "Moving files", sign: "box", place: "track", moves: true },
    asking: { label: "Needs you", sign: "hand", place: "front", moves: true },
    blocked: { label: "Blocked", sign: "bar", place: "back" },
    tired: { label: "Limit nearly used", sign: "low", place: "track", moves: true },
    finished: { label: "Finished", sign: "tick", place: "back" },
    failed: { label: "Failed", sign: "cross", place: "back" },
    asleep: { label: "Asleep", sign: "moon", place: "bench" },
    stopped: { label: "Stopped", sign: "square", place: "back" },
    cloud: { label: "Working in the cloud", sign: "cloud", place: "track", moves: true },
    remote: { label: "Working on another computer", sign: "screen", place: "desk", moves: true }
  };

  // One pose per state. t is in seconds; rest(state) is the still picture used for reduced motion.
  function pose(state, t) {
    const w = (hz, shift = 0) => Math.sin(2 * Math.PI * (t * hz + shift)), up = x => Math.max(0, x);
    const p = { x: 0, y: 0, rot: 0, sx: 1, sy: 1, legs: [[0, 0], [0, 0]], arms: [30, -30], front: "", look: [0, 0], eyes: "open", mouth: "calm", prop: "" };
    const stride = (hz, swing, lift) => {
      p.legs = [[w(hz) * swing, -up(w(hz, .25)) * lift], [-w(hz) * swing, -up(-w(hz, .25)) * lift]];
      p.y = -Math.abs(w(hz)) * lift * .7; p.look = [6, 0];
    };
    switch (state) {
      case "queued": p.y = 9; p.legs = [[58, 4], [-58, 4]]; p.arms = [-34, 34]; p.front = "01"; p.look = [0, 1]; break;
      case "arriving": stride(1.1, 24, 4); p.arms = [w(1.1) * -24 + 12, -26]; p.front = "0"; p.prop = "bundle"; p.rot = 2; break;
      case "running": case "cloud":
        stride(1.9, 46, 7); p.rot = 8; p.arms = [w(1.9) * 58, w(1.9) * 58 - 10]; p.front = "0"; p.mouth = "open"; p.prop = "dash";
        if (state === "cloud") { p.legs = [[26, 2], [-14, 2]]; p.y = w(.5) * 2 - 9; p.rot = 4; p.arms = [50, -62 + w(1) * 12]; p.front = ""; p.prop = "cloud"; p.mouth = "calm"; }
        break;
      case "thinking": p.arms = [32, -166 + w(.7) * 5]; p.front = "1"; p.look = [3, -4]; p.rot = w(.35) * 1.5 - 2; p.mouth = "flat"; p.prop = "thought"; break;
      case "typing": p.y = 8; p.legs = [[60, 6], [-60, 6]]; p.arms = [-16 + w(3) * 7, 16 + w(3, .4) * 7]; p.front = "01"; p.look = [0, -2]; p.prop = "laptop"; break;
      case "carrying": stride(1.3, 28, 4); p.arms = [164, -164]; p.prop = "box"; p.mouth = "flat"; break;
      case "asking": p.arms = [30, -128 + w(.6) * 5]; p.y = -up(w(.6)) * 1.5; p.look = [0, 0]; p.prop = "placard"; break;
      case "blocked": p.arms = [24, -24]; p.look = [0, 3]; p.mouth = "flat"; p.prop = "barrier"; break;
      case "tired": stride(.6, 13, 2); p.y += 4; p.sy = .94; p.rot = 9; p.arms = [6, -4]; p.front = "0"; p.eyes = "half"; p.mouth = "sad"; p.prop = "drop"; p.look = [4, 4]; break;
      case "finished": p.arms = [-14, 14]; p.front = "01"; p.eyes = "glad"; p.mouth = "smile"; p.prop = "parcel"; break;
      case "failed": p.y = 10; p.sy = .93; p.rot = -7; p.legs = [[70, 5], [-58, 5]]; p.arms = [36, -60]; p.look = [-1, 4]; p.eyes = "half"; p.mouth = "sad"; p.prop = "torn"; break;
      case "asleep": p.y = 14; p.sy = .78 + w(.2) * .008; p.sx = 1.08; p.legs = [[84, 6], [-84, 6]]; p.arms = [62, -62]; p.eyes = "closed"; p.look = [0, 7]; p.prop = "zz"; break;
      case "stopped": p.arms = [18, -62]; p.mouth = "flat"; p.prop = "stop"; break;
      case "remote": p.y = 0; p.size = .8; p.y = -12; p.arms = [34, -128 + w(.8) * 8]; p.look = [2, 0]; p.prop = "screen"; break;
      case "calm": p.sy = 1 + w(.11) * .006; p.eyes = "open"; break;
      case "rest": p.eyes = "closed"; p.look = [0, 2]; break;
    }
    return p;
  }
  // The moment of each loop that reads best as a still picture.
  const still = { running: .13, arriving: .22, carrying: .19, tired: .4, asking: .4, typing: .1, thinking: .7, cloud: .3 };
  const rest = state => pose(state, still[state] || 0);

  const line = "#2c332b", paper = "#fbf7ea", wood = "#c79a5e", tin = "#cfd6cc";
  const props = {
    bundle: `<path d="M96 80v-5q0-4 4-4h6q4 0 4 4v5" fill="none" stroke="${line}" stroke-width="3.400"/><rect x="86" y="79" width="34" height="26" rx="5" fill="#e0a75a" stroke="${line}" stroke-width="2.400"/><path d="M94 79v26M112 79v26" stroke="${line}" stroke-width="2.400"/>`,
    dash: `<path d="M8 66H21M3 79H18M10 92H22" stroke="var(--pet-air)" stroke-width="3.4" stroke-linecap="round"/>`,
    cloud: `<path d="M20 116Q9 115 10 105Q12 96 23 97Q28 86 41 91Q52 82 66 90Q80 85 87 95Q103 93 107 105Q108 116 96 117Z" fill="var(--pet-cloud)" stroke="var(--pet-cloud-line)" stroke-width="2"/>`,
    thought: `<g fill="var(--pet-air)"><circle cx="91" cy="28" r="3"/><circle cx="98" cy="18" r="4.4"/><circle cx="109" cy="8" r="6"/></g>`,
    laptop: `<path d="M35 82h50q3 0 3.400 3l2.600 20H29l2.600-20q.4-3 3.400-3Z" fill="${tin}" stroke="${line}" stroke-width="2.400" stroke-linejoin="round"/><circle cx="60" cy="94" r="3.400" fill="${line}"/><path d="M20 106h80" stroke="${wood}" stroke-width="5" stroke-linecap="round"/>`,
    box: `<path d="M36 2h48v27H36Z" fill="${wood}" stroke="${line}" stroke-width="2" stroke-linejoin="round"/><path d="M36 11h48M60 2v9" stroke="${line}" stroke-width="2"/>`,
    placard: `<path d="M99 58V20" stroke="${wood}" stroke-width="4" stroke-linecap="round"/><rect x="80" y="-7" width="38" height="31" rx="7" fill="#ffd166" stroke="${line}" stroke-width="2.4"/><path d="M94.500 5a4.700 4.700 0 1 1 6.600 4.300q-2 1-2 3.400" fill="none" stroke="${line}" stroke-width="3" stroke-linecap="round"/><circle cx="99.200" cy="17.600" r="1.900" fill="${line}"/>`,
    barrier: `<path d="M24 92v20M96 92v20" stroke="${wood}" stroke-width="4" stroke-linecap="round"/><rect x="14" y="80" width="92" height="15" rx="4" fill="${paper}" stroke="${line}" stroke-width="2"/><path d="M26 81h12l-9 13H17ZM52 81h12l-9 13H43ZM78 81h12l-9 13H69Z" fill="#d1483a"/>`,
    drop: `<path d="M100 30q10 14 0 19q-10-5 0-19Z" fill="#8fd0f0" stroke="${line}" stroke-width="1.600"/><g transform="translate(76 0) scale(1.300)"><rect width="30" height="15" rx="4" fill="${paper}" stroke="${line}" stroke-width="2.200"/><path d="M32.500 5v5" stroke="${line}" stroke-width="3" stroke-linecap="round"/><rect x="3.500" y="3.500" width="5" height="8" rx="1" fill="#c7791c"/></g>`,
    parcel: `<rect x="36" y="66" width="48" height="37" rx="6" fill="${paper}" stroke="${line}" stroke-width="2.400"/><path d="m48 85 8.500 8.500 16-17" fill="none" stroke="#24764a" stroke-width="6" stroke-linecap="round" stroke-linejoin="round"/>`,
    torn: `<path d="M83 82l13 3-3 6 5 5-6 4 2 8-16-3Z" fill="${paper}" stroke="${line}" stroke-width="2" stroke-linejoin="round"/><path d="M103 88l12 4-5 18-13-3 4-7-4-4Z" fill="${paper}" stroke="${line}" stroke-width="2" stroke-linejoin="round"/>`,
    zz: `<path d="M88 34h12l-12 14h12M104 14h9l-9 11h9" fill="none" stroke="var(--pet-air)" stroke-width="3.600" stroke-linecap="round" stroke-linejoin="round"/>`,
    stop: `<path d="M100 112V84" stroke="${wood}" stroke-width="4" stroke-linecap="round"/><rect x="84" y="56" width="32" height="32" rx="7" fill="${paper}" stroke="${line}" stroke-width="2.400"/><rect x="93" y="65" width="14" height="14" rx="2" fill="${line}"/>`,
    screen: `<path d="M60 112v-8M44 114h32" stroke="var(--pet-air)" stroke-width="4" stroke-linecap="round"/><path d="M8 24q0-7 7-7h90q7 0 7 7v74q0 7-7 7H15q-7 0-7-7ZM17 26v70h86V26Z" fill="${tin}" fill-rule="evenodd" stroke="${line}" stroke-width="2.200"/>`
  };
  const behind = new Set(["dash"]);
  const inHand = new Set(["bundle", "placard", "box", "stop"]);

  // 16 px state signs: one shape per state, readable without colour.
  const signs = {
    clock: '<circle cx="8" cy="8" r="6"/><path d="M8 4.600V8l2.400 1.600"/>', in: '<path d="M2 8h8M7 4.500 10.500 8 7 11.500M14 2.500v11"/>',
    run: '<path d="M3 5h6M1.500 8.200H8M3 11.400h6M10.500 4.500 14 8.200l-3.500 3.700"/>', dots: '<g fill="currentColor" stroke="none"><circle cx="3" cy="8" r="1.700"/><circle cx="8" cy="8" r="1.700"/><circle cx="13" cy="8" r="1.700"/></g>',
    type: '<path d="M2.500 13.500 3 10.500 11 2.500 13.500 5 5.500 13Z"/>', box: '<path d="M2.500 5.500 8 2.500l5.500 3v6L8 14l-5.500-2.500ZM2.500 5.500 8 8.500l5.500-3M8 8.500V14"/>',
    hand: '<path d="M5 9V4a1.100 1.100 0 0 1 2.200 0v3-4a1.100 1.100 0 0 1 2.200 0v4-3a1.100 1.100 0 0 1 2.200 0V10q0 4-3.600 4-2.200 0-3.600-2.200L2.600 9q.8-1.400 2.400 0Z"/>',
    bar: '<circle cx="8" cy="8" r="6"/><path d="M4.800 8h6.400" stroke-width="2.600"/>', low: '<path d="M1.500 5h11v6.500h-11ZM14.600 7v2.500M4 7.200v2"/>',
    tick: '<path d="m2.500 8.500 3.700 3.700 7.300-8" stroke-width="2.200"/>', cross: '<path d="M5.300 1.800h5.400l3.500 3.500v5.400l-3.500 3.500H5.300l-3.500-3.500V5.300ZM5.800 5.800l4.400 4.400M10.200 5.800l-4.400 4.400"/>',
    moon: '<path d="M13 9.800A5.700 5.700 0 0 1 6.200 3 5.700 5.700 0 1 0 13 9.800Z"/>', square: '<rect x="3.500" y="3.500" width="9" height="9" rx="1.200" fill="currentColor"/>',
    cloud: '<path d="M4.500 12.500a3 3 0 0 1-.2-6 4 4 0 0 1 7.600.9 2.600 2.600 0 0 1-.3 5.100Z"/>', screen: '<path d="M2 3h12v8H2ZM5.500 13.800h5M8 11v2.800"/>'
  };
  const sign = (name, cls = "") => `<svg class="sign ${cls}" viewBox="0 0 16 16" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.600" stroke-linecap="round" stroke-linejoin="round">${signs[name]}</svg>`;

  // All layers live once in the page, like tiles in GPUI's sprite atlas; pets only refer to them.
  function atlas() {
    let out = `<symbol id="p-leg" overflow="visible"><path d="${leg}"/></symbol><symbol id="p-arm" overflow="visible"><path d="${arm}"/></symbol>`;
    for (const [id, pet] of Object.entries(pets)) {
      for (const layer of ["shade", "main", "light"]) out += `<symbol id="p-${id}-${layer}" overflow="visible"><path d="${pet[layer]()}"/></symbol>`;
      out += `<symbol id="p-${id}-cut" overflow="visible">${pet.curls ? `<path d="${pet.curls()}" fill="none" stroke="currentColor" stroke-width="2.400" stroke-linecap="round"/>` : `<path d="${pet.cut()}"/>`}</symbol>`;
      const [, , gap, size] = pet.eyes;
      for (const eye in faces) out += `<symbol id="p-${id}-${eye}" overflow="visible"><path fill-rule="evenodd" transform="translate(${-gap})" d="${faces[eye](size * 1.1)}"/><path fill-rule="evenodd" transform="translate(${gap})" d="${faces[eye](size * 1.1)}"/></symbol>`;
    }
    const holder = document.createElement("div");
    holder.innerHTML = `<svg width="0" height="0" style="position:absolute" aria-hidden="true">${out}</svg>`;
    document.body.prepend(holder.firstChild);
  }

  const use = (id, color, extra = "") => `<use href="#p-${id}" fill="${color}" color="${color}" ${extra}/>`;
  const turn = (x, y, r, dy = 0) => `translate(${f(x)} ${f(y + dy)}) rotate(${f(r)})`;

  function markup(id, state, { small = false } = {}) {
    const pet = pets[id] || pets.other, c = pet.color, p = rest(state), [ex, ey] = pet.eyes;
    const [sx, sy] = pet.shoulder, [hx, hy] = pet.hip;
    const front = p.prop && !behind.has(p.prop) ? `<g data-part="prop">${props[p.prop]}</g>` : "", back = behind.has(p.prop) ? `<g data-part="prop">${props[p.prop]}</g>` : "";
    const arm = i => `<g data-part="arm${i}">${use("arm", c.limb)}</g>`;
    const limbs = small ? "" : `<g data-part="leg0">${use("leg", c.limb)}</g><g data-part="leg1">${use("leg", c.limb)}</g>`;
    const at = i => p.front.includes(i);
    const early = p.prop === "screen" ? front : "", held = inHand.has(p.prop) ? front : "", late = !early && !held ? front : "";
    return `${small || p.prop === "cloud" || p.prop === "screen" ? "" : '<ellipse data-part="shadow" cx="60" cy="111" rx="27" ry="4" fill="var(--pet-shadow)"/>' + back}<g data-part="all">${limbs}${small ? "" : (at(0) ? "" : arm(0)) + (at(1) ? "" : arm(1))}<g data-part="body">${use(id + "-shade", c.shade)}${use(id + "-main", c.main)}${use(id + "-cut", c.shade)}${use(id + "-light", c.light)}
      <g data-part="face"><use data-part="eyes" href="#p-${id}-${p.eyes}" fill="${c.ink}"/><path data-part="mouth" d="${mouths[p.mouth]}" fill="${c.ink}"/></g></g>${small || !p.front || late ? "" : p.front.split("").map(arm).join("")}</g>${small ? "" : held + late + early}${!small && late && p.front ? `<g data-part="over">${p.front.split("").map(arm).join("")}</g>` : ""}`;
  }
  function parts(svg) {
    const out = {};
    svg.querySelectorAll("[data-part]").forEach(node => { out[node.dataset.part] = node; });
    return out;
  }
  // Write one pose into the layers: only transforms change, never a path.
  function apply(node, id, p, dir = 1) {
    const pet = pets[id] || pets.other, q = node.parts ||= parts(node), hover = pet.hover || 0, grow = id === "orbist" ? 1 : .88;
    const set = (name, value) => q[name]?.setAttribute("transform", value);
    const float = p.prop === "cloud" || p.prop === "screen" || p.prop === "laptop" ? 0 : hover;
    const flip = dir < 0 ? "translate(120 0) scale(-1 1)" : "";
    set("all", `${flip} translate(${f(p.x)} ${f(p.y - float)})${p.size ? ` translate(60 100) scale(${p.size}) translate(-60 -100)` : ""}`); set("over", `${flip} translate(${f(p.x)} ${f(p.y - float)})`);
    const [hx, hy] = pet.hip, [sx, sy] = pet.shoulder, drop = p.y > 5 ? p.y - 2 : 0;
    set("leg0", turn(hx, hy, p.legs[0][0], p.legs[0][1] - drop)); set("leg1", turn(120 - hx, hy, p.legs[1][0], p.legs[1][1] - drop));
    set("arm0", turn(sx, sy, p.arms[0])); set("arm1", turn(120 - sx, sy, p.arms[1]));
    set("body", `rotate(${f(p.rot)} 60 90) translate(60 90) scale(${(p.sx * grow).toFixed(3)} ${(p.sy * grow).toFixed(3)}) translate(-60 -96)`);
    set("face", `translate(${f(pet.eyes[0] + p.look[0])} ${f(pet.eyes[1] + p.look[1])})`);
    set("mouth", `translate(0 ${f(8 * pet.eyes[3])})`);
    if (dir < 0 && p.prop === "dash") set("prop", flip);
  }
  /* svg(id, state, {size, label, small}) gives markup with the still pose; mount() wires the parts afterwards. */
  function svg(id, state, { size = 96, label = "", small = size <= 32, cls = "" } = {}) {
    if (!pets[id]) id = "other";
    const a11y = label ? `role="img" aria-label="${label}"` : 'aria-hidden="true"';
    const box = small ? "6 0 112 112" : "0 -8 120 128", ring = id === "orbist" ? orbistRing() : ["", ""];
    const badge = small && states[state] ? `<g class="pet-badge s-${state}" transform="translate(70 66)"><rect width="46" height="46" rx="15"/><g transform="translate(7 7) scale(2)" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${signs[states[state].sign]}</g></g>` : "";
    return `<svg class="pet ${cls}" data-pet="${id}" data-state="${state}"${small ? " data-small" : ""} viewBox="${box}" style="width:${size / 16}rem;height:${size / 16 * (small ? 1 : 128 / 120)}rem" ${a11y}>${ring[0]}${markup(id, state, { small })}${ring[1]}${badge}</svg>`;
  }
  const orbistRing = () => [
    `<g transform="rotate(-14 60 74)"><path d="M4 74a56 15 0 0 1 112 0" fill="none" stroke="var(--mate-deep)" stroke-width="5" stroke-linecap="round"/></g>`,
    `<g transform="rotate(-14 60 74)"><path d="M4 74a56 15 0 0 0 112 0" fill="none" stroke="var(--mate)" stroke-width="6.500" stroke-linecap="round"/><circle cx="101" cy="84" r="6.500" fill="var(--mate)" stroke="#3a2f1c" stroke-width="2"/></g>`
  ];
  function mount(root = document) {
    root.querySelectorAll("svg.pet:not([data-ready])").forEach(node => {
      const p = rest(node.dataset.state);
      if ("small" in node.dataset) { p.x = p.y = p.rot = p.size = 0; p.look = [p.look[0] - 4, Math.min(p.look[1], 2)]; }
      apply(node, node.dataset.pet, p);
      node.dataset.ready = "1";
    });
  }
  // Moving sprites per state: a runner moves 4 coat layers, 4 limbs, its prop and its shadow.
  const cost = { running: 10, arriving: 10, carrying: 10, tired: 10, cloud: 8, thinking: 5, typing: 2, asking: 6, remote: 1 };
  return { cost, pets, states, pose, rest, apply, svg, mount, atlas, sign, still };
})();
