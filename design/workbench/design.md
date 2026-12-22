# Workbench

**The layout coding-agent users already know, with the interruptions and the walls of text taken out.**

This is for you if you come from Orca, t3code or a similar tool and want to be productive in the first minute.

![First mate and task list](captures/01-workspace-light.png)

[Open the demo](index.html) · [Open the flow tree](flows.html) (download the folder first; GitHub shows only the source)

## Learned from Orca and t3code

Read at Orca `5cf7b176` and t3code `7b7b325c`. Ideas, not artwork.

| Practice | Seen in | Here |
| --- | --- | --- |
| Rank by who needs you, then by recency | Orca `sidebar-list/sorting/smart-attention.ts`, where it is an option | The only order. Needs you, Working, Good to know, Waiting, Later, Done |
| One status in one slot, strict priority | Orca `worktree-status-rollup.ts`; t3code `Sidebar.logic.ts` | One 20 px glyph per row, six shapes |
| "Not confirmed" is not "done" | Orca, the same rollup | Stopping stays Stopping until the agent confirms |
| The request sits above the message box | Orca `NativeChatApprovalCard.tsx`; t3code `ComposerPendingApprovalActions.tsx` | The dock, with command, risk, computer and folder |
| A request that arrives while you type waits | t3code `composerTypingGuard.ts`, 1.5 s | Stronger: it never takes the keyboard |
| Finished work folds to "Worked for 28 min" | t3code `MessagesTimeline.logic.ts` | Folded by default. One line, then the result |
| Show a control only when it differs from the default | t3code `composerControlsOwnership.ts` | The box has Send, Speak and +. Choices appear as removable chips |
| One next action for a change | Orca `status-strip.tsx` | The dock's filled button |
| Say how old the data is | Orca `HostOfflineBanner.tsx` | "Offline. What you see is from 14:20" |
| Search opens with what needs you | Orca's jump palette | The same |

**What both lack, added here:** a key for "the next request that needs you" (Ctrl+J), a key to allow or deny, and one place for attention instead of a bell, a feed, an inbox and a board.

**What we leave out:** Orca's three card styles and eight filters, t3code's twelve row tokens, text under 11 px, and showing every tool call by default.

## Principles

1. Familiar first. Nothing here needs explaining.
2. One list, one order. The list is the inbox, the board and the menu.
3. The thread holds three things: what you asked, what came out, what it needs.
4. Evidence opens beside the thread when there is something to review.
5. Defaults are silent.

## Structure

| Question | Answer |
| --- | --- |
| How do you move? | A list at the left, one thread per task, Ctrl+J for the next request |
| What is the workspace? | A thread, with a panel for evidence |
| What is a card? | A dock above the message box |
| How do settings work? | Topics at the left. Shared values first, then "On Studio" with a picker, as ADR 0019 asks |

## Tokens

**Type:** Red Hat Text 400 to 700, Red Hat Mono for commands and codes. 23 settings title, 19 thread title, 18 dock title, 16 message, 14.5 text, 12.5 secondary.

| Colour | Light | Dark | Use |
| --- | --- | --- | --- |
| Ground | `#eceeed` | `#131516` | Window, list |
| Panel | `#ffffff` | `#1c1f20` | Thread |
| Ink | `#16191a` | `#edf0ef` | Text |
| Dim | `#535b5e` | `#aab3b4` | Secondary |
| Main | `#0b5b49` | `#66cfae` | Main action, progress |
| You | `#ffc247` on `#fff3d6` | `#f2b53a` on `#35290f` | Needs you |
| Bad | `#ae241c` | `#ff9c8f` | Failure, risk |

**Spacing:** 4, 8, 10, 14, 20, 24. **Radius:** 7 controls, 12 panels. **Depth:** one white sheet on a tinted ground. Shadows only on menus.

**Motion:** none except the listening meter.

## Components

| Component | Size | States |
| --- | --- | --- |
| List | 296 px | With project and state, titles only |
| Row | 44 px or more, title up to 2 lines | Needs you, failed, working (ring shows percent), done, waiting, news; current; new |
| Thread | Text column 760 px | Working, finished, failed, stopped, moving, offline |
| Dock | Up to 808 px wide, 68% high, then scrolls | All ten kinds; amber edge for requests, grey for news |
| Message box | 44 px text, 34 px tools | Empty, typing, chips, offline, refused, listening |
| Panel | 340 px; 40% of the window for a review | Now, Raw log; Proof, Changes |
| Settings row | 50 px, one line of help | Value, exception, waiting, locked with a reason |

## Words

| Place | Limit |
| --- | --- |
| Row title | 8 words, second line 4 |
| Message from the first mate | 20 words |
| Dock lead | 14 words |
| Setting help | 8 words |
| Button | 3 words |

## Adapting

- **Narrow:** the list sits above the thread and hides inside a task. Back returns.
- **Medium and 150%:** the panel moves under the thread. Nothing is hidden.
- **Long languages:** rows take two lines; the footer wraps.
- **Right to left:** list at the right, thread at the left, commands unchanged.
- **Phone:** list, then one task per screen with its request in view.

## Accessibility

AA in both themes. Each glyph has its own shape. The list is a navigation landmark with counted groups. Opening a request focuses the dock itself, never a button in it.

## What you can change

List density, evidence panel for every task or only for reviews, every shortcut, theme, size, motion, language.

## Building it in GPUI

- Closest to today's code: a list, a conversation view and a side panel exist in some form.
- `gpui-component`, already a dependency, has resizable panels and virtual lists.
- The dock replaces the full-window card stack. It is the change that closes #346, #347 and #355 together.
- The ring glyph is a small `canvas` arc.

**Hard:** little. The work is in removing, not adding.

## Trade-offs

- It looks like its neighbours. People will feel at home, and will not remember it.
- Chrome creeps back easily: the list, thread, panel and dock all invite "one more button".
- 225 words with a request open, because list, thread, dock and panel are all in view.
- It is the least surprising answer to a request for creative ones. It is here because you asked for what Orca and t3code do best.

## Flow tree by area

[Open Orbist](flows/start.svg) · [First start](flows/first.svg) · [Ask for work](flows/ask.svg) · [Watch and stop](flows/watch.svg) · [Decide](flows/decide.svg) · [Review a change](flows/review.svg) · [Find and look back](flows/find.svg) · [Settings](flows/settings.svg) · [Accounts and usage](flows/accounts.svg) · [Projects, automation, skills](flows/work.svg) · [Devices and cloud](flows/devices.svg) · [Secrets and integrations](flows/secrets.svg) · [When something breaks](flows/trouble.svg) · [Keyboard and access](flows/access.svg) · [Phone](flows/phone.svg)
