# composer-placement-vi

Verdict: pass
Majors: 0
Desktop tree: `64c627446f812817bcbbd01aeb1cce16fd6f74fd`

Capture: `target/visual/composer-placement-vi.png`, produced with `target/debug/orbist --snapshot composer-placement-vi target/visual/composer-placement-vi.png 1440 900` (after building with `heavy cargo build --locked --package orbist-desktop --features snapshot --target-dir target`).

The real GPUI frame shows advice on its own line above a single centered row of all three Vietnamese placement labels (`Thiết bị`, `Đám mây · Claude`, `Đám mây · Codex`). Codex is cyan; Device and Claude retain normal text colour. Verification, sandbox boundary and checkout details each sit on one clean centered line above the composer. The full localized composer placeholder (`Nhờ thuyền phó…`) fits with the caret aligned before the first letter, the asking tether clears the placement strip along the left gutter to meet the composer, and the right icon rail shows crew grouped by state. (Pre-existing status bar text `this computer` remains untranslated outside this PR's scope.)

The imported Main board remains unchanged. The placement strip follows the current design guide; sample crew and cloud details differ from that reference.
