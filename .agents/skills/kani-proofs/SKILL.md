---
name: kani-proofs
description: Write, run, extend or debug Kani formal proofs for orbist-policy and orbist-routing. Use when changing those crates, adding a #[kani::proof] harness, when `cargo xtask proofs`, `scripts/kani` or the CI proofs job fails, or when a counterexample, unwinding assertion or harness timeout appears.
---

# Kani proofs

## Scope

Kani 0.68.0 checks only `orbist-policy` and `orbist-routing`. Async, IO, UI and large-map crates are out of scope. Proofs are bounded: they cover every value of the symbolic inputs within the stated sizes and unwind limits, not larger inputs. Say "bounded" when you cite them.

## Convention

`cargo --locked xtask proofs` enforces this statically, with no exemptions:

- One `#[cfg(kani)] mod proofs { use super::*; ... }` per source file, in the file that owns the functions.
- Every production function (free, inherent and trait impl, private and `const` included, at any inline module depth; not `#[test]` or `cfg(test)`) has a `#[kani::proof]` harness in its own file.
- Free `foo`: harness `foo` or `foo__<case>`. Method `foo` on `BarBaz`: `bar_baz_foo` or `bar_baz_foo__<case>`.
- Each case must call the target directly and contain `assert!`, `assert_eq!`, `assert_ne!` or `kani::assert`.
- A harness that uses `kani::assume` must also use `kani::cover!`, so a vacuous proof shows up.
- No source comments (`cargo xtask no-comments`). Stable Clippy does not compile `cfg(kani)` code, so review proofs by hand.

## Commands

- `scripts/kani --setup` installs the pinned version (`cargo install --locked kani-verifier --version 0.68.0`, then `cargo kani setup`). The pin lives only in `scripts/kani`.
- `scripts/kani` checks the pin (exit 2 if wrong), runs the static gate, then Kani on both crates with `-j`, a per-harness timeout and terse output. It fails on any failed or timed-out harness, zero harnesses, or an unsatisfied cover (Kani exits 0 for that case).
- Fast loop: `scripts/kani --harness NAME`. Extra arguments go to `cargo kani`. Useful: `--exact`, `--default-unwind N`.
- Run it as `heavy scripts/kani` on shared machines. Two solver jobs run by default. Use `KANI_JOBS=1` to reduce peak memory. Check the source inventory with `cargo --locked xtask proofs --list`. An unfiltered run fails if Kani misses or repeats a listed case. CI runs the `proofs` job when policy, routing or xtask is affected; it is part of the required `check` job.

## Writing a useful property

State the contract, not the implementation. Good: a deny at any level always wins; a result never ranks below a matching rule; output is a subset of the input; ordering is total. Bad: recompute the same expression and assert equality. Use symbolic scalars (`kani::any::<u8>()`), small fixed arrays and enums via `kani::Arbitrary`. Constrain with `kani::assume` only to express a real precondition, and add `kani::cover!` for the interesting case so the assumption cannot be vacuous.

## Keeping proofs tractable

- Small arrays and short vectors; set `#[kani::unwind(N)]` just above the longest loop (N = bound + 1).
- Prefer symbolic scalars over symbolic strings.
- `BTreeMap`: one entry, then `std::mem::forget` the map. Two entries timed out.
- Policy: two rules per level works.
- Split a slow harness into `foo__<case>` harnesses rather than loosening the property.

## Diagnosing failures

- Counterexample: run `heavy cargo kani -p CRATE --harness NAME -Z concrete-playback --concrete-playback print --output-format terse`. Playback refuses `-j`, so do not go through `scripts/kani`. The printed unit test holds the failing input bytes. Read the failing assertion and the inputs before touching code.
- `unwinding assertion` failure: a loop or recursion exceeds the bound. Raise `#[kani::unwind]` or shrink the input; do not delete the assertion.
- Timeout: shrink sizes, split cases, or use a symbolic scalar instead of a collection. Do not raise the timeout in CI to hide growth.
- Kani 0.68.0 models `<`, `<=`, `>` and `>=` on `bool`, and on tuples containing `bool`, wrongly: `true >= false` fails. `Ord::cmp` is correct. Write `!before || now` instead, and do not trust a proof of code that uses those operators on bools. Recheck when the pin moves.
- Unsatisfied cover: the assumptions exclude the case. Fix the assumptions.

## What a proof does and does not show

It shows the property holds for all inputs inside the bounds, under the assumptions, assuming the model of std is right. It says nothing about larger collections, concurrency, IO, or code outside the two crates. Tests and journeys still apply.

## Never make it green by weakening

Do not weaken an assertion or narrow assumptions merely to get green. A counterexample is a possible product bug: report the concrete inputs and the property, and leave the decision to the owner.
