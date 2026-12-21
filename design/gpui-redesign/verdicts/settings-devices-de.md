# settings-devices-de

Verdict: pass
Score: 88
Majors: 0
Desktop tree: `328894a562c1778cc76756ebb42e3d4119b4a797`

Capture: `target/visual/settings-devices-de.png` rendered offscreen with `target/debug/orbist --snapshot settings-devices-de target/visual/settings-devices-de.png 1440 900`.

1. Sidebar navigation (`Einstellungen`, `INTELLIGENZ`, `Grenzen und Schutzmaßnahmen`, `Verbindungen`, `Geräte`, `Persönliche Cloud`, `Entwickler`), breadcrumb (`Einstellungen / Geräte`), title (`Geräte`), update banner, stalled move banner (`Verschiebung erneut versuchen`), and Personal cloud card are translated and fit cleanly without overflow, clipping, or overlap. Severity: none.
2. `Grenzen und Schutzmaßnahmen` wraps cleanly to two lines with its icon aligned. `3 online · 0 offline` matches `de.yml` (standard German loanwords) and sits cleanly above the topology diagram. Severity: none.
3. Pre-existing sample fixture strings under `DEINE ERSTEN OFFIZIERE` (`Studio first mate`, `this computer`, `Leave`, `Home first mate`, `Take over`, `Travel first mate`, `Switch`) remain untranslated outside this PR's scope. Severity: minor.
