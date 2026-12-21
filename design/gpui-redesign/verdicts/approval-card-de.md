# approval-card-de

Verdict: pass
Majors: 0
Desktop tree: `ca1be712d97addb08917129c6adb8d03c5936606`

Capture: `target/visual/approval-card-de.png`, produced with `target/debug/orbist --snapshot approval-card-de target/visual/approval-card-de.png 1440 900`.

Every new approval string renders cleanly in German (`Nach main pushen?`, `Kopieren`, `Nutzt das Netzwerk · Studio · ~/work/orbist`, `Stattdessen antworten…`, `Ablehnen`, `Für dieses Projekt immer`, `Einmal erlauben`). No clipping, overlap or container overflow; the card toolbar wraps cleanly onto two lines. Pre-existing card chrome (`List / Stack / Conversation`, `Required action`, `Usual / Wide / Full / Maximized`) and status bar `this computer` remain English outside #346/#347 scope.

The imported `Stg-Stack` board remains unchanged as a reference.
