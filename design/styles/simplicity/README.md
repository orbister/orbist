# Simplicity

A style for Orbist built from Orca's greys and components. Open [index.html](index.html) by double-click, or serve the folder from any address: paths are relative, and it needs no inline script or style and nothing from outside the folder. The yellow **Demo** button at the bottom right changes the scene, theme, text size, language, motion and window. It is not part of the app.

## The idea

1. Everything is a solid grey surface with a clear edge: no glow, no transparency, no outlines on black.
2. Colour means something or is absent: orange needs you, red failed, green is done or added.
3. The crew stands on one ring around Orbist. Whoever needs you leaves the ring and waits next to the chat box.
4. Every screen has one main action, three text sizes and no shortcut hint except Enter on that action.
5. Settings use the whole window: section, setting, explanation and control share one line, in one surface per page.

You can start at any scene by link, for example `index.html#show=approval&theme=light&size=150&lang=de`. Settings pages are `show=settings:usage`, details `show=settings:projects/orbist`. `still=1` stops motion and `demo=0` hides the switch.

![Main screen](captures/01-main-dark.png)

## Tokens

Values are from [stablyai/orca](https://github.com/stablyai/orca) `42c50570`, `src/renderer/src/assets/main.css`. The Components scene shows the same table with swatches.

| Token | Use | Dark | Orca | Light | Orca |
| --- | --- | --- | --- | --- | --- |
| `frame` | top bar, settings navigation | `#2a2a2a` | `--shell-frame` | `#eaeaea` | `--worktree-sidebar-accent` |
| `canvas` | background of a view, field fill | `#171717` | `--card` | `#f5f5f5` | `--muted` |
| `surface` | cards, chat box, menus, rows | `#262626` | `--secondary` | `#ffffff` | `--card` |
| `raised` | second button, current row | `#353535` | `--worktree-sidebar-accent` | `#eaeaea` | same |
| `fill` | hover, chosen segment | `#404040` | `--accent` | `#d4d4d8` | `--worktree-sidebar-section-divider` |
| `tab` | current tab on the frame | `#404040` | `--accent` | `#ffffff` | `--card` |
| `fg`, `muted` | text, second line | `#f0f0f0`, `#acacac` | `--foreground`, `--muted-foreground` | `#0a0a0a`, `#696969` | same |
| `line-strong` | edge of a surface | white 14% | `--worktree-sidebar-section-divider` | `#d4d4d8` | same |
| `edge` | edge of a control | `#71717a` | `--split-divider` | `#868690` | same |
| `ring` | focus | `#999999` | `--chat-focus-ring` | `#686868` | same |
| `primary` | the one main action | `#e5e5e5` | `--primary` | `#171717` | same |
| `need` | needs you | `#ffb86a` | `--agent-question-text` | `#ca3500` | same |
| `fail` | failed, erase | `#ff6568` | `--destructive` | `#ca0113` | `--destructive`, 88% |
| `ok` | done | `#86efac` | `--status-success` | `#147638` | same |
| `added`, `removed` | diff | `#a2c9a9`, `#d37f70` | `--chat-diff-*` | `#415a0b`, `#7c0808` | same |

Three values differ from Orca on purpose. The focus ring mixes 60% instead of 50% so that it reaches 3:1 on every fill. Light red is mixed with the text colour to reach 4.5:1 on the canvas. Controls use Orca's divider grey as their edge, because its own input edge is below 3:1.

- **Type:** Geist. Title 20 px semibold, once per view. Text 14 px. Small 12.5 px for second lines and code (Geist Mono).
- **Spacing:** 4, 8, 12, 16, 24, 32 px. Rows are at least 44 px high, buttons 32 px, both 44 px on a phone.
- **Radius:** 8 px for controls, 14 px for surfaces, round for discs and switches.
- **Shadow:** only on what floats: cards, menus, toasts.
- **Motion:** hover 120 ms. The arc on a working agent turns once in 1.8 s. Nothing else moves, and it stops with reduced motion.

## Components

Button (main, second, quiet, erase), switch, segments, picker, field, search, disc with agent icon and state, state word, row, choice, chat box, card, toast, notice, menu, meter, key, code and diff. All states in both themes: [captures/00-components.png](captures/00-components.png). Views use these parts only.

**Chat box.** One solid box: files, message, then one line with attach, where it runs, agent and model, dictate, send. It grows with the message up to 45% of the window, then scrolls. The ring gives way to one line of text when there is no room for it.

**Wide settings.**

| Window | Layout |
| --- | --- |
| 1920 | the surface fills the window, wider name columns |
| 1440 | section name at the left, then setting, explanation and control on one line. Keyboard and Skills use two columns |
| 1000 | the section name moves above its rows. Beside a wide control the explanation moves under the setting |
| 390 | one column, navigation on its own page |

At 1440 × 900, every page except Accounts and a project's own page fits without scrolling.

**Agent icons** are Orca's, unchanged: [icons/SOURCES.md](icons/SOURCES.md). The brief also named `resources/claude.webp` and `resources/opencode.webp`. In Orca those are animated pet characters, so this style uses the marks from Orca's icon component instead.

## How each state looks

State is always a place or a shape plus a word. Colour comes third.

| State | On the main screen | Elsewhere |
| --- | --- | --- |
| Working | on the ring, an arc turns on the disc, "Step 5 of 6" | arc icon and the step |
| Queued | on the ring, dashed disc | clock, "Queued" |
| Needs you | above the chat box, "!" on the disc, "Needs you: run a command" | orange word, counted on Cards |
| Failed | above the chat box, "×" on the disc | red word |
| Done | above the chat box until you have seen it, tick on the disc | green word |
| Stopped | above the chat box, pause on the disc | grey word |
| Calm | empty ring, "Nothing is running" | |
| Offline, stopped, not sent | a line under the top bar with what happened and one button | |
| Saved data can't be opened | its own page: file, reason, last good copy, what is missing | |

With more than eight agents on the ring, the rest are behind "more". When the window is too small for the ring, and on a phone, the crew is a list with those who need you on top.

## What was removed or folded away

| Screen | Today | Here | Where it went |
| --- | --- | --- | --- |
| Top bar | 7 keycaps, menu and keyboard buttons | names, one bell | keys are in Search and Settings, Keyboard |
| Main | two icon rails, status bar, quota meters, stars, glow, tether line | ring, those who wait, chat box | Tasks, Knowledge and Activity are named buttons, or pinned beside the crew in Settings, Panels. Branch is in the task, the quota in the agent picker and Accounts |
| Main | size of a crewmate shows the size of its task | one size | "Size" in the task |
| Main | placement strip with 3 choices and up to 4 lines | one picker in the chat box | each place carries its explanation in the picker |
| Card | view switch, find, point at, maximize, put aside, four sizes, each with keys | title, body, answer, "2 of 5" | the ⋯ menu, same shortcuts. The size is in Appearance |
| Merge card | risk radar, bars, dots, drawn before/after | files, lines, checks, target, the facts Orbist recorded, and what the agent wrote under its name. No verdict on risk. Files with real line counts | files open in place |
| Task | 7 tabs with number keys, 9 boxed facts | Info, Files, Activity | Timeline and Crewmate are in Activity, the message field is always there, a waiting card is the main button, the browser is in ⋯ |
| Board | 3 rows of filters | one search, one agent picker | project comes from the tab, tags are found by search |
| Knowledge | graph first | list first | graph behind one button |
| Settings | 760 px column, an icon per row, a figure per page | wide rows | |
| Accounts | about 2,600 px high | about 1,000 px | extra balance is in the plan line, actions in ⋯ |
| Usage | capacity and savings repeated from other pages | only usage | Accounts and Token optimization |
| Limits | "1800" seconds, "200000" tokens | "30 min", "200k" | |
| General | four red rows at the end | one row, "Show" | same words, each asks before it runs |
| Appearance | window wash | gone | surfaces are solid |
| Devices | drawing of the network | gone | the rows say the same |

Approvals are not shortened: the card shows the whole command, folder, computer and the reason with who wrote it.

## In GPUI

| Part | How |
| --- | --- |
| Surfaces, rows, controls | `div` with background, 1 px border and radius. No blur, no gradient |
| Ring and arc | one `canvas` path for the ellipse, one short arc per working agent on a shared 30 fps clock, off when nobody works |
| Discs and names | absolute positions from an angle and the measured area. Names stand outside the ring, right or left aligned |
| Agent icons | `img()` for the PNG files, `svg().text_color()` for Codex, OpenCode, Grok, Copilot and Pi. Claude's keeps its own orange |

Hard parts:

- **Settings rows in three layouts.** GPUI has no container queries. Measure the content width once per frame in the page and pass a layout value to the rows.
- **A chat box that grows.** `gpui_component::input::Input` needs auto-grow with a maximum, and the ring must be laid out after it. Measure the box first, then give the rest to the canvas.
- **Right to left.** Rows mirror, the ring does not. Names on the ring keep their side.
- **Geist is a new font for the app.** It has no Arabic or CJK, so the present fallback fonts stay.

## Prior art

Read at orca `42c50570`, t3code `ec15386e`, goat `16bcaf11`, infinitary-apps `00104ce3`.

| | Orca | t3code | GOAT 2 | Infinitary |
| --- | --- | --- | --- | --- |
| Main screen | sidebar of worktrees, panes for chats and terminals (`docs/STYLEGUIDE.md`, "Groups, pill tabs, and pane cards") | sidebar of threads, one chat (`apps/web/src/components/AppSidebarLayout.tsx`, `ChatView.tsx`) | 44 px rail, sidebar, one work area (`DESIGN.md` §4.2) | a first mate with its crew in orbit (`src/renderer/src/character/crew/CrewOrbit.tsx`) |
| Chat box | solid rounded box with a toolbar in it; controls fold into ⋯ when narrow (`src/renderer/src/components/native-chat/composer/editor/NativeChatComposerField.tsx`, `controls/NativeChatComposerToolbar.tsx`) | rounded box with model, effort and mode in its footer (`apps/web/src/components/chat/ChatComposer.tsx`) | one raised card, controls show nothing for a default (`DESIGN.md` §1.3) | one field (`src/renderer/src/design/core/ComposerField.tsx`) |
| Settings | navigation at the left, one group per card, 44 px rows, 720 px column (`docs/STYLEGUIDE.md`, `settings/section-layout/SettingsGroup.tsx`) | navigation at the left, rows with the control at the right (`apps/web/src/components/settings/settingsLayout.tsx`) | no cards in cards, one kind of control per row (`DESIGN.md` §1.3 and "NO 6") | a column of tabs (`src/renderer/src/settings/SettingsScreen.tsx`) |
| Agent identity | the vendor's mark (`src/renderer/src/components/agent/icons/AgentIcon.tsx`) | the vendor's mark (`apps/web/src/components/chat/ProviderInstanceIcon.tsx`) | the vendor's mark everywhere (`packages/provider-icons/src/ProviderGlyph.tsx`) | the same wireframe solid for all, the state in motion and colour (`src/renderer/src/character/crew/crewmate.ts`) |

**What fits our philosophy.** The orbit stays, because it answers "who works, who waits, who is stuck" without reading a list. From Orca we take the greys, the solid chat box and the icons. From GOAT 2 we take the rule that rows show only exceptions, so "Ready" and "Up to date" are plain grey. We leave Orca's 720 px settings column: the owner asked for wide settings, and one line per setting shows a whole page at once.

## Questions for the owner

1. **Agent and model in the chat box.** Today Orbist's routing chooses. The brief puts a picker in the box; the demo defaults to "Auto". May a user override routing for one message?
2. **Project colours.** This style drops them and keeps the icon, because colour is only for state. Is that fine?
3. **Quota meters.** They leave the main screen. Is the agent picker enough, plus a notice before an allowance runs out?
4. **Commands on a phone.** The demo follows today's rule: a phone shows the whole command but only a computer can allow it. Should that stay?
5. **Vendor marks.** Today's marks are our own drawings. May we ship the vendors' marks, as Orca does?
