# Changelog

## Unreleased

### Diagnostics

- Observe now exports recorded times and stable task IDs. Replay a corpus offline with `cargo run -p orbist-engine --example replay -- PATH/corpus.json`.

### Crew

#### Fixes

- Orbist blocks managed agents from using owner privileges directly through their processes, children, tools or connections, but does not isolate programs outside its supervision under the same system user. Callers whose session cannot be confirmed are told to use a system terminal, an SSH session or the Orbist app. Local inspection shows only allowed fields. Agent evidence counts only for a designated command that succeeded, and never cancels an owner's confirmed check. Agents create tasks only in their own project, relaunch only their own children and plan only tasks they direct. Only the Global task the owner gave creates tasks in other projects or adds projects.
- The service recognizes systemd user sessions and offers recovery advice for unverified launches. Crew steering and assignment follow task delegation. Linux preserves provider exit signals, and only run supervisors reap orphaned processes.

- Independent reviews wait for an eligible account and recheck project access before sending a patch.
- Delegated work uses its own project account binding. Shared accounts count each workspace run once across restarts.
- History exports and task command outputs mask registered runtime secrets, values of environment variables with secret names, `--token=` style assignments, home folder paths, and system and provider account names.

#### Features

- **Configure Limits, Token optimization and Routing directly in Settings** — Limits & safeguards displays unset spending budgets without currency and lets you set, change or clear the threshold inline. The default applies to each task including its children. Local turns warn at 80% and wait when recorded spending reaches the limit or costs are unknown. Workers receive the remaining allowance with the order. Local account and project caps also pause running work and recheck queued turns when raised. Token optimization adds inline System 1 API key setup, a local key check and a local before/after sample comparison. Routing shows Low, Medium and High levels even when unassigned, creates slots on first selection and simulates tasks locally with production routing rules (#292, #293, #294).
- **Switch held pinned accounts from the card and inspect routing tiers** — Held account-pool cards now offer a one-click `Switch to <sibling>` action that moves and resumes the turn once across restart, and route explanations name the routing tier and reason (#274).
- **Recover interrupted work** — Review runs that stopped unexpectedly and choose how to continue. Checkpoint restores are protected.
- **Reach local service features from the CLI** — `orbist --headless` adds `lesson`, `command`, `history`, `artifact`, `repositories`, `git` and `spec`. Managed runs may read lessons and run commands and record evidence for their own task; everything else needs the owner. A command grant covers one task with a run directory, and `--limit` sets how many times the same command may fail in a row. `history retain` needs `--confirm`. `artifact share` takes files from the task's project folder and refuses `.env` files and `.git`. `git` accepts ordinary subcommands on the selected repository at the revision `repositories` shows, refuses options before the subcommand and options that run other programs, and needs `--confirm` for commands that discard work.

### Desktop

- The sidebar shows panel names and opens one panel at a time. Sidebar and crew collapse choices persist independently. Default text and icons are 25% larger. Previous custom sizes carry over.
- Hold modifiers briefly to reveal matching shortcuts. Remaps update accessible names. Talk and Abandon remain reserved. Releasing Shift keeps text focus, and silence leaves a retry notice. Removed two inactive card commands.
#### Fixes

- **Saved data recovery** — Show a cause-specific title and working action for newer data (`Check for updates`), unfinished upgrades (`Try again`), and damaged data (`Restore a backup…` when a verified copy exists, otherwise `Open data folder`). Distinguish busy, missing and inaccessible data. Retry after an unclean shutdown. Never reopen newer, half-upgraded or damaged data on its own; wait for the chosen action. Compare file ages and record counts, require pairing again after restore, preserve the original in `backups/`, offer read-only export when records remain readable, and keep technical details under a collapsible **Details** section with Copy.
- Review before merge preserves a hold until the next check. PR file lists at the 100-file limit show as partial when the total is unknown.
- Merge cards show only recorded delivery facts for each revision (`Files` capped with `and N more` and binary counts, `Lines`, `Checks` with separate passed/failed/pending/skipped/cancelled/unknown counts and failed check names, `Target` from PR base in PR mode or local branch in local merge, `Revision`, `Commit author`, `Reviewer`), show `Not reported` or `No checks` for missing data, display hold reasons prominently above actions while demoting `Merge` from primary, never inflate checks with `git diff --check`, omit the risk radar until live data produces it, omit before/after unless two real images decode, rename the after-merge strip button to `Copy command`, preserve other cards when a release read fails, and cache decoded viewer images by `(path, mtime, len)` with symlink containment or show `Preview not available · Open file` (#348).

- **Named themes now apply their real palettes** — Tokyo Night, Dracula and Catppuccin Mocha each apply distinct surface, text, accent and hairline colors across the app instead of falling back to Dark. Theme preview tiles read from the same palette table. (#322)
- **“Make my own” opens an inline theme builder** — Edit base colors with a live preview and WCAG AA contrast checks, save custom themes to `~/Orbist/themes/<name>.toml`, reload changes without restarting, fall back to Dark on invalid files and show a clear notice when asking a crewmate without an account. (#322)
- Keyboard settings name shortcut conflicts and let you reassign a key or test it safely. Panels previews changes on this computer and adapts to narrow windows.
- Settings search, automation tabs, draft status, conditions and weekday labels follow the selected language.
- **Show composer placement labels** — The Device, Cloud · Claude and Cloud · Codex placement buttons above the composer now display their visible labels with the selected choice highlighted in the accent colour, wrap cleanly for longer translations and reveal the provider sandbox summary without overlapping crew badges or the composer.
- **Show Devices scope per setting and verify receipts** — Settings keeps shared rows visible and places computer settings and overrides in an “On <computer>” group with an anchored header picker (no title-bar picker) and Reset to shared. Pending machine settings wait for an exact installation receipt before clearing. Harness and Account choose the next launch on every harness and Environment sets the Codex sandbox mode; a launch waits only while a setting it reads is pending on its device and otherwise runs elsewhere. Applied values take effect from the next run, the same editor's repeat edit replaces the pending value, devices that drift ahead or lose their settings are brought back in step at connect, old devices ask to be updated and failed installs offer Retry. Credential, Skill and Version stay saved but are no longer offered until a launch uses them (#385), and the standalone harness homes switch is gone. Test connectivity checks the selected peer. Device removal starts with a review, disables Confirm with the blocker's reason and says what is kept, and Resume preserves the previous concurrency limit.

#### Features

- **Automation unsaved drafts, placement and dry-run simulation** — `New automation` (`N`) opens an unsaved draft editor with Name focused and discard confirmation. Rules support `Auto` vs `Pinned` computer/agent placement with optional fallback to the project target or Auto (reusing `fleet::place` and enforcing rule pin → project pin → Auto precedence, Pause holds, Explicit-only pins, and removed-computer holds). Automation leads with upcoming & failed runs, warns on invalid schedules, simulates rules without side effects, and lets you retry held occurrences without losing their history. Only the latest waiting occurrence can start on reconnect. Phones show the selected target.
- **Review missed notifications** — Press Alt+T to focus the stack or open the title-bar bell for recent events. Closing a notification keeps unsent work and service recovery available.
- **Manage provider accounts in Settings** — Refresh one account, inspect models, reconnect a login, configure Claude polling and review CLI updates by computer.
- **See independent quota windows on Accounts and Usage** — Claude session, weekly, Fable weekly and other model windows, Codex duration-classified pools and credits, and Antigravity Gemini/Claude buckets now stay separate from parsing through persistence and display, with extra usage and credit balances kept separate from percentages.
- **Filter Usage & costs and drill into contributing tasks** — Usage & costs now separates subscription usage, reported API charges and estimates, shares capacity windows with Accounts, applies account, model, project and computer filters to every figure and list, and lets you inspect a contributing task and return with filters preserved.
- **Skills replace Runbooks with safe dry-run previews** — Runbooks migrate once into skills preserving enabled states (keeping legacy records readable for older peers). View, copy (with duplicate notice instead of a role refusal), create, edit, delete, validate, dry-run preview steps without side effects, and open the skills folder without needing a connected account.
- **Project readiness validation** — Settings → Projects shows readiness inline, validates folder/repository/account/cap/computer health with one-click recovery actions, and isolates unsaved drafts per project.
- **Preview and restore appearance defaults** — Settings → Appearance expands the live preview and adds a reversible Restore defaults button that keeps language and sound settings intact. (#296)
- **Clearer app update status and recovery** — Settings → General clarifies that provider updates live in Accounts, surfaces available updates and restart prompts inline, notes manual downloads when automatic install is unavailable and adds inline Try again and Dismiss controls after failure. (#295)
- **Import an existing agent-home** — Preview files, profiles, tools and exclusions in Settings → Projects before copying to a new folder.
- **Dictate requests on the desktop** — Connect an OpenAI-compatible transcription endpoint and speak your request.
- **Switch first mates and motion from the toolbar** — Open the first-mate switcher, motion controls and shortcut help by mouse or keyboard. Pause all in the tray pauses automation until you resume it.

### Devices

#### Features

- **Pair a computer over the LAN** — Confirm the worker fingerprint in Settings → Devices and paste a one-use code at the worker prompt. The command works without shared files and keeps the code out of process arguments.

- **Choose settings for each computer** — Pick a computer in Settings to manage its agent limits, preset, worker routing, MCP access, login references, project tool prompts and health diagnostics. Offline edits wait for that computer to reconnect. Panels stays local to this desktop.
- **Run heavy jobs without overloading a computer** — Start, follow and stop one heavy command from Settings → Devices. Orbist holds it while the processor is busy.
- **Pair a worker with a one-time code** — Add a headless computer on your network with a one-time code or a terminal QR code.

#### Fixes

- **Move projects from every workspace** — Moving your home to another computer now includes projects from every workspace, not only the open one.

### Cloud

#### Features

- **See why sign-in or a cloud provider is unavailable** — Disabled GitHub and Google sign-in and unconnected providers now state the reason and link to Setup steps. Skip always works.

### Installation

#### Improvements

- **Provision desktop Talk dependencies from the installer** — Desktop installers check for `ffmpeg`, `ffplay` and `whisper-cli`, provision missing tools with `--install-voice-deps` (`-InstallVoiceDeps` on Windows) or report them as pending approval while keeping Orbist installed.
- **Check release downloads** — Source releases include SHA-256 checksums. Installers explain how to build the libraries while desktop binaries are pending.
- **Choose stable or nightly when installing** — The install command asks which channel you want. Pass a channel to skip the question.

### Mobile

#### Features

- **Explore a sample on iOS and Android** — Choose Look around a sample on the join screen to browse tasks and answer cards locally without pairing a computer.
- **Pair your phone with a Unix computer** — Scan the one-time pairing code and confirm the computer. Exchange messages with a person at the terminal, answer questions and annotate notes. Revoke access from the terminal.
- **Get new-card alerts while connected** — Opt in on iOS or Android for alerts that keep card contents private. Background push is unavailable.
- **Pick up a project on your phone** — Filter the workspace by project. Your draft stays with that project while you switch. Search the conversation you’ve loaded, read earlier rounds and open waiting questions on Home.
- **Queue a request while offline** — On a supported coordinator, choose Queue to send text when your phone reconnects to the same computer. Photos stay in your draft. If delivery is uncertain, retry the same request from Conversation.

#### Improvements

- **Read and reply on smaller screens** — The composer, cards and note controls adapt to narrow screens and landscape on iOS and Android.
- **Follow work from the task record** — Search for a task and open its record. On a supported coordinator, steer or stop running work and continue an interrupted task.

### Projects

#### Features

- **Review and merge finished work from a card** — Merge cards show committed work ready for review, along with delivery progress and holds.

### Releases

#### Features

- **Read release notes from one shared ledger** — The changelog, documentation, store notes and update manifest now share the same entries.

#### Improvements

- **Verify multi-device recovery** — CI checks configuration, credential references, stale readings, task resumption, failover and checkpoint recovery. Enrollment tests wait for readiness and report timeouts.
- **See why an update failed** — Orbist explains a failed check, restart or rollback and returns to the previous version if a new one is unhealthy. What’s changed stays available after you dismiss it.

### Routing

#### Features

- **Sign in to provider accounts from Settings** — Run the sign-in on the host computer, see quota freshness and choose where each account is used.
- **Connect a custom API endpoint** — Use a compatible endpoint with a key stored in the device vault.

#### Fixes

- **Keep scanning past unrelated vendor links during sign-in** — Informational vendor URLs or trailing sentence punctuation no longer hide the Claude sign-in link.

### Security

#### Features

- **Review and revoke Always grants** — See the approval policy that applies and revoke grants you no longer want.

### Settings

- Secrets shows a closed padlock while locked and translates usage details. Integrations keeps actions together at larger text sizes and translates built-in permissions.
- Integrations distinguishes configured MCP commands from missing executables and offers connection checks and recovery.
- Secrets shows local availability and asks for confirmation before replacing a credential. Locked storage hides credential actions. Replacing a key verifies the new keyring entry before switching, and End access refuses protected or changed references. Adding a duplicate name no longer replaces the saved value.

#### Features

- **Use the desktop app in twelve languages** — Choose English, Español, Tiếng Việt, 简体中文, 繁體中文, 日本語, 한국어, Français, Deutsch, Português (Brasil), Русский or العربية in Settings → Appearance. Arabic text displays, but the layout stays left to right.
- **Change everyday choices in General** — Start Orbist at login on Linux and macOS, choose notifications and decide how long to keep the working files of closed tasks. Files are kept forever unless you change it.

#### Improvements

- **Keep your keyboard shortcuts** — Changed and removed shortcuts now survive a restart.
