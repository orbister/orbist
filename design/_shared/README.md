# Shared parts

What all five demos use, so they can be compared fairly. Each design's own templates, styles and flow tree live in its own folder.

## Open a demo

Double-click `index.html` in a design's folder. It runs from `file://` with no network, build step or install. Any current browser works; the checks use Chromium.

The bar at the bottom belongs to the demo, not to the design:

| Control | What it does |
| --- | --- |
| Design | The same scene in another design |
| Flow tree | Every view, interaction and condition. Click a view to run it live |
| Script | Plays a scenario step by step: the action, what to expect, what changed |
| Scene, Reset | 25 starting points, from a normal afternoon to saved data that will not open |
| +1 min, +10, Run time | Lets time pass: tasks progress, codes run out |
| Arrives | Makes a request come in by itself |
| Offline, Slow, Refused, Code expires | Makes things fail |
| Device, theme, language, size | Desktop, narrow, phone, or desktop and phone on the same state |

An address holds the whole state, for example `index.html#/card/a1?scene=busy&theme=dark&fail=offline`.

## Rules every design keeps

These come from `docs/product.md` and the UX review (#364). The runtime or the content model enforces them, so a design cannot drop one by accident.

1. Something that arrives never takes the keyboard. Enter goes to what you were typing.
2. A held Enter never answers a request. A key press in the first half second after a request opens is ignored.
3. A permission shows its command, risk, computer and folder before Allow. A missing command says "Command not provided".
4. Always is offered only where the product allows it. Secrets and the network say why it is missing.
5. A control that cannot work is replaced by its reason. No dead buttons.
6. A fact nobody reported says "Not reported". Pictures appear only when the card carries them.
7. Unknown allowance is a word, never an empty bar.
8. Stop is always one shortcut away and says that work so far is kept.
9. Every change to a setting saves at once and offers Undo.
10. Release is its own decision, separate from the merge.

## Files

| File | Holds |
| --- | --- |
| [coverage.json](coverage.json) | 185 views, states and interactions taken from the product spec, ADR 0019 and #364 |
| [jobs.json](jobs.json) | The ten measured jobs and five measured screens |
| [brainstorm.md](brainstorm.md) | Fifteen concepts, why five were chosen, and every source |
| `fixture.js`, `art.js`, `icons.js` | Invented projects, computers and accounts; drawn pictures; Lucide icons (ISC) |
| `settings.js` | Every setting once, with its scope |
| `mock.js` | The in-browser mock: one state, 109 actions, time, failures and scenes |
| `model.js` | What a card says and what a page lists. Words and rules, no layout |
| `i18n.js` | 356 German and Arabic entries. The rest falls back to English |
| `runtime.js`, `kit.js`, `demo.css` | Rendering, routing, keys, the demo bar and small repeated pieces |
| `flow.js`, `flow.css` | The flow tree, in the browser and as static SVG |

## Tools

Node 22 or newer and an installed Chromium. Nothing to install.

```sh
node design/_shared/tools/check.mjs      # the flow trees are complete and true
node design/_shared/tools/audit.mjs      # contrast, clipping, covered or tiny controls, Tab
node design/_shared/tools/measure.mjs    # interactions and visible words
node design/_shared/tools/render.mjs     # flows.data.js, SVG, thumbnails, captures
```

`flows.json` is the only place to edit a flow tree. Each arrow carries the steps that perform it and each view a check, so `check.mjs` runs every arrow in the demo and fails when the tree and the demo disagree. It also fails on a missing coverage entry, an arrow to nowhere, a view nobody can reach, a dead end, a condition with one branch, and a control without a handler.

None of this runs in CI yet.
