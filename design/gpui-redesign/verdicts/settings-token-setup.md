# settings-token-setup

Verdict: pass
Score: 90
Majors: 0
Desktop tree: `a54ed3259d45c2bc575bc13cc2195b28741262a3`

Judged against design.md Intelligence > Token optimization and #293 in pending setup state without a saved API key.

1. Inline setup: `Enable System 1` shows `Setup pending` next to the toggle, with provider picker (`Cloudflare Clef`), masked `Provider API key` input, vault storage note, `Save and enable`, and `Cancel` cleanly aligned inside the card. Zero overflow, clipping, or overlap. Severity: none.
2. Status line reflects `Setup pending · finish entering your API key`; no spurious `unsupported` banner appears. Severity: none.
3. At 1200px height the capture ends at the bottom edge of `Connection check`, placing `Sample comparison · local estimate` below the fold (verified separately by `system1_setup_wizard_handles_missing_key_and_cancel`). Severity: minor.
