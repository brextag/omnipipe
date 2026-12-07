"""OmniPipe CLI entrypoint (`opipe`) with minimalist modern styling."""

from __future__ import annotations

import sys
from typing import Optional

import typer
from rich import box
from rich.console import Console
from rich.table import Table

from opipe.detector import (
    CLOUD_PROVIDERS_SPEC,
    add_custom_cli,
    find_binary,
    get_backend_model,
    get_default_backend,
    mask_key,
    remove_custom_cli,
    scan_all_backends,
    set_api_key,
    set_backend_model,
    set_default_backend,
)
from opipe.account import (
    fetch_account_status,
    get_saved_account,
    login_with_browser,
    logout_account,
    run_account_action,
)
from opipe.license import activate_license, get_license_status, is_pro
from opipe.runners import RunnerError, execute_backend

for _stream in (sys.stdout, sys.stderr):
    if hasattr(_stream, "reconfigure"):
        try:
            _stream.reconfigure(encoding="utf-8", errors="replace")
        except Exception:
            pass

console = Console()

app = typer.Typer(
    name="opipe",
    help="OmniPipe — Minimalist AI agent router and multiplexer for local CLI agents, Ollama models, and cloud APIs.",
    add_completion=False,
    invoke_without_command=True,
    rich_markup_mode="rich",
)

PRIVATE_KEYWORDS = (
    "private",
    "secret",
    "password",
    "token",
    "api_key",
    "apikey",
    "credential",
    "confidential",
    "ssn",
    "internal",
    "local",
    ".env",
)


@app.callback()
def main_callback(
    ctx: typer.Context,
    new_window: bool = typer.Option(
        False,
        "--window",
        "-w",
        help="Open the interactive OmniPipe terminal prompt studio in a dedicated console window.",
    ),
) -> None:
    """Launch the interactive prompt box when `opipe` is invoked with no subcommand."""
    if ctx.invoked_subcommand is None:
        from opipe.tui import launch_new_window, run_interactive_shell

        if new_window:
            launch_new_window()
        else:
            run_interactive_shell()


@app.command("app")
def app_cmd() -> None:
    """Launch the native Rust OmniPipe Desktop application."""
    from pathlib import Path
    import subprocess

    pkg_root = Path(__file__).resolve().parent.parent
    candidates = [
        pkg_root / "omnipipe-desktop" / "target" / "release" / "omnipipe-desktop.exe",
        pkg_root / "omnipipe-desktop" / "target" / "debug" / "omnipipe-desktop.exe",
        pkg_root / "omnipipe-desktop" / "target" / "release" / "omnipipe-desktop",
        pkg_root / "omnipipe-desktop" / "target" / "debug" / "omnipipe-desktop",
    ]
    for exe in candidates:
        if exe.exists():
            subprocess.Popen([str(exe)], cwd=str(Path.cwd()))
            console.print(f"[#a1a1aa]✓ Launched OmniPipe Desktop[/#a1a1aa] [dim]({exe.name})[/dim]")
            return

    console.print(
        "[#ef4444]✕ OmniPipe Desktop binary not found. Build it with `cargo build --release` inside `omnipipe-desktop/`.[/#ef4444]"
    )
    raise typer.Exit(code=1)


@app.command("tui")
def tui_cmd(
    new_window: bool = typer.Option(
        False,
        "--window",
        "-w",
        help="Spawn a separate console window for the interactive session.",
    ),
) -> None:
    """Launch the interactive prompt box and agent router."""
    from opipe.tui import launch_new_window, run_interactive_shell

    if new_window:
        launch_new_window()
    else:
        run_interactive_shell()


def _resolve_auto_backend(prompt: str, scan_data: dict) -> tuple[str, str]:
    """Select optimal backend automatically based on prompt privacy, length, and available backends."""
    available: list[str] = scan_data["available_ids"]
    if not available:
        raise RunnerError(
            "No available backends detected. Configure an API key with `opipe auth` or install Ollama / a CLI agent."
        )

    prompt_lower = prompt.lower()
    is_private = any(kw in prompt_lower for kw in PRIVATE_KEYWORDS)
    is_short = len(prompt.strip()) < 220

    local_ollama = [b for b in available if b.startswith("ollama:")]
    local_cli = [b for b in available if b.startswith("cli:")]
    cloud_apis = [b for b in available if b.startswith("api:")]

    if is_private:
        if local_ollama:
            return local_ollama[0], "private content -> local ollama"
        if local_cli:
            return local_cli[0], "private content -> local cli"

    if is_short:
        if local_ollama:
            return local_ollama[0], "short prompt -> local ollama"
        if "api:groq" in cloud_apis:
            return "api:groq", "short prompt -> groq"
        if "api:gemini" in cloud_apis:
            return "api:gemini", "short prompt -> gemini-2.5-flash"

    for preferred in ("api:gemini", "api:anthropic", "api:openai", "api:groq", "cli:agy", "cli:claude"):
        if preferred in available:
            return preferred, f"complex prompt ({len(prompt)} chars) -> {preferred}"

    return available[0], f"first available ({available[0]})"


@app.command("scan")
def scan_cmd(
    show_header: bool = typer.Option(True, hidden=True),
) -> None:
    """Scan your PC for installed CLI agents, local Ollama models, and configured Cloud APIs."""
    from opipe.tui import render_minimal_header

    data = scan_all_backends()
    default_id = data["default_backend"] or (data["available_ids"][0] if data["available_ids"] else "none")
    tier_info = get_license_status()

    if show_header:
        render_minimal_header(default_id, scan_data=data, compact=True)

    table = Table(
        box=box.SIMPLE,
        border_style="#3f3f46",
        header_style="bold #a1a1aa",
        pad_edge=False,
        expand=True,
    )
    table.add_column("Backend", style="bold #f4f4f5", no_wrap=True)
    table.add_column("Type", style="#71717a", no_wrap=True)
    table.add_column("Engine", style="#a1a1aa")
    table.add_column("Status", no_wrap=True)
    table.add_column("Default", no_wrap=True)
    table.add_column("Source / Path", style="#71717a")

    for item in data["cli_agents"]:
        status = "[#22c55e]● ready[/#22c55e]" if item["available"] else "[#52525b]○ missing[/#52525b]"
        is_def = "[bold #f4f4f5]default[/bold #f4f4f5]" if item["id"] == data["default_backend"] else ""
        table.add_row(item["id"], "cli", item["name"], status, is_def, str(item["detail"]))

    if data["ollama_models"]:
        for item in data["ollama_models"]:
            status = "[#22c55e]● online[/#22c55e]"
            is_def = "[bold #f4f4f5]default[/bold #f4f4f5]" if item["id"] == data["default_backend"] else ""
            table.add_row(item["id"], "ollama", item["name"], status, is_def, str(item["detail"]))
    else:
        table.add_row(
            "ollama:*",
            "ollama",
            "Local Daemon",
            "[#52525b]○ offline[/#52525b]",
            "",
            "localhost:11434",
        )

    for item in data["cloud_apis"]:
        status = "[#22c55e]● configured[/#22c55e]" if item["available"] else "[#52525b]○ unset[/#52525b]"
        is_def = "[bold #f4f4f5]default[/bold #f4f4f5]" if item["id"] == data["default_backend"] else ""
        table.add_row(item["id"], "api", item["name"], status, is_def, str(item["detail"]))

    console.print(table)
    console.print()

    total_ready = len(data["available_ids"])
    default_label = data["default_backend"] or "none"
    tier_label = "pro" if tier_info["active"] else "free"
    console.print(
        f"[#71717a]ready:[/#71717a] [#e4e4e7]{total_ready}[/#e4e4e7]  [dim]·[/dim]  "
        f"[#71717a]default:[/#71717a] [#e4e4e7]{default_label}[/#e4e4e7]  [dim]·[/dim]  "
        f"[#71717a]tier:[/#71717a] [#e4e4e7]{tier_label}[/#e4e4e7]\n"
    )


@app.command("auth")
def auth_cmd(
    provider: str = typer.Argument(..., help="Cloud provider name: gemini, openai, anthropic, or groq."),
    api_key: str = typer.Argument(..., help="API key to save in ~/.omnipipe/config.json."),
) -> None:
    """Save a Cloud API key for `gemini`, `openai`, `anthropic`, or `groq`."""
    provider_clean = provider.lower().strip()
    if provider_clean not in CLOUD_PROVIDERS_SPEC:
        valid = ", ".join(CLOUD_PROVIDERS_SPEC.keys())
        console.print(f"[#ef4444]✕ Invalid provider '{provider}'. Choose from: {valid}[/#ef4444]")
        raise typer.Exit(code=1)

    set_api_key(provider_clean, api_key)
    masked = mask_key(api_key)
    backend_id = CLOUD_PROVIDERS_SPEC[provider_clean]["id"]
    console.print(
        f"[#a1a1aa]✓ Saved key for[/#a1a1aa] [bold #f4f4f5]{backend_id}[/bold #f4f4f5] "
        f"[dim]({masked} -> ~/.omnipipe/config.json)[/dim]"
    )


@app.command("add-cli")
def add_cli_cmd(
    name: str = typer.Argument(..., help="Custom CLI binary name (e.g., 'fcc-claude')."),
    binary: Optional[str] = typer.Option(
        None,
        "--binary",
        "-b",
        help="Optional executable name or full path (defaults to <name>).",
    ),
    flag: str = typer.Option(
        "-p",
        "--flag",
        "-f",
        help="Headless prompt flag passed before the prompt (default: '-p'; pass 'none' for positional).",
    ),
) -> None:
    """Register any custom CLI agent (e.g., `opipe add-cli fcc-claude`) in `~/.omnipipe/config.json`."""
    backend_id = add_custom_cli(name, binary=binary, flag=flag)
    resolved = find_binary((binary or name).strip().removeprefix("cli:"))
    status_str = f"ready at {resolved}" if resolved else "saved (binary not yet in PATH)"
    console.print(
        f"[#a1a1aa]✓ Added custom CLI[/#a1a1aa] [bold #f4f4f5]{backend_id}[/bold #f4f4f5] "
        f"[dim](flag: {flag} · {status_str})[/dim]"
    )


@app.command("remove-cli")
def remove_cli_cmd(
    name: str = typer.Argument(..., help="Custom CLI name to remove (e.g., 'fcc-claude')."),
) -> None:
    """Remove a custom CLI agent from `~/.omnipipe/config.json`."""
    if remove_custom_cli(name):
        console.print(f"[#a1a1aa]✓ Removed custom CLI[/#a1a1aa] [bold #f4f4f5]cli:{name.removeprefix('cli:')}[/bold #f4f4f5]")
    else:
        console.print(f"[#ef4444]✕ Custom CLI '{name}' not found in config.json.[/#ef4444]")


@app.command("use")
def use_cmd(
    backend_id: str = typer.Argument(
        ...,
        help="Backend ID to set as default (e.g., 'cli:agy', 'cli:agy@gemini-2.5-pro', 'api:gemini').",
    ),
    model: Optional[str] = typer.Option(
        None,
        "--model",
        "-m",
        help="Optional model name to pin for this backend (e.g., 'gemini-2.5-pro', 'claude-sonnet-4-5').",
    ),
) -> None:
    """Set the default backend (and optional model override) in `~/.omnipipe/config.json`."""
    raw_id = backend_id.strip()
    inline_model: str | None = None
    if "@" in raw_id:
        clean_id, inline_model = raw_id.split("@", 1)
        clean_id = clean_id.strip()
        inline_model = inline_model.strip() or None
    else:
        clean_id = raw_id

    if ":" not in clean_id or clean_id.split(":", 1)[0] not in ("api", "ollama", "cli"):
        console.print(
            f"[#ef4444]✕ Invalid backend '{clean_id}'. Expected api:<provider>, ollama:<model>, or cli:<agent>.[/#ef4444]"
        )
        raise typer.Exit(code=1)

    set_default_backend(clean_id)
    chosen_model = model or inline_model
    if chosen_model:
        set_backend_model(clean_id, chosen_model)

    active_model = get_backend_model(clean_id)
    model_suffix = f" [dim](model: {active_model})[/dim]" if active_model else ""
    console.print(f"[#a1a1aa]✓ Default target set to[/#a1a1aa] [bold #f4f4f5]{clean_id}[/bold #f4f4f5]{model_suffix}")


@app.command("model")
def model_cmd(
    model_name: Optional[str] = typer.Argument(
        None,
        help="Model name to switch to (omit or pass 'list' to view available models; pass 'reset' to clear).",
    ),
    backend: Optional[str] = typer.Option(
        None,
        "--backend",
        "-b",
        help="Backend ID to apply/list models for (defaults to your current default backend, e.g. 'cli:agy').",
    ),
) -> None:
    """List available models or switch the active model for your current backend (`cli:agy`, `cli:claude`, `api:*`)."""
    from opipe.tui import _print_models_table

    target_backend = (backend or get_default_backend() or "cli:agy").strip().split("@", 1)[0]
    if not model_name or model_name.strip().lower() in ("list", "ls", "show"):
        _print_models_table(target_backend)
        return

    set_backend_model(target_backend, model_name)
    saved = get_backend_model(target_backend)
    if saved:
        console.print(
            f"[#a1a1aa]✓ Model for[/#a1a1aa] [bold #f4f4f5]{target_backend}[/bold #f4f4f5] "
            f"[#a1a1aa]set to[/#a1a1aa] [bold #f4f4f5]{saved}[/bold #f4f4f5]"
        )
    else:
        console.print(
            f"[#a1a1aa]✓ Reset model for[/#a1a1aa] [bold #f4f4f5]{target_backend}[/bold #f4f4f5] [#a1a1aa]to default[/#a1a1aa]"
        )


@app.command("run")
def run_cmd(
    prompt: str = typer.Argument(..., help="The prompt to execute."),
    to: Optional[str] = typer.Option(
        None,
        "--to",
        "-t",
        help="Target backend ID (e.g., 'cli:agy', 'cli:agy@gemini-2.5-pro', 'api:gemini').",
    ),
    model: Optional[str] = typer.Option(
        None,
        "--model",
        "-m",
        help="Override the model for this run (e.g., 'gemini-2.5-pro', 'gemini-2.5-flash').",
    ),
    auto: bool = typer.Option(
        False,
        "--auto",
        "-a",
        help="[Pro] Automatically route prompt to the optimal local or cloud backend.",
    ),
) -> None:
    """Run a prompt on the specified, default, or auto-routed backend."""
    try:
        target_backend = to
        if auto:
            if not is_pro():
                console.print(
                    "[#a1a1aa]✕ Smart --auto routing requires OmniPipe Pro. "
                    "Activate with[/#a1a1aa] [bold #f4f4f5]opipe activate OPIPE-DEV-PRO[/bold #f4f4f5]"
                )
                raise typer.Exit(code=1)

            scan_data = scan_all_backends()
            target_backend, reason = _resolve_auto_backend(prompt, scan_data)
            console.print(f"[dim]↳ auto-routed to {target_backend} ({reason})[/dim]")

        if not target_backend:
            target_backend = get_default_backend()

        if not target_backend:
            scan_data = scan_all_backends()
            if scan_data["available_ids"]:
                target_backend = scan_data["available_ids"][0]
            else:
                console.print(
                    "[#ef4444]✕ No backend configured. Use `opipe use <id>` or pass `--to <id>`.[/#ef4444]"
                )
                raise typer.Exit(code=1)

        effective_model = model or (
            target_backend.split("@", 1)[1] if "@" in target_backend else get_backend_model(target_backend)
        )
        label = f"{target_backend.split('@', 1)[0]} ({effective_model})" if effective_model else target_backend
        console.print(f"[dim]● {label}[/dim]\n")
        execute_backend(target_backend, prompt, stream=True, render_markdown=True, model_override=model)
        console.print()

    except RunnerError as exc:
        console.print(f"\n[#ef4444]✕ {exc}[/#ef4444]")
        raise typer.Exit(code=1)


@app.command("pipe")
def pipe_cmd(
    prompt: str = typer.Argument(..., help="Initial prompt to start the pipeline."),
    chain: str = typer.Option(
        ...,
        "--chain",
        "-c",
        help="Comma-separated backend chain (e.g., 'ollama:llama3.2,api:gemini' or 'cli:agy,cli:claude').",
    ),
) -> None:
    """Pipe output sequentially across multiple AI backends (`step 1 -> step 2 -> ...`)."""
    steps = [s.strip() for s in chain.split(",") if s.strip()]
    if len(steps) < 2:
        console.print("[#ef4444]✕ A pipeline requires at least 2 comma-separated backends in --chain.[/#ef4444]")
        raise typer.Exit(code=1)

    if len(steps) > 2 and not is_pro():
        console.print(
            f"[#a1a1aa]✕ {len(steps)}-step pipelines require OmniPipe Pro. "
            "Activate with[/#a1a1aa] [bold #f4f4f5]opipe activate OPIPE-DEV-PRO[/bold #f4f4f5]"
        )
        raise typer.Exit(code=1)

    chain_display = " -> ".join(steps)
    console.print(f"[dim]pipeline: {chain_display}[/dim]\n")

    current_payload = prompt
    total = len(steps)

    try:
        for idx, backend_id in enumerate(steps, start=1):
            is_final = idx == total
            if idx == 1:
                step_prompt = current_payload
            else:
                step_prompt = (
                    f"Original user request:\n{prompt}\n\n"
                    f"Output from previous pipeline stage ({steps[idx - 2]}):\n{current_payload}\n\n"
                    "Please refine, verify, or complete the response based on the above stage output."
                )

            if not is_final:
                console.print(f"[dim]● step {idx}/{total} · {backend_id} (capturing...)[/dim]")
                captured = execute_backend(backend_id, step_prompt, stream=False, render_markdown=False)
                preview = captured[:140].replace("\n", " ") + ("..." if len(captured) > 140 else "")
                console.print(f"[dim]  ↳ {len(captured)} chars · {preview}[/dim]\n")
                current_payload = captured
            else:
                console.print(f"[dim]● step {idx}/{total} · {backend_id}[/dim]\n")
                execute_backend(backend_id, step_prompt, stream=True, render_markdown=True)
                console.print()

    except RunnerError as exc:
        console.print(f"\n[#ef4444]✕ Pipeline halted at '{backend_id}': {exc}[/#ef4444]")
        raise typer.Exit(code=1)


@app.command("account")
def account_cmd(
    action: str = typer.Argument(
        "status",
        help="Action: status, open, login, logout, refresh, or clear-license.",
    ),
) -> None:
    """View or manage your OmniPipe cloud account, web dashboard, and local license override."""
    try:
        ok = run_account_action(action, console)
        if not ok:
            raise typer.Exit(code=1)
    except KeyboardInterrupt:
        console.print("[dim]Cancelled.[/dim]")
        raise typer.Exit(code=1)
    except typer.Exit:
        raise
    except Exception as exc:
        console.print(f"[#ef4444]✕ {exc}[/#ef4444]")
        raise typer.Exit(code=1)


@app.command("login")
def login_cmd() -> None:
    """Sign in to your saved OmniPipe cloud account via browser."""

    def _on_start(code: str, login_url: str, opened: bool) -> None:
        console.print(f"\n[#a1a1aa]One-time verification code:[/#a1a1aa] [bold #f4f4f5]{code}[/bold #f4f4f5]")
        if opened:
            console.print(f"[dim]Opened browser to:[/dim] {login_url}")
        else:
            console.print(f"[dim]Open this URL in your browser:[/dim] {login_url}")
        console.print("[dim]Waiting for approval in browser (Ctrl+C to cancel)...[/dim]\n")

    try:
        acc = login_with_browser(print_fn=_on_start)
        plan = "Pro" if acc.get("is_pro") else "Free"
        console.print(f"[#22c55e]✓ Signed in as[/#22c55e] [bold #f4f4f5]{acc.get('email') or 'user'}[/bold #f4f4f5] [dim]({plan})[/dim]")
    except KeyboardInterrupt:
        console.print("[dim]Cancelled.[/dim]")
        raise typer.Exit(code=1)
    except Exception as exc:
        console.print(f"[#ef4444]✕ {exc}[/#ef4444]")
        raise typer.Exit(code=1)


@app.command("whoami")
def whoami_cmd() -> None:
    """Show the currently signed-in OmniPipe account and plan."""
    saved = get_saved_account()
    if not saved:
        console.print("[#a1a1aa]Not signed in.[/#a1a1aa] Run [bold #f4f4f5]opipe login[/bold #f4f4f5] to sign in.")
        return

    try:
        res = fetch_account_status()
        if not res.get("authenticated"):
            console.print("[#a1a1aa]Session expired or revoked.[/#a1a1aa] Run [bold #f4f4f5]opipe login[/bold #f4f4f5] again.")
            return
        acc = res["account"]
        plan = "Pro" if acc.get("is_pro") else "Free"
        console.print(f"[#22c55e]●[/#22c55e] [bold #f4f4f5]{acc.get('email') or 'Signed-in user'}[/bold #f4f4f5] [dim]· {plan}[/dim]")
    except Exception as exc:
        plan = "Pro" if saved.get("is_pro") else "Free"
        console.print(f"[#a1a1aa]●[/#a1a1aa] [bold #f4f4f5]{saved.get('email') or 'Signed-in user'}[/bold #f4f4f5] [dim]· {plan} (cached; {exc})[/dim]")


@app.command("logout")
def logout_cmd() -> None:
    """Sign out and revoke this terminal session."""
    was_signed_in, email = logout_account()
    if was_signed_in:
        note = f" ({email})" if email else ""
        console.print(f"[#a1a1aa]✓ Signed out{note}[/#a1a1aa]")
    else:
        console.print("[#a1a1aa]Already signed out.[/#a1a1aa]")


@app.command("activate")
def activate_cmd(
    license_key: str = typer.Argument(..., help="OmniPipe Pro license key (or 'OPIPE-DEV-PRO' for local testing)."),
) -> None:
    """Activate an OmniPipe Pro license key via Lemon Squeezy (or `OPIPE-DEV-PRO`)."""
    success, message = activate_license(license_key)
    if success:
        console.print(f"[#a1a1aa]✓ {message}[/#a1a1aa]")
    else:
        console.print(f"[#ef4444]✕ {message}[/#ef4444]")
        raise typer.Exit(code=1)


if __name__ == "__main__":
    app()
