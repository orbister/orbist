# settings-limits-unset-de

Verdict: pass
Score: 84
Majors: 0
Desktop tree: `a54ed3259d45c2bc575bc13cc2195b28741262a3`

Judged against design.md Intelligence > Limits and #292 in Deutsch at 640px width with `ask_above = None`.

1. Budget row: `Fragen, bevor eine Aufgabe mehr ausgibt als`, `Auf diesem Computer · warnt bei 80 %, hält bei 100 % an`, and `Nicht eingerichtet` fit cleanly inside the card with no currency symbol, overflow, or clipping. Severity: none.
2. Narrow 4-column settings nav wraps long German labels mid-word (`Tokenoptimieru / ng`, `Erscheinungsbi / ld`, `Automatisierun / g`, `Schutzmaßnah / men`). Pre-existing nav layout behavior outside #292's Limits card. Severity: minor.
3. Pre-existing untranslated chrome labels remain in English (`Find a setting`, `LIMITS`, `Automatic`, `Each model's limit`). All new #292 strings are translated cleanly. Severity: minor.
