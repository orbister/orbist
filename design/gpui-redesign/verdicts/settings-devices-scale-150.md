# settings-devices-scale-150

Verdict: pass
Score: 92
Majors: 0
Desktop tree: `328894a562c1778cc76756ebb42e3d4119b4a797`

Capture: `target/visual/settings-devices-scale-150.png` rendered offscreen with `target/debug/orbist --snapshot settings-devices-scale-150 target/visual/settings-devices-scale-150.png 1440 900`.

1. At 150% scale, title bar (`<`, `Settings`, `Esc`), breadcrumb (`Settings / Devices`), heading, subtitle, update banner, stalled move banner, Personal cloud card, and Your first mates rows all fit cleanly with no overflow, clipping, or overlap. Severity: none.
2. `Token optimization` and `Limits & safeguards` wrap cleanly to two lines in the sidebar rail with icons aligned. `YOUR DEVICES` begins below the fold as expected at 150% scale on a 1440×900 viewport. Severity: none.
