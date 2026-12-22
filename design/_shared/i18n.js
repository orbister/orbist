/* English | German | Arabic. Task names, commands and what agents write stay in their own language.
   Anything missing here falls back to English, as docs/product.md asks. "Longest text" stretches
   every English label by about 40% to test the layout. */
(function () {
  const TABLE = `
Your move|Du bist dran|دورك
Ask first|Erst fragen|اسأل أولًا
of|von|من
1 of|1 von|1 من
, on|, auf|، على
on|auf|على
working|in Arbeit|قيد العمل
waiting|warten|في الانتظار
done today|heute fertig|تم اليوم
no cap|ohne Grenze|بلا سقف
minutes left. Works once|Minuten übrig. Gilt einmal|دقائق متبقية. يعمل مرة واحدة
min left, then it is refused|Min. übrig, dann wird abgelehnt|د متبقية ثم يُرفض
Working|In Arbeit|قيد العمل
Waiting|Wartet|في الانتظار
Done|Fertig|تم
Needs you|Braucht dich|يحتاج إليك
Good to know|Gut zu wissen|للعلم
When you have time|Wenn du Zeit hast|عندما يتوفر وقت
Later|Später|لاحقًا
Put aside|Zurückgestellt|مؤجل
Bring back|Zurückholen|إعادة
Finished|Abgeschlossen|انتهى
Failed|Fehlgeschlagen|فشل
Merged|Zusammengeführt|تم الدمج
Ready to merge|Bereit zum Zusammenführen|جاهز للدمج
Backlog|Rückstand|قائمة الانتظار
In the backlog|Im Rückstand|في قائمة الانتظار
Stopped|Angehalten|متوقف
Stopping|Wird angehalten|جارٍ الإيقاف
Stopped by you|Von dir angehalten|أوقفته أنت
Quiet|Ruhig|هادئ
Nothing needs you|Nichts braucht dich|لا شيء يحتاج إليك
Nothing is running|Es läuft nichts|لا شيء يعمل
No task yet|Noch keine Aufgabe|لا مهام بعد
Permission|Erlaubnis|إذن
Question|Frage|سؤال
Merge|Zusammenführen|دمج
Release|Veröffentlichen|إصدار
Sign-in|Anmeldung|تسجيل الدخول
Guide|Anleitung|دليل
Routine|Routine|روتيني
Allowance|Kontingent|الحصة
Unknown|Unbekannt|غير معروف
What’s new|Neuigkeiten|الجديد
Allow once|Einmal erlauben|السماح مرة واحدة
Always in this project|In diesem Projekt immer|دائمًا في هذا المشروع
Deny|Ablehnen|رفض
Accept|Annehmen|قبول
Send back|Zurückgeben|إعادة للتعديل
Send back with a note|Mit Notiz zurückgeben|إعادة مع ملاحظة
Try again|Erneut versuchen|إعادة المحاولة
Clear|Entfernen|إزالة
Stop|Anhalten|إيقاف
Stop task|Aufgabe anhalten|إيقاف المهمة
Stop all|Alles anhalten|إيقاف الكل
Start|Starten|بدء
Continue|Fortsetzen|متابعة
Undo|Rückgängig|تراجع
Send|Senden|إرسال
Queue|Vormerken|إضافة للانتظار
Speak|Sprechen|تحدث
Close|Schließen|إغلاق
Back|Zurück|رجوع
Find|Suchen|بحث
Settings|Einstellungen|الإعدادات
Setting|Einstellung|الإعداد
History|Verlauf|السجل
All history|Ganzer Verlauf|السجل كاملًا
Memory|Gedächtnis|الذاكرة
What Orbist remembers|Was Orbist sich merkt|ما يتذكره Orbist
Tasks|Aufgaben|المهام
New task|Neue Aufgabe|مهمة جديدة
All|Alle|الكل
Projects|Projekte|المشاريع
Automation|Automatik|الأتمتة
Accounts|Konten|الحسابات
Devices|Geräte|الأجهزة
Computers|Computer|أجهزة الكمبيوتر
Tools|Werkzeuge|الأدوات
Rules|Regeln|القواعد
This app|Diese App|هذا التطبيق
Desk|Pult|المكتب
Board|Tafel|اللوحة
First mate|Erster Maat|المساعد الأول
Loose prints|Einzelbilder|صور منفردة
Zoom out|Verkleinern|تصغير
Solo|Nur dieses|هذا فقط
Write a task or ask a question|Aufgabe schreiben oder etwas fragen|اكتب مهمة أو اطرح سؤالًا
Write a task or ask|Aufgabe schreiben oder fragen|اكتب مهمة أو اسأل
For|Für|لـ
Any project|Beliebiges Projekt|أي مشروع
any project|jedes Projekt|أي مشروع
Runs on|Läuft auf|يعمل على
Best place|Bester Ort|أفضل مكان
Claude cloud|Claude-Cloud|سحابة Claude
Before the merge|Vor dem Zusammenführen|قبل الدمج
Follow the project|Wie im Projekt|حسب المشروع
Follows the project|Wie im Projekt|حسب المشروع
Follows the project’s rules|Folgt den Projektregeln|يتبع قواعد المشروع
Ask me|Frag mich|اسألني
Ask before the merge|Vor dem Zusammenführen fragen|السؤال قبل الدمج
Ask me before the merge|Vor dem Zusammenführen fragen|اسألني قبل الدمج
Asks before the merge|Fragt vor dem Zusammenführen|يسأل قبل الدمج
Asks you before the merge|Fragt dich vor dem Zusammenführen|يسألك قبل الدمج
Add a file|Datei anhängen|إرفاق ملف
Attach a file|Datei anhängen|إرفاق ملف
No file|Keine Datei|لا ملف
Options|Optionen|خيارات
is offline|ist offline|غير متصل
Laptop is offline|Laptop ist offline|Laptop غير متصل
Scenes|Szenen|المشاهد
At my desk|Am Schreibtisch|على مكتبي
Deep work|Konzentriert|عمل عميق
Away tonight|Heute Abend weg|غائب الليلة
How far work goes by itself|Wie weit Arbeit allein geht|مدى تقدم العمل وحده
Merges by itself|Führt selbst zusammen|يدمج وحده
Up to the merge|Bis zum Zusammenführen|حتى الدمج
Asks at each step|Fragt bei jedem Schritt|يسأل في كل خطوة
Release by itself|Selbst veröffentlichen|يصدر وحده
Ask before tools|Vor Werkzeugen fragen|السؤال قبل الأدوات
Ask before each tool|Vor jedem Werkzeug fragen|السؤال قبل كل أداة
Uses the network|Nutzt das Netzwerk|يستخدم الشبكة
Writes files|Schreibt Dateien|يكتب ملفات
Reads only|Liest nur|قراءة فقط
Reads a secret|Liest ein Geheimnis|يقرأ سرًا
Risk unknown|Risiko unbekannt|الخطورة غير معروفة
Command not provided|Befehl nicht angegeben|لم يُقدَّم الأمر
Secrets and the network ask every time|Geheimnisse und Netzwerk fragen jedes Mal|الأسرار والشبكة تسأل كل مرة
Changes the staging database and pushes one branch|Ändert die Testdatenbank und lädt einen Zweig hoch|يغيّر قاعدة بيانات الاختبار ويدفع فرعًا واحدًا
Computer|Computer|الكمبيوتر
Folder|Ordner|المجلد
Files|Dateien|الملفات
Lines|Zeilen|الأسطر
Checks|Prüfungen|الفحوصات
Reviewed by|Geprüft von|راجعه
Risk|Risiko|الخطورة
Into|Nach|إلى
Not reported|Nicht angegeben|غير مذكور
Safe up to|Gesichert bis|محفوظ حتى
Done when|Fertig, wenn|يكتمل عندما
Branch|Zweig|الفرع
Version|Version|الإصدار
Role|Rolle|الدور
Address|Adresse|العنوان
Suggested|Vorschlag|مقترح
Answer|Antworten|إجابة
Your answer|Deine Antwort|إجابتك
Answer in my own words|In eigenen Worten antworten|الإجابة بكلماتي
Proof|Nachweis|الإثبات
Changes|Änderungen|التغييرات
Proof and changes|Nachweis und Änderungen|الإثبات والتغييرات
Before|Vorher|قبل
After|Nachher|بعد
Matches|Stimmt|مطابق
Not proven|Nicht belegt|غير مثبت
Checking|Wird geprüft|قيد الفحص
Check again|Erneut prüfen|إعادة الفحص
Checked by|Geprüft von|فحصه
claims match|Aussagen stimmen|ادعاءات مطابقة
Comment|Kommentieren|تعليق
Comment on this file|Diese Datei kommentieren|علّق على هذا الملف
Now|Jetzt|الآن
Result|Ergebnis|النتيجة
Raw log|Rohprotokoll|السجل الخام
Picture|Bild|الصورة
Details|Details|التفاصيل
Tell this task something|Dieser Aufgabe etwas sagen|أخبر هذه المهمة بشيء
Delivered|Zugestellt|تم التسليم
Waiting to send|Wartet auf Versand|بانتظار الإرسال
You|Du|أنت
Runs with|Läuft mit|يعمل باستخدام
It has the most allowance left today|Hat heute das meiste Kontingent|لديه أكبر حصة متبقية اليوم
Claude was busy with Tidepool|Claude war mit Tidepool beschäftigt|كان Claude مشغولًا بـ Tidepool
Next that needs you|Als Nächstes braucht dich|التالي الذي يحتاج إليك
While you were away|Während du weg warst|أثناء غيابك
Fine|In Ordnung|حسنًا
See each one|Einzeln ansehen|عرض كل واحد
Remove|Entfernen|إزالة
Keep it|Behalten|إبقاء
On|Ein|تشغيل
Off|Aus|إيقاف
All computers|Alle Computer|كل الأجهزة
On every computer|Auf jedem Computer|على كل جهاز
Same|Gleich|نفسه
Same as others|Wie die anderen|مثل البقية
Same as all|Wie alle|مثل الكل
Offline|Offline|غير متصل
Ready|Bereit|جاهز
Signed out|Abgemeldet|خرج من الحساب
Old reading|Alter Stand|قراءة قديمة
Kept for you|Für dich reserviert|محجوز لك
Keep for me|Für mich reservieren|احجزه لي
Let tasks use it|Für Aufgaben freigeben|السماح للمهام
Check now|Jetzt prüfen|فحص الآن
Sign in|Anmelden|تسجيل الدخول
Not known|Nicht bekannt|غير معروف
5 hours|5 Stunden|5 ساعات
Week|Woche|أسبوع
Month|Monat|شهر
Your accounts|Deine Konten|حساباتك
Add another|Weiteres hinzufügen|إضافة آخر
Find a setting|Einstellung suchen|ابحث عن إعداد
Restore defaults|Standard wiederherstellen|استعادة الافتراضي
General|Allgemein|عام
Appearance|Darstellung|المظهر
Keyboard|Tastatur|لوحة المفاتيح
Layout|Anordnung|التخطيط
Limits|Grenzen|الحدود
Usage|Verbrauch|الاستخدام
Choosing models|Modellwahl|اختيار النماذج
Saving tokens|Tokens sparen|توفير الرموز
Skills|Fähigkeiten|المهارات
Permissions|Erlaubnisse|الأذونات
Personal cloud|Persönliche Cloud|السحابة الشخصية
Integrations|Verbindungen|التكاملات
Secrets|Geheimnisse|الأسرار
Updates|Aktualisierungen|التحديثات
Data and reset|Daten und Zurücksetzen|البيانات وإعادة الضبط
Intelligence|Intelligenz|الذكاء
Personal|Persönlich|شخصي
Work|Arbeit|العمل
Connections|Verbindungen|الاتصالات
Notify me|Benachrichtigen|أبلغني
When I’m needed|Wenn ich gebraucht werde|عند الحاجة إليّ
Also when work finishes|Auch bei fertiger Arbeit|وعند انتهاء العمل أيضًا
Never|Nie|أبدًا
Routine news|Routinemeldungen|الأخبار الروتينية
One note a day|Eine Meldung am Tag|ملاحظة واحدة يوميًا
As it happens|Sofort|عند حدوثها
Quiet hours|Ruhezeiten|ساعات الهدوء
Urgent requests still arrive|Dringendes kommt trotzdem an|تصل الطلبات العاجلة رغم ذلك
Remind me about waiting results|An wartende Ergebnisse erinnern|ذكّرني بالنتائج المنتظرة
After 4 hours|Nach 4 Stunden|بعد 4 ساعات
After a day|Nach einem Tag|بعد يوم
Prove finished work|Fertige Arbeit nachweisen|إثبات العمل المنتهي
When I ask|Auf Wunsch|عند الطلب
Always|Immer|دائمًا
Before each merge|Vor jedem Zusammenführen|قبل كل دمج
Another account checks each claim|Ein anderes Konto prüft jede Aussage|حساب آخر يفحص كل ادعاء
Keep finished working copies|Fertige Arbeitskopien behalten|الاحتفاظ بالنسخ المنتهية
Forever|Für immer|للأبد
Only clean, merged copies are removed|Nur saubere, zusammengeführte Kopien werden entfernt|تُزال النسخ النظيفة المدموجة فقط
Learn my preferences|Meine Vorlieben lernen|تعلم تفضيلاتي
Asks before it keeps one. Uses tokens|Fragt vor dem Merken. Verbraucht Tokens|يسأل قبل الحفظ. يستهلك رموزًا
Sound|Ton|الصوت
Start at login|Bei der Anmeldung starten|البدء عند تسجيل الدخول
Show in the Dock|Im Dock zeigen|إظهار في Dock
Only on macOS|Nur unter macOS|على macOS فقط
Turn speech into text|Sprache in Text umwandeln|تحويل الكلام إلى نص
On this computer|Auf diesem Computer|على هذا الجهاز
With my own service|Mit eigenem Dienst|بخدمتي الخاصة
Audio stays on this computer|Ton bleibt auf diesem Computer|يبقى الصوت على هذا الجهاز
Monthly spending cap|Monatliche Obergrenze|سقف الإنفاق الشهري
New work waits at the cap|Neue Arbeit wartet an der Grenze|ينتظر العمل الجديد عند السقف
None|Keine|بلا
Stop a task after|Aufgabe anhalten nach|إيقاف المهمة بعد
30 minutes|30 Minuten|30 دقيقة
1 hour|1 Stunde|ساعة
2 hours|2 Stunden|ساعتان
No limit|Ohne Grenze|بلا حد
Work through the backlog when idle|Rückstand in Pausen abarbeiten|إنجاز المتأخر عند الفراغ
Leaves allowance for you|Lässt dir Kontingent übrig|يترك لك حصة
How hard to work|Auslastung|شدة العمل
All it can|So viel wie möglich|أقصى ما يمكن
Balanced|Ausgewogen|متوازن
In the background|Im Hintergrund|في الخلفية
Paused|Pausiert|متوقف مؤقتًا
Tasks at once|Aufgaben gleichzeitig|المهام المتزامنة
Memory per command|Speicher pro Befehl|الذاكرة لكل أمر
Pause on battery below|Bei Akku pausieren unter|إيقاف عند بطارية أقل من
Theme|Farbschema|السمة
Follow system|Wie das System|حسب النظام
Light|Hell|فاتح
Dark|Dunkel|داكن
Size|Größe|الحجم
Motion|Bewegung|الحركة
Reduced|Reduziert|مخفضة
Language|Sprache|اللغة
Longest text (test)|Längster Text (Test)|أطول نص (اختبار)
Checking|Prüfung|الفحص
Quick|Schnell|سريع
Second account|Zweites Konto|حساب ثانٍ
And my approval|Und meine Zustimmung|وموافقتي
Deliver as|Liefern als|التسليم كـ
Pull request|Pull-Request|طلب سحب
Local merge|Lokal zusammenführen|دمج محلي
Grouped pull request|Gesammelter Pull-Request|طلب سحب مجمّع
Monthly cap|Monatsgrenze|السقف الشهري
Same as the app|Wie die App|مثل التطبيق
No cap|Ohne Grenze|بلا سقف
Keep the spec up to date|Spezifikation aktuell halten|إبقاء المواصفات محدثة
Repositories|Repositorys|المستودعات
Task names|Aufgabennamen|أسماء المهام
Spent this month|Diesen Monat ausgegeben|المنفق هذا الشهر
Leave|Trennen|مغادرة
Add a project|Projekt hinzufügen|إضافة مشروع
Add project|Projekt hinzufügen|إضافة المشروع
Your projects|Deine Projekte|مشاريعك
Shortcuts|Kurzbefehle|الاختصارات
Restore shortcuts|Kurzbefehle zurücksetzen|استعادة الاختصارات
Press the new keys|Neue Tasten drücken|اضغط المفاتيح الجديدة
Saved|Gespeichert|تم الحفظ
Allowed once|Einmal erlaubt|سُمح مرة واحدة
Denied. It looks for another way|Abgelehnt. Es sucht einen anderen Weg|رُفض. يبحث عن طريقة أخرى
Your saved data did not open|Deine Daten ließen sich nicht öffnen|تعذر فتح بياناتك المحفوظة
Nothing is lost and nothing is running. The file is untouched.|Nichts ist verloren, nichts läuft. Die Datei ist unberührt.|لم يُفقد شيء ولا شيء يعمل. الملف لم يُمس.
Give work to agents. Review what comes back|Gib Agenten Arbeit. Prüfe, was zurückkommt|أسند العمل إلى الوكلاء وراجع ما يعود
Works on this computer. Nothing leaves it.|Läuft auf diesem Computer. Nichts verlässt ihn.|يعمل على هذا الجهاز ولا شيء يغادره.
Start on this computer|Auf diesem Computer starten|البدء على هذا الجهاز
Continue with GitHub|Weiter mit GitHub|المتابعة عبر GitHub
Join another computer|Mit anderem Computer verbinden|الانضمام إلى جهاز آخر
Not in this build|Nicht in dieser Version|غير متوفر في هذه النسخة
Who does the work?|Wer macht die Arbeit?|من ينجز العمل؟
What do you work on?|Woran arbeitest du?|على ماذا تعمل؟
Skip for now|Vorerst überspringen|تخطٍ الآن
Signed in already|Schon angemeldet|مسجّل الدخول
Not signed in|Nicht angemeldet|غير مسجّل
Use|Nutzen|استخدام
Offline. New tasks wait here until you are back.|Offline. Neue Aufgaben warten hier, bis du zurück bist.|غير متصل. تنتظر المهام الجديدة هنا حتى تعود.
You’re offline. Tasks on other computers may still run. New tasks wait here.|Du bist offline. Aufgaben auf anderen Computern laufen vielleicht weiter. Neue warten hier.|أنت غير متصل. قد تستمر المهام على أجهزة أخرى. تنتظر الجديدة هنا.
Find a task, setting, project or command|Aufgabe, Einstellung, Projekt oder Befehl suchen|ابحث عن مهمة أو إعداد أو مشروع أو أمر
Nothing matches|Nichts gefunden zu|لا نتائج لـ
Ask the first mate instead|Stattdessen den Ersten Maat fragen|اسأل المساعد الأول بدلًا من ذلك
runs it one time|führt ihn einmal aus|ينفذه مرة واحدة
the agent looks for another way|der Agent sucht einen anderen Weg|يبحث الوكيل عن طريقة أخرى
work so far is kept|bisherige Arbeit bleibt|يبقى ما أُنجز
waits until you bring it back|wartet, bis du sie zurückholst|ينتظر حتى تعيده
goes into main|geht nach main|يذهب إلى main
each claim beside its moment|jede Aussage neben ihrem Moment|كل ادعاء بجانب لحظته
say what should change|sag, was sich ändern soll|قل ما يجب تغييره
opens a text field|öffnet ein Textfeld|يفتح حقل نص
A rule needs approval|Eine Regel braucht Zustimmung|قاعدة تحتاج إلى موافقة
signed out|abgemeldet|خرج من الحساب
no answer|keine Antwort|لا استجابة
Notify me {v}.|Benachrichtige mich {v}.|أبلغني {v}.
when I’m needed|wenn ich gebraucht werde|عند الحاجة إليّ
Tell me routine news {v}.|Erzähl mir Routinemeldungen {v}.|أخبرني بالروتين {v}.
once a day|einmal am Tag|مرة يوميًا
Keep quiet {v}.|Bleib ruhig {v}.|التزم الهدوء {v}.
from 22:00 to 08:00|von 22:00 bis 08:00|من 22:00 إلى 08:00
Remind me about waiting results {v}.|Erinnere mich an wartende Ergebnisse {v}.|ذكّرني بالنتائج المنتظرة {v}.
after 4 hours|nach 4 Stunden|بعد 4 ساعات
Prove finished work {v}.|Weise fertige Arbeit nach, {v}.|أثبت العمل المنتهي {v}.
when I ask|wenn ich darum bitte|عندما أطلب
Keep finished working copies {v}.|Behalte fertige Arbeitskopien {v}.|احتفظ بالنسخ المنتهية {v}.
forever|für immer|للأبد
{v} my preferences.|{v} meine Vorlieben.|{v} تفضيلاتي.
Learn|Lerne|تعلم
Do not learn|Lerne nicht|لا تتعلم
Spend {v}.|Gib {v} aus.|أنفق {v}.
up to $50 a month|bis zu 50 $ im Monat|حتى 50$ شهريًا
Let a task run {v}.|Lass eine Aufgabe {v} laufen.|دع المهمة تعمل {v}.
up to 2 hours|bis zu 2 Stunden|حتى ساعتين
Run {v} at once.|Führe {v} gleichzeitig aus.|نفّذ {v} معًا.
3 tasks|3 Aufgaben|3 مهام
Work {v}.|Arbeite {v}.|اعمل {v}.
at a balanced pace|in ausgewogenem Tempo|بوتيرة متوازنة`;
  const d = { de: {}, ar: {} }; TABLE.trim().split('\n').forEach(l => { const [en, de, ar] = l.split('|'); if (de && !d.de[en]) d.de[en] = de; if (ar && !d.ar[en]) d.ar[en] = ar; });
  const rules = {
    de: [[/^(\d+) need you$/, '$1 brauchen dich'], [/^1 needs you$/, '1 braucht dich'], [/^(\d+) tasks working$/, '$1 Aufgaben in Arbeit'], [/^1 task working$/, '1 Aufgabe in Arbeit'], [/^(\d+) of (\d+) passed$/, '$1 von $2 bestanden'], [/^(\d+)% used$/, '$1 % genutzt'], [/^Resets (.+)$/, 'Neu ab $1'], [/^On (.+)$/, 'Auf $1'], [/^Move to (.+)$/, 'Nach $1 verschieben'], [/^(.+), another account$/, '$1, ein anderes Konto'], [/^main at (.+)$/, 'main bei $1'], [/^Then (\d+) more$/, 'Dann noch $1'], [/^Clear (\d+) at once$/, '$1 auf einmal entfernen'], [/^Starts after (.+)$/, 'Startet nach $1'], [/^Signed in on (.+)$/, 'Angemeldet auf $1'], [/^Stop (\d+) tasks\?$/, '$1 Aufgaben anhalten?'], [/^(\d+) h (\d+) min$/, '$1 Std. $2 Min.'], [/^(\d+) min$/, '$1 Min.'], [/^(\w+), (\d+) min$/, '$1, $2 Min.'], [/^Started (.+)$/, '$1 gestartet'], [/^Remove (.+)$/, '$1 entfernen']],
    ar: [[/^(\d+) need you$/, '$1 طلبات تحتاج إليك'], [/^1 needs you$/, 'طلب واحد يحتاج إليك'], [/^(\d+) tasks working$/, '$1 مهام قيد العمل'], [/^1 task working$/, 'مهمة واحدة قيد العمل'], [/^(\d+) of (\d+) passed$/, 'نجح $1 من $2'], [/^(\d+)% used$/, 'استُخدم $1%'], [/^Resets (.+)$/, 'يتجدد $1'], [/^On (.+)$/, 'على $1'], [/^Move to (.+)$/, 'نقل إلى $1'], [/^(.+), another account$/, '$1، حساب آخر'], [/^Then (\d+) more$/, 'ثم $1 أخرى'], [/^Clear (\d+) at once$/, 'إزالة $1 دفعة واحدة'], [/^Starts after (.+)$/, 'تبدأ بعد $1'], [/^Signed in on (.+)$/, 'مسجّل الدخول على $1'], [/^(\d+) h (\d+) min$/, '$1 س $2 د'], [/^(\d+) min$/, '$1 د'], [/^(\w+), (\d+) min$/, '$1، $2 د'], [/^Remove (.+)$/, 'إزالة $1']],
  };
  window.I18N = {
    d, rules, miss: new Set(), get(l, s) { const t = d[l] || {}; if (t[s]) return t[s]; for (const [re, to] of rules[l] || []) { const m = s.match(re); if (m) return to.replace(/\$(\d)/g, (_, i) => t[m[i]] || m[i]); } this.miss.add(s); return s; },
    stretch(s) { if (s.length < 2 || /^[\d\s:.%$+−-]+$/.test(s)) return s; const map = { a: 'ä', e: 'é', i: 'ï', o: 'ö', u: 'ü' }; return s.replace(/\{v\}|[aeiou]/g, c => map[c] || c) + ' ' + 'ñandu '.repeat(Math.ceil(s.length * 0.4 / 6)).trim(); },
  };
})();
