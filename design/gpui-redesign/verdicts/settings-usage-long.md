# settings-usage-long

Verdict: pass
Score: 88
Majors: 0
Desktop tree: `0a50018e6ecf5b72c9700ba649bf986029120dfb`

Judged in Deutsch (`crowded` fixture, 1280x2200) against design.md Intelligence > Usage & costs (#290).

1. No `nicht unterstützt / Erneut versuchen` banner; breadcrumb (`Einstellungen / Nutzung und Kosten`), heading, `Heute · UTC`, `Letzte 7 Tage · UTC`, totals, and provenance row (`Abonnement-Nutzung`, `Gemeldete API-Kosten`, `Geschätzte API-Kosten`) fit cleanly with zero overflow or clipping. Severity: none.
2. `Kapazität und bevorstehende Zurücksetzungen` shows translated `% verbraucht`, `Zusatzguthaben`, status pills (`aktiv`, `veraltet`), and single-line `Zeit unbekannt`. Severity: none.
3. `Wrapped` wraps onto its own row under `NUTZUNG ANZEIGEN ALS` / `ZEITRAUM` / `ARBEIT` due to wider German labels; `Wrapped` and provider window identifiers (`5-hour session`, `Weekly`, `Fable weekly`, `Gemini weekly`, `Claude 5-hour`, `Plan`) remain English. Severity: minor.
4. `TOKENS PRO MODELL` continues below the 2200px viewport edge. Severity: minor.
