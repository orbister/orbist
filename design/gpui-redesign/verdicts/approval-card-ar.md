# approval-card-ar

Verdict: pass
Majors: 0
Desktop tree: `ca1be712d97addb08917129c6adb8d03c5936606`

Capture: `target/visual/approval-card-ar.png`, produced with `target/debug/orbist --snapshot approval-card-ar target/visual/approval-card-ar.png 1440 900`.

Every new approval string renders cleanly in Arabic (`الدفع إلى الفرع الرئيسي main؟`, `نسخ`, `يستخدم الشبكة · Studio · ~/work/orbist`, `الرد بدلًا من ذلك…`, `رفض`, `دائمًا لهذا المشروع`, `السماح مرة واحدة`). No clipping, overlap or container overflow. Pre-existing card chrome (`List / Stack / Conversation`, `Required action`, `Usual / Wide / Full / Maximized`) and status bar `this computer` remain English outside #346/#347 scope.

The imported `Stg-Stack` board remains unchanged as a reference.
