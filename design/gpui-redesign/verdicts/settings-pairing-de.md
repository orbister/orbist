# settings-pairing-de

Verdict: pass
Score: 95
Majors: 0
Desktop tree: `eabb89806304bef946f6d9b838a25a537214178d`

Judged against Set-Devices-Discover and design.md Settings > Devices. Issue #259 adds explicit fingerprint confirmation and keeps the pairing code out of the displayed command.

1. Breadcrumb `Einstellungen / Geräte`, title `Geräte`, subtitle, and top-right `Einstellungen Esc` chrome render cleanly in German at 150% scale. Severity: none.
2. Pairing card shows `Fingerabdruck auf dem anderen Computer prüfen und bestätigen.` above the fixed command `orbist --headless worker --join -`, with generous right-hand breathing room and no secret displayed. Severity: none.
3. Two same-name `Studio` rows (`192.168.1.2 · LAN` and `192.168.1.3 · LAN`) show distinct `Bestätigt 8EFWkwRUSVi7` and `Bestätigen 01XcK5_uLQyZ` buttons with no overlap or clipping. Severity: none.
4. Profile rows (`Persönlich`, `Worker`, `Eingeschränkt`) and descriptions are translated with aligned `Wählen` buttons and single-line fit. Severity: none.
5. Pre-existing move banner and sidebar item `Grenzen und Schutzmaßnahmen` wrap cleanly to two lines at 150% scale. Severity: minor.
