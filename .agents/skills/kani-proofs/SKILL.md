---
name: kani-proofs
description: Write, run, extend or debug bounded Kani proofs in Orbist's Linux core packages. Use when changing core decisions, adding a harness, investigating a counterexample or diagnosing a failure of cargo xtask proofs, scripts/kani or the CI proofs job.
---

# Kani proofs

## Scope

The [proof groups](../../../.config/kani.toml) partition the [Linux core suite](../../../scripts/ci_tests.py), including storage and networking. Use the [acceptance map](../../../docs/acceptance.md) and [product cases](../../../docs/development.md#bounded-verification-by-product-case) to choose properties. Say "bounded" when citing a result. Report the input model, assumptions, unwind limits and anything left to native tests.

In packages with I/O, prove the actual decision or state transition with modeled inputs at the external boundary. Examples include a storage migration receiving a newer version or a route upgrade receiving a mismatched peer identity. Keep the native integration tests for effects and ordering. Never replace the decision under test with a model of its answer.

## Convention

`cargo --locked xtask proofs` checks source structure.

- One `#[cfg(kani)] mod proofs { use super::*; ... }` per source file, in the file that owns the functions.
- A package marked `["*"]` requires a same-file `#[kani::proof]` harness for every production function, including private and `const` functions, methods and default trait bodies. Other entries name required production decisions as `path.rs:Type::method` or `path.rs:function`, relative to `src/`. Add each new decision to its package and the product map. Never remove an obligation to pass a check.
- Free `foo`: harness `foo` or `foo__<case>`. Method `foo` on `BarBaz`: `bar_baz_foo` or `bar_baz_foo__<case>`.
- Each case must call the target directly and contain `assert!`, `assert_eq!`, `assert_ne!` or `kani::assert`.
- A harness that uses `kani::assume` must also use `kani::cover!`, so a vacuous proof shows up.
- A `#[kani::proof]` in a package with no group fails `cargo xtask proofs`, because nothing would run it. Put the pure decision in a crate Kani builds (such as `orbist-policy`) and call it from the app. The `[unrun]` table in `.config/kani.toml` names the exact exempt harnesses with reason and issue. The check fails on entries whose harness is gone, so the list only shrinks. Never count `[unrun]` harnesses as proved.
- When a harness runs async I/O, locks or large containers, move the decision into a small pure function that production calls, prove that, and cover the I/O with native tests.
- No source comments (`cargo xtask no-comments`). Stable Clippy does not compile `cfg(kani)` code, so review proofs by hand.

## Commands

- `scripts/kani --setup` installs the pinned version (`cargo install --locked kani-verifier --version 0.68.0`, then `cargo kani setup`). The pin lives only in `scripts/kani`.
- `scripts/kani` checks the pin (exit 2 if wrong), validates the inventory and runs Kani on all core packages. Use Python 3.11 or newer to read the groups. A failed or timed-out case, empty run, inconsistent results or unsatisfied cover fails the runner. Kani alone can exit zero with an unsatisfied cover.
- Focus on one group with `scripts/kani --group rules` or one case with `scripts/kani --group rules --harness budget_admit`. Extra arguments go to `cargo kani`. Use `--exact` with a fully qualified harness name.
- On shared machines use `heavy scripts/kani`. Two solver jobs run by default. Use `KANI_JOBS=1` to reduce peak memory. List cases with `cargo --locked xtask proofs --list`. An unfiltered run fails if Kani misses or repeats a listed case. CI runs every group when Linux core is affected and requires success in `check`. Each group is one CI job with a 45-minute limit; when a group approaches it, shard it by package (`connections-net`, `connections-remote`, `connections-cloud`). The `check` job requires every shard through the `proofs` matrix result.
- `cargo --locked xtask proofs --all-functions` audits every source function across these packages. It exits nonzero and prints each function without a direct harness, including adapters and helpers outside the required contracts. Calling a function indirectly does not give it a direct harness.

## Writing a useful property

State the contract, not the implementation. Good: a deny at any level always wins; a result never ranks below a matching rule; output is a subset of the input; ordering is total. Bad: recompute the same expression and assert equality. Use symbolic scalars (`kani::any::<u8>()`), small fixed arrays and enums via `kani::Arbitrary`. Constrain with `kani::assume` only to express a real precondition, and add `kani::cover!` for the interesting case so the assumption cannot be vacuous.

## Keeping proofs tractable

- Small arrays and short vectors; set `#[kani::unwind(N)]` just above the longest loop (N = bound + 1).
- Prefer symbolic scalars over symbolic strings.
- For expensive collection traversal, share one production iterator helper between the public API and bounded inputs. Check the wrapper too. Keep nonempty native tests against real collections. If a proof intentionally omits destructor behavior, make that boundary explicit.
- Policy: two rules per level works.
- Split a slow harness into `foo__<case>` harnesses rather than loosening the property.

## Diagnosing failures

- Counterexample: run `heavy cargo kani -p CRATE --harness NAME -Z concrete-playback --concrete-playback print --output-format terse`. Playback refuses `-j`, so do not go through `scripts/kani`. The printed unit test holds the failing input bytes. Read the failing assertion and the inputs before touching code.
- `unwinding assertion` failure: a loop or recursion exceeds the bound. Raise `#[kani::unwind]` or shrink the input; do not delete the assertion.
- Timeout on a tiny harness: a loop with a symbolic bound (for example comparing a `&str` chosen from several literals) unwinds forever without `#[kani::unwind]`. Set the smallest bound above the longest compared length. Symbolic selectors that make string lengths symbolic multiply the cost; split them into concrete `foo__<case>` harnesses.
- Timeout: shrink sizes, split cases, or use a symbolic scalar instead of a collection. Do not raise the timeout in CI to hide growth.
- Kani 0.68.0 models `<`, `<=`, `>` and `>=` on `bool`, and on tuples containing `bool`, wrongly: `true >= false` fails. `Ord::cmp` is correct. Write `!before || now` instead, and do not trust a proof of code that uses those operators on bools. Recheck when the pin moves.
- Unsatisfied cover: the assumptions exclude the case. Fix the assumptions.
- Solver memory: CI runs one solver at a time under `ulimit -v 12582912` (12 GiB). Terse output hides CBMC's "ran out of memory" message, so a harness shows `VERIFICATION:- FAILED` with `0 of N failed` and no cover line, `CBMC failed with status 6`, or a Kani driver panic in `cbmc_output_parser.rs` that aborts the rest of the group. `scripts/kani` names these harnesses. Reproduce with the same `ulimit -v` and `--verbose`, which prints the formula size. Split or shrink the harness; do not raise the limit to hide growth.

## What a proof does and does not show

It shows the property holds for all represented inputs under the stated assumptions and Kani's model of Rust. A concrete fixture establishes only its own case. Larger collections, interleavings, live I/O, platform behavior and unmodeled code still need tests and journeys.

## Never make it green by weakening

Do not weaken an assertion or narrow assumptions merely to get green. A counterexample is a possible product bug: report the concrete inputs and the property, and leave the decision to the owner.
