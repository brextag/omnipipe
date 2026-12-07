# OmniPipe (`opipe`)

[![npm version](https://img.shields.io/npm/v/omnipipe?color=141413&label=npm)](https://www.npmjs.com/package/omnipipe)
[![License: MIT](https://img.shields.io/badge/license-MIT-141413)](./LICENSE)
[![Website](https://img.shields.io/badge/web-omnipipe.vercel.app-141413)](https://omnipipe.vercel.app)
[![Desktop App](https://img.shields.io/badge/desktop-Rust%20%7E7%20MB-141413)](#desktop-studio-opipe-app)

**One workspace for every AI agent on your machine.**

OmniPipe (`opipe`) is a **zero-dependency CLI** and **~7 MB native Rust (`eframe`/`egui`) desktop studio** that auto-discovers your local CLI agents (`claude`, `codex`, `opencode`, `agy`, custom CLIs), local Ollama models, and Cloud APIs (Gemini, OpenAI, Anthropic, Groq) — then lets you prompt them in parallel or pipe output from one runtime straight into another.

<!-- Drop your 20s demo GIF or screenshot here:
![OmniPipe Desktop Studio](./assets/demo.gif)
-->

---

## Install

```bash
npm install -g omnipipe
```

Requirements:
- **CLI**: Node.js 18+
- **Desktop Studio (`opipe app`)**: Instant prebuilt native binary on Windows (`6.98 MB`); auto-builds with Rust (`cargo`) on first run on macOS & Linux.

---

## Quickstart

```bash
# 1. Auto-detect installed CLI agents, Ollama models, and API keys
opipe scan

# 2. Launch the interactive terminal prompt studio
opipe

# 3. Launch the native Rust multi-pane Desktop Studio
opipe app

# 4. Pipe one agent's output straight into another
opipe pipe "Design a rate limiter in Rust" --chain cli:codex,cli:claude

# 5. Sign in & manage your synced OmniPipe Cloud Account
opipe login
opipe account
```

---

## Why OmniPipe?

- **Zero Electron bloat**: The native desktop studio is compiled Rust (`eframe`/`egui`) at **~7 MB**, not a 300 MB Chromium wrapper.
- **Unifies CLI agents + local models + APIs**: Works with the agents already authenticated on your machine (`claude`, `codex`, `opencode`, `agy`, or any custom CLI via `opipe add-cli`).
- **Parallel Workspace Grid + Sequential Pipe Chains**: Broadcast one prompt to multiple agents side-by-side in `opipe app`, or chain outputs sequentially with `opipe pipe`.
- **Single local config**: CLI, TUI, and Desktop Studio all share `~/.omnipipe/config.json`.
- **Optional Cloud Account**: Sign in with Google or Email at [omnipipe.vercel.app/account.html](https://omnipipe.vercel.app/account.html) and manage sessions with `opipe login`, `opipe account`, and the **Account** tab in `opipe app`.

---

## CLI Commands

| Command | Description |
| --- | --- |
| `opipe` / `opipe tui` | Launch the interactive terminal prompt studio |
| `opipe app` | Launch the native Rust OmniPipe Desktop Studio |
| `opipe scan` | Scan for CLI agents, Ollama models, and API keys |
| `opipe run "<prompt>"` | Run a prompt on the default or `--to <backend>` target |
| `opipe pipe "<prompt>" -c <b1,b2>` | Pipe output sequentially across backends |
| `opipe use <backend_id>` | Set the default backend (e.g. `cli:claude`, `api:gemini`) |
| `opipe model [name]` | List or switch the active model for a backend |
| `opipe add-cli <name> [-f flag]` | Register any custom CLI agent |
| `opipe remove-cli <name>` | Remove a custom CLI agent from config |
| `opipe auth <provider> <key>` | Save an API key (`gemini`, `openai`, `anthropic`, `groq`) |
| `opipe login` | Sign in to your OmniPipe cloud account via browser |
| `opipe account [action]` | Account manager (`status`, `open`, `login`, `logout`, `refresh`, `clear-license`) |
| `opipe whoami` | Show currently signed-in account and plan |
| `opipe logout` | Revoke and sign out of the current terminal session |

---

## Supported Backends

| Prefix | Backends | Transport |
| --- | --- | --- |
| `cli:*` | `cli:claude`, `cli:codex`, `cli:opencode`, `cli:agy`, `cli:ollama`, + any custom CLI (`opipe add-cli`) | Local subprocess |
| `ollama:*` | Any model served by `http://localhost:11434` (`ollama:llama3.2`, etc.) | Local HTTP |
| `api:*` | `api:gemini`, `api:openai`, `api:anthropic`, `api:groq` | Direct HTTPS (BYOK) |

---

## Desktop Studio (`opipe app`)

Inside `opipe app`, you get four tabs backed by `~/.omnipipe/config.json`:
1. **Workspace Grid** — Run multiple agents side-by-side, broadcast prompts, maximize panes, and switch per-pane models.
2. **Pipe Chain** — Click backends to compose sequential pipelines (`Stage 1 → Stage 2 → ...`).
3. **API Keys** — Configure Gemini, OpenAI, Anthropic, and Groq keys locally.
4. **Account** — Browser sign-in (`Google` / `Email`), live plan sync, web dashboard shortcut, sign out, and local overrides.

### Building `omnipipe-desktop` from Source

```bash
cd omnipipe-desktop
cargo build --release
```

To sync the compiled binary and Rust sources into the npm package:

```bash
cd npm
npm run sync-desktop
```

---

## Repository Structure

```text
├── npm/               # Zero-dependency Node CLI (`opipe` / `omnipipe`) published to npm
├── omnipipe-desktop/  # Native Rust (eframe/egui) multi-pane Desktop Studio
└── opipe/             # Python Typer + Rich CLI implementation
```

---

## Links

- **Website & Account Dashboard**: [omnipipe.vercel.app](https://omnipipe.vercel.app)
- **npm Package**: [npmjs.com/package/omnipipe](https://www.npmjs.com/package/omnipipe)
- **Issues & Feature Requests**: [github.com/brextag/omnipipe/issues](https://github.com/brextag/omnipipe/issues)

---

## License

MIT — see [LICENSE](./LICENSE).
