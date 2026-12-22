# Where the icons come from

Agent icons are copied unchanged from [stablyai/orca](https://github.com/stablyai/orca) at `42c50570bb6a78e90d728960df73b125277e77c5`, MIT, Copyright (c) 2026 Lovecast Inc. ([license](../licenses/orca-MIT.txt)). The marks belong to their owners. Use them only to say which agent did something.

| Agent | Here | In Orca |
| --- | --- | --- |
| Antigravity, Muse, Gemini, Cursor, Kimi | `agents/<name>.png` | `src/shared/agent-icons/<name>.png` |
| Qwen Code | `agents/qwen-code.png` | `src/shared/agent-icons/qwen-code.png` |
| Claude | `AGENT_GLYPHS.claude` in `../js/icons.js` | `ClaudeIcon` in `src/renderer/src/components/status-bar/accounts/provider-icons.tsx` |
| Codex | `AGENT_GLYPHS.codex` | `OpenAIIcon` in the same file |
| OpenCode, Grok, Copilot, Pi | `AGENT_GLYPHS.<name>` | `src/renderer/src/components/agent/icons/agent-icon-glyphs.tsx` |

`resources/claude.webp` and `resources/opencode.webp` are not used. In Orca they are animated pet characters (`src/renderer/src/components/pet/pet-models.ts`), not agent icons. Orca's own agent icon component draws the vector marks listed above.

Interface icons in `../js/icons.js` are from lucide-static 1.94.0, ISC ([license](../licenses/lucide-ISC.txt)). The Orbist mark is `crates/desktop/assets/brand/tray-template.svg`.

Fonts: Geist (from Orca's `src/renderer/src/assets/fonts`) and Geist Mono (from `mobile/assets/fonts`), OFL 1.1 ([license](../licenses/Geist-OFL.txt)); Noto Sans Arabic 5.3.1 from Fontsource, OFL 1.1 ([license](../licenses/NotoSansArabic-OFL.txt)).
