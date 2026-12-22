# Mixing Desk

**One channel per project. Push the fader up and it stops asking.**

This is for you if you run two to five projects at once and want to decide how much each one may bother you, in one move.

![The desk](captures/01-workspace-light.png)

[Open the demo](index.html) · [Open the flow tree](flows.html) (download the folder first; GitHub shows only the source)

## Principles

1. Every channel has the same shape, so your hand learns the place of everything.
2. Trust is a control you can see. The fader sets how far work goes by itself.
3. Requests light up in their own channel. Several can be open side by side.
4. The same desk turns to accounts, computers and rules. One thing to learn.
5. A scene changes the whole desk at once, and shows what it will change first.

## Structure

| Question | Answer |
| --- | --- |
| How do you move? | Banks across the top, channels left and right, lines up and down |
| What is the workspace? | A channel for each project, and one for the first mate |
| What is a card? | A cue slip that opens inside its channel |
| How do settings work? | Most of them are on the channels. The rest are rows in the bank they belong to |

## Tokens

**Type:** National Park, 400 to 800, drawn after routed trail signs, which read like engraving on a panel. 25 title, 20 name tape and open cue, 17 lead, 16.5 cue, 16 text, 14 secondary.

| Colour | Light | Dark | Use |
| --- | --- | --- | --- |
| Desk | `#c9cdd0` | `#121416` | Window |
| Channel | `#e6e8e9` | `#212427` | Channel, settings |
| Well | `#d8dbdd` | `#181b1d` | Closed cue, control ground |
| Tape | `#ffffff` | `#eceae5` | Names, always dark text |
| Ink | `#17191b` | `#eff1f2` | Text, fader cap, main button |
| Dim | `#494f54` | `#a9b1b7` | Secondary |
| Cue | `#ff7a1a` | `#ff8a33` | Needs you |
| Level | `#1f8a4c` | `#49c37d` | Working, on |
| Peak | `#c8281e` | `#ff6455` | Last two segments of a meter, failure |

**Spacing:** 6, 10, 12, 16, 18. **Radius:** 5 controls, 7 channels, 3 tape. **Depth:** a 2 px lower edge on keys; they travel 2 px when pressed.

**Motion:** the fader cap glides in 220 ms, also when a scene moves it, so you see what changed. Reduced motion: it jumps.

## Components

| Component | Size | States |
| --- | --- | --- |
| Channel | Equal parts, at least 250 px; the pulled-out one takes the room and the others shrink to 150 | Quiet, cue lit, pulled out, solo |
| Name tape | 42 px, name 20 | Links to the project |
| Cue slip | Closed 58 px; open grows | Closed, open, selected (4 px edge), news |
| Fader | 44 by 110, 3 notches of 36 | Merges by itself, up to the merge, asks at each step |
| Level meter | 12 segments of 7 by 20 | Level, peak, no cap |
| Lamp key | 34 px | On, off |
| Scene key | 50 px, 3 across | Off, preview open, on |
| First mate channel | 330 px, start or end | Field, options, scenes, loose cues |
| Bank channel | 248 px or more | Account, computer, rule, tool |

## Words

| Place | Limit |
| --- | --- |
| Cue title | 8 words, second line 8 |
| Fader notch | 4 words; only the chosen one shows until you point at the fader |
| Lamp key | 2 words, full name for screen readers |
| Scene | 2 words |
| Lead in a slip | 14 words |

## Adapting

- **Narrow:** channels stack; each keeps its fader.
- **Medium and 150%:** two channels across, the first mate beside them.
- **Four or more projects:** channels shrink to 250 px, then scroll sideways. The demo shows three.
- **Long languages:** the longest risk of the five, because channels are narrow. Lamp keys wrap to two lines.
- **Right to left:** channels run from the right. Faders keep their direction: up is always more trust.
- **Phone:** channels stack as short lists. Faders stay on the computer.

## Accessibility

AA in both themes. A fader is a radio group named "How far work goes by itself", so arrows, Tab and screen readers work without dragging. Lamps carry their state in `aria-checked` and in bold text beside them where there is room. Keys act on the selected channel, which has the thickest edge.

## What you can change

First mate at the start or end, scenes, solo, every shortcut, theme, size, motion, language. Your own scenes would come next.

## Building it in GPUI

- A fader is a slot, a cap and three hit areas. Drag can come later; clicking a notch is enough.
- Each channel scrolls on its own while the fader row stays. That needs nested scroll areas and care with wheel events.
- Meters are 12 rectangles.
- Scenes need one new idea in the product: a named set of values for settings that already exist. Everything else maps to settings we have.

**Hard:** several open requests at once, with keys that must act on exactly one. The selected edge and Left and Right solve it in the demo; it needs testing with people.

## Trade-offs

- The most words on screen of the five: 280 on the workspace. Three requests can be open at once, and that is the price.
- With one project it is a single channel and most of the idea is gone. With eight it scrolls.
- Moving a fader feels light, and "Merges by itself" is not light. Undo is offered each time, and release keeps its own key.
- The metaphor has to stay in the shapes. The words are plain ("Merges by itself"), never studio terms.

## Flow tree by area

[Open Orbist](flows/start.svg) · [First start](flows/first.svg) · [Ask for work](flows/ask.svg) · [Watch and stop](flows/watch.svg) · [Decide](flows/decide.svg) · [Review a change](flows/review.svg) · [Find and look back](flows/find.svg) · [Settings](flows/settings.svg) · [Accounts and usage](flows/accounts.svg) · [Projects, automation, skills](flows/work.svg) · [Devices and cloud](flows/devices.svg) · [Secrets and integrations](flows/secrets.svg) · [When something breaks](flows/trouble.svg) · [Keyboard and access](flows/access.svg) · [Phone](flows/phone.svg)
