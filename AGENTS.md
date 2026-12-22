# Orbist

Read [the product spec](docs/product.md) and refer to [Infinitary](https://github.com/infinitary-labs/infinitary-apps) for inherited behavior.
Keep capability changes in the spec and [acceptance map](docs/acceptance.md) with links to the tests and outstanding journeys.
Before resolving a spec issue, record prior art in the issue or PR, for every aspect it touches (UI, UX and core engine): first "How do Orca, t3code, GOAT 2 and Infinitary resolve it?", then "Which way fits our philosophy?" judged against the priority order in [the product spec](docs/product.md). Decide on quality alone; implementation difficulty is not a reason to pick a weaker design.
Analyze the reference source at its latest `main`: shallow clones live in `~/dev/refs/{orca,t3code,goat,infinitary-apps}` (`stablyai/orca`, `pingdotgg/t3code`, `goat-si/goat`, `infinitary-labs/infinitary-apps`). Refresh with `git -C ~/dev/refs/<repo> fetch --depth 1 origin HEAD && git -C ~/dev/refs/<repo> reset --hard FETCH_HEAD`, or clone with `--depth 1` if missing. Cite file paths with the commit you read.
Follow [the GPUI design](design/gpui-redesign/design.md) for UI changes. Keep the interactive preview aligned with current behavior and preserve the imported canvas as a reference.
Before handing off UI work, open every `cargo xtask snapshot` capture yourself, including a long-locale and 150% scale state. Check for text overflow, clipping, overlap, missing chrome, untranslated strings and ragged wrapping. Cover each fixed layout defect with a containment test.
Keep changes small and preserve existing product and saved-data behavior.
Follow [debug trace coverage](docs/development.md#debug-trace-coverage) for runtime Rust changes.
For [Linux core packages](.config/kani.toml), use the [kani-proofs skill](.agents/skills/kani-proofs/SKILL.md) and `scripts/kani`.

Delegate implementation through SO when available.
Load `use-so-mcp` before delegating and use `so-cli` for shell status and run inspection.
Leave harness selection on auto and respect the orchestrator's reserved accounts.

Follow the [handoff workflow](docs/development.md#instruction-to-merge). The coordinator records the first implementation instruction in UTC, syncs main before fanout and before opening the PR, and owns integration.
SO agents run affected tests only. The coordinator runs `heavy scripts/check --quick` locally (omit `heavy` where unavailable) before costly integration. Leave jobs that CI already runs (Kani proof groups, the full `scripts/check --local` gate, journeys, platform and release builds) to CI: push and read the CI result instead of running them locally. Run a single Kani harness locally only to reproduce a CI counterexample.
Cover new runtime decisions (policy, routing, quota, scheduling, storage and protocol boundaries) with bounded Kani harnesses registered in `.config/kani.toml`, alongside native tests.
Shift left: a mistake that reaches review, CI or a user is not fixed until the same change adds the earliest check that fails on it (a unit test, Kani harness, lint or `scripts/check` step), with a test showing that it does. A rule in this file is allowed only for a first occurrence that no check can detect. If the mistake repeats, replace the rule with a failing check before other work. Fix a flaky or failing test on main before starting feature work.
For desktop settings changes, run `heavy cargo test -p orbist-desktop --test icons --test live --test live_devices -- every_icon_named_in_the_source_is_embedded general_shows_live_choices_and_restores_them_after_restart picker_edits_only_the_selected_worker scoped_pages_change_worker_launch_and_show_its_receipt`. Use `common::tab_to` for keyboard targets whose tab order can change.
If it fails, report the failing check and use targeted diagnostics.
Do not repeatedly run the full gate.
Report ready PRs and CI blockers promptly. Merge only with explicit authorization and all required checks passing on the reviewed head. Never bypass checks.

Before every push to a PR branch, run `git fetch origin main && scripts/check --push` and fix what it reports. Do not wrap it in `heavy`: only its Clippy step queues for a slot. It formats the code, then runs the comment, trace-coverage, test-assignment, locale, layout-test and visual-verdict checks, and Clippy for changed packages only. Merge `origin/main` into a PR branch instead of rebasing, because a capture is valid only while its commit stays on the branch. Upload captures to `evidence/ui-captures` under `pr-<N>/<full commit>/`. Before marking a PR ready, run `python3 scripts/pr_body.py <N>`.
Keep a PR in draft until its head is final: drafts run only lint, Linux and capture jobs, and marking it ready runs the full matrix. For platform-specific work, add the `full-ci` label.
Save unfinished work on a branch without a PR, such as `wip/<name>`, so it starts no CI run.
