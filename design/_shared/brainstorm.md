# Brainstorm

Fifteen concepts, written before anything was drawn. Each is judged on the four things every design must keep: no wall of text, no micromanagement, output a person can review quickly, and customizable. Five were chosen because they differ in structure: how you move, what the workspace is, what a card is and how settings work.

## Chosen

| Concept | Metaphor | How it serves the four | Biggest risk |
| --- | --- | --- | --- |
| **Strip Bay** | Paper flight strips in an air traffic control tower | One line per task. The bay says whose move it is. A strip out of line needs you. Cells and bays can be rearranged | Many strips in one bay become a list |
| **Lights Out** | The dark cockpit: a light is on only when something is wrong | An empty screen is the good state. One request at a time. Settings are sentences you edit | People feel lost when nothing is on screen |
| **Workbench** | The coding-agent layout people already know, composed from Orca and t3code | Familiar on day one. Finished work folds to one line. Each project and panel can be arranged | Easiest to fill with chrome again |
| **Contact Sheet** | A photographer's contact sheet and grease pencil | Every task is a picture of its result. Review is looking, marking and comparing | Work without a visible result needs an honest picture |
| **Mixing Desk** | A mixing console: one channel per project | One fader sets how far a project goes alone. Scenes change the whole desk at once | Looks like more controls than it is |

## Rejected

| Concept | Metaphor | How it would serve the four | Biggest risk | Why not |
| --- | --- | --- | --- | --- |
| Cutting Room | Film editing timeline, playhead at now | Scrub back to see what happened | Time is the wrong axis for "what needs me?" | First chosen, then dropped for Workbench. Its best parts live on: the recording with claims, and "while you were away" |
| Transit map | Projects are lines, tasks are trains | Dependencies are visible | Long labels do not fit on a map | Drawn honestly it is a board with curves |
| Rundown | Newsroom running order | One ordered list of what is next | Order is false precision for parallel work | Strip Bay does the same with less |
| Session grid | Launching clips in rows and columns | Start several things together | Tasks are not loops; the grid stays mostly empty | Kept one idea: scenes, in Mixing Desk |
| Broadsheet | A printed page, size shows importance | Hierarchy without colour | A page of text, the first thing to avoid | Breaks rule one |
| Letters | Each request is a one-page memo | One thing at a time, calm | Slow with eight requests | Lights Out keeps the calm, faster |
| The pass | A kitchen's ticket rail | Age is visible | Everything looks late | Strip Bay shows age without alarm colours |
| Hand of cards | Hold at most five cards | Limits interruptions | Closest to what Orbist has now | Not a new direction |
| Strategy map | Units, control groups, a small map | Find the idle one fast | Asks people to command units | Micromanagement as a genre |
| Living brief | A document with notes in the margin | Review as tracked changes | Turns into a wall of text | Breaks rule one |

## Sources, and what each gave

Ideas only. No artwork, wording or identity is copied.

| Source | What it gave |
| --- | --- |
| [Mackay, "Is paper safer?"](https://www.lri.fr/~mackay/pdffiles/TOCHI2000.SaferPaper.pdf), a study of flight strips in Paris | Controllers kept paper strips because each is an object they can place. Position carries meaning before anyone reads. Strip Bay |
| [FAA AM-96/05](https://www.faa.gov/sites/faa.gov/files/data_research/research/med_humanfacs/oamtechreports/AM96-05.pdf), reduced strips | Smaller strips lowered awareness. Strips stay 56 px high by default |
| [Airbus on the dark cockpit](https://www2023.icao.int/ESAF/Documents/meetings/2017/AFI%20FOSAS%202017/Day%201%20Docs/Day_1_2_Airbuspihlo.pdf) and [pilots discussing it](https://www.pprune.org/safety-crm-qa-emergency-response-planning/499611-dark-cockpit-philosophy.html) | In normal operation all lights are out; a light means act. Lights Out |
| [Photo Mechanic contact sheets](https://docs.camerabits.com/support/solutions/articles/48000207551) and [PetaPixel on marking them](https://petapixel.com/what-is-a-contact-sheet/) | A size slider from many to one, circle the good, cross the bad. Contact Sheet |
| [Walter Murch on his wall of stills](https://ibc.org/interviews/interview-filmmaker-walter-murch-on-plumbing-performance-and-writing/11179.article) | One representative frame per scene is enough to recall it. Contact Sheet |
| [Studio One's console](https://www.soundonsound.com/techniques/using-studio-ones-mixing-console) and [Lawo fader strips](https://docs.lawo.com/audio-production-mc-mixing-consoles/mc36/mc36-operation/mc36-front-panel-controls/mc36-fader-strip-controls) | Name strip, meter, mute, fader, in the same place on every channel; banks reuse the same strips. Mixing Desk |
| [Ableton Live's Session View](https://www.ableton.com/en/live-manual/12/session-view/) | A scene launches a whole row at once. Desk scenes in Mixing Desk |
| [Markers in Blackmagic's review tool](https://help.cloud.blackmagicdesign.com/presentations/adding-markers/) | A comment belongs to a moment. The proof player in every design |
| [Toast's kitchen display](https://support.toasttab.com/en/article/Customize-the-Appearance-of-KDS-Tickets?lang=en_US) | Ticket headings change colour with age. Rejected for Orbist: age is shown as a number, so nothing turns red because you had lunch |
| [Superhuman on triage](https://blog.superhuman.com/email-triage/) | Decide in one pass, by keyboard. Later and Undo in every design |
| Orca `5cf7b176`, t3code `7b7b325c` | Studied for Workbench. The list is in [workbench/design.md](../workbench/design.md) |
| GOAT 2 `31dc0bdd`, `DESIGN.md` | "Default is silent": normal states show nothing. Used in all five |
| Infinitary `a46cd095` | The behaviour behind cards, approvals and phones, through `docs/product.md` |

The searches found no good source for two popular claims, so nothing here depends on them: that editing suites are grey for colour accuracy, and that newsroom systems mark time over and under.
