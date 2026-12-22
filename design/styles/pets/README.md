# Pets: a style for Orbist

Open `index.html` by double-click. It needs no server and no network. The black **Demo** button in the corner changes scene, theme, text size, motion, pets, language and window. It is not part of the app. All data is invented.

It also runs from a web address, in any folder, under a strict content policy: `default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; font-src 'self'`. It needs these files: `index.html`, `style.css`, `pets.js`, `icons.js`, `data.js`, `settings.js`, `app.js`, `fonts/*.woff2` and `icons/*.png`. Ship the license texts in `fonts/` and `licenses/` with them.

## The idea

1. Orbist sits in the middle of a quiet lawn, and every coding agent is a small fluffy animal that runs around it while it works.
2. What a pet does, holds and where it stands is its state: a pet that needs you leaves the track, comes to the front and holds up a sign.
3. The lawn, panels and cards stay calm and nearly without colour, so the colour on the screen is the crew.
4. The words stay sober, and permission, money, limit and failure cards show the agent's plain icon and no pet.
5. When nobody works, nothing moves, and Orbist closes its eyes.

## The characters

Each pet takes one trait from its agent's logo. None copies a logo or a company's mascot. The real icon stands beside the task name on the stage, and on cards, records and settings.

| Agent | Shape | Taken from the logo | Coat |
| --- | --- | --- | --- |
| Claude | round, with a mane of long rays | the burst of rays | terracotta |
| Codex | a sheep of six curls with a dark face | six interlocked loops | cream and slate |
| Antigravity | tall arch with a coral peak, floats above its shadow | the arch and its warm tip | sky blue |
| Muse | small body under two crossed loop ears | the lying loop | royal blue |
| Gemini | four soft points | the four-pointed star | violet |
| OpenCode | square coat around a square face | the frame | stone grey |
| Cursor | six-sided hood with an arrow bib | the arrow in the cube | charcoal, light rim |
| Any other | a pear with a sprout | none, the icon says who it is | oat |
| Orbist | large, sits still, wears one tilted ring in the project's colour | the core with one orbit | moon cream |

### How each state looks

| State | Pose and prop | Sign | Where it stands |
| --- | --- | --- | --- |
| Waiting to start | sits, hands in its lap | clock | top corner |
| Walking in | walks with a suitcase | arrow to a line | track |
| Working | runs, leans forward | speed lines | track |
| Thinking | hand on its head, looks up | three dots | beside Orbist |
| Writing | sits at a laptop | pencil | beside Orbist |
| Moving files | carries a box over its head | box | track |
| Needs you | stands still, holds up a sign | hand | front, beside its question |
| Blocked | stands behind a barrier | bar in a circle | front left |
| Limit nearly used | walks slowly, half-closed eyes, low battery | low battery | track |
| Finished | holds up the result | tick | front left |
| Failed | sits, torn page | cross in an octagon | front left |
| Asleep | lies flat, eyes closed | moon | top corner |
| Stopped | stands beside a stop board | square | front left |
| In the cloud | rides a cloud | cloud | track |
| On another computer | waves from inside a screen | screen | beside Orbist |

The state is always written out too, in the tag, in the button's accessible name and in the Crew panel. At 32 px and below the limbs go away and the sign sits on the corner. The **Character sheet** in the demo menu shows all of this at 96, 48 and 24 px, in colour and in grey.

### How one pet is built

`pets.js` is the whole rig. A pet is eight one-colour layers: dark coat, light coat, face, eyes with mouth, two arms, two legs. A prop and a shadow come on top. The fur is not an effect. A function walks along a smooth outline and replaces every 5 px with one tuft that bends toward the ground, so each layer is a single closed path.

`pose(state, t)` returns angles and offsets. The same table gives the motion and the still picture, so they cannot drift apart.

| On screen | Moving sprites per frame, with the shadow |
| --- | --- |
| One running pet | 10 |
| One thinking, writing or asking pet | 5, 2, 6 |
| Six running pets, the most that travel | 60 |
| The busy scene: two run, one rides a cloud, one writes, one thinks | 35 |
| 20 agents: each keeps its place, workers move hands and feet | 46 |
| Nobody works, a card is open, reduced motion, or pets off | 0 |

The numbers come from the counter in the demo menu. The loop runs at 30 frames per second.

### Rules that keep it calm

- All pets on the track share one angular speed, so they never meet. A lap takes 46 seconds. Pointing at a pet or focusing it stops the lap.
- With more than seven agents, or in a small window, nobody travels. Tags shrink to icon, sign and task number.
- Pets never stand on text or on the input. While a card is open all of them rest.
- **Lively** runs laps, **Calm** keeps everybody in place, **Off** shows the agent icons in the same places with the same signs.

## Tokens

| Token | Dark | Light | Use |
| --- | --- | --- | --- |
| ground | `#1b201c` | `#edf0e4` | window, side bar |
| lawn / path | `#2c382f` / `#3b4a3e` | `#dbe5cc` / `#c5d2b2` | stage and track |
| panel / raised | `#242b25` / `#303931` | `#fafbf6` / `#ffffff` | cards, rows |
| edge | `#86957f` | `#75816d` | borders of controls, at least 3:1 |
| text / soft | `#f2f4ea` / `#bcc6b5` | `#20271f` / `#525c4c` | words |
| leaf | `#8fd9a8` | `#1f6b45` | the main action, chosen, done |
| honey | `#ffd166` | `#ffd166` | only "needs you" |
| warn / brick | `#ffbf69` / `#ff9e8d` | `#854e00` / `#a82e1e` | risk / failure |

**Why these colours.** The pets already bring orange, blue, violet and cream. A green-grey ground is the one hue none of them has, so every coat stands out on it in both themes. Honey is kept for one meaning. The three other themes of today (Tokyo Night, Dracula, Catppuccin Mocha) work by changing the same tokens.

**Type.** Nunito for words: its round ends match the soft shapes, it stays readable at 13 px, and it has Vietnamese and Cyrillic. The demo adds Vazirmatn for Arabic. JetBrains Mono stays for commands, paths and task numbers. Sizes: 13, 15, 16, 20 and 26 px, all scaled by the text size setting.

**Space and corners.** Steps of 4 px. Corners 8, 12, 18 and 26 px: small for keys, 12 for buttons, 18 for rows and messages, 26 for cards and the input. One shadow, only under things that float.

**Motion.** Stride 1.9 per second, one lap 46 s, controls 160 ms, notices 240 ms. Calm uses 55% speed.

## Components

- **Stage**: counts in words, track, Orbist, pets with tags, waiting pets in the top corner, returned pets at the front left. In small windows the counts become signs with numbers.
- **Question strip**: the first open question and one button, with the asking pet beside it.
- **Input**: a solid box with the text on top and place and agent below it.
- **Card**: one at a time, with title, agent, kind, content and a fixed row of actions. Permission shows the whole command, folder, computer and target.
- **Rows** for settings, crew, knowledge and activity; **choice**, **switch**, **segments**, **chip**, **meter**, **notice**.
- **Phone**: the stage in small, then the question and the crew as a list. Cards come from the bottom with large buttons.

### App states

| State | How it looks |
| --- | --- |
| Nobody works | empty track, Orbist rests, input ready |
| Offline | a line above the stage says what goes on and what waits; the cloud pet stands at a barrier |
| Stopped | every pet at the front beside a stop board, one **Resume** |
| Saved data can't be opened | plain page without pets: file, error, last good copy, what is missing in it |
| First run | three questions; each agent you sign in with joins Orbist |
| Several notices | three at most, then "1 more. Put all aside"; missed ones behind the bell |

## Building it in GPUI

Checked against `gpui-pre` 0.3.16, the version in `crates/desktop/Cargo.toml`. Nothing here has been built in Rust yet.

| Part | Difficulty | How |
| --- | --- | --- |
| Moving a limb | low | `svg()` sprites take a colour and a transform (`paint_svg`). Images cannot be turned (`paint_image`), which is why every layer has one colour. |
| Limbs in a loop | low | `with_timed_transformation` moves a sprite before each present without drawing the view again. It turns around the centre of the element, so draw each limb in a box centred on its joint. |
| Running along the track | medium | Repaint only the stage, 30 times per second, and place each layer with one matrix. Add a test for the limit of 60. |
| Fur | low | Write the paths to SVG files once. The sprite atlas keeps one mask per layer and size. |
| Sharp fur at 80 to 150% and on dense screens | medium | One mask per size step. Watch the atlas memory. |
| Two-colour props | low | Two sprites, or one still image, since a prop never turns. |
| Mirrored pets | low | Scale of -1 in the matrix. |
| Orbist's ring | low | Back half, body, front half: two paths around the sprites. |
| Screen readers | medium | One button per pet with task, agent, state and time. The drawing itself is hidden. |

## Prior art

Read at Orca `42c50570`, t3code `ec15386e`, GOAT 2 `16bcaf11`, Infinitary `00104ce3`.

| | Orca | t3code | GOAT 2 | Infinitary |
| --- | --- | --- | --- | --- |
| Main screen | workspaces, terminals and chat panes | a chat; a new one asks "What should we work on?" (`apps/web/src/components/chat/DraftHeroHeadline.tsx`) | a list of bots and a chat with one (`apps/web/src/bot-home/BotSidebar.tsx`) | a first mate with its crew in orbit (`src/renderer/src/app/HomeMate.tsx`, `character/crew/CrewOrbit.tsx`) |
| Chat box | input with attach, mode, plan and permission controls (`native-chat/composer/controls/`) | input with model, effort and a footer of controls (`chat/ChatComposer.tsx`, `ComposerFooterControls.tsx`) | input with a dock for model and stalls (`bot-home/BotModelDock.tsx`, `BotStallDock.tsx`) | one field, few controls (`src/renderer/src/design/core/ComposerField.tsx`) |
| Settings | grouped pages with search (`settings/navigation/settings-pages.ts`, `SettingsSidebarSearch.tsx`) | pages by subject, provider wizard (`components/settings/`) | one screen per subject (`apps/web/src/AppearanceSettingsScreen.tsx`) | tabs with search (`settings/SettingsScreen.tsx`, `SettingsFindField.tsx`) |
| Agent identity | the real icon (`agent/icons/AgentIcon.tsx`) | provider icon (`chat/ProviderInstanceIcon.tsx`) | a face per bot with a provider badge (`packages/bot-face/src/shapes.ts`, `packages/provider-icons/src/ProviderChip.tsx`) | shapes in orbit, words on hover (`character/crew/CrewSummary.tsx`) |

**Orca's own pet** (`src/renderer/src/components/pet/PetOverlay.tsx`) is one picture floating over the window, 60 to 360 px large. `pet-agent-state.ts` reduces all agents to one mood: waiting beats running beats review. It cannot say which agent waits, it can sit on top of content, and it is hidden from screen readers. It respects reduced motion, and we keep that.

What we do differently: one pet per agent, each with its own state; pets have places and never float over content; a pet is a button that opens its task; the state is also a sign and a word.

What fits our philosophy: the priorities in `docs/product.md` put a quiet window and one decision at a time first. That speaks for Infinitary's orbit as the main screen, Orca's grouped settings and real icons, and GOAT's idea that a face shows the state while a badge shows the provider. The pets replace status text at rest, not the words when you need to decide.

## Files taken from others

- `icons/` and `icons.js`: agent icons from Orca (MIT, `licenses/orca-MIT.txt`), recorded in `parity/reuse.toml`. The logos belong to their owners and are used only to identify the agent.
- `fonts/`: subsets of Nunito, Vazirmatn and JetBrains Mono, SIL Open Font License, texts beside them.
- The pets are original.

## Questions for the owner

1. Should **Lively** be the default, or **Calm** with Lively as a choice?
2. The left bar now has words and holds Chat, Board, Knowledge and Activity. Today it has three icons. Is that change fine?
3. "Limit nearly used" and "Asleep" need a signal from the app. May an agent count as tired from 85% of its account's limit?
4. Orbist becomes a character with a face. Should the app icon stay the ring mark, or follow?
5. Are you comfortable with characters inspired by other companies' logos in a public app, or should a lawyer look first?

## Not decided here

Sounds, pets for every agent Orca knows, and pets on the lock screen of a phone. Only the main screen and the Appearance page are translated, into German and Arabic. A native speaker has not checked them.
