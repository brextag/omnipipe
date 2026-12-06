# ⚡ OmniPipe (`opipe`)

**OmniPipe** is a unified AI agent router and multiplexer for Windows, Linux, and macOS. It automatically scans your machine for installed local CLI agents (`agy`, `ollama`, `claude`, `codex`, `craft-anything`, `opencode`), local Ollama models (`http://localhost:11434/api/tags`), and configured Cloud API keys (`gemini`, `openai`, `anthropic`, `groq`), letting you execute prompts or pipe outputs across any combination of backends.

---

## Installation

```bash
pip install -e .
```

---

## Core Commands

### 1. Scan for Available Backends
```bash
opipe scan
```
Displays an obsidian/cobalt-blue Rich table of all detected CLI agents, local Ollama models, Cloud API keys, the active default badge, and Free/Pro tier status.

### 2. Configure Cloud API Keys
```bash
opipe auth gemini <YOUR_GEMINI_API_KEY>
opipe auth openai <YOUR_OPENAI_API_KEY>
opipe auth anthropic <YOUR_ANTHROPIC_API_KEY>
opipe auth groq <YOUR_GROQ_API_KEY>
```
Keys are stored in `~/.omnipipe/config.json` (or automatically detected from `GEMINI_API_KEY`, `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `GROQ_API_KEY` environment variables).

### 3. Set Default Backend
```bash
opipe use api:gemini
# or
opipe use ollama:llama3.2
# or
opipe use cli:agy
```

### 4. Run a Prompt
```bash
# Run on the configured default backend
opipe run "Explain async generators in Python"

# Run on a specific target backend
opipe run "Write a FastAPI healthcheck endpoint" --to api:gemini

# Smart auto-routing (Pro feature)
opipe run "Summarize this private .env configuration" --auto
```

### 5. Pipe Output Between Backends
```bash
# 2-step pipeline (Free & Pro)
opipe pipe "Draft a Rust CLI argument parser" --chain ollama:llama3.2,api:gemini

# Multi-hop pipeline (3+ steps — Pro feature)
opipe pipe "Design a distributed rate limiter" --chain ollama:llama3.2,api:gemini,api:anthropic
```

### 6. Activate OmniPipe Pro
```bash
# Activate with a Lemon Squeezy license key
opipe activate <YOUR_LICENSE_KEY>

# Or test Pro features locally with the developer override key
opipe activate OPIPE-DEV-PRO
```
