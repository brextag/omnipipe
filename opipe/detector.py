"""Auto-detection of CLI agents, local Ollama models, and Cloud API keys."""

from __future__ import annotations

import json
import os
import shutil
import subprocess
from pathlib import Path
from typing import Any

import httpx

CONFIG_DIR = Path.home() / ".omnipipe"
CONFIG_FILE = CONFIG_DIR / "config.json"

CLI_AGENTS_SPEC: list[dict[str, Any]] = [
    {
        "id": "cli:agy",
        "binary": "agy",
        "name": "Antigravity CLI",
        "headless_args": ["-p"],
    },
    {
        "id": "cli:ollama",
        "binary": "ollama",
        "name": "Ollama CLI",
        "headless_args": ["run"],
    },
    {
        "id": "cli:claude",
        "binary": "claude",
        "name": "Claude Code",
        "headless_args": ["-p"],
    },
    {
        "id": "cli:codex",
        "binary": "codex",
        "name": "OpenAI Codex CLI",
        "headless_args": [],
    },
    {
        "id": "cli:craft-anything",
        "binary": "craft-anything",
        "name": "Craft Anything",
        "headless_args": [],
    },
    {
        "id": "cli:opencode",
        "binary": "opencode",
        "name": "OpenCode CLI",
        "headless_args": [],
    },
    {
        "id": "cli:fcc-claude",
        "binary": "fcc-claude",
        "name": "FCC Claude CLI",
        "headless_args": ["-p"],
    },
]

CLOUD_PROVIDERS_SPEC: dict[str, dict[str, str]] = {
    "gemini": {
        "id": "api:gemini",
        "name": "Google Gemini (gemini-2.5-flash)",
        "env_var": "GEMINI_API_KEY",
        "default_model": "gemini-2.5-flash",
    },
    "openai": {
        "id": "api:openai",
        "name": "OpenAI (gpt-4o-mini)",
        "env_var": "OPENAI_API_KEY",
        "default_model": "gpt-4o-mini",
    },
    "anthropic": {
        "id": "api:anthropic",
        "name": "Anthropic (claude-3-5-sonnet-latest)",
        "env_var": "ANTHROPIC_API_KEY",
        "default_model": "claude-3-5-sonnet-latest",
    },
    "groq": {
        "id": "api:groq",
        "name": "Groq (llama-3.3-70b-versatile)",
        "env_var": "GROQ_API_KEY",
        "default_model": "llama-3.3-70b-versatile",
    },
}


def load_config() -> dict[str, Any]:
    """Load configuration from ~/.omnipipe/config.json."""
    if not CONFIG_FILE.exists():
        return {"api_keys": {}, "default_backend": None, "models": {}, "custom_clis": {}, "license": {}}
    try:
        data = json.loads(CONFIG_FILE.read_text(encoding="utf-8"))
        if not isinstance(data, dict):
            return {"api_keys": {}, "default_backend": None, "models": {}, "custom_clis": {}, "license": {}}
        data.setdefault("api_keys", {})
        data.setdefault("default_backend", None)
        data.setdefault("models", {})
        data.setdefault("custom_clis", {})
        data.setdefault("license", {})
        return data
    except Exception:
        return {"api_keys": {}, "default_backend": None, "models": {}, "custom_clis": {}, "license": {}}


def save_config(config: dict[str, Any]) -> None:
    """Save configuration to ~/.omnipipe/config.json."""
    CONFIG_DIR.mkdir(parents=True, exist_ok=True)
    CONFIG_FILE.write_text(json.dumps(config, indent=2), encoding="utf-8")


def set_api_key(provider: str, api_key: str) -> None:
    """Save an API key for a supported cloud provider."""
    provider_key = provider.lower().strip()
    if provider_key not in CLOUD_PROVIDERS_SPEC:
        valid = ", ".join(CLOUD_PROVIDERS_SPEC.keys())
        raise ValueError(f"Unsupported provider '{provider}'. Choose from: {valid}")
    config = load_config()
    config.setdefault("api_keys", {})[provider_key] = api_key.strip()
    save_config(config)


def get_api_key(provider: str) -> tuple[str | None, str | None]:
    """Retrieve API key and its source ('env' or 'config') for a provider."""
    provider_key = provider.lower().strip()
    spec = CLOUD_PROVIDERS_SPEC.get(provider_key)
    if not spec:
        return None, None
    env_val = os.environ.get(spec["env_var"])
    if env_val and env_val.strip():
        return env_val.strip(), f"env:{spec['env_var']}"
    config = load_config()
    cfg_val = config.get("api_keys", {}).get(provider_key)
    if cfg_val and str(cfg_val).strip():
        return str(cfg_val).strip(), "config.json"
    return None, None


def mask_key(key: str | None) -> str:
    """Mask an API key for safe terminal display."""
    if not key:
        return "Not configured"
    clean = key.strip()
    if len(clean) <= 8:
        return "*" * len(clean)
    return f"{clean[:4]}...{clean[-4:]}"


def get_default_backend() -> str | None:
    """Return the user's configured default backend ID, if any."""
    return load_config().get("default_backend")


def set_default_backend(backend_id: str) -> None:
    """Set the default backend ID in ~/.omnipipe/config.json."""
    config = load_config()
    config["default_backend"] = backend_id.strip()
    save_config(config)


def get_backend_model(backend_id: str) -> str | None:
    """Return the custom model override configured for a backend (e.g., 'cli:agy' or 'api:gemini')."""
    base_id = backend_id.split("@", 1)[0].strip()
    models = load_config().get("models", {})
    if isinstance(models, dict):
        val = models.get(base_id)
        if val and str(val).strip():
            return str(val).strip()
    return None


def set_backend_model(backend_id: str, model_name: str | None) -> None:
    """Save or clear a custom model override for a specific backend in ~/.omnipipe/config.json."""
    base_id = backend_id.split("@", 1)[0].strip()
    config = load_config()
    models = config.setdefault("models", {})
    if not model_name or model_name.strip().lower() in ("default", "reset", "none"):
        models.pop(base_id, None)
    else:
        resolved = resolve_model_alias(base_id, model_name.strip())
        models[base_id] = resolved
    save_config(config)


def resolve_model_alias(backend_id: str, raw_input: str) -> str:
    """Resolve space-separated or shorthand model names (e.g. 'gemini-4-argon high' or 'argon high') to exact model IDs."""
    cleaned = raw_input.strip()
    if not cleaned:
        return cleaned

    available = list_models_for_backend(backend_id)
    avail_ids = {m_id.lower(): m_id for m_id, _ in available}

    # 1. Exact ID match
    if cleaned.lower() in avail_ids:
        return avail_ids[cleaned.lower()]

    # 2. Space-separated hyphenated match (e.g. "gemini-4-argon high" -> "gemini-4-argon-high")
    hyphenated = "-".join(cleaned.lower().split())
    if hyphenated in avail_ids:
        return avail_ids[hyphenated]

    # 3. Shorthand match (e.g. "argon high" -> "gemini-4-argon-high", "neon xhigh" -> "gemini-4-neon-xhigh")
    tokens = [t.lower().strip("()") for t in cleaned.split() if t.strip("()")]
    if tokens and available:
        for m_id, m_label in available:
            haystack = f"{m_id.lower()} {m_label.lower()}"
            if all(tok in haystack.replace("(", " ").replace(")", " ").split() or tok in m_id.lower().split("-") for tok in tokens):
                return m_id

    return hyphenated if " " in cleaned else cleaned


_MODELS_CACHE: dict[str, list[tuple[str, str]]] = {}

KNOWN_BACKEND_MODELS: dict[str, list[tuple[str, str]]] = {
    "cli:claude": [
        ("sonnet", "Claude Sonnet (Default alias)"),
        ("opus", "Claude Opus (Latest alias)"),
        ("haiku", "Claude Haiku (Fast alias)"),
        ("claude-sonnet-4-5", "Claude Sonnet 4.5"),
        ("claude-opus-4-1", "Claude Opus 4.1"),
        ("claude-3-5-sonnet-latest", "Claude 3.5 Sonnet"),
    ],
    "cli:codex": [
        ("o4-mini", "OpenAI o4-mini (Default)"),
        ("o3", "OpenAI o3"),
        ("gpt-4.1", "OpenAI GPT-4.1"),
        ("gpt-4o", "OpenAI GPT-4o"),
    ],
    "api:gemini": [
        ("gemini-2.5-flash", "Gemini 2.5 Flash (Default)"),
        ("gemini-2.5-pro", "Gemini 2.5 Pro"),
        ("gemini-2.0-flash", "Gemini 2.0 Flash"),
    ],
    "api:openai": [
        ("gpt-4o-mini", "GPT-4o Mini (Default)"),
        ("gpt-4o", "GPT-4o"),
        ("gpt-4.1", "GPT-4.1"),
        ("o4-mini", "o4-mini"),
    ],
    "api:anthropic": [
        ("claude-3-5-sonnet-latest", "Claude 3.5 Sonnet (Default)"),
        ("claude-3-7-sonnet-latest", "Claude 3.7 Sonnet"),
        ("claude-3-5-haiku-latest", "Claude 3.5 Haiku"),
    ],
    "api:groq": [
        ("llama-3.3-70b-versatile", "Llama 3.3 70B Versatile (Default)"),
        ("llama-3.1-8b-instant", "Llama 3.1 8B Instant"),
        ("mixtral-8x7b-32768", "Mixtral 8x7B"),
    ],
}


def list_models_for_backend(backend_id: str, refresh: bool = False) -> list[tuple[str, str]]:
    """Return available (model_id, display_name) pairs for a backend, querying live CLIs (`agy models`, `opencode models`, Ollama)."""
    base_id = backend_id.split("@", 1)[0].strip().lower()
    if not refresh and base_id in _MODELS_CACHE:
        return _MODELS_CACHE[base_id]

    models: list[tuple[str, str]] = []

    if base_id == "cli:agy":
        bin_path = find_binary("agy")
        if bin_path:
            try:
                res = subprocess.run(
                    [bin_path, "models"],
                    capture_output=True,
                    text=True,
                    encoding="utf-8",
                    errors="replace",
                    timeout=10,
                )
                for line in (res.stdout or "").splitlines():
                    clean = line.strip()
                    if not clean or clean.lower().startswith("fetching"):
                        continue
                    if "\t" in clean:
                        m_id, m_label = clean.split("\t", 1)
                        models.append((m_id.strip(), m_label.strip()))
                    else:
                        parts = clean.split(maxsplit=1)
                        models.append((parts[0], parts[1] if len(parts) > 1 else parts[0]))
            except Exception:
                pass
        if not models:
            models = [
                ("gemini-4-argon-medium", "Gemini 4 Argon (Medium)"),
                ("gemini-4-argon-high", "Gemini 4 Argon (High)"),
                ("gemini-4-neon-high", "Gemini 4 Neon (High)"),
                ("gemini-4-carbon-high", "Gemini 4 Carbon (High)"),
                ("gemini-4-hydrogen-high", "Gemini 4 Hydrogen (High)"),
                ("gemini-3.8-flash-high", "Gemini 3.8 Flash (High)"),
                ("claude-sonnet-5-5-high", "Claude Sonnet 5.5 (High)"),
                ("claude-opus-5-5-high", "Claude Opus 5.5 (High)"),
            ]

    elif base_id == "cli:opencode":
        bin_path = find_binary("opencode")
        if bin_path:
            try:
                res = subprocess.run(
                    [bin_path, "models"],
                    capture_output=True,
                    text=True,
                    encoding="utf-8",
                    errors="replace",
                    timeout=8,
                )
                for line in (res.stdout or "").splitlines():
                    clean = line.strip()
                    if clean and not clean.lower().startswith("fetching"):
                        models.append((clean, "OpenCode Model"))
            except Exception:
                pass

    elif base_id.startswith("ollama:") or base_id == "cli:ollama":
        for item in detect_ollama_models():
            m_name = item.get("model", "")
            if m_name:
                models.append((m_name, item.get("detail", "Local Ollama")))

    elif base_id in KNOWN_BACKEND_MODELS:
        models = list(KNOWN_BACKEND_MODELS[base_id])
    elif "claude" in base_id:
        models = list(KNOWN_BACKEND_MODELS["cli:claude"])

    _MODELS_CACHE[base_id] = models
    return models


def _build_search_path() -> str:
    """Construct extended search PATH including Windows/Unix user binary folders."""
    home = Path.home()
    extra_dirs: list[Path] = [
        home / ".cargo" / "bin",
        home / ".local" / "bin",
        home / "AppData" / "Roaming" / "npm",
        home / "AppData" / "Local" / "agy" / "bin",
        home / "AppData" / "Local" / "Programs",
        home / "AppData" / "Local" / "Programs" / "Ollama",
        home / "AppData" / "Local" / "Programs" / "Antigravity",
        home / "AppData" / "Local" / "Programs" / "Antigravity" / "bin",
        home / "AppData" / "Local" / "Programs" / "claude",
    ]

    programs_dir = home / "AppData" / "Local" / "Programs"
    if programs_dir.is_dir():
        try:
            for child in programs_dir.iterdir():
                if child.is_dir():
                    extra_dirs.append(child)
                    bin_sub = child / "bin"
                    if bin_sub.is_dir():
                        extra_dirs.append(bin_sub)
                    res_bin = child / "resources" / "app" / "bin"
                    if res_bin.is_dir():
                        extra_dirs.append(res_bin)
        except OSError:
            pass

    current_path = os.environ.get("PATH", "")
    path_parts = [p for p in current_path.split(os.pathsep) if p]
    seen = {os.path.normcase(p) for p in path_parts}

    for d in extra_dirs:
        d_str = str(d)
        norm = os.path.normcase(d_str)
        if norm not in seen and d.exists():
            path_parts.append(d_str)
            seen.add(norm)

    return os.pathsep.join(path_parts)


def find_binary(binary_name: str) -> str | None:
    """Find a CLI binary across system PATH and extended user binary paths."""
    search_path = _build_search_path()
    found = shutil.which(binary_name, path=search_path)
    return found


def detect_cli_agents() -> list[dict[str, Any]]:
    """Scan system and user binary directories for built-in and user-added custom CLI agents."""
    search_path = _build_search_path()
    results: list[dict[str, Any]] = []
    seen_ids: set[str] = set()

    for spec in CLI_AGENTS_SPEC:
        binary_path = shutil.which(spec["binary"], path=search_path)
        seen_ids.add(spec["id"])
        results.append(
            {
                "id": spec["id"],
                "type": "CLI Agent",
                "binary": spec["binary"],
                "name": spec["name"],
                "available": binary_path is not None,
                "path": binary_path,
                "headless_args": spec["headless_args"],
                "detail": binary_path if binary_path else "Not found in PATH",
            }
        )

    custom_clis = load_config().get("custom_clis", {})
    if isinstance(custom_clis, dict):
        for name, meta in custom_clis.items():
            clean_name = name.strip().removeprefix("cli:")
            if not clean_name:
                continue
            cid = f"cli:{clean_name}"
            if cid in seen_ids:
                continue
            seen_ids.add(cid)
            binary = meta.get("binary", clean_name) if isinstance(meta, dict) else clean_name
            flag = meta.get("flag", "-p") if isinstance(meta, dict) else "-p"
            binary_path = shutil.which(binary, path=search_path) or (binary if Path(binary).exists() else None)
            results.append(
                {
                    "id": cid,
                    "type": "Custom CLI",
                    "binary": binary,
                    "name": f"Custom CLI ({clean_name})",
                    "available": binary_path is not None,
                    "path": binary_path,
                    "headless_args": [flag] if flag else [],
                    "detail": binary_path if binary_path else f"Not found ({binary})",
                }
            )

    return results


def add_custom_cli(name: str, binary: str | None = None, flag: str = "-p") -> str:
    """Register a custom CLI agent in ~/.omnipipe/config.json and return its backend ID (`cli:<name>`)."""
    clean_name = name.strip().removeprefix("cli:")
    if not clean_name:
        raise ValueError("CLI name cannot be empty.")
    config = load_config()
    custom_clis = config.setdefault("custom_clis", {})
    custom_clis[clean_name] = {
        "binary": (binary or clean_name).strip(),
        "flag": flag.strip(),
    }
    save_config(config)
    return f"cli:{clean_name}"


def remove_custom_cli(name: str) -> bool:
    """Remove a custom CLI agent from ~/.omnipipe/config.json."""
    clean_name = name.strip().removeprefix("cli:")
    config = load_config()
    custom_clis = config.get("custom_clis", {})
    if isinstance(custom_clis, dict) and clean_name in custom_clis:
        custom_clis.pop(clean_name, None)
        save_config(config)
        return True
    return False


def detect_ollama_models(timeout: float = 0.8) -> list[dict[str, Any]]:
    """Probe local Ollama daemon at http://localhost:11434/api/tags."""
    url = "http://localhost:11434/api/tags"
    models: list[dict[str, Any]] = []
    try:
        with httpx.Client(timeout=timeout) as client:
            resp = client.get(url)
            resp.raise_for_status()
            payload = resp.json()
            for item in payload.get("models", []):
                name = item.get("name", "")
                if not name:
                    continue
                size_bytes = item.get("size", 0)
                size_gb = f"{size_bytes / (1024 ** 3):.1f} GB" if size_bytes else "local"
                details = item.get("details", {}) or {}
                param_size = details.get("parameter_size", "")
                meta = f"{param_size} ({size_gb})".strip() if param_size else size_gb
                models.append(
                    {
                        "id": f"ollama:{name}",
                        "type": "Local Model",
                        "name": f"Ollama ({name})",
                        "model": name,
                        "available": True,
                        "detail": f"http://localhost:11434 [{meta}]",
                    }
                )
    except Exception:
        pass
    return models


def detect_cloud_apis() -> list[dict[str, Any]]:
    """Detect configured Cloud API keys from environment variables or config.json."""
    results: list[dict[str, Any]] = []
    for provider, spec in CLOUD_PROVIDERS_SPEC.items():
        key, source = get_api_key(provider)
        masked = mask_key(key)
        detail = f"{masked} ({source})" if key else f"Missing ({spec['env_var']})"
        results.append(
            {
                "id": spec["id"],
                "type": "Cloud API",
                "provider": provider,
                "name": spec["name"],
                "available": key is not None,
                "masked_key": masked,
                "source": source,
                "detail": detail,
            }
        )
    return results


def scan_all_backends() -> dict[str, Any]:
    """Perform a full scan of CLI agents, local Ollama models, and Cloud APIs."""
    cli_agents = detect_cli_agents()
    ollama_models = detect_ollama_models()
    cloud_apis = detect_cloud_apis()
    default_backend = get_default_backend()

    all_items = cli_agents + ollama_models + cloud_apis
    available_ids = [item["id"] for item in all_items if item["available"]]

    return {
        "cli_agents": cli_agents,
        "ollama_models": ollama_models,
        "cloud_apis": cloud_apis,
        "all": all_items,
        "available_ids": available_ids,
        "default_backend": default_backend,
    }
