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

- **Merge runbooks into skills.** The 18 built-in runbooks become built-in skills alongside `orbist-config`. User runbooks become personal or project skills (`SKILL.md` in Orbist's personal skills folder `<data>/skills/<slug>/SKILL.md`, plus journal records `skill/{project_id}/{slug}` and `skill-enabled/{project_id}/{slug}`).
- **One-time, non-destructive migration.** `work::migrate_runbooks_to_skills` converts existing `runbook/` journal records (built-in toggles, `"My ..."` copies, and project runbooks) into skills once, preserving exact enabled states and setting a per-record marker under `skills/migrated-runbooks-v1/` at service startup. The journal batch (skill record, enabled flag, and migration marker) commits atomically before any personal `SKILL.md` is written atomically via temp file and rename; rerunning migration repairs any missing `SKILL.md` for committed migrated personal skills without creating duplicate slugs. Each new legacy key can migrate once. Deleting a converted skill leaves its marker intact. Legacy `runbook/` records remain in place so older peers can still read them, and `toggle_skill` (plus `save_skill` when a legacy record exists) keeps `Runbook.enabled` in step so a disabled skill does not reappear on an older peer.
- **Launch selection unchanged.** `skill_bank` applies `Project > Personal > Plugin > BuiltIn` precedence, excludes disabled skills, keeps `orbist-config` always enabled offline, and includes enabled personal/project/built-in skills in launch instructions.
- **Dedicated duplicate error.** `MemoryError::AlreadyExists(String)` replaces `Refusal::OutOfScope` for duplicate copies in both `copy_runbook` and `copy_built_in_skill`.
- **No-account Settings → Skills.** Replaces Settings → Runbooks (keeping `SettingsTab::Runbooks` and `"runbooks"` search aliases for link compatibility). `View`, `Make your own`, `New skill`, `Edit`, `Delete` (with inline confirmation), `Validate`, dry-run `Preview steps` (never executing commands or side effects), and `Open folder` all work without a connected account. Optional `"Ask a crewmate to draft it"` routes through `ask_setting`.

## Consequences

- Existing runbooks survive upgrade with the same enabled state and apply to the next launch in scope.
- Older peers remain compatible because legacy `runbook/` records and `LocalReply` shapes are unchanged; new `LocalRequest` variants are additive.
- Lessons stay unchanged as project-scoped learned facts.
