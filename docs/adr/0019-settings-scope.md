# ADR 0019 · Settings scope per setting

Proposed 2026-12-21. Revises [N01](../product.md#n01) and [N03](../product.md#n03). Supersedes the page-level Device picker approved for #218.

## Context

Settings show one Device picker in the title bar on Intelligence, Integrations, Secrets, Projects and Observe, and the whole page switches to "Editing <device>". Most of those pages mix scopes. Intelligence holds shared routing policy beside per-computer accounts, preset and slots. Projects holds synced project settings beside "Ask before tools on this computer". General holds synced preferences beside this computer's dictation vault and updates. Sync already separates synced categories from local ones ([N10](../product.md#n10)), and setup already layers project and machine overrides ([N12](../product.md#n12)).

The page-level picker hides which value applies where. It suggests that shared settings change per computer. It also mixes up "which computer am I configuring" with "where does work run" (placement, [N07](../product.md#n07)). Splitting Settings into a per-device tree and a shared tree would duplicate Intelligence and Projects and make users guess where a setting lives.

## Decision

- **Scope belongs to each setting, not to a page.** Every setting declares exactly one scope:
  - **Shared**: one value synced to every authorized computer. Examples: projects, routing policy, runbooks, automation, preferences, MCP configuration, account references.
  - **Computer**: a value that exists only on one computer. Examples: agent slots, preset and workload, signed-in host logins, keyring and vault entries, the dictation endpoint, caches, desktop layout, keyboard map and appearance.
  - **Shared with override**: a shared default that one computer may override. Examples: tool prompts per project, MCP access for new runs, worker routing participation, secret reference preference.
- **Navigation stays by topic.** The sidebar is unchanged. There is no separate per-device tree.
- **Layout within a page.** Shared rows come first. Computer rows and overrides sit in an "On <computer>" group whose header holds the compact computer picker. The title bar has no picker. The selection is remembered across pages. With one enrolled computer the group has no picker and reads "On this computer".
- **Effective value.** An overridden row shows the effective value, the shared value, the override source and Reset to shared. Pending, offline, unsupported and removed states stay inline under [N03](../product.md#n03). Receipts stay under #261.
- **Remote edits.** Forms that act only on the local computer are hidden for a remote selection. Remote edits keep the existing revision, receipt and "Edited elsewhere — review" rules.
- **Configuring is not placing.** The computer picker chooses only whose settings are edited. Where work runs is decided by placement: a project pin, a rule pin (#325), manual placement or Auto, all within the target's participation and workload policy.
- **One registry.** Each setting key records its scope in a single registry in code. A check fails when a Settings row renders without a registered scope, when a Shared key is written only to local storage, or when a Computer key is synced.

## Consequences

The title-bar Device picker and the "Editing <device>" column header are removed from the spec and the preview. Intelligence, Integrations, Secrets, Projects, Observe and General gain an "On <computer>" group. Saved values do not move: scope changes where a value is shown, and today's stores already match these scopes. Users see which values follow them to every computer and which stay local, and remote targets stay explicit. #289 keeps its compact selector and anchored popover, now placed on the group header.
