# approval-waiting-typing

Verdict: pass
Majors: 0
Desktop tree: `ca1be712d97addb08917129c6adb8d03c5936606`

Capture: `target/visual/approval-waiting-typing.png`, produced with `target/debug/orbist --snapshot approval-waiting-typing target/visual/approval-waiting-typing.png 1440 900`.

While the user is typing (`and then upda|`), the arriving approval card stays deferred behind the `2 decisions waiting` pill on the composer. The card stack does not open, the composer keeps focus and remains fully readable, and the waiting crewmate keeps its `Needs you` badge with the tether clearing the placement strip.

The imported `Main` board remains unchanged as a reference.
