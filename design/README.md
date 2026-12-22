# Designs

One folder per style. `gpui-redesign/` is the current one and stays as it is. The other five are proposals to choose from.

Each proposal is a working demo of the whole app. Download the repository and double-click `index.html` in a folder: no server, network or install. [How the demos work](_shared/README.md).

| | |
| --- | --- |
| ![Strip Bay](strip-bay/captures/01-workspace-light.png) | ![Lights Out](lights-out/captures/01-workspace-light.png) |
| **[Strip Bay](strip-bay/design.md)** Every task is one strip. Where it lies tells you whose move it is | **[Lights Out](lights-out/design.md)** When nothing is lit, nothing needs you |
| ![Workbench](workbench/captures/01-workspace-light.png) | ![Contact Sheet](contact-sheet/captures/01-workspace-light.png) |
| **[Workbench](workbench/design.md)** The layout you know from Orca and t3code, made quieter | **[Contact Sheet](contact-sheet/design.md)** Every task is a picture of its result |
| ![Mixing Desk](mixing-desk/captures/01-workspace-light.png) | |
| **[Mixing Desk](mixing-desk/design.md)** One channel per project. Push the fader up and it stops asking | **[Current design](gpui-redesign/design.md)** Crew in orbit around the first mate |

## How they differ

| | Current | Strip Bay | Lights Out | Workbench | Contact Sheet | Mixing Desk |
| --- | --- | --- | --- | --- | --- | --- |
| You move by | Tabs, rails, dialogs | One board, up and down | Eight lamps | List and threads | Zooming | Banks and channels |
| The workspace is | Orbit around a first mate | Three bays | One plane, often empty | A thread and a panel | Film strips of results | A channel per project |
| A card is | A stack over the window | A strip that unfolds | One lit request | A dock above the message box | A frame under a loupe | A slip in its channel |
| Settings are | Pages | A register, one column per computer | Sentences | Pages, shared then local | Test prints | Faders, lamps, scenes |
| Best at | Showing the crew | Clearing many things | Leaving you alone | Being familiar | Reviewing results | Setting trust |
| Worst at | Reading a request before answering | An empty screen | Reaching the fifth request | Being memorable | Work without pictures | Few words |

## The four things to keep

| | Current | Strip Bay | Lights Out | Workbench | Contact Sheet | Mixing Desk |
| --- | --- | --- | --- | --- | --- | --- |
| No wall of text | Good, but it hides names and commands | Fair | Good | Fair | Best | Weakest |
| No micromanagement | Fair | Good | Best | Good | Good | Best |
| Quick human review | Weak | Good | Good | Good | Best | Good |
| Customizable | Good | Good | Fair | Fair | Fair | Best |

These four rows are my judgment. The tables below are measured.

## Measured

`node design/_shared/tools/measure.mjs` does every job in every demo and counts. A click, a key press or one piece of typing is one.

| Interactions | Current | Strip Bay | Lights Out | Workbench | Contact Sheet | Mixing Desk |
| --- | --- | --- | --- | --- | --- | --- |
| Give a task away | 3 | 3 | 3 | 3 | 3 | 3 |
| Read the most urgent command and allow it | 5 ¹ | 1 | 1 | 1 | 2 | 1 |
| Answer a question further down the line | 3 | 2 | 3 | 2 | 2 | 1 |
| Find out which task failed, and why | 1, which one only ¹ | 1 | 1 | 1 | 1 | 1 |
| See the plan of a running task | 1 | 1 | 1 | 1 | 1 | 1 |
| Stop one task | 2, or 4 in the app ¹ | 1 | 2 | 2 | 1 | 1 |
| Stop everything | Does nothing ¹ | 2 | 2 | 2 | 2 | 2 |
| Check the proof and merge | 1, without real figures ¹ | 3 | 4 | 2 | 3 | 3 |
| Let a project merge by itself | 2 | 4 | 4 | 4 | 2 | 1 |
| Change one setting on another computer | 4 | 4 | 6 | 4 | 4 | 4 |
| **All ten** | | **22** | **27** | **22** | **21** | **18** |

¹ From the live app, as measured in #347, #348, #349 and #353. The current preview cannot do these jobs. The other current numbers come from its preview.

| Visible words at 1440 × 900 | Current ² | Strip Bay | Lights Out | Workbench | Contact Sheet | Mixing Desk |
| --- | --- | --- | --- | --- | --- | --- |
| Workspace | 58 | 218 | 152 | 192 | 133 | 280 |
| Everything at once | 14 | 203 | 139 | 189 | 125 | 333 |
| One request | 81 | 218 | 150 | 225 | 64 | 280 |
| A running task | 81 | 219 | 105 | 223 | 83 | 150 |
| General settings | 124 | 154 | 97 | 160 | 117 | 142 |
| **Average** | **72** | **202** | **129** | **198** | **104** | **237** |
| Tasks and requests named on the workspace | 2 | 17 | 6 | 11 | 11 | 17 |

² Not a like-for-like comparison. The current preview holds four tasks and names two of them. The five demos hold eleven tasks and eight requests, name them, and show the command. Compare the five with each other. The current design does show the fewest words, and that is worth keeping in mind.

## Recommendation

**Build Lights Out, and borrow two parts.**

1. It fits the product's order best. `docs/product.md` puts minimal interruption second and a simple interface third, after execution quality. This is the only design whose normal state is an empty screen.
2. It says what each choice does before you make it. That answers the worst findings of #364 (#346, #347, #350) in one pattern.
3. It is the least new drawing in GPUI: text, lines and tiles.

Borrow from the others:

- **The loupe from Contact Sheet** for merges and results: the before-and-after slider, and stills beside each claim. Lights Out is plain where Contact Sheet is strongest.
- **The fader from Mixing Desk** on a project's page. It is the clearest control for "stop asking me".

What it costs: 27 interactions against 18 to 22, mostly for people who skip ahead in the line, and settings sentences that need one template per language.

**If you want the safe choice, take Workbench.** It is closest to today's code, familiar at once, and fixes the same problems.

**What I would not do** is merge all five. Each works because it has one idea.

## Also here

- [Fifteen concepts and why ten were left out](_shared/brainstorm.md), with sources
- [What every design covers](_shared/coverage.json): 185 views, states and interactions
- [Rules every design keeps](_shared/README.md#rules-every-design-keeps)
