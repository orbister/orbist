# Contact Sheet

**Every task is a picture of its result. Circle, compare, move on.**

This is for you if you build things people look at, and judge work faster by seeing it than by reading about it.

![The sheet](captures/01-workspace-light.png)

[Open the demo](index.html) · [Open the flow tree](flows.html) (download the folder first; GitHub shows only the source)

## Principles

1. Show the result, not the report.
2. Colour belongs to the pictures. The app itself is black, white and one red pencil.
3. You move by zooming: sheet, frame, stills.
4. A mark means something: circle needs you, tick has landed, cross has failed.
5. A picture is real or it is not there. Work without a visible result gets a drawing made from its own facts.

## Structure

| Question | Answer |
| --- | --- |
| How do you move? | Zoom in, zoom out, left and right along the strip |
| What is the workspace? | One strip of film for each project, frames in order of need |
| What is a card? | A frame under the loupe, its facts and choices beside it |
| How do settings work? | Test prints: you pick between pictures of the effect |

## Where pictures come from

| Kind of work | Picture |
| --- | --- |
| A screen or a page | A capture from the task, before and after |
| A terminal task | Its last lines |
| A permission | A drawing of its reach: computer, then what the command touches |
| A question | One picture per answer |
| A sign-in, a note, a guide | A plain print with one large word or number |
| Work in progress | The latest capture; the hatched part is what is left |
| Nothing recorded | "Picture not kept" |

## Tokens

**Type:** Familjen Grotesk 400 to 700. Sofia Sans Extra Condensed on the film's edge only. 38 calm statement, 27 title, 21 edge, 18 lead, 16 text, 14 secondary.

| Colour | Light | Dark | Use |
| --- | --- | --- | --- |
| Table | `#f3f4f4` | `#0f0e0e` | Window |
| Film | `#1c1a19` | `#201d1c` | Strips, loupe |
| Panel | `#ffffff` | `#1d1b1a` | Settings, fields |
| Ink | `#191716` | `#f1eeea` | Text, main button |
| Dim | `#56524f` | `#b3aca5` | Secondary |
| Pencil | `#cf2318` | `#ff5546` | Circle and cross |
| Landed | `#25633d` | `#25633d` | Tick |

**Spacing:** 6, 10, 14, 18, 28. **Radius:** none. Photographs have corners. **Depth:** none.

**Motion:** none in the demo. In the app, a circle is drawn in 250 ms when a request arrives and stays still after that. Reduced motion: it is simply there.

## Components

| Component | Size | States |
| --- | --- | --- |
| Frame | 158, 206 or 320 px wide, 16:10 | Circle, tick, cross, developing (hatched), put aside, new |
| Strip | Film edge 28 px, project name | With frames, empty |
| Loupe | Picture 1.7 parts, side 1 part, at least 320 | One request, one task |
| Before and after | One picture, one slider | Mouse, touch, arrow keys |
| Answer prints | 200 px or more, up to 3 across | Suggested, hover ring |
| Claim row | Text and 3 stills | Matches, not proven, being checked, current |
| Test print | 138 by 83 | Chosen has a circle |
| Button | 38 px, 44 on phones | Main, plain, danger, text |

## Words

| Place | Limit |
| --- | --- |
| Frame caption | Title 7 words, state 4 |
| Loupe lead | 14 words |
| Answer | 4 words and a reason of 6 |
| Print label | 4 words |
| Legend for a set of prints | 10 words |

## Adapting

- **Narrow:** three frames across; the loupe stacks above its facts.
- **150%:** frames keep their width, so fewer fit.
- **Long languages:** captions wrap, pictures do not change.
- **Right to left:** strips start at the right. Pictures, commands and the before-and-after slider do not mirror.
- **Phone:** two frames across. This is the design that gains most from a phone's screen.

## Accessibility

AA in both themes. Marks have names ("Permission, 8 min"), and the caption repeats the state in words. The reach drawing's text alternative lists the same facts, which also stand beside it. The slider is a range input. Nobody needs to see a picture to decide: the facts column is complete.

## What you can change

Frame size (also + and −), every shortcut, theme, motion, language. Which picture stands for a task would come next.

## Building it in GPUI

- Pictures need a cache with sizes for the three zoom levels. Proof artifacts (N13, ADR 0018) already define storage and digests.
- Pencil marks are three stroked paths scaled to the frame. `PathBuilder` is in use today.
- The hatched part is a repeating pattern: draw it once as a small image.
- Captures must come from the agents. A verifier already records proof; a frame needs one still at each safe point.

**Hard:** the pictures themselves. Without reliable captures from tasks, this design falls back to terminal frames and loses its point. Start with projects that have a page to capture.

## Trade-offs

- Back-end work looks alike. Three terminal frames in a row say little.
- Opening the most urgent request takes one more step than in the other four, because the sheet comes first.
- Pictures cost storage and sync time. A phone away from home may show older ones.
- The fewest words on a request (64) and on the workspace (133) among the five.

## Flow tree by area

[Open Orbist](flows/start.svg) · [First start](flows/first.svg) · [Ask for work](flows/ask.svg) · [Watch and stop](flows/watch.svg) · [Decide](flows/decide.svg) · [Review a change](flows/review.svg) · [Find and look back](flows/find.svg) · [Settings](flows/settings.svg) · [Accounts and usage](flows/accounts.svg) · [Projects, automation, skills](flows/work.svg) · [Devices and cloud](flows/devices.svg) · [Secrets and integrations](flows/secrets.svg) · [When something breaks](flows/trouble.svg) · [Keyboard and access](flows/access.svg) · [Phone](flows/phone.svg)
