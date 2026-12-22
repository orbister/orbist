// Sample data only. Every number on a card is the sum of the rows below it.
const AGENTS = {
  claude: { name: "Claude", glyph: "claude", model: "claude-sonnet-5-5", left: 38 },
  codex: { name: "Codex", glyph: "codex", model: "gpt-5.5-codex", left: 69 },
  antigravity: { name: "Antigravity", png: "antigravity", model: "gemini-3-pro", left: 26 },
  muse: { name: "Muse", png: "muse", model: "Default model", left: null },
  gemini: { name: "Gemini", png: "gemini", model: "gemini-3-pro", left: 71 },
  cursor: { name: "Cursor", png: "cursor", model: "composer-2", left: 45 },
  opencode: { name: "OpenCode", glyph: "opencode", model: "Default model", left: null },
  grok: { name: "Grok", glyph: "grok", model: "Default model", left: null },
  pi: { name: "Pi", glyph: "pi", model: "OpenRouter", left: 78 },
  kimi: { name: "Kimi", png: "kimi", model: "Default model", left: null },
  copilot: { name: "Copilot", glyph: "copilot", model: "Default model", left: null },
  qwen: { name: "Qwen Code", png: "qwen-code", model: "Default model", left: null }
};

const PLACES = [
  { id: "here", name: "This computer", icon: "laptop", note: "Local tools, files and caches" },
  { id: "studio", name: "studio-mac", icon: "monitor", note: "2 free slots" },
  { id: "server", name: "home-server", icon: "server", note: "3 free slots" },
  { id: "cloud-claude", name: "Cloud · Claude", icon: "cloud", note: "Provider sandbox, no Orbist hooks. Uses your GitHub checkout." },
  { id: "cloud-codex", name: "Cloud · Codex", icon: "cloud", note: "Provider sandbox, no Orbist hooks. Uses your GitHub checkout." }
];

const PROJECTS = [
  { id: "global", name: "Global", icon: "globe" },
  { id: "orbist", name: "orbist", icon: "folder" },
  { id: "fieldnotes", name: "fieldnotes", icon: "zap" }
];

const TASKS = {
  "ORB-31": {
    title: "Migrate device grants", agent: "claude", place: "server", min: 11, size: "Large",
    note: "The migration is written and its dry run passed. It now needs to run against staging.",
    steps: ["Read the old grants", "Write the migration", "Dry run", "Run on staging", "Check the result"], at: 3,
    tokens: "184k", branch: "orb-31-grants", files: [["migrations/0042_device_grants.sql", 48, 0], ["src/grants.ts", 22, 9]],
    card: {
      kind: "approval", ask: "Run a command",
      command: "npm run migrate -- --env staging --to 0042_device_grants \\\n  && npm test -- --run grants \\\n  && npm run migrate:status -- --env staging",
      folder: "~/work/orbist/.worktrees/orb-31",
      why: "The dry run passed. This applies the migration to staging and checks it."
    }
  },
  "ORB-24": {
    title: "Choose pairing scope", agent: "antigravity", place: "here", min: 11, size: "Medium",
    note: "The first-run flow needs a scope decision before the work can start.",
    steps: ["Read the pairing flow", "Compare both ways", "Ask for a decision", "Build it"], at: 2,
    tokens: "96k", branch: "orb-24-pairing", files: [["docs/pairing.md", 31, 4]],
    card: {
      kind: "question", ask: "Answer a question",
      question: "When should a new user pair a second computer?",
      options: [
        ["Later, from Settings", "First run stays at three steps. Work runs on one computer until then.", true],
        ["During first run", "Adds a step. Work can move between computers from the start."],
        ["Only when a task needs it", "Orbist asks the first time this computer is busy."]
      ]
    }
  },
  "ORB-28": {
    title: "Fix the framework search path", agent: "codex", place: "here", min: 18, size: "Medium",
    note: "App and widget open on older systems again. Signing is untouched.",
    steps: ["Reproduce", "Fix", "Add a test", "Open a pull request"], at: 4,
    tokens: "307k", branch: "orb-28-search-path",
    files: [["scripts/embed-frameworks.sh", 88, 2], ["src/bundle-search.ts", 24, 6], ["tests/bundle-search.test.ts", 16, 0], ["docs/build.md", 4, 4], ["package.json", 2, 2], ["project.yml", 2, 2]],
    checks: [12, 12],
    card: {
      kind: "merge", ask: "Merge a change",
      // Recorded by Orbist. What the agent says is the note above.
      facts: ["The checks ran on the last commit", "No conflicts with main"],
      you: [["Sign the helper on your Mac", "npm run codesign:local"]],
      crew: ["Update the build notes"]
    }
  },
  "ORB-22": {
    title: "Restore tab history", agent: "pi", place: "here", min: 4, size: "Small",
    note: "Saved conversations reopen in the same project after a restart.",
    steps: ["Reproduce", "Fix", "Check a restart"], at: 3, tokens: "41k", branch: "orb-22-tabs",
    files: [["src/tabs.ts", 19, 7], ["tests/tabs.test.ts", 23, 0]], checks: [3, 3],
    card: { kind: "note", ask: "Finished" }
  },
  "ORB-30": {
    title: "Check the release package", agent: "cursor", place: "studio", min: 7, size: "Medium",
    note: "2 of 9 checks failed. Both need a signing key that studio-mac does not have.",
    steps: ["Build the package", "Run the checks", "Write the summary"], at: 1, tokens: "77k", branch: "orb-30-release",
    files: [], checks: [7, 9],
    card: {
      kind: "failed", ask: "Failed",
      log: "verify package/orbist.zip\n  7 passed, 2 failed\n  FAIL signature: no signing key in the keychain\n  FAIL notarized: skipped, not signed"
    }
  },
  "ORB-26": {
    title: "Verify checkpoint replay", agent: "codex", place: "server", min: 8, size: "Extra large",
    note: "Replaying acknowledged requests through a restart. Four of six checks have passed.",
    steps: ["Read the replay code", "Write the restart test", "Replay requests", "Replay approvals", "Stop it midway", "Report"], at: 4,
    tokens: "221k", branch: "orb-26-replay", files: [["tests/replay.test.ts", 142, 0], ["src/replay.ts", 12, 3]]
  },
  "ORB-29": {
    title: "Shorten the release notes", agent: "gemini", place: "studio", min: 3, size: "Small",
    note: "Cutting the notes to what a user can see.",
    steps: ["Read the changes", "Write", "Check links"], at: 1, tokens: "18k", branch: "orb-29-notes", files: [["CHANGELOG.md", 14, 40]]
  },
  "ORB-33": {
    title: "Draw the empty board", agent: "muse", place: "here", min: 2, size: "Small",
    note: "First version is drawn. Checking it in both themes.",
    steps: ["Draw", "Check both themes"], at: 1, tokens: "22k", branch: "orb-33-empty", files: [["src/board/empty.tsx", 36, 5]]
  },
  "ORB-34": {
    title: "Translate settings labels", agent: "opencode", place: "studio", min: 0, size: "Medium",
    note: "Starts when Draw the empty board is done.",
    steps: ["Collect labels", "Translate", "Check widths"], at: 0, tokens: "0", branch: "orb-34-labels", files: []
  },
  "ORB-27": {
    title: "Audit device access", agent: "claude", place: "server", min: 14, size: "Large",
    note: "Reading every place that checks a grant. Nine of fourteen read.",
    steps: ["List the checks", "Read each one", "Write findings"], at: 1, tokens: "131k", branch: "orb-27-audit", files: []
  },
  "FLD-12": {
    title: "Index field notes", agent: "claude", place: "here", min: 6, size: "Large", project: "fieldnotes",
    note: "Building a local search index from 48 Markdown notes.",
    steps: ["Read the notes", "Build the index", "Check a search"], at: 1, tokens: "64k", files: []
  },
  "FLD-13": {
    title: "Read the trail glossary", agent: "codex", place: "here", min: 2, size: "Medium", project: "fieldnotes",
    note: "Reading the reference folder.", steps: ["Read", "Summarize"], at: 0, tokens: "9k", files: []
  }
};

// These notes are the agent's own words. Notes that Orbist sets later are not.
for (const x of Object.values(TASKS)) x.wrote = x.note;

const EARLIER = [
  ["ORB-21", "Keep drafts per project", "claude", "Yesterday"],
  ["ORB-20", "Name the backup folder", "gemini", "Yesterday"],
  ["ORB-18", "Read quota from the CLI", "codex", "Friday"]
];

const TALK = [
  { me: true, text: "Keep first-run pairing small, and get the grants migration onto staging today." },
  { text: "Antigravity compared two ways to pair and has a question for you. Claude wrote the migration and its dry run passed. It needs your permission to run it on staging." },
  { cards: ["ORB-31", "ORB-24"] },
  { me: true, text: "What about the release package?" },
  { text: "Cursor ran the checks on studio-mac. 7 of 9 passed. The other two need a signing key that studio-mac does not have. You can move the task to this computer, which has the key." },
  { cards: ["ORB-30"] }
];

const KNOWLEDGE = [
  { kind: "Direction", title: "Work belongs to you, on your computers", text: "Orbist keeps work, history and keys on the computers you own. A cloud copy is an option, never a requirement.", used: ["ORB-24", "ORB-31"], from: "You, in conversation", when: "12 days ago" },
  { kind: "Direction", title: "First run has three steps at most", text: "Anything that can wait goes to Settings.", used: ["ORB-24"], from: "You, in conversation", when: "3 days ago" },
  { kind: "Concept", title: "Device grant", text: "What one device may do, and until when. Each command checks it again before it runs.", used: ["ORB-31", "ORB-27"], from: "docs/grants.md", when: "5 days ago" },
  { kind: "Concept", title: "Checkpoint", text: "A copy of a task's changes and last answer that another computer can continue from.", used: ["ORB-26"], from: "docs/checkpoints.md", when: "8 days ago" },
  { kind: "Finding", title: "The signing key exists only on this computer", text: "Release checks fail on studio-mac and home-server because of it.", used: ["ORB-30"], from: "ORB-30", when: "Today" },
  { kind: "Finding", title: "Old grants have no end date", text: "The migration sets them to 90 days.", used: ["ORB-31"], from: "ORB-27", when: "Today" }
];

const ACTIVITY = [
  ["14:32", "claude", "Claude asks to run a command", "ORB-31"],
  ["14:29", "cursor", "Cursor failed 2 of 9 checks", "ORB-30"],
  ["14:27", "you", "You asked about the release package", null],
  ["14:24", "antigravity", "Antigravity asks a question", "ORB-24"],
  ["14:21", "pi", "Pi finished Restore tab history", "ORB-22"],
  ["14:18", "codex", "Codex passed check 4 of 6", "ORB-26"],
  ["14:12", "orbist", "Orbist moved Audit device access to home-server", "ORB-27"],
  ["14:05", "you", "You allowed a command once", "ORB-28"],
  ["13:58", "codex", "Codex opened a pull request", "ORB-28"],
  ["13:50", "orbist", "Orbist started 4 tasks", null]
];

const MISSED = [
  { icon: "circle-alert", tone: "need", title: "Claude needs you", text: "Allow a command for Migrate device grants", act: "card:ORB-31", label: "Review", time: "14:32" },
  { icon: "circle-x", tone: "failed", title: "Cursor failed", text: "Check the release package: 2 of 9 checks", act: "card:ORB-30", label: "Look", time: "14:29" },
  { icon: "circle-check", tone: "done", title: "Pi finished", text: "Restore tab history", act: "card:ORB-22", label: "Look", time: "14:21" },
  { icon: "download", tone: "", title: "Update ready", text: "Orbist 0.2.0 installs when no task runs", act: "set:general", label: "Open", time: "13:40" },
  { icon: "gauge", tone: "", title: "Claude allowance at 62%", text: "Weekly, resets in 3 days 12 hours", act: "set:accounts", label: "Open", time: "12:10" }
];
