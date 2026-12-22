# settings-routing-sim

Verdict: pass
Score: 86
Majors: 0
Desktop tree: `a54ed3259d45c2bc575bc13cc2195b28741262a3`

Judged against design.md Intelligence > Routing and #294 on an empty-model profile after running `Simulate`.

1. Stable level rows: `Low`, `Medium`, and `High` all appear in order with `No models available yet. Connect an account first.` and `Set up an account >` links. Zero overflow, clipping, or overlap. Severity: none.
2. Task simulator: `Build / Medium / Build / Simulate` controls wrap cleanly and show `Decision path` (`Build · Medium · Build → Medium → Unassigned → work → studio-mac`). Severity: none.
3. Pre-existing `unsupported / Retry` device-settings banner renders on `Routing` under `FixtureWorkspace` (covered by `settings_hierarchy::unsupported_device_settings_offer_keyboard_retry`). Severity: minor.
4. At 1200px height the frame cuts below `Decision path`, placing `Tier`, `Allowance`, `Rejected alternatives`, and the assumption notice below the fold (verified by `routing_shows_stable_unassigned_levels_and_simulator`). Severity: minor.
