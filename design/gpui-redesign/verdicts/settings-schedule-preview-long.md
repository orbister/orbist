# settings-schedule-preview-long

Verdict: pass
Score: 84
Majors: 0
Desktop tree: `6c9ea0dc1a341eaee585485148e41bd22f10075b`

Judged against design.md Settings > Automation preview with `Morning review` preview expanded in Deutsch at 1280×1080.

1. The `VORSCHAU` row wraps cleanly to two lines inside the bottom card with real timestamps (`Als Nächstes: 2026-12-22 08:30 CET, 2026-12-23 08:30 CET, 2026-12-24 08:30 CET`) and no overflow or clipping. Severity: none.
2. Pre-existing untranslated items remain outside the schedule-preview fix: `Setup`, `History`, `Notes` tabs, `Draft` state (from `Rule::state()`), and `Find a setting` / `Optional condition` placeholders created before the snapshot switches locale to Deutsch. Severity: minor.
