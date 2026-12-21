# Orbist

Read [the product spec](docs/product.md) and refer to [Infinitary](https://github.com/infinitary-labs/infinitary-apps) for inherited behavior.
Keep capability changes in the spec and [acceptance map](docs/acceptance.md) with links to the tests and outstanding journeys.
Follow [the GPUI design](design/gpui-redesign/design.md) for UI changes. Keep the interactive preview aligned with current behavior and preserve the imported canvas as a reference.
Keep changes small and preserve existing product and saved-data behavior.
Follow [debug trace coverage](docs/development.md#debug-trace-coverage) for runtime Rust changes.

Delegate implementation through SO when available.
Load `use-so-mcp` before delegating and use `so-cli` for shell status and run inspection.
Leave harness selection on auto and respect the orchestrator's reserved accounts.

Follow the [handoff workflow](docs/development.md#instruction-to-merge). The coordinator records the first implementation instruction in UTC, syncs main before fanout and before opening the PR, and owns integration.
SO agents run affected tests only. The coordinator runs `heavy scripts/check --quick` locally (omit `heavy` where unavailable) before costly integration. Leave jobs that CI already runs (Kani proof groups, the full `scripts/check --local` gate, journeys, platform and release builds) to CI: push and read the CI result instead of running them locally. Run a single Kani harness locally only to reproduce a CI counterexample.
Cover new runtime decisions (policy, routing, quota, scheduling, storage and protocol boundaries) with bounded Kani harnesses registered in `.config/kani.toml`, alongside native tests.
Shift left: when a mistake reaches review, CI or a user, fix it and add the earliest check that would have caught it (a unit test, Kani harness, lint, `scripts/check --quick` step or a rule in this file) in the same change.
For desktop UI or snapshot changes, include i02_locales in affected tests. Review all changed targets including integration tests for Clippy’s 100-line function limit and missing semicolons in multiline unit-returning closures. Library-only checks miss integration test lint.
If it fails, report the failing check and use targeted diagnostics.
Do not repeatedly run the full gate.
Report ready PRs and CI blockers promptly. Merge only with explicit authorization and all required checks passing on the reviewed head. Never bypass checks.
