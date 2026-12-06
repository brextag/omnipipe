# OmniPipe (`opipe`)

**OmniPipe** is a unified AI agent router and multiplexer for **macOS** and **Windows** (plus Linux CLI). It scans your machine for installed local CLI agents (`agy`, `claude`, `fcc-claude`, `codex`, `opencode`, `ollama`, `craft-anything`), local Ollama models (`http://localhost:11434`), and configured Cloud API keys (`gemini`, `openai`, `anthropic`, `groq`), letting you execute prompts, switch models, or pipe outputs across any combination of backends.

## Requirements

- **Node.js >= 18**
- **Rust (`cargo` via [rustup.rs](https://rustup.rs))** — required to auto-compile the native Rust Desktop Studio (`opipe app`) on first run on macOS/Linux (Windows ships with the prebuilt `.exe` bundled).

## Install

```bash
npm install -g omnipipe
```

Both `opipe` and `omnipipe` are installed globally with zero npm runtime dependencies.

## Quick Start

```bash
# Launch the interactive prompt studio
opipe

# Launch the native Rust Desktop Studio (auto-builds on macOS first run)
opipe app

# Force rebuild the cached desktop binary (macOS/Linux)
opipe app --rebuild

# Scan detected CLI agents, Ollama models, and Cloud API keys
opipe scan

# Save a Cloud API key to ~/.omnipipe/config.json
opipe auth gemini <YOUR_API_KEY>

# Set your default backend (and optional model)
opipe use cli:agy
opipe use api:gemini --model gemini-2.5-pro

# Run a prompt
opipe run "Explain async iterators in JavaScript"

# Pipe output across backends
opipe pipe "Draft a CLI parser" --chain cli:agy,cli:claude

# Register a custom CLI agent
opipe add-cli fcc-claude --flag -p

# List or switch models for the active backend
opipe model
opipe model gemini-2.5-pro
```

## Configuration

Settings, API keys, custom CLI definitions, and cached macOS desktop binaries are stored in `~/.omnipipe/`.
