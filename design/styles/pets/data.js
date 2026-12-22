/* Sample data for the demo. Nothing here is real: names, folders, numbers and hosts are invented. */
"use strict";
const AGENTS = {
  claude: "Claude", codex: "Codex", antigravity: "Antigravity", muse: "Muse", gemini: "Gemini", opencode: "OpenCode", cursor: "Cursor", kimi: "Kimi"
};
const PLACES = [
  ["studio", "This computer", "Studio · laptop", "laptop"],
  ["build", "Build host", "Another computer · connected", "server"],
  ["cloud-claude", "Cloud · Claude", "Runs in a sandbox · needs a pushed branch", "cloud"],
  ["cloud-codex", "Cloud · Codex", "Runs in a sandbox · needs a pushed branch", "cloud"]
];
const PROJECTS = [
  { id: "global", name: "Global", icon: "globe", color: "#8fd9a8", folder: "All projects" },
  { id: "orbist", name: "Orbist", icon: "chip", color: "#ffb48a", folder: "~/work/orbist" },
  { id: "fieldnotes", name: "Fieldnotes", icon: "book", color: "#b9a7ff", folder: "~/work/fieldnotes" }
];
const TASK = (id, agent, title, state, time, more = {}) => ({ id, agent, title, state, time, place: "Studio", files: 3, ...more });
const CREW = {
  calm: [
    TASK("ORB-26", "codex", "Verify checkpoint replay", "running", 8, { files: 7, note: "Replaying saved approvals through a restart. Four of six checks have passed." })
  ],
  busy: [
    TASK("ORB-26", "codex", "Verify checkpoint replay", "running", 8, { files: 7, note: "Replaying saved approvals through a restart. Four of six checks have passed." }),
    TASK("ORB-27", "claude", "Audit device grants", "typing", 6, { files: 4, note: "Writing the test for an expired grant." }),
    TASK("ORB-24", "antigravity", "Choose pairing scope", "thinking", 11, { note: "Comparing three ways to pair a phone on first run." }),
    TASK("ORB-28", "muse", "Draw the empty board", "running", 3, { files: 2, note: "Drawing the board without tasks in both themes." }),
    TASK("ORB-29", "gemini", "Translate the settings", "cloud", 14, { place: "Cloud", files: 12, note: "German is done. Arabic is in progress." }),
    TASK("ORB-30", "opencode", "Update the install guide", "queued", 0, { files: 0, note: "Starts when ORB-26 is done." })
  ]
};
CREW.needs = CREW.busy.map(item => item.id === "ORB-24" ? { ...item, state: "asking", note: "Needs one decision before the work can go on." } : item)
  .map(item => item.id === "ORB-28" ? { ...item, state: "finished", note: "The empty board is drawn. Ready to read." } : item);
CREW.crowd = [
  ...CREW.needs,
  TASK("ORB-31", "claude", "Shorten the start time", "running", 21, { files: 9 }), TASK("ORB-32", "codex", "Check the Windows build", "remote", 17, { place: "Build host" }),
  TASK("ORB-33", "kimi", "Read the crash reports", "thinking", 5), TASK("ORB-34", "claude", "Rename the export file", "typing", 2, { files: 1 }),
  TASK("ORB-35", "gemini", "Compare two date pickers", "running", 9), TASK("ORB-36", "opencode", "Sort the help pages", "carrying", 4, { files: 31 }),
  TASK("ORB-37", "muse", "Redraw three icons", "tired", 26), TASK("ORB-38", "claude", "Publish the change log", "asking", 12),
  TASK("ORB-39", "codex", "Test a slow network", "queued", 0), TASK("ORB-40", "antigravity", "Measure memory use", "queued", 0),
  TASK("ORB-41", "claude", "Clean up old branches", "queued", 0), TASK("ORB-42", "gemini", "Find dead links", "finished", 7),
  TASK("ORB-43", "opencode", "Pack the Linux build", "failed", 18, { note: "The disk of the build host is full.", place: "Build host" }), TASK("ORB-44", "kimi", "Count the test gaps", "stopped", 10)
];
CREW.states = Object.keys(Pets.states).map((state, i) => TASK("ORB-" + (51 + i), Object.keys(AGENTS)[i % 8], Pets.states[state].label, state, i + 1));

const CARDS = {
  "ORB-24": {
    kind: "question", title: "Which way should the first pairing go?", why: "The first run can pair one device or two. This decides what gets built next.",
    options: [["Computer first, phone later", "The first run stays at three steps. The phone is added from Settings."], ["Computer and phone together", "One more step. Needs a phone in reach."], ["Ask during the first run", "The person decides. One more question for everyone."]], advice: 0
  },
  "ORB-27": {
    kind: "approval", title: "Claude wants to publish a branch", icon: "upload", risk: "Leaves this computer. Others with access to the repository can see it.",
    command: "git push origin orb-27-device-grants && gh pr create --draft --base main --head orb-27-device-grants --title \"Check expired device grants\" --body-file .orbist/pr-27.md",
    folder: "~/work/orbist/.worktrees/orb-27", computer: "Studio (this computer)", target: "github.com/example/orbist", why: "The tests pass here. A draft pull request lets the checks run."
  },
  "ORB-26": {
    kind: "merge", title: "Merge the checkpoint fix?", answer: "Saved approvals now survive a restart.", files: 7, added: 184, removed: 39, checks: [6, 6], into: "main",
    changed: [["crates/store/src/replay.rs", 96, 21], ["crates/store/tests/replay.rs", 71, 0], ["docs/recovery.md", 12, 9], ["4 more files", 5, 9]],
    after: "Restart Orbist once on every computer.", branch: "orb-26-replay → main"
  },
  "ORB-28": {
    kind: "result", title: "The empty board is drawn", answer: "An empty board now says what it is for and offers one button.", facts: [["Time", "9 min"], ["Files", "2"], ["Tokens", "41k"], ["Checks", "3 of 3 passed"]],
    done: ["Drew the state for the dark and the light theme.", "Checked it at 80, 100 and 150% text size."], left: "The phone still shows the old picture."
  },
  "ORB-38": {
    kind: "limit", title: "The Claude account is at 92% of its limit", why: "At 100% the three Claude agents stop until 16:30.",
    used: 92, resets: "16:30", options: [["Keep going", "Claude works until the limit, then waits."], ["Move new work to Codex", "Running work stays. New tasks start with Codex."], ["Pause Claude now", "Three agents stop after their current step."]], advice: 1
  },
  "ORB-43": {
    kind: "failure", title: "The Linux build could not be packed", why: "The disk of the build host is full. 1.2 GB were needed, 0.3 GB are free.", log: "pack: write error: No space left on device (os error 28)",
    kept: "The changes are saved on the branch orb-43-pack. Nothing was published."
  }
};
const TALK = [
  ["you", "Keep the first run short. And check that approvals survive a restart.", "14:02"],
  ["mate", "I split this in two. Antigravity compares the ways to pair a phone. Codex checks the restart on the build host.", "14:02"],
  ["crew", "codex", "running", "ORB-26", "Four of six checks have passed.", "14:19"],
  ["crew", "muse", "finished", "ORB-28", "The empty board is drawn.", "14:21"],
  ["you", "Good. Also bring the settings into German.", "14:22"],
  ["mate", "Gemini has started with that in the cloud. I will show you the long pages first, they are the hard ones.", "14:22"]
];
const ACTIVITY = [
  ["14:24", "hand", "Antigravity asked for a decision", "ORB-24"], ["14:22", "cloud", "Gemini started in the cloud", "ORB-29"], ["14:21", "tick", "Muse finished the empty board", "ORB-28"],
  ["14:18", "you", "You allowed one command: cargo test -p store", "ORB-26"], ["14:12", "in", "Claude started on Studio", "ORB-27"], ["14:03", "in", "Codex started on Build host", "ORB-26"],
  ["13:41", "cross", "Codex failed: the reference folder was missing", "FLD-13"], ["13:40", "you", "You stopped the nightly check", "Rule"]
];
const KNOWLEDGE = [
  ["Direction", "The first run has at most three steps", "You · 14:02", "Orbist"], ["Direction", "Never publish without asking", "You · 2 December", "All projects"],
  ["Learned", "The build host needs 1.2 GB free disk for a Linux build", "Codex · 13:58", "Orbist"], ["Learned", "The settings tests need the --quick option on a laptop", "Claude · 19 December", "Orbist"],
  ["Document", "docs/product.md", "Living spec · changed 14:10", "Orbist"], ["Document", "docs/recovery.md", "Changed by ORB-26", "Orbist"]
];

const WORDS = {
  de: {
    "Stage": "Bühne", "Cards": "Karten", "Chat": "Gespräch", "Board": "Board", "Knowledge": "Wissen", "Activity": "Aktivität", "Settings": "Einstellungen", "Search": "Suchen", "Crew": "Crew", "Notices": "Hinweise",
    "Global": "Global", "Add project": "Projekt hinzufügen", "Ask your first mate…": "Frag deinen ersten Offizier…", "Runs on": "Läuft auf", "This computer": "Dieser Computer", "Build host": "Build-Rechner", "Cloud · Claude": "Cloud · Claude", "Cloud · Codex": "Cloud · Codex",
    "Agent": "Agent", "Orbist chooses": "Orbist wählt", "Send": "Senden", "Attach a file": "Datei anhängen", "Dictate": "Diktieren", "Nobody is working": "Niemand arbeitet", "{n} working": "{n} arbeiten", "1 working": "1 arbeitet", "{n} need you": "{n} brauchen dich", "1 needs you": "1 braucht dich", "{n} waiting to start": "{n} warten auf den Start", "1 waiting to start": "1 wartet auf den Start", "{n} finished": "{n} fertig", "1 finished": "1 fertig", "{n} stopped or failed": "{n} angehalten oder gescheitert", "1 stopped or failed": "1 angehalten oder gescheitert",
    "Waiting to start": "Wartet auf den Start", "Walking in": "Kommt gerade", "Working": "Arbeitet", "Thinking": "Denkt nach", "Writing": "Schreibt", "Moving files": "Verschiebt Dateien", "Needs you": "Du wirst gebraucht", "Blocked": "Blockiert", "Limit nearly used": "Limit fast erreicht", "Finished": "Abgeschlossen", "Failed": "Fehlgeschlagen", "Asleep": "Schläft", "Stopped": "Gestoppt", "Working in the cloud": "Arbeitet in der Cloud", "Working on another computer": "Arbeitet auf anderem Rechner", "{n} min": "{n} Min.",
    "Verify checkpoint replay": "Sicherungspunkte prüfen", "Audit device grants": "Gerätefreigaben prüfen", "Choose pairing scope": "Umfang der Kopplung wählen", "Draw the empty board": "Leere Tafel zeichnen", "Translate the settings": "Einstellungen übersetzen", "Update the install guide": "Installationsanleitung erneuern",
    "Which way should the first pairing go?": "Wie soll die erste Kopplung ablaufen?", "Answer": "Antworten", "Read": "Lesen", "Look": "Ansehen", "and {n} more": "und {n} weitere", "Studio · connected": "Studio · verbunden", "{n}% used": "{n} % genutzt",
    "Intelligence": "Intelligenz", "Personal": "Persönlich", "Workspace": "Arbeitsbereich", "Connections": "Verbindungen", "Records": "Datensätze", "Accounts": "Konten", "Routing": "Routing", "Token optimization": "Tokenoptimierung", "Usage & costs": "Nutzung und Kosten", "Limits & safeguards": "Grenzen und Schutzmaßnahmen", "General": "Allgemein", "Appearance": "Erscheinungsbild", "Keyboard": "Tastatur", "Panels": "Panels", "Projects": "Projekte", "Skills": "Skills", "Automation": "Automatisierung", "Devices": "Geräte", "Integrations": "Integrationen", "Secrets": "Geheimnisse", "Observe": "Beobachten", "Search settings": "Einstellungen suchen", "Back to the stage": "Zurück zur Bühne",
    "Size, color, pets, fonts and sound.": "Größe, Farben, Tiere, Schriften und Ton.", "Preview": "Vorschau", "Your changes show here at once.": "Deine Änderungen erscheinen sofort hier.", "Theme": "Design", "Dark": "Dunkel", "Light": "Hell", "Follow the system": "Wie das System", "Uses dark or light like your computer.": "Dunkel oder hell wie dein Computer.", "Text size": "Textgröße", "Pets": "Tiere", "How much the pets move": "Wie viel sich die Tiere bewegen", "They never cover text and rest while a card is open.": "Sie verdecken nie Text und ruhen, solange eine Karte offen ist.", "Lively": "Lebhaft", "Calm": "Ruhig", "Off": "Aus", "They run around Orbist while they work.": "Sie laufen um Orbist herum, während sie arbeiten.", "Each stays in its place. Only hands and feet move.": "Jedes bleibt an seinem Platz. Nur Hände und Füße bewegen sich.", "No pets. The agent icons stand on the track.": "Keine Tiere. Die Symbole der Agenten stehen auf der Bahn.", "Reduce motion": "Bewegung reduzieren", "Nothing moves. Every state is a still picture.": "Nichts bewegt sich. Jeder Zustand ist ein stehendes Bild.", "Fonts and sound": "Schriften und Ton", "Interface font": "Schrift der Oberfläche", "Code font": "Code-Schrift", "Volume": "Lautstärke", "Sounds for finished work and questions.": "Töne für fertige Arbeit und Fragen.", "Restore defaults": "Standards wiederherstellen", "Undo the last change": "Letzte Änderung zurücknehmen", "Ready to read": "Bereit zum Lesen", "Make your own theme": "Eigenes Farbschema anlegen", "Copies this theme to a file you can edit.": "Kopiert dieses Farbschema in eine Datei, die du ändern kannst."
  },
  ar: {
    "Stage": "الساحة", "Cards": "البطاقات", "Chat": "المحادثة", "Board": "اللوح", "Knowledge": "المعرفة", "Activity": "النشاط", "Settings": "الإعدادات", "Search": "بحث", "Crew": "الطاقم", "Notices": "الإشعارات",
    "Global": "عام", "Add project": "إضافة مشروع", "Ask your first mate…": "اطلب من مساعدك الأول…", "Runs on": "تعمل على", "This computer": "هذا الحاسوب", "Build host": "خادم البناء", "Cloud · Claude": "السحابة · Claude", "Cloud · Codex": "السحابة · Codex",
    "Agent": "الوكيل", "Orbist chooses": "يختار Orbist", "Send": "إرسال", "Attach a file": "إرفاق ملف", "Dictate": "إملاء", "Nobody is working": "لا أحد يعمل", "{n} working": "{n} يعملون", "1 working": "واحد يعمل", "{n} need you": "{n} بحاجة إليك", "1 needs you": "واحد بحاجة إليك", "{n} waiting to start": "{n} بانتظار البدء", "1 waiting to start": "واحد بانتظار البدء", "{n} finished": "{n} انتهوا", "1 finished": "واحد انتهى", "{n} stopped or failed": "{n} متوقفون أو فشلوا", "1 stopped or failed": "واحد متوقف أو فشل",
    "Waiting to start": "بانتظار البدء", "Walking in": "في الطريق", "Working": "يعمل", "Thinking": "يفكر", "Writing": "يكتب", "Moving files": "ينقل الملفات", "Needs you": "يحتاج إليك", "Blocked": "محظور", "Limit nearly used": "الحد يكاد ينفد", "Finished": "انتهت", "Failed": "فشلت", "Asleep": "نائم", "Stopped": "توقفت", "Working in the cloud": "يعمل في السحابة", "Working on another computer": "يعمل على كمبيوتر آخر", "{n} min": "{n} د",
    "Verify checkpoint replay": "التحقق من نقاط الحفظ", "Audit device grants": "مراجعة أذونات الأجهزة", "Choose pairing scope": "اختيار نطاق الاقتران", "Draw the empty board": "رسم اللوحة الفارغة", "Translate the settings": "ترجمة الإعدادات", "Update the install guide": "تحديث دليل التثبيت",
    "Which way should the first pairing go?": "كيف يجب أن يتم الاقتران الأول؟", "Answer": "إجابة", "Read": "قراءة", "Look": "عرض", "and {n} more": "و{n} غيرها", "Studio · connected": "Studio · متصل", "{n}% used": "{n}% مستخدم",
    "Intelligence": "الذكاء", "Personal": "شخصي", "Workspace": "مساحة العمل", "Connections": "الاتصالات", "Records": "السجلات", "Accounts": "الحسابات", "Routing": "التوجيه", "Token optimization": "تحسين الرموز", "Usage & costs": "الاستخدام والتكاليف", "Limits & safeguards": "الحدود والضمانات", "General": "عام", "Appearance": "المظهر", "Keyboard": "لوحة المفاتيح", "Panels": "اللوحات", "Projects": "المشاريع", "Skills": "المهارات", "Automation": "الأتمتة", "Devices": "الأجهزة", "Integrations": "التكاملات", "Secrets": "الأسرار", "Observe": "المراقبة", "Search settings": "البحث في الإعدادات", "Back to the stage": "العودة إلى الساحة",
    "Size, color, pets, fonts and sound.": "الحجم والألوان والحيوانات والخطوط والصوت.", "Preview": "معاينة", "Your changes show here at once.": "تظهر تغييراتك هنا فورًا.", "Theme": "السمة", "Dark": "داكن", "Light": "فاتح", "Follow the system": "مثل النظام", "Uses dark or light like your computer.": "داكن أو فاتح مثل جهازك.", "Text size": "حجم النص", "Pets": "الحيوانات", "How much the pets move": "مقدار حركة الحيوانات", "They never cover text and rest while a card is open.": "لا تغطي النص أبدًا وتستريح عندما تكون بطاقة مفتوحة.", "Lively": "نشيط", "Calm": "هادئ", "Off": "متوقف", "They run around Orbist while they work.": "تركض حول Orbist أثناء العمل.", "Each stays in its place. Only hands and feet move.": "يبقى كل منها في مكانه. تتحرك الأيدي والأقدام فقط.", "No pets. The agent icons stand on the track.": "بلا حيوانات. تقف أيقونات الوكلاء على المسار.", "Reduce motion": "تقليل الحركة", "Nothing moves. Every state is a still picture.": "لا شيء يتحرك. كل حالة صورة ثابتة.", "Fonts and sound": "الخطوط والصوت", "Interface font": "خط الواجهة", "Code font": "خط الشيفرة", "Volume": "مستوى الصوت", "Sounds for finished work and questions.": "أصوات للعمل المنتهي وللأسئلة.", "Restore defaults": "استعادة الإعدادات الافتراضية", "Undo the last change": "تراجع عن آخر تغيير", "Ready to read": "جاهز للقراءة", "Make your own theme": "أنشئ سمتك الخاصة", "Copies this theme to a file you can edit.": "ينسخ هذه السمة إلى ملف يمكنك تعديله."
  }
};
