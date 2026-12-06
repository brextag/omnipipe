"""Unified execution handlers for local Ollama models, Cloud APIs, and CLI agents."""

from __future__ import annotations

import json
import subprocess
import sys
from typing import Any

import httpx
from rich.console import Console
from rich.markdown import Markdown
from rich.panel import Panel

from opipe.detector import CLOUD_PROVIDERS_SPEC, find_binary, get_api_key, get_backend_model, load_config

console = Console()


class RunnerError(Exception):
    """Clean, user-facing execution error without raw tracebacks."""


def execute_backend(
    backend_id: str,
    prompt: str,
    stream: bool = True,
    render_markdown: bool = True,
    model_override: str | None = None,
) -> str:
    """Route and execute a prompt against `ollama:<model>`, `api:<provider>`, or `cli:<agent>` (supports `@<model>` suffix)."""
    clean_id = backend_id.strip()
    inline_model: str | None = None
    if "@" in clean_id:
        clean_id, inline_model = clean_id.split("@", 1)
        clean_id = clean_id.strip()
        inline_model = inline_model.strip() or None

    if ":" not in clean_id:
        raise RunnerError(
            f"Invalid backend ID '{clean_id}'. Expected format: 'ollama:<model>', 'api:<provider>', or 'cli:<agent>'."
        )

    effective_model = model_override or inline_model or get_backend_model(clean_id)

    prefix, target = clean_id.split(":", 1)
    prefix = prefix.lower().strip()
    target = target.strip()

    if prefix == "ollama":
        return _run_ollama(effective_model or target, prompt, stream=stream)
    elif prefix == "api":
        return _run_cloud_api(
            target.lower(),
            prompt,
            stream=stream,
            render_markdown=render_markdown,
            model_override=effective_model,
        )
    elif prefix == "cli":
        return _run_cli_agent(target.lower(), prompt, stream=stream, model_override=effective_model)
    else:
        raise RunnerError(
            f"Unknown backend prefix '{prefix}' in '{clean_id}'. Use 'ollama:', 'api:', or 'cli:'."
        )


def _run_ollama(model_name: str, prompt: str, stream: bool = True) -> str:
    """Execute a prompt against local Ollama daemon (`http://localhost:11434/api/generate`)."""
    if not model_name:
        raise RunnerError("Ollama model name cannot be empty (e.g., 'ollama:llama3.2').")

    url = "http://localhost:11434/api/generate"
    payload = {
        "model": model_name,
        "prompt": prompt,
        "stream": True,
    }

    chunks: list[str] = []
    try:
        with httpx.Client(timeout=httpx.Timeout(120.0, connect=3.0)) as client:
            with client.stream("POST", url, json=payload) as resp:
                if resp.status_code == 404:
                    raise RunnerError(
                        f"Ollama model '{model_name}' not found locally. Run `ollama pull {model_name}` first."
                    )
                if resp.status_code >= 400:
                    body = resp.read().decode("utf-8", errors="replace")
                    raise RunnerError(f"Ollama HTTP {resp.status_code}: {body}")

                for line in resp.iter_lines():
                    if not line:
                        continue
                    try:
                        data = json.loads(line)
                    except json.JSONDecodeError:
                        continue
                    if "error" in data:
                        raise RunnerError(f"Ollama error: {data['error']}")
                    token = data.get("response", "")
                    if token:
                        chunks.append(token)
                        if stream:
                            sys.stdout.write(token)
                            sys.stdout.flush()
                    if data.get("done"):
                        break

        if stream and chunks:
            sys.stdout.write("\n")
            sys.stdout.flush()

        return "".join(chunks).strip()

    except httpx.ConnectError:
        raise RunnerError(
            "Could not connect to local Ollama server at http://localhost:11434. Is `ollama serve` running?"
        )
    except httpx.TimeoutException:
        raise RunnerError("Connection to local Ollama server timed out.")
    except httpx.RequestError as exc:
        raise RunnerError(f"Network error communicating with Ollama: {exc}")


def _run_cloud_api(
    provider: str,
    prompt: str,
    stream: bool = True,
    render_markdown: bool = True,
    model_override: str | None = None,
) -> str:
    """Execute a prompt against a cloud provider (`gemini`, `openai`, `groq`, `anthropic`)."""
    if provider not in CLOUD_PROVIDERS_SPEC:
        valid = ", ".join(CLOUD_PROVIDERS_SPEC.keys())
        raise RunnerError(f"Unsupported cloud API provider '{provider}'. Supported: {valid}")

    api_key, _ = get_api_key(provider)
    if not api_key:
        env_var = CLOUD_PROVIDERS_SPEC[provider]["env_var"]
        raise RunnerError(
            f"No API key configured for 'api:{provider}'. "
            f"Run `opipe auth {provider} <YOUR_KEY>` or set `{env_var}`."
        )

    resolved_model = model_override or CLOUD_PROVIDERS_SPEC[provider]["default_model"]

    if provider == "gemini":
        output = _call_gemini(api_key, prompt, model=resolved_model)
    elif provider == "openai":
        output = _call_openai_compatible(
            api_key=api_key,
            prompt=prompt,
            url="https://api.openai.com/v1/chat/completions",
            model=resolved_model,
            provider_label="OpenAI",
        )
    elif provider == "groq":
        output = _call_openai_compatible(
            api_key=api_key,
            prompt=prompt,
            url="https://api.groq.com/openai/v1/chat/completions",
            model=resolved_model,
            provider_label="Groq",
        )
    elif provider == "anthropic":
        output = _call_anthropic(api_key, prompt, model=resolved_model)
    else:
        raise RunnerError(f"Unsupported provider '{provider}'.")

    if stream:
        if render_markdown:
            console.print(Markdown(output))
        else:
            console.print(output)

    return output.strip()


def _call_gemini(api_key: str, prompt: str, model: str | None = None) -> str:
    """Call Google Gemini REST API."""
    resolved_model = model or CLOUD_PROVIDERS_SPEC["gemini"]["default_model"]
    url = f"https://generativelanguage.googleapis.com/v1beta/models/{resolved_model}:generateContent"
    payload: dict[str, Any] = {
        "contents": [{"parts": [{"text": prompt}]}],
    }
    try:
        with httpx.Client(timeout=60.0) as client:
            resp = client.post(
                url,
                params={"key": api_key},
                json=payload,
                headers={"Content-Type": "application/json"},
            )
            if resp.status_code in (400, 401, 403):
                detail = _extract_json_error(resp)
                raise RunnerError(f"Gemini API authentication/request error (HTTP {resp.status_code}): {detail}")
            if resp.status_code >= 400:
                detail = _extract_json_error(resp)
                raise RunnerError(f"Gemini API error (HTTP {resp.status_code}): {detail}")

            data = resp.json()
            candidates = data.get("candidates") or []
            if not candidates:
                raise RunnerError("Gemini API returned an empty response (no candidates).")
            parts = (candidates[0].get("content") or {}).get("parts") or []
            text = "".join(p.get("text", "") for p in parts).strip()
            return text
    except httpx.TimeoutException:
        raise RunnerError("Request to Google Gemini API timed out.")
    except httpx.RequestError as exc:
        raise RunnerError(f"Network error contacting Google Gemini API: {exc}")


def _call_openai_compatible(
    api_key: str,
    prompt: str,
    url: str,
    model: str,
    provider_label: str,
) -> str:
    """Call OpenAI or Groq chat completions endpoint."""
    payload = {
        "model": model,
        "messages": [{"role": "user", "content": prompt}],
    }
    headers = {
        "Authorization": f"Bearer {api_key}",
        "Content-Type": "application/json",
    }
    try:
        with httpx.Client(timeout=60.0) as client:
            resp = client.post(url, json=payload, headers=headers)
            if resp.status_code in (401, 403):
                detail = _extract_json_error(resp)
                raise RunnerError(f"{provider_label} API key rejected (HTTP {resp.status_code}): {detail}")
            if resp.status_code >= 400:
                detail = _extract_json_error(resp)
                raise RunnerError(f"{provider_label} API error (HTTP {resp.status_code}): {detail}")

            data = resp.json()
            choices = data.get("choices") or []
            if not choices:
                raise RunnerError(f"{provider_label} API returned no choices.")
            message = choices[0].get("message") or {}
            return str(message.get("content", "")).strip()
    except httpx.TimeoutException:
        raise RunnerError(f"Request to {provider_label} API timed out.")
    except httpx.RequestError as exc:
        raise RunnerError(f"Network error contacting {provider_label} API: {exc}")


def _call_anthropic(api_key: str, prompt: str, model: str | None = None) -> str:
    """Call Anthropic Messages API."""
    url = "https://api.anthropic.com/v1/messages"
    resolved_model = model or CLOUD_PROVIDERS_SPEC["anthropic"]["default_model"]
    payload = {
        "model": resolved_model,
        "max_tokens": 4096,
        "messages": [{"role": "user", "content": prompt}],
    }
    headers = {
        "x-api-key": api_key,
        "anthropic-version": "2023-06-01",
        "Content-Type": "application/json",
    }
    try:
        with httpx.Client(timeout=60.0) as client:
            resp = client.post(url, json=payload, headers=headers)
            if resp.status_code in (401, 403):
                detail = _extract_json_error(resp)
                raise RunnerError(f"Anthropic API key rejected (HTTP {resp.status_code}): {detail}")
            if resp.status_code >= 400:
                detail = _extract_json_error(resp)
                raise RunnerError(f"Anthropic API error (HTTP {resp.status_code}): {detail}")

            data = resp.json()
            content_blocks = data.get("content") or []
            texts = [blk.get("text", "") for blk in content_blocks if blk.get("type") == "text"]
            return "".join(texts).strip()
    except httpx.TimeoutException:
        raise RunnerError("Request to Anthropic API timed out.")
    except httpx.RequestError as exc:
        raise RunnerError(f"Network error contacting Anthropic API: {exc}")


def _extract_json_error(resp: httpx.Response) -> str:
    """Safely extract human-readable error message from a failed HTTP response."""
    try:
        data = resp.json()
        if isinstance(data, dict):
            err = data.get("error")
            if isinstance(err, dict):
                return str(err.get("message") or err)
            if isinstance(err, str):
                return err
        return resp.text[:300]
    except Exception:
        return resp.text[:300] or f"HTTP {resp.status_code}"


def _run_cli_agent(
    agent_name: str,
    prompt: str,
    stream: bool = True,
    model_override: str | None = None,
) -> str:
    """Execute a local CLI agent via subprocess (supports built-in and custom CLI agents like `fcc-claude`)."""
    custom_clis = load_config().get("custom_clis", {})
    custom_meta = custom_clis.get(agent_name) if isinstance(custom_clis, dict) else None
    target_bin = (
        custom_meta.get("binary", agent_name)
        if isinstance(custom_meta, dict)
        else agent_name
    )

    binary_path = find_binary(target_bin) or find_binary(agent_name)
    if not binary_path:
        raise RunnerError(
            f"CLI agent binary '{target_bin}' was not found on your system PATH. "
            "Run `opipe scan` or register it with `opipe add-cli <name>`."
        )

    cmd = _build_cli_command(agent_name, binary_path, prompt, model_override=model_override, custom_meta=custom_meta)

    try:
        if stream:
            proc = subprocess.Popen(
                cmd,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
                encoding="utf-8",
                errors="replace",
            )
            captured: list[str] = []
            assert proc.stdout is not None
            for line in proc.stdout:
                captured.append(line)
                sys.stdout.write(line)
                sys.stdout.flush()
            proc.wait(timeout=300)
            full_output = "".join(captured).strip()
            if proc.returncode != 0 and not full_output:
                raise RunnerError(f"CLI agent '{agent_name}' exited with code {proc.returncode}.")
            return full_output
        else:
            completed = subprocess.run(
                cmd,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=300,
            )
            stdout = (completed.stdout or "").strip()
            stderr = (completed.stderr or "").strip()
            if completed.returncode != 0 and not stdout:
                err_detail = stderr or f"exit code {completed.returncode}"
                raise RunnerError(f"CLI agent '{agent_name}' failed: {err_detail}")
            return stdout if stdout else stderr

    except subprocess.TimeoutExpired:
        raise RunnerError(f"CLI agent '{agent_name}' timed out after 300 seconds.")
    except FileNotFoundError:
        raise RunnerError(f"Executable for CLI agent '{agent_name}' could not be launched.")
    except OSError as exc:
        raise RunnerError(f"OS error launching CLI agent '{agent_name}': {exc}")


def _build_cli_command(
    agent_name: str,
    binary_path: str,
    prompt: str,
    model_override: str | None = None,
    custom_meta: dict[str, Any] | None = None,
) -> list[str]:
    """Construct headless command-line arguments for a given CLI agent."""
    if agent_name in ("agy", "claude", "fcc-claude") or "claude" in agent_name:
        cmd = [binary_path]
        if model_override:
            cmd.extend(["--model", model_override])
        flag = custom_meta.get("flag", "-p") if isinstance(custom_meta, dict) else "-p"
        if flag:
            cmd.append(flag)
        cmd.append(prompt)
        return cmd
    if agent_name == "codex":
        cmd = [binary_path]
        if model_override:
            cmd.extend(["--model", model_override])
        cmd.append(prompt)
        return cmd
    if agent_name == "ollama":
        return [binary_path, "run", model_override or "llama3.2", prompt]
    if agent_name == "opencode":
        cmd = [binary_path, "run"]
        if model_override:
            cmd.extend(["--model", model_override])
        cmd.append(prompt)
        return cmd
    cmd = [binary_path]
    if model_override:
        cmd.extend(["--model", model_override])
    flag = custom_meta.get("flag", "-p") if isinstance(custom_meta, dict) else "-p"
    if flag and flag.lower() != "none":
        cmd.append(flag)
    cmd.append(prompt)
    return cmd
