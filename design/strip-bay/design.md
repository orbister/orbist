# Strip Bay

**Every task is one strip. Where it lies tells you whose move it is.**

This is for you if you run many small tasks, like to clear a list by keyboard, and want to see everything without opening anything.

![The board](captures/01-workspace-light.png)

[Open the demo](index.html) · [Open the flow tree](flows.html) (download the folder first; GitHub shows only the source)

## Principles

1. Position before words. Three bays answer "whose move?" before you read.
2. One task, one strip, one place. A task never shows twice.
3. A strip pulled out of line needs you. This works without colour.
4. One yellow strip: the one on your desk now.
5. Strips unfold where they lie. There are no pages between you and the work.

## Structure

| Question | Answer |
| --- | --- |
| How do you move? | Up and Down through strips. Nothing else changes place |
| What is the workspace? | Three bays: Your move, Working, Done. Waiting sits under Working |
| What is a card? | The strip, unfolded. The first one is always open |
| How do settings work? | A register: one row per setting, one column per computer. Exceptions are yellow cells |

## Tokens

**Type:** Archivo Narrow, 400 to 700. 26 page title, 20 bay and open strip, 17 lead, 16 strip title, 15 text, 13 secondary. Commands in the system monospace at 13.5.

| Colour | Light | Dark | Use |
| --- | --- | --- | --- |
| Board | `#dcdedb` | `#1c1f1d` | Window |
| Well | `#cfd2cf` | `#141715` | Bay |
| Paper | `#fdfdfc` | `#2a2e2b` | Strip |
| Ink | `#181c1a` | `#eef1ee` | Text, main button |
| Dim | `#4c544f` | `#b0b8b3` | Secondary text |
| Call | `#ffd53a` | `#e9c137` | The open request, an exception |
| Bad | `#a8231b` | `#ff9a8d` | Failure, risk |
| Project | `#1f5f8f` `#2d7748` `#863d70` | `#5fa3d6` `#5fb27f` `#cc7fb3` | Holder at the strip's end, always beside the task's letters |

**Spacing:** 4, 6, 8, 12, 16, 24. **Radius:** 4, bays 6. **Depth:** a 2 px lower edge gives a strip its thickness. No shadows on things at rest.

**Motion:** a strip slides out of line in 180 ms, ease-out. Reduced motion: none.

## Components

| Component | Size | States |
| --- | --- | --- |
| Strip | 56 px high, 38 compact; holder 14, key cell 62, other cells 64 to 110 | Resting, pulled out (26 px), open, progress line (3 px), failed, put aside, focus ring 3 px |
| Open strip | Title 20 px; body padding 16 by 28 | Permission, question, merge, result, failure, sign-in, allowance, guide, note, unknown |
| Bay | Open bay takes 1.75 parts, others 1 and 0.8 | With strips, empty, loading |
| Blank strip | 56 px, full width, fixed at the bottom | Empty, typing, offline, refused, listening |
| Register row | 48 px; setting column 200 px or more, 104 per computer | Value, Same, exception, not here, locked with a reason, waiting for a computer |
| Button | 36 px, 44 on phones | Main (ink fill), plain, danger (red text), quiet, busy |
| Menu | 280 px wide, 36 px rows | Chosen row has a tick |

## Words

| Place | Limit |
| --- | --- |
| Strip title | 8 words |
| Second line | 6 words |
| Cell | 2 words |
| Lead sentence in an open strip | 14 words |
| Button | 3 words |
| Error | What happened, then what stays, 14 words |

The kind of request is named only on the open strip, because the title already says it.

## Adapting

- **Narrow window (under 720):** one column. Your move, then Working, then Done.
- **Medium (under 1120):** Done moves below. Time cells leave the smaller bay.
- **150%:** the same as medium. The register keeps its columns down to 82 px.
- **Long languages:** titles wrap; second lines end in an ellipsis; cells grow with their word.
- **Right to left:** the board mirrors. Strips pull out to the right. Commands stay left to right.
- **Phone:** the bays become three tabs. A strip opens as a full screen.

## Accessibility

Text passes WCAG AA in both themes. Every control is a real button in Tab order. State is carried by position, word and shape as well as colour. The register is an ARIA table, and each cell's name includes its setting and computer. New strips are announced once and never move focus.

## What you can change

First bay (Your move or Working), strip height, agent and computer cells, progress lines, every shortcut, theme, size, motion and language.

## Building it in GPUI

- Strips are fixed-height rows, a good fit for a virtual list. The open strip breaks the fixed height, so use a variable-height list and re-measure one row.
- The pulled-out offset needs the bay not to clip. Draw the bay behind the list rather than around it.
- The register is the largest new piece. A grid with one column per computer has no counterpart in today's settings code. `scope` per setting (ADR 0019) already gives it the data.
- The app has no right-to-left layout code today. Mirroring rows is mechanical here because every strip is one row of cells.
- Reuse the card projection; only its frame changes.

**Hard:** keeping keyboard focus steady while strips move between bays.

## Trade-offs

- It is a list. With 40 open requests it is a long list, and the project filter becomes necessary.
- 218 visible words on a busy board, more than today's preview (58). It names 17 things there; the preview names 2.
- Little personality in the empty state. When nothing needs you, it is a quiet board, not a moment.
- The register shows shared and per-computer values at once. That is honest, and denser than a form.

## Flow tree by area

[Open Orbist](flows/start.svg) · [First start](flows/first.svg) · [Ask for work](flows/ask.svg) · [Watch and stop](flows/watch.svg) · [Decide](flows/decide.svg) · [Review a change](flows/review.svg) · [Find and look back](flows/find.svg) · [Settings](flows/settings.svg) · [Accounts and usage](flows/accounts.svg) · [Projects, automation, skills](flows/work.svg) · [Devices and cloud](flows/devices.svg) · [Secrets and integrations](flows/secrets.svg) · [When something breaks](flows/trouble.svg) · [Keyboard and access](flows/access.svg) · [Phone](flows/phone.svg)
