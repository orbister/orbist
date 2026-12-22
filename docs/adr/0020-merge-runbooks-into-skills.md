# ADR 0020 · Merge runbooks into skills

Proposed 2026-12-22. Resolves [#323](https://github.com/orbister/orbist/issues/323) and informs [#300](https://github.com/orbister/orbist/issues/300). Revises [I01](../product.md#i01) and [I05](../product.md#i05).

## Context

Orbist inherited two parallel guidance systems:

- **Runbooks**: journal records `Runbook { name, steps, enabled }` under `runbook/{project_id}/{name}`, overlaid onto 18 built-in entries in `crates/engine/src/work/memory.rs`. Settings → Runbooks showed tiles, but `View`, the dashed `Make your own` tile, and `Open folder` sent raw `Intent::Ask` prompts that silently did nothing without a connected account. Copying a built-in twice returned `Refusal::OutOfScope`, displaying a misleading device/role permission error.
- **Skills**: `SKILL.md` files discovered under `.agents/skills`, `.claude/skills`, and `.codex/skills` with `project > personal > plugin > built-in` precedence plus the always-on `orbist-config` skill (`crates/engine/src/work/resources.rs`).

### Prior art

- **Orca (`orca@5cf7b176`)**: skills only (no runbooks); `SkillDetailDialog` shows scope, description, Reveal, Share, and Delete (`src/renderer/src/components/skills/catalog/SkillDetailDialog.tsx@5cf7b176`), with non-mutating install previews (`src/main/skills/install/skill-install-preview.ts@5cf7b176`).
- **t3code (`t3code@7b7b325c`)**: no runbooks and no skills management UI; skills are provider-discovered (`apps/server/src/provider/Drivers/ClaudeSkills.ts@7b7b325c`).
- **GOAT 2 (`goat@31dc0bdd`)**: skills only alongside MCP servers (`apps/web/src/SkillsMcpSettingsScreen.tsx@31dc0bdd`), with fail-closed approval gates for skill edits (`crates/goat2-host-skills/src/skills/skill_approval.rs@31dc0bdd`) and explicit inline duplicate errors (`apps/web/src/skillsMcpLogic.ts@31dc0bdd`).
- **Infinitary (`infinitary-apps@a46cd095`)**: keeps runbooks and skills separate (`docs/runbooks.md@a46cd095`), grouping `Built in` / `Yours` / `From your projects`, opening built-in copies read-only, checking ID collisions before exclusive copy creation (`src/core/runbooks/runbooks.ts@a46cd095`), and validating files statically.

### Which way fits Orbist

Prioritizing execution quality, minimal interruption, and a simple interface ([product spec](../product.md)), maintaining two separate guidance concepts confuses users and duplicates toggling/discovery. Following Orca and GOAT 2 on a **single Skills concept**, while keeping Infinitary's read-only View, explicit duplicate-copy refusal, and static dry-run validation, gives Orbist one clear mental model without losing any capability.

## Decision

- **Merge runbooks into skills.** The 18 built-in runbooks become built-in skills alongside `orbist-config`. Personal skills live solely as `SKILL.md` in Orbist's personal skills folder (`<data>/skills/<slug>/SKILL.md`), so disk is the single source of truth for a personal skill's name, description and body. The journal keeps only what the file cannot hold: enabled state (`skill-enabled/{project_id}/{slug}`), project skills (`skill/{project_id}/{slug}` for `project_id > 0`), and per-record migration markers (`skills/migrated-runbooks-v1/{legacy_key}` mapping to the migrated slug).
- **One-time, non-destructive migration.** `work::migrate_runbooks` converts existing `runbook/` journal records (built-in toggles, `"My ..."` copies, and project runbooks) into skills once at startup and on listing, preserving exact enabled states. For personal runbooks, `SKILL.md` is written and fsynced first (reusing an identical file if a previous attempt crashed before commit) before committing the migration marker and enabled flag; once the marker exists, a missing `SKILL.md` means the user deleted it and is never recreated, and any leftover enabled state without a file is ignored and cleaned. Legacy `runbook/` records remain untouched for older peers, and `toggle_skill` keeps `Runbook.enabled` in step using the marker mapping.
- **Safe create, edit and delete.** Creating a personal skill or copying a built-in writes exclusively and returns `MemoryError::AlreadyExists` if the file already exists (including requests without a hash from older desktops). Editing checks the disk hash immediately before rename, keeps the replaced content in a single `SKILL.md.bak` file, and refuses mismatches with `MemoryError::ChangedOnDisk`. Deleting checks the disk hash the user saw, removes `SKILL.md`, then clears the enabled state. Pre-existing legacy names (`aux`, `con.md`, `foo.`) stay listable and deletable, and legacy runbooks with refused names migrate to safe new slugs.
- **Launch selection unchanged.** `skill_bank` applies `Project > Personal > Plugin > BuiltIn` precedence, excludes disabled skills, keeps `orbist-config` always enabled offline, and includes enabled personal/project/built-in skills in launch instructions.
- **Dedicated duplicate error.** `MemoryError::AlreadyExists(String)` replaces `Refusal::OutOfScope` for duplicate copies in both `copy_runbook` and `copy_built_in_skill`.
- **No-account Settings → Skills.** Replaces Settings → Runbooks (keeping `SettingsTab::Runbooks` and `"runbooks"` search aliases for link compatibility). `View`, `Make your own`, `New skill`, `Edit`, `Delete` (with inline confirmation), `Validate`, dry-run `Preview steps` (never executing commands or side effects), and `Open folder` all work without a connected account. Optional `"Ask a crewmate to draft it"` routes through `ask_setting`.

## Consequences

- Existing runbooks survive upgrade with the same enabled state and apply to the next launch in scope.
- Older peers remain compatible because legacy `runbook/` records and `LocalReply` shapes are unchanged; new `LocalRequest` variants are additive.
- Lessons stay unchanged as project-scoped learned facts.
