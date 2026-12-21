# settings-devices

Verdict: pass
Score: 92
Majors: 0
Desktop tree: `301edd77043525548c1924092813e7c979915675`

Capture: `target/visual/settings-devices.png` rendered offscreen with `target/debug/orbist --snapshot settings-devices target/visual/settings-devices.png 1440 900`.

1. Title bar displays `<`, `Settings`, and `Esc` with no device picker (matching ADR 0019 / #289). Breadcrumb `Settings / Devices` sits above the `Devices` title and subtitle. Severity: none.
2. Update banner, stalled move banner, Personal cloud card, and Your first mates rows align cleanly with no overflow, clipping, overlap, or ragged wrapping. Severity: none.
3. `YOUR DEVICES` leads with the `3 online · 0 offline` summary row above the topology diagram. Severity: none.
4. Pre-existing `Esc` keycap remains in the title bar outside this PR's scope. Severity: minor.
