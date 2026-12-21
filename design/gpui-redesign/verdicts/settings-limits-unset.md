# settings-limits-unset

Verdict: pass
Score: 93
Majors: 0
Desktop tree: `a54ed3259d45c2bc575bc13cc2195b28741262a3`

Judged against design.md Intelligence > Limits and #292 with `ask_above = None`.

1. Budget row: displays `Ask before a task spends more than`, scope/threshold explanation `On this computer · warns at 80%, holds at 100%`, and a content-sized `Not configured` button with no currency symbol. Zero overflow, clipping, or overlap. Severity: none.
2. Top banner: no spurious `unsupported / Retry` device-settings banner on the local-only Limits tab. Severity: none.
3. All limit rows render with individual icons, aligned segmented controls, and wrapped skill chips inside the card. Times remain in seconds (pre-existing minor note matching `settings-limits-long.md`). Severity: minor.
