# settings-pairing-scale-150

Verdict: pass
Score: 96
Majors: 0
Desktop tree: `eabb89806304bef946f6d9b838a25a537214178d`

Judged against Set-Devices-Discover and design.md Settings > Devices. Issue #259 adds explicit fingerprint confirmation and keeps the pairing code out of the displayed command.

1. Breadcrumb `Settings / Devices`, title `Devices`, subtitle, and top-right `Settings Esc` chrome render cleanly at 150% scale. Severity: none.
2. Pairing card shows `Confirm the fingerprint on the other computer.` above the fixed command `orbist --headless worker --join -`, with no secret displayed or clipped text. Severity: none.
3. Two same-name `Studio` rows (`192.168.1.2 · LAN` and `192.168.1.3 · LAN`) show distinct `Confirmed 8EFWkwRUSVi7` and `Confirm 01XcK5_uLQyZ` buttons with clear visual separation and no overlap. Severity: none.
4. Profile rows (`Personal`, `Worker`, `Restricted`) and descriptions align cleanly with `Choose` buttons on single lines. Severity: none.
5. Pre-existing update and move banners fit on single lines below the pairing card at 150% scale. Severity: none.
