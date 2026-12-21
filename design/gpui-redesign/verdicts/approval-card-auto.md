# approval-card-auto

Verdict: pass
Majors: 0
Desktop tree: `ca1be712d97addb08917129c6adb8d03c5936606`

Capture: `target/visual/approval-card-auto.png`, produced with `target/debug/orbist --snapshot approval-card-auto target/visual/approval-card-auto.png 1440 900`.

The automatically opened approval card renders without a scrim over the composer or orbit stage, showing `Run this command?`, the always-open command (`$ cargo test -p orbist-desktop --test cards_safety`), metadata (`Writes files · Studio · ~/work/orbist`), collapsed `Reply instead…`, and `Deny` / `Always for this project` / `Allow once`. The composer (`Ask your first mate…`, `2 decisions waiting`) remains bright and unobstructed below.

The imported `Stg-Stack` board remains unchanged as a reference.
