# Lights Out

**When nothing is lit, nothing needs you.**

This is for you if you want to forget the window until it matters, and would rather change a sentence than fill in a form.

![One request, lit](captures/01-workspace-light.png)

[Open the demo](index.html) · [Open the flow tree](flows.html) (download the folder first; GitHub shows only the source)

## Principles

1. An empty screen is the good state. Quiet is a result, not a gap.
2. One request at a time, the most urgent. The rest is a number.
3. Every choice says what it does before you make it.
4. Amber has one meaning: you. Nothing else is amber.
5. The menu is the health check. Eight lamps stay in the same place and light up with a reason.

## Structure

| Question | Answer |
| --- | --- |
| How do you move? | Eight lamps at the bottom. A lamp that is out is only a menu entry |
| What is the workspace? | One plane. A request, or "Nothing needs you" |
| What is a card? | A lit heading, the facts, then lines: choice, dots, consequence |
| How do settings work? | Sentences. The underlined words are the values |

## Tokens

**Type:** B612, 400 and 700, drawn for cockpit displays. 42 calm statement, 29 title, 21 settings sentence, 18 lead, 17 choice, 16 text, 14 secondary.

| Colour | Light | Dark | Use |
| --- | --- | --- | --- |
| Ground | `#e8e9e7` | `#101211` | Window |
| Tile | `#dcdedb` | `#1b1e1d` | Lamp that is out |
| Raised | `#f5f5f3` | `#232726` | Command, field |
| Ink | `#151817` | `#eceeed` | Text, main choice |
| Dim | `#4d5553` | `#a6aeab` | Consequence, names |
| Lit | `#ffb21a` | `#ffb21a` | You |
| Red | `#b9241a` | `#ff8f82` | Failure, risk |

**Spacing:** 4, 8, 14, 18, 28. **Radius:** 3. **Depth:** tone steps only.

**Motion:** none by design. A lamp is on or off. The listening meter is the only thing that moves, and it stops under reduced motion.

## Components

| Component | Size | States |
| --- | --- | --- |
| Lit heading | 44 px bar: kind, task, age | Amber (needs you), tile (news), red (saved data) |
| Choice line | 42 px, 48 on phones; key, label 17, dots, consequence 15 | Main (ink fill), plain, danger, unavailable with its reason, busy |
| Then 7 more | Text button | Closed, open list, 1 new, put aside |
| Names | 15 px, always in view | Working with percent, waiting with cause, failed |
| Field | 52 px | Empty, typing, offline, refused, listening |
| Lamp | 8 across, 60 px high; 4 across when narrow | Out, lit with a reason of 4 words, current |
| Settings word | Underlined, 26 px target | Resting, open choices, exception (amber), waiting for a computer |

## Words

| Place | Limit |
| --- | --- |
| Request title | 8 words |
| Lead | 14 words |
| Consequence | 7 words, starts with a verb or a noun, no full stop |
| Lamp reason | 4 words |
| Settings sentence | 12 words, one value each |
| Error | 14 words |

A choice without a consequence line is not finished.

## Adapting

- **Narrow:** lamps become two rows of four. Consequences move under their choice.
- **150% or a short window:** lamps lose their reason and shrink to 36 px, names move into the page, the request gets the room.
- **Long languages:** lines wrap; the dots give way first.
- **Right to left:** labels start at the right, dots run to the left, lamps mirror.
- **Phone:** the same screen. The most urgent request is already open when you unlock.

## Accessibility

AA contrast in both themes. A lamp's state is its fill, its bold name and its reason. Choice lines are single buttons, so a screen reader hears "Allow once, runs it one time". Settings words have full names, for example "Quiet hours: from 22:00 to 08:00".

## What you can change

Lamps always or only when lit, every shortcut, theme, size, motion, language. The order of lamps and what may light one would come next.

## Building it in GPUI

- The simplest of the five to draw: text, lines and tiles. No new drawing code.
- Dots are a flexible 2 px dotted border between two texts.
- Settings sentences need inline buttons inside wrapping text. GPUI lays out text runs and elements separately, so build a small flow layout that wraps words and buttons together.
- Each lamp needs one function that returns a reason or nothing. Those facts exist today, spread over several pages.

**Hard:** the sentences. Each needs its own template per language, because word order changes. 55 sentences in 12 languages is real translation work. A plain row is the fallback.

## Trade-offs

- One request at a time makes reaching the fifth one slower: three interactions instead of two.
- 27 interactions for the ten jobs, the most of the five. It trades reach for quiet.
- An empty screen can feel like nothing is happening. The names of running tasks are there for that reason.
- If too many things may light a lamp, all of them stay lit and mean nothing. The rule "amber means you" has to be defended in every review.

## Flow tree by area

[Open Orbist](flows/start.svg) · [First start](flows/first.svg) · [Ask for work](flows/ask.svg) · [Watch and stop](flows/watch.svg) · [Decide](flows/decide.svg) · [Review a change](flows/review.svg) · [Find and look back](flows/find.svg) · [Settings](flows/settings.svg) · [Accounts and usage](flows/accounts.svg) · [Projects, automation, skills](flows/work.svg) · [Devices and cloud](flows/devices.svg) · [Secrets and integrations](flows/secrets.svg) · [When something breaks](flows/trouble.svg) · [Keyboard and access](flows/access.svg) · [Phone](flows/phone.svg)
