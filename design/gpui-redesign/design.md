# Orbist on GPUI — redesign

Use the [interactive Orbist reference](orbist.html) alongside the [product acceptance cases](../../docs/product.md). Open the HTML locally for a sample workspace. It uses simulated data.
The first five canvas pages preserve all 42 imported boards. The sixth page adds v1 studies with fictional data. When a board differs, follow the current interactions on this page. The product spec owns behavior and permission boundaries.

- Canvas: https://claude.ai/artifact/E7kKEQiHCndFCCS3WwLz6z
- Canvas source: `design/gpui-redesign/canvas/` (one `.dc.html` file per board, `canvas.json` lays them out)

## Brand

Orbist is the fork's own name and mark, independent of Infinitary.
The mark is the main screen drawn small: a lit core, one orbit tilted −20° whose front arc crosses the core, and one crewmate on it, in cyan only.
The app icon puts it on the void colour in a rounded square; below 32 px the inner ring drops and the strokes thicken.
The menu bar and tray use a one-colour template of the core and its orbit.
The wordmark is "orbist" in Space Grotesk Light, lowercase.

Board: `Brand`. The drawn assets are in `crates/desktop/assets/brand`. The window icon and the tray use them (the tray template is tinted light where the system does not recolour it); packaging does not use them yet.

## What stays

- **Distraction-free.** The default screen is the first mate, its crew and one input. Everything else is one key away and never on screen by default.
- **Hide the machinery.** A person meets the first mate, the crew and a few settings. The redesign removes words before it adds pictures.
- **Conversation and cards.** Ask in a continuous conversation. Results arrive as a stack of cards, one shown at a time, the answer one key away.
- **Keyboard first.** Every view shows the keys for its main actions as keycaps.
- **The brand.** Deep-space void, one ice-cyan accent, ember for heat, lava for failure, Space Grotesk for words, JetBrains Mono for data, hairlines, no emoji, sentence case.

## What changes

1. **State is shown by motion, shape and place, not by words.**
2. **Each crewmate wears its agent's mark**, redrawn as a wireframe so the crew reads as one family.
3. **A crewmate's size is its task's complexity.**
4. **Notes lead with a verdict and a picture**, and keep the reading for whoever opens it.
5. **The app is drawn with GPUI**: gpui 0.3, gpui-component 0.13 and sorcar's ui-kit.

## The crew's state language

| State | Where | Moves | Colour |
| --- | --- | --- | --- |
| Queued | on the ring | dashed ring, slow drift | dim cyan |
| Working | on the ring | comet arc circles the mark (1.4 s), the mark thrums (1.1 s) | ember |
| Asking you | leaves the ring toward the input, dashed line to it | beacon breathes (3.2 s), 6 px forward | cyan accent |
| Failed | drops below the ring, stops | cracks on a diagonal, one faint flicker every 5 s | lava |
| Landed | on the shelf under the first mate | folds in (720 ms), then rests | filled cyan with a tick |

Colour backs each state up but is never the only cue: a still frame (reduced motion) still reads from place and shape.

## Agent marks

Claude, Codex, Antigravity, Cursor, Grok and Pi each get a mark on a 24-unit grid: 1.5 px stroke, round caps, a dot at each tip, and a back copy at 28% offset by 1.1 units for depth.
Marks are one colour and take the state's colour (`gpui::svg().text_color(...)`).
They are drawn after each vendor's mark, not copies of it.

## Size is complexity

| Size | Pod | Means |
| --- | --- | --- |
| S | 24 px | one step, one file |
| M | 32 px | a few steps in one area of one repository |
| L | 44 px | several steps across many files, with tests |
| XL | 58 px | a long plan across repositories or saved data |

The crewmate judges complexity in its own plan (an instruction, not host code) and reports a typed `complexity: 1..=4`; the pod grows over 360 ms when the plan grows.

## Notes

Each illustrated note has four bands: the head (agent pod, title, task key, verdict chip), the glance (up to four deciding numbers), one figure chosen by the kind of result, and the action bar with the main answer bottom-right on a key.
Detail opens in place (a file's diff, a step's log) and is never shown by default.

Figures: diff map, checks strip, before / after, plan graph, run timeline, metric delta, options compare, evidence map.
Each lights at most one element in accent; ember and lava appear only when something needs the captain.

## The main screen

The window is a GPUI window with a scalable title bar (app mark, pinned Global tab, project tabs, add project, ⌘K search, task board, Settings) and a 28 px status bar (branch, which computer, one quota meter per signed-in agent).
Click a meter or focus it and press Enter to switch accounts in place. Choose `Auto` or pin a specific account or the host’s `system` login. The meter adds no extra chrome at rest.
The sidebar opens with icons and names. Select one entry to open its panel beside the stage, then select it again to close. Collapse names to icons with tooltips on narrow windows without saving that temporary choice. Save manual sidebar and crew collapse choices separately. Crew marks stay grouped by state.
Use 20 px per rem at 100%, scaling text, controls and icons together. Keep keycaps out of resting chrome. After 300 ms of holding modifiers, show only the remaining key on exact matches. Clear badges on release, blur and shortcut dispatch. Use current full combinations in accessible names, tooltips, Keyboard, command results and the guide. Reserve Alt+M and Alt+B for recording and abandoning.
The stage holds the first mate, its ring of crew, pinned output notes and the input.
Above the composer sits the placement strip: placement advice on its own line above a centered group of visible localized buttons (`Device`, `Cloud · Claude`, `Cloud · Codex`) with the active choice in the accent colour. The strip reserves space below the orbit and above the composer, placing cloud verification, sandbox boundary and checkout details on separate lines without covering crew badges or the input, while the asking tether routes clear of the strip to the composer.
When a crewmate waits on a decision, its pod shows a non-wrapping "Needs you" badge, the composer shows the waiting decision count (clicking opens the card), and the Cards button shows a count. Clicking a waiting crewmate's detail sheet embeds the decision inline with a plain-language summary, risk class, collapsible raw command, and matching actions and keyboard hotkeys, hiding empty fields.
When an agent finishes or asks a question, its card pops up automatically over the canvas (non-modal, dismissable) and fires a system notification through the notify setting; clicking the notification focuses that card. An output card can be pinned to the canvas as a persistent note (summary, links, changed files, PR) that survives restart and syncs to the phone; finished crew nodes leave the canvas once their output card is shown while history stays in the board and cards list.
Clicking a crewmate opens its summary (steps as a track, time, files, tokens, size) with its one main action on ⏎.

Global keeps its own first mate. Ask Global to create a project from an absolute folder or HTTPS repository. A missing location brings up one folder picker. Creation selects the project tab. Global can also open a named tab, the board or project settings. Progress and device/account usage appear in the existing output card stack.

Keep the cyan tesseract for Global. Projects use a random pair of color and center icon. Repeat the icon in the tab and tint the center halo and accent line. Choose folder, bolt, branch, book, code or CPU in project settings. The dark palette uses #79E5FA, #C5ABFF, #77E4B0, #FFA9DB, #FFD479 and #92C5FF on the void and raised surfaces. Keep text labels and selected-tab backgrounds independent of hue. In the preview, edit these under Project context.

Antigravity is available for Global, each project’s first mate and crewmates. Ask for an overview, create a project or send a task to a project from here. A project tab restores that project’s conversation, instructions, draft and last view. Closing a tab leaves work running.
In the native app, use Ctrl+Tab for the previous project or Global and cycle by recency. The browser preview uses Ctrl+. (⌘. on Mac) to avoid switching browser tabs. Give this command a remappable binding. Preserve the operating system's app switcher. A notification opens its precise project, task and pending decision. Switching back restores the previous focus. The preview also answers the app's card, board, composer and put-aside keys and lists them under Settings. Its Settings pages mirror the live app’s page list, titles and main rows with static sample values; the boards in `canvas` show the full layouts.
For a folder without a repository, hide branch, worktree and merge controls. If a project contains several repositories, name the target before a repository action.

Boards: `Main`, `States`, `Marks`.

## Panels

- **One row shape everywhere.** A panel row is one line: the crewmate's mark at 18 px in its state style, the task key in mono, and a title cut short with an ellipsis. A held or checking task adds one small icon (pause, flask), never a word. A row and its crewmate on the orbit read the same.
- **Counts are marks, not words.** Each count sits beside its state mark: a breathing cyan beacon for waiting, a spinning ember arc for working, a slow dashed ring for queued, a tick in a cyan disc for done. The words live only in the accessible label. Done uses the cyan "ok" colour, because the brand has no green.
- **Every panel collapses** from the chevron at its left; collapsed, it keeps only its header with those counts. Search tasks (⇧⌘F) shows in the Tasks header only while the panel is open, with its shortcut in the tooltip; Open task board (⌘B) stays in the top bar, so the header keeps to one line.
- **Activity** keeps its one-line rows on a hairline rail; the captain's own actions take violet.
- **Tasks** groups Waiting on you, Working, Queued and Done · 7d.
- **Batches, Knowledge and Automation** show state as shapes: a step strip for a batch, project tags for a direction, a trigger icon and a mono next-run time for a rule. Their commands sit behind one ⋯ menu.
- **Added panels** carry a status mark, paused and stopped states and a panel log; the "Create your own panel" slot stays a dashed outline.

Boards: `Pan-Rails`, `Pan-Anatomy`, `Pan-Details`.

## Settings

The sidebar groups Accounts, Routing, Token optimization, Usage & costs and Limits & safeguards under Intelligence; General, Appearance, Keyboard and Panels under Personal; Projects, Skills and Automation under Workspace; and Devices, Integrations and Secrets under Connections. The group labels are not selectable. The sidebar search filters pages by name and common setting terms (searching "runbooks" still finds Skills). On narrow windows, wrap the groups above the page. Routing includes model assignments (always rendering Low, Medium and High in stable order, linking to Accounts when no model is available, and creating slots on first selection) plus a local task simulator running production routing rules with zero tokens. Token optimization leads with estimated savings and System 1 overhead for the last 30 days, adds inline masked API key setup directly below the Enable System 1 switch when no eligible key is present, a local connection check and a deterministic before/after sample comparison. Limits & safeguards renders unset budgets without currency, sizes value buttons to content, reflows on narrow screens and edits or clears budgets inline with 80% warning / 100% hold threshold explanations. Show exact time and token choices compactly (10 min, 200k). A held budget card explains how to review, raise or clear the local limit. Held account-pool cards use the current account label for display, send the offered ID and offer a one-click `Switch to <sibling>` action alongside `Acknowledge`, and route explanations name the tier and reason.

Each row has one scope under [ADR 0019](../../docs/adr/0019-settings-scope.md). Shared rows come first. Computer rows and overrides follow in an “On <computer>” group on Intelligence, Integrations, Secrets, Projects, Observe and General. With at least two enrolled computers, the group header holds a compact picker that combines a state dot, name and chevron, and opens an anchored popover without moving content; source, policy limit and applied/desired revisions stay in row details. The title bar has no device picker. Show loading and failures inline with retry. Remember the selection on return. An overridden row shows the effective value, the shared value, the source and Reset to shared. On Routing, show Preset (Balanced or Background) and Cap (one or two agent slots) with the applied value, source, optional policy limit and desired override. Hide local forms for a remote selection. Where remote Token optimization, Usage & costs or Limits & safeguards is unavailable, say so and offer to select this computer. Offline shows last contact and pending revision. A lost enrollment stays unavailable until an explicit selection. Offer Sign in on the named machine beside Codex when online. Show worker routing on Routing. Integrations switches configured MCP access. Secrets lists available and missing references, cycling only through available choices and Automatic. Projects can require tool prompts. Observe shows free memory and the health trace setting. Panels, Appearance and Keyboard are computer settings for this desktop and have no picker. Devices and local recovery have no picker.

Accounts groups identities by provider. Show status, default role and quota first. More reveals host, method, eligible computers and borrower, then actions for refresh, reconnect and model inspection. Advanced holds assignment, sharing, limits and disconnection. Keep the add form available between sign-ins. Place Claude polling controls and per-host CLI updates below accounts. Name the installation method and the session blocking an update. Show recovery inline for changed identity and broken model assignments.

Usage & costs leads with dated usage for today and the last seven UTC days, showing cost provenance and whether undated usage was excluded. Recompute every readout, capacity list and model breakdown from the selected account, model, project and computer. Keep filters in place when returning from a task. Show a missing reading as unavailable and label stale values. It separates subscription usage, reported API charges and estimates, shares independent quota windows and extra balances with Accounts, filters by account, model, project and computer, and drills into contributing tasks while preserving active filters.

Automation preview shows the next three scheduled occurrences in the configured time zone without running or saving the draft.

Integrations names each service health state in text as well as with a status mark. Keep the account, target and recovery action together. A configured MCP command can still lack an executable on this computer. Keep the counter, menu and disclosure together on the right, with the target below the name.

Appearance leads with a preview using the current theme, typography, scale and density, alongside explicit Undo and Restore defaults actions (preserving language, sound and unrelated preferences). Built-in theme tiles (Dark, Light, Tokyo Night, Dracula, Catppuccin Mocha) draw directly from the unified palette table; custom themes in `~/Orbist/themes/<name>.toml` reload live and fall back to Dark with an inline error when invalid. "Make my own" opens the inline theme builder with live preview, WCAG AA contrast gating, Open themes folder, Duplicate/Delete, and "Ask a crewmate to edit this theme" (with an explicit notice when no account is connected).

Secrets shows local availability and expiry beside each reference. Say “Expiry unknown” when the store has no date. While locked, show metadata and Check again. Hide credential actions and entry forms. Keep Check and Copy hidden for unavailable references. Opening Replace focuses the masked input for keyboard use. Show affected use before replacement or revocation. Keep replacement entry masked and separate from the add form. Clear it on cancel, success or target change. Use a closed amber padlock while locked and an open accent padlock when unlocked. Omit empty notices.

Keyboard settings filter shortcut names and current bindings as the user types; a no-match state suggests another search. Test shortcuts reports the action for one keystroke without running it. Name the conflicting action inline and require explicit reassignment. Talk and Abandon stay reserved.

General shows the managed policy source and setting count only when policy applies. List Always grants with task and destination. Revoke changes the row to Ended. On a live execution prompt, Enter allows once. Deny is separate. Hide Always for this project for secrets and network requests. A changed MCP command requires fresh review.

General → Dictation offers Base URL, Model, masked API key and Verify. The composer toggles Record to cloud and Stop, shows progress and leaves the transcript editable. The interactive preview uses a sample transcript and never records or contacts a provider.

The tab column groups its tabs (You, Work, Connections, Records, and Developer in development builds), each tab with an icon; the chosen tab is the page's one accent. Under the open section it lists that section's fixed children, indented and without icons (Devices → Personal cloud; Intelligence → Models, Routing, Limits), and, on a detail page, the one open detail under its real name. The current page carries the marker; its section is set in full text colour without one.
Settings has three levels at most: Settings, section, detail. The page header opens with the whole path as a breadcrumb, `Settings / Devices / Personal cloud`: ancestors are links, the current page is plain text and shows its real name (device, project or rule). It has no Esc keycap. Escape goes up one level, and closes Settings from a section.
One row grid serves every section: icon, label with hint, control at the right edge, 16 px side padding and a 52 px minimum height. Values wrap inside the card. Do not repeat an icon within a card; a uniform group such as the run limits uses one distinct icon each.
Every section is one box of rows: an icon, a label, at most one quiet hint, and one control on the right (switch, segmented choice, button, link or value).
Rare and risky rows sit last ("Start over"), and what an organization sets folds into one line at the top.

| Tab | What the redesign decides |
| --- | --- |
| General | Everyday (login, notifications and dock availability), Working files (Forever by default), Claude Code policy (read-only), Dictation, Updates and Start over. Keep **Delete all local data** for saved records. End with **Reset Orbist…** and **Uninstall Orbist…** using the same danger styling and inline scope, confirmation and Cancel controls. |
| Appearance | Size as the real steps (80–150%), built-in and custom theme preview tiles derived from the active palette table, inline theme builder with live preview and contrast check, Undo and Restore defaults in the Preview card, window wash and volume as stepped bars. |
| Keyboard | The [20 configurable desktop commands](../../crates/desktop/src/keys.rs) (plus reserved Talk and Abandon) appear under Talking, Cards, Tasks and Windows. The chosen row opens Record, Remove, Reset and a read-only Where it works label. Show that cross-app overlays are unavailable. Up and Down recall sent messages and return to the draft. |
| Panels | A live miniature of the window above the two rail lists; a panel's state pill cycles Shown, Collapsed, Hidden. Update the preview immediately on moves, visibility changes and local reset. Stack rail controls at narrow widths. |
| Projects | One row per project with its delivery icon, readiness status (Ready or issue count), and waiting and working dots; Add project starts with a folder and goal and keeps drafts on error. A folder can contain zero or more repositories. Project detail leads with Readiness + Validate and one-click recovery actions, and isolates unsaved drafts per project. |
| A project's page | Show instructions, specification location, quality, autonomy, an "Ask before tools" override (off by default so harnesses run autonomously under Orbist's I06 effect gate) and priority. Maintain the living spec by default with the **Maintain living spec** switch on [Set-ProjectPage](canvas/Set-ProjectPage.dc.html). Offer Auto or a pinned computer and explain holds. Keep folders without Git on this computer. Show delivery only for repositories. See [Project grants and deploy hold](canvas/Set-ProjectGrants.dc.html) for standing actions, manual merge overrides, batch controls and the editable project cap. |
| Intelligence | Each row shows the sign-in method, masked key label, CLI version (unknown until probed), current holder (omitted when idle), eligible computers, plan, independent quota windows (session, weekly, model-scoped weekly, Antigravity Gemini/Claude pools) with elapsed-window ticks and separate extra usage/credit balances, explicit unknown, exhausted and stale states, last successful refresh and failures, `Use on`, `Reserve for interactive`, concurrency cap, cooldown and one ⋯ menu. Group rows by provider with a `Spread` / `One at a time` toggle and `Import existing sign-ins`. |
| Account connection | Choose a host login, Pi provider key or Custom API. Show the destination before Connect. Keep key inputs masked, clear on cancel and show verification links and user codes only while waiting. The ⋯ menu expands below the row. Save or cancel one setting at a time, including project scope and roles, sharing, model, price, budget, interactive reserve, cap and cooldown. |
| Models and routing | Keep Low, Medium and High visible. An empty level links to Accounts or lists reported provider models. Show reasoning and fallback only after assignment. Place First mate, account priority, routing mode (Active, Preview, Upstream), task rules and the latest decision together. Label kind, level and stage above the local simulation controls. Report no route without inventing an account or computer. Show the executed tier, reason, skipped options, allowance certainty, wait reason and availability weighting. Preference learning and System 1 start off independently. Show a hold until the selected provider has a token. The four levels drawn as the crew solids; unified System 1 & Decisions (provider/fallback chain, skill routing, output compression, MCP tool pruning, terse instruction preset and standalone CLI hooks); limits as inline fields. |
| Token optimization | Lead with estimated savings and overhead. Keep the masked key field beside the switch. Show pending setup until a valid credential is available for the selected chain. Choose a task for local pruning estimates. Omit prices unless known for the model. |
| Limits and safeguards | Show unset budgets without currency. State that spending includes children and that a running turn can overshoot. Offer one task allowance, Change limit and Stop on a hold. Omit the allowance when usage is unknown. Allow the amount to wrap onto its own row and keep the text inside the padded control. Use compact durations and token counts. Explain warning, hold and recovery on the execution computer. |
| Skills (formerly Runbooks) | Built-in and user skills as tile grids with switches, read-only `View`, `Make your own` (with inline duplicate/success notice and highlight), `New skill` dashed tile, in-page editor (`Edit`, confirmed `Delete`, `Validate`, dry-run `Preview steps` showing step risk class and failed-step retry without executing side effects), Recent results strip, and `Open folder` — all working without an account. |
| Automation | Lead with Upcoming & failed runs, grouped Needs attention / Active / Drafts / Paused; `Pause all` dims every dot. `New automation` (`N`) opens an unsaved draft editor with Name focused and `Discard draft?` protection. |
| An automation rule | Setup reads as a sentence (When → What happens → Only if), placement (`Auto` vs `Pinned` Computer/Agent from the project’s advertised worker accounts + `Use project placement if unavailable`, independent of Settings device scope), a project change resets an incompatible pin to Auto and clears approval, seven-day run strip, invalid schedule warning, dry-run `Simulate` (no side effects), and `Retry` for held History entries. Drafts and changed rules offer Turn on after review, active rules offer Pause and individually paused rules offer Resume. Pause all is cleared from the list. |
| Integrations | One row per service with a health dot and an action count; one chevron opens its actions. |
| Secrets | A keyring banner, one row per secret with which crewmate may use it, and history as a small bar figure. |
| Devices | A topology figure above the device rows; each device's actions behind ⋯; add a computer or a phone as tiles. The phone tile opens the invite dialog: QR, minutes left, the addresses a phone can be given by hand, Copy link (Alt+C), New code (Alt+N) and Revoke (Alt+X, in lava); ⌥ on macOS. Every address a phone can reach is listed. A paired phone is a device row with Remove. Personal cloud opens from here. Click anywhere on a computer row, or press Enter on it, for Health and history; a phone row opens the phone's page (status, last contact, approval permission, Remove) in the same way. The ⋯ button never opens the row. Add a phone opens a dialog on the scrim with the QR, minutes left, Copy link, New code, Revoke and Close; Escape closes it. Your first mates lists Global and each project's first mate with its computer; Take over appears only when available, and an empty list shows a sentence and Add a project. |
| Usage | Three readouts plus separate subscription usage, reported API charges and estimates, shared independent quota windows and upcoming resets, a System 1 savings strip (subscription tokens saved vs System 1 spend across Orbist and standalone CLI hooks), account/model/project/computer filters with task drill-in, daily bars, where it went, per-model bars and recent tasks, all following the figure rules. |
| Observe | A two-pane session viewer, only in development and alpha builds. |

Boards: `Set-*`.

### Desktop access

In the [preview](orbist.html), search for **First run** with Ctrl+K or ⌘K. Choose **Another computer** or **One already running** to open `connect-desktop`. Run `orbist --headless request-desktop KEY` on the home computer using the displayed fingerprint.

On the home computer, **Settings → Devices** shows the fingerprint and requested role in `allow-desktop`. Compare the fingerprint before granting access. Alt+A allows the first request. Alt+F refuses it (lava). After approval, paste the link returned by the command on the requesting computer and choose **Connect**.

The preview simulates both computers independently. Use `demo-home` as the sample link. Reload to reset the Worker request.

### Saved data recovery

When saved data cannot be opened, show a centered recovery card using today's surface styling with no layout redesign and no device picker. Give each cause its own title and one primary action that works: **Update Orbist to open this data** (`Check for updates` + `Open data folder`) for newer data, **Orbist did not finish updating saved data** (`Try again` + `Open data folder`) for an unfinished upgrade, and **Orbist can't read its saved data** (`Restore a backup…` + `Open data folder`, or only `Open data folder` when no verified copy exists or the disk is full or read-only) for damaged data. For a held lease, offer to show the running window where possible and retry. For a missing configured folder offer creation. Name required read and write permissions and show the folder action only when available. Retry a repairable database or interrupted upgrade. Reserve restore for unreadable data. Compare ages and readable counts and explain missing work, answers and settings since the copy, pairing again and the preservation directory. When records remain readable and the folder is writable, offer `Export readable data` read-only. Choosing `Restore a backup…` lists verified copies with time and record count, requires confirmation showing what may be lost, and preserves the original file in `backups/` before replacing it. Keep the technical reason and path inside a collapsed **Details** disclosure with Copy. Focus starts on the title and the reason uses the alert role.

States: `store-recovery-locked`, `store-recovery-permission`, `store-recovery-missing`, `store-recovery-newer`, `store-recovery-migration`, `store-recovery-damaged`, `store-recovery-damaged-de`, `store-recovery-damaged-ar`.

### Personal cloud

Keep this inside Settings → Devices. No web dashboard. The Personal cloud row shows the current primary and last confirmed sync. Open it for one choice of Local (default), Orbist Managed, Cloudflare or Docker. Local keeps work on the computer and makes no cloud recovery promise. For a remote primary show its destination and what will sync before enabling encrypted sync. Collect only missing configuration. Keep advanced overrides collapsed, showing what inherits the primary and how to reset an exception.

[Storage and recovery](canvas/Set-CloudStorage.dc.html) shows scoped vault setup, a paused move and its digest, cleanup after activation and service upgrade controls.

The Managed example shows account totals next to their limits of 3 workspaces, 10 computers, 2 phones, 100 MB of encrypted storage and 1,000 monthly webhooks. Each workspace can contain many projects. At a limit, explain which resource is full and link to its list before starting another pairing or workspace.

Show the last confirmed copy even when sync stalls. Offer retry with the reason. Recovery opens a preview of the workspace, copy time and destination. Require the applicable recovery proof, explain any local changes at risk and confirm before replacing data. Signing in alone grants no device trust.

Expose the Network mode selector (`Online`, `Privacy`, `Offline`) at the top of Personal cloud: `Privacy` keeps direct sync and authorized providers active while blocking Orbist services and diagnostics, and `Offline` blocks all outbound network traffic (discovery, providers, push, relay, updates, diagnostics). Expose editable Sync policy controls (snapshot categories, opt-in uncommitted edits, encrypted secrets recipient, and verified-copy retention count), pause policy changes during conflicts, show same-field conflicts with both sides for explicit per-field resolution, export recovery kits once per request after explicit offline consent, and list locked vs. unlocked workspaces so isolated workspaces remain locked after account unlock until their own kit or a trusted device unlocks them.

Boards: `Set-PersonalCloud`, `Set-CloudSync`, `Set-CloudConflicts`, `Set-CloudRecovery`.

### Phones in Devices

Start with an isolated sample on iOS and Android. The computer issues one pairing QR. Scan once and confirm the computer on the phone. The phone opens the same board under existing identity and grant checks. Work stays on the computers.

Keep the latest ask and reply together above the decision card. Let choices and notes wrap at phone widths. Send the answer and optional note back to that conversation. Connected alerts are opt-in and generic, with no project, message or card content.

In the [Devices preview](orbist.html), simulate the scan and confirmation without a credential, camera or system notification. Only the confirmed demo shares the desktop preview’s Orbist conversation and ORB-24.

### Machines and agent settings

In Devices → Add a computer ([Set-Devices-Discover](canvas/Set-Devices-Discover.dc.html)), run `orbist --headless worker --join -` on the other computer. Show each discovered name, address, transport and first 12 fingerprint characters grouped in fours. When nothing is found, explain why and show manual address and fingerprint entry (also available when other computers are listed). Confirm the fingerprint shown on the worker, then choose a profile and authorize. Never authorize an unpinned computer without fingerprint comparison. If the key disappears, require a fresh confirmation. Show the join command and single-use code with separate Copy controls. Paste the code at the prompt. Never include the code in a command, a saved view or a diagnostic. Keep Cancel and the expiry countdown visible until pairing ends; after 32 failed attempts show the ended state immediately with New code, and cancel open offers when closing the app.
After pairing, start deterministic **Machine setup** (`SetupSession`). The two frames on `Crd-MachineSetup` are successive states. Only the active frame owns Enter. Keep one **Machine setup** session card reachable from Devices and the task record across dismissal, disconnect and restart, on both local and remote computers. Apply approved settings, install permitted dependencies and verify automatically. Update one step track in place. Only a blocker brings the card forward. Explain what waits, where to act and why. Show one next action, such as sign-in on the target, plus Roll back for owned changes. Keep credentials out of the record. Resume from confirmed steps, then file the result quietly in history.

Lead Devices with the online and offline counts. Group per-machine policies and configuration under Advanced. Both the menu and detail page open Review removal. Show active work and blockers before retirement or the pairing requirement before phone removal. Test connectivity shows the selected computer’s reply, timeout or unsupported status. Offer Drain or Resume according to the confirmed state and preserve the earlier concurrency ceiling.

Open a computer for native health and timestamped history (`Set-DeviceHealth`). Show capacity, power, applied revision and links back to setup and work. When disconnected, replace live availability with last contact and mark readings stale. Show the authenticated route and resume from confirmed progress after a connection change. Orbist never schedules host sleep or wake. Show power readings only. Allow explicit-only participation or pause new work. Preview blockers and drain before retirement. Keep a pinned request on hold if its computer retires.

On a running task show provider start, progress and attempt history. Keep Stop requested visible until termination is confirmed. Offer to include pending subtasks. For Git projects preview the destination, size, exclusions and session limits before moving. Preserve the source when blocked and show the verified successor on the same task.

Separate what a machine may access from how much work it accepts. Show Dedicated, Balanced, Background and Paused with the recommended preset first. Keep build and agent concurrency, resource limits and maintenance controls ([Set-DeviceRecommendation](canvas/Set-DeviceRecommendation.dc.html)) under advanced controls, with explicit confirmation before Drain or Reclaim.
For each setting, show the effective tool, harness, account, environment reference or MCP revision, its winning layer/source and target machine, managed policy limits, and desired vs applied revisions. Mark pending changes while offline, resolve conflicts with a side-by-side comparison before applying either version, and say that an applied value takes effect from the next run. Show settings no launch reads yet as saved, not used; show an old device's update prompt and a failed install's reason with Retry ([Set-MachineMemory](canvas/Set-MachineMemory.dc.html)).
On the local coordinator, open **Health and history → Configuration** ([Set-Configuration](canvas/Set-Configuration.dc.html)) to compare desired and applied revisions per managed account for the selected project. List each effective value with its winning module and layer under the target computer and account. Show drift and interrupted deployments separately. Offer Repair for missing managed files, Apply for a pending revision and Roll back when a previous snapshot exists. Leave edited files for review. Show the selected operation and its effect before confirmation. Cancel returns to inspection. Recheck after each action. Never show local recovery actions on a remote device.

In the device detail show the active coordinator, standby readiness, last confirmed checkpoint and any voting-only witness (`Set-Standby`). If no current standby can safely take over, show what is waiting and how to restore authority. Successful failover is quiet. Show the six-step home move progress with receiver startup phases (falling back to stage and text for older peers), Retry and Cancel on interruption, explicit confirmation before manual standby takeover, and the successor name when a returning old home yields (`Set-HomeMove`).

## Stage views and functions

On first launch offer GitHub and Google for an Orbist account. Explain encrypted sync and workspace recovery before the choice. Give **Skip and work locally** equal keyboard access. Skip goes straight to the fresh workspace without a reminder. Cancellation or failure keeps Skip available. An issuer without a usable client shows disabled with the reason and a Setup steps link. An unconnected hosted provider names the missing files in `personal-cloud/<name>/` and asks for a restart, or shows a problem with Setup steps on error. Show Managed setup even when signed out. Use `?cloud=unconfigured` in the interactive preview to try this state. Sign-in can be revisited in Devices and leaves Local selected until a cloud is chosen. Agent logins stay separate. Show both read-only `config migrate` commands on [Stg-FirstRun](canvas/Stg-FirstRun.dc.html) with Copy Git preview and Copy local preview. Warn about secrets and private instructions before copying. Never scan or import a home on first run.

| View | What the redesign decides |
| --- | --- |
| First run | The app's own question and three drawn choices; the sign-in step beside it with agent-mark chips. Choosing another computer swaps that step for the allow command for this computer, a link field and Connect; failures show under them. Use `Stg-SignIn` for optional account sign-in. Keep `Stg-FirstRun` as the imported reference. |
| Stage greeting | Start fresh. Offer a folder, a project brief or a new request. |
| Input, last turn, notices | Every state of the input and every notice strip drawn at real size; recording as Abandon, waveform, Accept, Submit. |
| Command search | One grouped list (commands, cards, settings, tasks) with keys; a refused command stays visible with its reason. |
| Top bar | Global and project tabs replace the focus pill. Keep updates, motion controls and shortcut help available. [Stg-TopBar](canvas/Stg-TopBar.dc.html) shows the popovers with the original focus pill. |
| Task board | Each tile is the crewmate's pod (size = complexity, ring = state) with key, title and one word; Waiting on you sits on top. |
| Task record | Tabs with number keys; Info as a grid of icon-and-number facts on [Stg-Record](canvas/Stg-Record.dc.html) including the latest checkpoint, capture lag, missed targets and any checkpoint used to resume. On Stg-Record, Info and Crewmate share a text-only Steer composer for active work. Show Queued until the task inbox confirms Delivered. Refuse changed attempts visibly. Show the plan as a step track; Timeline as lanes on one clock. |
| Task browser | One chrome row; the crewmate's mark is its pointer; Take control turns it violet. |
| Knowledge browser | The graph as wire dots with one lit node; the inspector beside it. |
| Stack, list, conversation | One card shape in three views behind one switch; the card tools in one row. |
| File and picture viewer | A full-window overlay that decodes real image files (with Fit and Actual size zoom modes and a filmstrip), or shows `Preview not available · Open file`. |

### Notifications

Close or swipe horizontally to dismiss only that toast. Never run its action or discard work. Give each toast eight visible seconds. Pause while queued, hidden, hovered or focused and resume the remaining time. Arrival leaves typing focus in place.

Anchor the newest toast and additional count above the status bar at right. Hover, focus or activate the count to reveal up to three cards without animation. View all opens overflow. Alt+T focuses notifications. Escape collapses and returns focus.

Pair a check, info circle, warning triangle, error circle or progress pulse with accessible severity, source, title and a wrapping impact sentence. For example, **Claude sign-in expired** means new tasks on this computer cannot use that account. Explain account changes for running tasks. Keep safe diagnostics behind Details. Announce each event once, politely except for urgent failures. Exclude keys, private URLs and message bodies from history, announcements and traces.

The title-bar bell shows unread count. Open it with the keyboard or choose View all. Alt+T opens history when the stack is empty. Keep the latest 50 session entries, newest first, with time, severity, source, repeat count and available actions. Filter by read status, toggle individual entries or mark all read. Group repeats by event and target. Update progress in place and retire actions on resolution.

Pin unresolved service problems and unsent messages above recent entries, even after eviction. Reading, dismissal and expiry leave recovery and confirmations intact. In [the preview](orbist.html), search for **Simulate notification burst**, **Simulate tailnet failure** or **Simulate unsent write**. Reload clears the preview session.

### Service notice

The window reads from the Orbist service on this computer and says when it cannot. Show failures in the notification stack and keep recovery available from the bell.

| State | Words | Actions |
| --- | --- | --- |
| Starting | Connecting to the Orbist service… | none |
| Disconnected | The Orbist service stopped. Reconnecting… | none; it reconnects or restarts on its own |
| Restarting | Restarting the Orbist service… | none |
| Tailnet fallback | Could not join your tailnet: the reason. Running on this computer only. | Retry |
| Unsent write | Message not sent · Retry, copy or discard your pending message. | Retry, Copy, Discard; one write at a time, kept until retried or discarded |

**Confirmation.** An action that would interrupt running work asks first, in the place it was pressed: one sentence that names what will pause, the action that goes ahead and the one that keeps things as they are. Retry and Pause and retry carry the Alt+R keycap (⌥R on macOS). With no work running it acts at once. Retry with work running reads "Retrying restarts the service and pauses this work until it is back: …" with Pause and retry and Keep running.

Boards: `Stg-*`.

## Cards and notes

A verified routine fix can finish quietly in the task record. Ask for attention when a person can change the outcome. A forecast of exhaustion shows affected work, expected reset and a remedy early enough to act. Quietly rebalance when that resolves the risk.
Pick the smallest useful illustration. Compare before and after, map tradeoffs, turn a choice into a playable prototype, animate a transition or use a labeled swimlane for a handoff. Supply a static equivalent and text summary. Widgets stay within the authority of the surrounding card.
Show repeated feedback as a dismissible suggestion with evidence, editable wording and a project or personal scope. Keep approval and undo close together.

One card shape for everything; the chip is derived (Decision, Note, Attention, Ended, Task, Past).
Each kind keeps the four bands and changes only what its band holds:

- **Decision** puts its choices on ⌘1–4; a **working preview** makes its figure playable.
- **Note** has one button; **Ended** and **Past** keep the shape with inert buttons and the choice marked.
- **Attention** cards (sign-in, allowance, error, stalled) each draw one figure of what is wrong and put the fix on ⏎.
- **Merge** asks the merge question in its title (`Merge "<task>" into <branch>?`, or `Merge "<task>"?` when target branch is unknown; review cards use `Independent review of "<task>"`), shows only recorded facts per revision (files capped with `and N more`, binary count, line counts, real check outcome buckets with failed check names, target branch from the PR base in PR mode or local branch in local merge, revision, commit author, reviewer) or `Not reported` / `No checks` for anything missing, marks mismatched figures `for an earlier revision` and never green, shows any hold reason prominently above the actions while demoting `Merge` from primary, omits the risk radar because live data does not produce it, shows before/after only when two real images decode, and keeps the after-merge strips under it with `Copy command`.
- **Plan** draws its parts as a plan graph with "Starts after…" labels.
- **Required action, setup, secrets ask, consent** lead with the consequence and why only the captain can act, then the instructions, then the keys.
- **Question stepper, welcome, what's new, panel card** keep their pages and steppers with one illustration each.

Boards: `Crd-*`, `Notes`, `Viz`.

## GPUI implementation references

| Piece | Built with |
| --- | --- |
| Window chrome | `gpui_component::TitleBar`, `StatusBar` |
| First mate, orbit, pods | `gpui::canvas` with `PathBuilder`; one `Animation::new(..).repeat_synced()` clock capped with `with_max_fps(30)`, paused while a card is up |
| Agent marks | `gpui::svg()` tinted with `text_color` |
| Crew summary | `gpui_component::HoverCard`, `Kbd` |
| The input | `sorcar_ui_kit::TextInput` |
| Diff rows | `sorcar_ui::views::diff::DiffView`, `gpui_component::Collapsible` |
| Run timeline | `gpui_component::Stepper` |
| Options | `gpui_component::RadioGroup` |
| Figures | `gpui_component::chart::{LineChart, BarChart}`, `canvas` for the rest |
| Theme | Orbist's tokens added to `sorcar_ui_kit::theme::Palette`; no view names a colour |

Under reduced motion every animation takes a zero duration; state still reads from place and shape.

The native shell uses `gpui_component::input::Input` for the composer: sorcar's ui-kit targets `gpui` 0.3.0, while gpui-component 0.13 is built on `gpui-pre` 0.3.16, so their types do not mix.
Ctrl+J (⌘J) opens the card stack; arrows move between cards and Alt+arrows select a crewmate on the orbit. Alt+1–3 switch list, stack and conversation; Ctrl+Shift+[ and ] move between cards; Ctrl+1–4 pick a choice. Ctrl+Shift+X (⇧⌘X) puts the card aside, Ctrl+Alt+X puts every card aside, Ctrl+Shift+E maximizes the card. A task record switches tabs with 1–7, and the picture viewer fits to viewport with 0 and switches to actual pixel size (100%) with 1. A required action runs its command with Ctrl+R (⌘R) and is marked done with Ctrl+. (⌘.). The empty greeting picks one of its three starts with 1–3.

## Open decisions

The desktop target is Rust and GPUI. These visual choices still need a decision before shipping the affected assets or motion.

1. **Crewmate shape and size.** `Crewmate.prompt.md` makes the solid the model level and says the level is "never a hue, a label, a mark, a size". This design uses the agent's mark for the shape and size for complexity, and moves the level into the summary.
2. **The phones.** The center crew animation changes on desktop, iOS and Android in the same change.
3. **Agent marks.** The marks are drawn after each vendor's mark; shipping the vendors' own marks needs their brand terms.
4. **The first mate's character.** Infinitary uses a tesseract. The mark proposes the core-and-orbit instead; whether the first mate itself becomes the lit core is a separate choice.

## The canvas source

Each `.dc.html` file is one board in the canvas's Design Component format; `canvas.json` lays the boards out on seven pages (Overview, Settings, Panels, Stage views, Cards and notes, Personal cloud and devices · v1, Mobile).
The files render inside the canvas editor, which serves the `support.js` they load; the canvas link above shows the original import. The new boards are static studies. Settings studies show the 760 px content column inside the existing Devices view.

Interface text comes from `crates/desktop/locales` through `tr!`, keyed by the English wording; `cargo xtask locales` fails on view text that bypasses it and on text left in English in another language.

## Mobile (iOS & Android)

The seventh [canvas page](canvas/canvas.json) has four mobile boards. Try the [interactive preview](mobile.html) with the keyboard up, at 360 × 720 and 640 × 360, and at 1.35× text size. It uses fictional data and simulates the [coordinator capabilities](../../docs/mobile-plan.md#connecting-the-engine). [I07](../../docs/product.md#i07), [N10](../../docs/product.md#n10) and [the phone grant](../../docs/adr/0007-phone-wire-and-trust.md) govern what a phone can do.

### Home and scope

Keep the [Filter button and Home, Tasks and Activity pill](canvas/Mobile-Shell.dc.html). Show computer, project and Connected or Last contact time below the pill in portrait and alongside it in landscape. Preserve the native light and dark palettes, hairlines, cyan accent, Space Grotesk and JetBrains Mono. Use at least 44 pt on iOS and 48 dp on Android for each target, including icons, tabs, segments and Point at. Sheets keep focus until dismissed and return it to the opener. Keep the active controls above the keyboard and let the content scroll.

All projects reads across projects. New asks there go to Global. A focused project shows only its own last turn, history, cards and tasks. Keep unsent text, edits and photos in memory per computer and scope. Switching away and back restores the original draft. A late response must never overwrite a different draft.

### Conversation

Open [Conversation](canvas/Mobile-Conversation.dc.html) from the last turn or the composer icon, including before the first send. In Everything, search the loaded rounds. Count each matching round once, even if both sides match. Show the count and total loaded, for example “1 matching round in 2 loaded rounds”. Provide one clear button. Protocol 16 returns only a boolean for more pages. Offer Load earlier even with no matches. Replace it with “Reading earlier rounds…” while loading. For a partial read, show “Only your last two messages could be read.” without a paging button.

In Cards, put Waiting on you above Answered. Open the exact current card on Home. Never offer bulk approval. A decision reply records the user's answer for the first mate. Execution approval stays on the computer.

### Offline delivery

[Pending asks](canvas/Mobile-Offline.dc.html) appear in Everything and count toward the composer badge. Require a verified pairing with full access and the welcome capabilities `orbist-workspace-v1` and `orbist-keyed-asks-v1`. The authenticated welcome also identifies the pairing with an opaque `orbistPairingId` that changes on re-pair. Protocol version alone cannot establish support. Hide Queue and explain why if the host lacks support or the identity cannot be verified.

- Queue requires an explicit tap. Save only text, leaving photos intact in the draft. Drain queued entries in order on a verified reconnect to the original computer, with the original phone identity, project and key. Ordinary drafts stay unsent.
- Order first attempts by queue time. A missing reply leaves that entry uncertain. Later queued asks can proceed on reconnect. Only an uncertain delivery can offer Retry, online and with the same key. Confirm before removing one locally. “Discard this entry locally? Work may already have started.”
- A verified change to read-only access makes queued and uncertain entries terminal refusals. Restoring write access cannot revive them. A network interruption alone pauses delivery. In the preview, Read only simulates this access change for the selected computer. Keep reading and local recovery available, disable remote writes and explain why. Hide Queue if this computer goes offline while read-only.
- Keep refused asks with a removed project visible under All projects. Explain where Copy to draft will put the text before the user taps it. Append to the All projects draft only when the original project is confirmed gone. Preserve unsent text and photos. Leave the entry in place until Discard.
- Explain terminal refusals in plain language. Offer Copy to draft and Discard. An identity change turns all queued and uncertain entries for that computer into terminal `home_changed` refusals. Never forward or retry them, even on reconnect. Pause sending until the original pin and pairing verify again or the user pairs anew. In the preview, Connected simulates verification of the original pairing. To pair again, choose Add a phone on the computer, then scan the QR code or paste the new link.
- On revocation, purge cached data, pending entries and drafts. Return to Join. A new pairing starts empty. [Offline decisions and schedule changes](../../docs/acceptance.md) still require the N10 grant, revision and expiry checks.

### Task record

Follow the [native record](canvas/Mobile-TaskRecord.dc.html). Show available Info, Timeline, Cards, Files, Activity and Crewmate tabs in a scrollable strip. In the preview, use a tablist with arrow keys and linked panels. Info keeps the original note and offers Continue when eligible. Crewmate holds text-only Steer and Stop for active coordinator work. Keep the footer visible above the keyboard, including at large text sizes. Disable unavailable controls with a reason. Never send Drop task to the coordinator. Its run allowlist accepts only `start-task`, `continue-task` and `start-again`.
