# settings-schedule-preview-long

Verdict: pass
Score: 84
Majors: 0
Desktop tree: `c6e3a6bfb8d2f177f786052fe52ff5eecc52f4fd`

Judged against design.md Settings > Automation preview with `Morning review` preview expanded in Deutsch at 1280×1080.

1. The `VORSCHAU` row wraps cleanly to two lines inside the bottom card with real timestamps (`Als Nächstes: 2026-12-22 08:30 CET, 2026-12-23 08:30 CET, 2026-12-24 08:30 CET`) and no overflow or clipping. Severity: none.
2. Pre-existing untranslated items remain outside the schedule-preview fix: `Setup`, `History`, `Notes` tabs, `Draft` state (from `Rule::state()`), and `Find a setting` / `Optional condition` placeholders created before the snapshot switches locale to Deutsch. Severity: minor.

Since the last review only the navigation entry changed from Runbooks to Skills. Compared the changed area with main at full size.
