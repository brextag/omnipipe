"""Minimalist, modern interactive terminal UI inspired by Claude Code & Antigravity CLI."""

from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path
from typing import Any

from prompt_toolkit import PromptSession
from prompt_toolkit.completion import Completer, Completion
from prompt_toolkit.document import Document
from prompt_toolkit.formatted_text import HTML
from prompt_toolkit.history import InMemoryHistory
from prompt_toolkit.styles import Style
from rich import box
from rich.console import Console
from rich.panel import Panel
from rich.table import Table
from rich.text import Text

from opipe import __version__
from opipe.detector import (
    CLOUD_PROVIDERS_SPEC,
    add_custom_cli,
    find_binary,
    get_backend_model,
    get_default_backend,
    list_models_for_backend,
    mask_key,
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

console = Console()

SLASH_COMMANDS = [
    "/help",
    "/app",
    "/scan",
    "/use",
    "/add-cli",
    "/model",
    "/auth",
    "/pipe",
    "/auto",
    "/account",
    "/login",
    "/whoami",
    "/logout",
    "/activate",
    "/clear",
    "/exit",
    "/quit",
]

# Minimalist monochrome / warm-zinc prompt_toolkit style (no neon)
PT_STYLE = Style.from_dict(
    {
        "prompt": "bold #e4e4e7",
        "chevron": "#a1a1aa",
        "bottom-toolbar": "bg:default #71717a",
        "bottom-toolbar.active": "bg:default bold #d4d4d8",
        "bottom-toolbar.dim": "bg:default #52525b",
    }
)


def launch_new_window() -> None:
    """Spawn a dedicated interactive OmniPipe terminal window on Windows/macOS/Linux."""
    cmd = [sys.executable, "-m", "opipe.main", "tui"]
    if sys.platform == "win32":
        creationflags = getattr(subprocess, "CREATE_NEW_CONSOLE", 0x00000010)
        subprocess.Popen(cmd, creationflags=creationflags)
        console.print("[dim]Opened OmniPipe in a new terminal window.[/dim]")
    else:
        run_interactive_shell()


def _resolve_active_backend(scan_data: dict[str, Any]) -> str:
    """Determine the currently active backend ID for the interactive session."""
    default_id = get_default_backend()
    if default_id:
        return default_id
    if scan_data["available_ids"]:
        return scan_data["available_ids"][0]
    return "api:gemini"


def _shorten_cwd() -> str:
    """Return a clean, shortened working directory path (`~/...`)."""
    try:
        cwd = Path.cwd()
        home = Path.home()
        if cwd == home or home in cwd.parents:
            rel = cwd.relative_to(home)
            return "~" if str(rel) == "." else f"~/{str(rel).replace(os.sep, '/')}"
        return str(cwd).replace(os.sep, "/")
    except Exception:
        return "."


def render_minimal_header(
    active_backend: str,
    auto_mode: bool = False,
    scan_data: dict[str, Any] | None = None,
    compact: bool = False,
) -> None:
    """Render a clean, minimalist Claude Code / Antigravity CLI style top logo and session summary."""
    tier_info = get_license_status()
    tier_label = "Pro" if tier_info["active"] else "Free"
    cwd_str = _shorten_cwd()

    # Minimalist geometric block mark + metadata columns (like Claude Code & Antigravity CLI)
    logo_lines = [
        ("  ╭───╮ ╭───╮  ", f"[bold #f4f4f5]OmniPipe[/bold #f4f4f5] [dim]v{__version__} · {tier_label}[/dim]"),
        ("  │ ◯ ├─┤ ◯ │  ", f"[#71717a]Unified AI Agent Router & Multiplexer[/#71717a]"),
        ("  ╰───╯ ╰───╯  ", f"[#71717a]cwd:[/#71717a] [#a1a1aa]{cwd_str}[/#a1a1aa]"),
    ]

    console.print()
    for glyph, meta in logo_lines:
        console.print(f"[#a1a1aa]{glyph}[/#a1a1aa]  {meta}")

    if compact:
        console.print()
        return

    if scan_data is None:
        scan_data = scan_all_backends()

    ready_ids = scan_data["available_ids"]
    ready_str = ", ".join(ready_ids) if ready_ids else "none configured"
    auto_str = "on" if auto_mode else "off"
    pinned_model = get_backend_model(active_backend)
    model_str = f" · model: [bold #e4e4e7]{pinned_model}[/bold #e4e4e7]" if pinned_model else ""

    info_body = (
        f"[#71717a]target[/#71717a]    [bold #e4e4e7]{active_backend}[/bold #e4e4e7]{model_str}  [dim](auto-route: {auto_str})[/dim]\n"
        f"[#71717a]ready[/#71717a]     [#a1a1aa]{ready_str}[/#a1a1aa]\n"
        f"[#71717a]commands[/#71717a]  [#a1a1aa]/use · /model · /auth · /pipe · /scan · /auto · /clear · /help · /exit[/#a1a1aa]"
    )

    console.print()
    console.print(
        Panel(
            info_body,
            box=box.ROUNDED,
            border_style="#3f3f46",
            padding=(0, 2),
            expand=False,
        )
    )
    console.print()


class OmniPipeCompleter(Completer):
    """Context-aware autocomplete for `/model <model_id>`, `/use <backend_id>`, `/auth <provider>`, and slash commands."""

    def __init__(self, get_state_fn: Any) -> None:
        self.get_state_fn = get_state_fn

    def get_completions(self, document: Document, complete_event: Any):
        text = document.text_before_cursor
        stripped = text.lstrip()
        if not stripped.startswith("/"):
            return

        active_backend, available_ids = self.get_state_fn()
        all_backends = list(
            dict.fromkeys(
                available_ids + ["cli:agy", "cli:claude", "cli:codex", "cli:opencode", "api:gemini", "api:openai", "api:anthropic", "api:groq"]
            )
        )

        # Still typing the first slash command word (no space yet)
        if " " not in stripped:
            for cmd in SLASH_COMMANDS:
                if cmd.startswith(stripped.lower()):
                    yield Completion(cmd, start_position=-len(stripped))
            return

        cmd, rest = stripped.split(" ", 1)
        cmd = cmd.lower()
        current_arg = rest.strip()

        if cmd == "/model":
            models = list_models_for_backend(active_backend)
            for m_id, m_desc in models:
                if not current_arg or current_arg.lower() in m_id.lower() or current_arg.lower() in m_desc.lower():
                    yield Completion(
                        m_id,
                        start_position=-len(rest),
                        display=m_id,
                        display_meta=m_desc,
                    )
            if not current_arg or "reset".startswith(current_arg.lower()):
                yield Completion(
                    "reset",
                    start_position=-len(rest),
                    display="reset",
                    display_meta="Reset to backend default model",
                )

        elif cmd == "/use":
            # Support `/use <backend>` OR `/use <backend> <model>`
            if " " not in rest:
                for b_id in all_backends:
                    if b_id.lower().startswith(current_arg.lower()):
                        yield Completion(b_id, start_position=-len(rest))
            else:
                target_b, model_prefix = rest.split(" ", 1)
                for m_id, m_desc in list_models_for_backend(target_b.strip()):
                    if not model_prefix.strip() or model_prefix.strip().lower() in m_id.lower():
                        yield Completion(
                            m_id,
                            start_position=-len(model_prefix),
                            display=m_id,
                            display_meta=m_desc,
                        )

        elif cmd == "/auth":
            if " " not in rest:
                for prov in CLOUD_PROVIDERS_SPEC:
                    if prov.startswith(current_arg.lower()):
                        yield Completion(prov, start_position=-len(rest))

        elif cmd == "/account":
            if " " not in rest:
                for act in ("status", "open", "login", "logout", "refresh", "clear-license"):
                    if act.startswith(current_arg.lower()):
                        yield Completion(act, start_position=-len(rest))


def _print_models_table(backend_id: str) -> None:
    """Display a clean minimalist table of available models for the given backend."""
    base_id = backend_id.split("@", 1)[0].strip()
    current_model = get_backend_model(base_id)
    models = list_models_for_backend(base_id)

    table = Table(
        title=f"[bold #e4e4e7]Available Models for {base_id}[/bold #e4e4e7]",
        title_justify="left",
        box=box.SIMPLE,
        header_style="bold #a1a1aa",
        border_style="#3f3f46",
        pad_edge=False,
    )
    table.add_column("Model ID", style="bold #f4f4f5", no_wrap=True)
    table.add_column("Name / Tier", style="#a1a1aa")
    table.add_column("Active", style="#22c55e", no_wrap=True)

    for m_id, m_desc in models:
        is_cur = "● active" if m_id == current_model else ""
        table.add_row(m_id, m_desc, is_cur)

    console.print()
    if models:
        console.print(table)
    else:
        console.print(f"[#a1a1aa]No pre-listed models for {base_id}. Pass any valid model ID to `/model <name>`.[/#a1a1aa]")
    cur_display = current_model or "default"
    console.print(
        f"\n[#71717a]active:[/#71717a] [#e4e4e7]{cur_display}[/#e4e4e7]  [dim]·[/dim]  "
        f"[#71717a]switch:[/#71717a] [#a1a1aa]/model <Model ID>[/#a1a1aa]  [dim]·[/dim]  "
        f"[#71717a]reset:[/#71717a] [#a1a1aa]/model reset[/#a1a1aa]\n"
    )


def _print_help_table() -> None:
    """Display minimalist slash commands reference."""
    table = Table(
        box=box.SIMPLE,
        header_style="bold #a1a1aa",
        border_style="#3f3f46",
        pad_edge=False,
    )
    table.add_column("Command", style="#e4e4e7", no_wrap=True)
    table.add_column("Description", style="#71717a")
    table.add_row("/app", "Launch the native Rust OmniPipe Desktop app")
    table.add_row("/scan", "List detected CLI agents, local Ollama models, and API keys")
    table.add_row("/use <id> [model]", "Switch active backend (e.g. /use cli:fcc-claude, /use cli:agy)")
    table.add_row("/add-cli <name> [flag]", "Register a custom CLI tool (e.g. /add-cli fcc-claude -p)")
    table.add_row("/model <name>", "Switch model on current backend (e.g. /model gemini-2.5-pro, /model reset)")
    table.add_row("/auth <provider> <key>", "Save API key for gemini, openai, anthropic, or groq")
    table.add_row("/pipe <A,B> <prompt>", "Pipe output across backends (e.g. /pipe cli:agy,cli:claude Review this)")
    table.add_row("/auto", "Toggle Pro smart routing on/off")
    table.add_row("/account [action]", "Manage OmniPipe account (status, open, login, logout, clear-license)")
    table.add_row("/login", "Sign in to your OmniPipe cloud account via browser")
    table.add_row("/whoami", "Show signed-in account and plan status")
    table.add_row("/logout", "Sign out of this terminal session")
    table.add_row("/activate <key>", "Activate OmniPipe Pro license (or OPIPE-DEV-PRO)")
    table.add_row("/clear", "Clear screen")
    table.add_row("/exit", "Quit OmniPipe")
    console.print()
    console.print(table)
    console.print()


def run_interactive_shell() -> None:
    """Launch the minimalist Claude-Code-style interactive prompt box loop."""
    from opipe.main import _resolve_auto_backend, scan_cmd

    scan_data = scan_all_backends()
    active_backend = _resolve_active_backend(scan_data)
    auto_mode = False

    render_minimal_header(active_backend, auto_mode=auto_mode, scan_data=scan_data)

    # Pre-warm model cache for the active backend so `/model ` dropdown is instant
    list_models_for_backend(active_backend)

    completer = OmniPipeCompleter(lambda: (active_backend, scan_data["available_ids"]))
    session: PromptSession[str] = PromptSession(
        history=InMemoryHistory(),
        completer=completer,
        complete_while_typing=True,
        style=PT_STYLE,
    )

    while True:
        tier_label = "pro" if is_pro() else "free"
        auto_label = "auto:on" if auto_mode else "auto:off"
        pinned_model = get_backend_model(active_backend)
        target_display = f"{active_backend} ({pinned_model})" if pinned_model else active_backend
        width = max(40, min(console.width, 100))
        rule_line = "─" * width

        def _bottom_toolbar() -> HTML:
            return HTML(
                f" <style fg='#52525b'>target:</style> <style fg='#d4d4d8'><b>{target_display}</b></style>"
                f" <style fg='#3f3f46'>·</style> <style fg='#71717a'>{auto_label}</style>"
                f" <style fg='#3f3f46'>·</style> <style fg='#71717a'>{tier_label}</style>"
                f" <style fg='#3f3f46'>·</style> <style fg='#52525b'>/model &lt;name&gt; · /help</style>"
            )

        # Top hairline border of the input box (Claude Code minimalist style)
        console.print(f"[#3f3f46]{rule_line}[/#3f3f46]")

        try:
            user_input = session.prompt(
                HTML("<chevron>❯</chevron> "),
                bottom_toolbar=_bottom_toolbar,
            ).strip()
        except (KeyboardInterrupt, EOFError):
            console.print(f"[#3f3f46]{rule_line}[/#3f3f46]")
            console.print("[dim]Goodbye.[/dim]")
            break

        # Bottom hairline border of the input box
        console.print(f"[#3f3f46]{rule_line}[/#3f3f46]")

        if not user_input:
            continue

        # Slash commands
        if user_input.startswith("/"):
            parts = user_input.split(maxsplit=2)
            cmd = parts[0].lower()

            if cmd in ("/exit", "/quit"):
                console.print("[dim]Goodbye.[/dim]")
                break

            elif cmd == "/help":
                _print_help_table()
                continue

            elif cmd == "/app":
                from opipe.main import app_cmd

                app_cmd()
                continue

            elif cmd == "/clear":
                console.clear()
                scan_data = scan_all_backends()
                render_minimal_header(active_backend, auto_mode=auto_mode, scan_data=scan_data)
                continue

            elif cmd == "/scan":
                scan_cmd(show_header=False)
                scan_data = scan_all_backends()
                continue

            elif cmd == "/use":
                if len(parts) < 2:
                    console.print(
                        "[#a1a1aa]Usage:[/#a1a1aa] /use <backend_id> [model] "
                        "[dim](e.g. /use cli:agy gemini-2.5-pro or /use cli:agy@gemini-2.5-flash)[/dim]\n"
                    )
                    continue
                raw_target = parts[1].strip()
                extra_model = parts[2].strip() if len(parts) >= 3 else None
                inline_model = None
                if "@" in raw_target:
                    new_backend, inline_model = raw_target.split("@", 1)
                    new_backend = new_backend.strip()
                    inline_model = inline_model.strip() or None
                else:
                    new_backend = raw_target

                if ":" not in new_backend or new_backend.split(":", 1)[0] not in ("api", "ollama", "cli"):
                    console.print(
                        f"[#ef4444]Invalid backend '{new_backend}'. Expected api:<provider>, ollama:<model>, or cli:<agent>.[/#ef4444]\n"
                    )
                    continue
                active_backend = new_backend
                set_default_backend(active_backend)
                if extra_model or inline_model:
                    set_backend_model(active_backend, extra_model or inline_model)
                cur_m = get_backend_model(active_backend)
                m_note = f" [dim](model: {cur_m})[/dim]" if cur_m else ""
                console.print(f"[#a1a1aa]✓ target set to[/#a1a1aa] [bold #f4f4f5]{active_backend}[/bold #f4f4f5]{m_note}\n")
                continue

            elif cmd == "/add-cli":
                if len(parts) < 2:
                    console.print(
                        "[#a1a1aa]Usage:[/#a1a1aa] /add-cli <binary_name> [flag] [dim](e.g. /add-cli fcc-claude -p)[/dim]\n"
                    )
                    continue
                cli_name = parts[1].strip()
                flag_val = parts[2].strip() if len(parts) >= 3 else "-p"
                backend_id = add_custom_cli(cli_name, flag=flag_val)
                scan_data = scan_all_backends()
                found = find_binary(cli_name.removeprefix("cli:"))
                loc = f"ready at {found}" if found else "saved to config.json"
                console.print(
                    f"[#a1a1aa]✓ Added custom CLI[/#a1a1aa] [bold #f4f4f5]{backend_id}[/bold #f4f4f5] [dim]({loc})[/dim]\n"
                )
                continue

            elif cmd == "/model":
                if len(parts) < 2 or parts[1].strip().lower() in ("list", "ls", "show"):
                    _print_models_table(active_backend)
                    continue
                model_arg = user_input.split(maxsplit=1)[1].strip()
                set_backend_model(active_backend, model_arg)
                cur_m = get_backend_model(active_backend)
                if cur_m:
                    console.print(
                        f"[#a1a1aa]✓ model for {active_backend} set to[/#a1a1aa] [bold #f4f4f5]{cur_m}[/bold #f4f4f5]\n"
                    )
                else:
                    console.print(f"[#a1a1aa]✓ model for {active_backend} reset to default[/#a1a1aa]\n")
                continue

            elif cmd == "/auth":
                if len(parts) < 3:
                    console.print("[#a1a1aa]Usage:[/#a1a1aa] /auth <provider> <api_key> [dim](gemini, openai, anthropic, groq)[/dim]\n")
                    continue
                provider = parts[1].lower().strip()
                key_val = parts[2].strip().strip('"').strip("'")
                if provider not in CLOUD_PROVIDERS_SPEC:
                    valid = ", ".join(CLOUD_PROVIDERS_SPEC.keys())
                    console.print(f"[#ef4444]Unknown provider '{provider}'. Choose from: {valid}[/#ef4444]\n")
                    continue
                set_api_key(provider, key_val)
                scan_data = scan_all_backends()
                console.print(
                    f"[#a1a1aa]✓ key saved for[/#a1a1aa] [bold #f4f4f5]api:{provider}[/bold #f4f4f5] [dim]({mask_key(key_val)})[/dim]\n"
                )
                continue

            elif cmd == "/auto":
                if not is_pro():
                    console.print("[#a1a1aa]Auto-routing requires Pro. Run[/#a1a1aa] [bold #f4f4f5]/activate OPIPE-DEV-PRO[/bold #f4f4f5]\n")
                    continue
                auto_mode = not auto_mode
                state_str = "enabled" if auto_mode else "disabled"
                console.print(f"[#a1a1aa]✓ auto-routing {state_str}[/#a1a1aa]\n")
                continue

            elif cmd == "/account":
                act = parts[1].strip() if len(parts) > 1 else "status"
                try:
                    run_account_action(act, console)
                except Exception as exc:
                    console.print(f"[#ef4444]✕ {exc}[/#ef4444]\n")
                continue

            elif cmd == "/login":
                def _on_start(code: str, url: str, opened: bool) -> None:
                    console.print(f"[#a1a1aa]Verification code:[/#a1a1aa] [bold #f4f4f5]{code}[/bold #f4f4f5]")
                    console.print(f"[dim]{'Opened' if opened else 'Open'}:[/dim] {url}")
                    console.print("[dim]Waiting for browser approval...[/dim]")

                try:
                    acc = login_with_browser(print_fn=_on_start)
                    plan = "Pro" if acc.get("is_pro") else "Free"
                    console.print(f"[#22c55e]✓ Signed in as[/#22c55e] [bold #f4f4f5]{acc.get('email') or 'user'}[/bold #f4f4f5] [dim]({plan})[/dim]\n")
                except Exception as exc:
                    console.print(f"[#ef4444]✕ {exc}[/#ef4444]\n")
                continue

            elif cmd == "/whoami":
                saved = get_saved_account()
                if not saved:
                    console.print("[#a1a1aa]Not signed in.[/#a1a1aa] Run /login\n")
                    continue
                try:
                    res = fetch_account_status()
                    if not res.get("authenticated"):
                        console.print("[#a1a1aa]Session expired or revoked.[/#a1a1aa] Run /login\n")
                    else:
                        acc = res["account"]
                        plan = "Pro" if acc.get("is_pro") else "Free"
                        console.print(f"[#22c55e]●[/#22c55e] [bold #f4f4f5]{acc.get('email') or 'user'}[/bold #f4f4f5] [dim]· {plan}[/dim]\n")
                except Exception as exc:
                    console.print(f"[#a1a1aa]● {saved.get('email') or 'user'} (cached; {exc})[/#a1a1aa]\n")
                continue

            elif cmd == "/logout":
                was_signed_in, _ = logout_account()
                console.print("[#a1a1aa]✓ Signed out.[/#a1a1aa]\n" if was_signed_in else "[#a1a1aa]Already signed out.[/#a1a1aa]\n")
                continue

            elif cmd == "/activate":
                if len(parts) < 2:
                    console.print("[#a1a1aa]Usage:[/#a1a1aa] /activate <LICENSE_KEY>\n")
                    continue
                ok, msg = activate_license(parts[1].strip())
                style = "#a1a1aa" if ok else "#ef4444"
                console.print(f"[{style}]{msg}[/{style}]\n")
                continue

            elif cmd == "/pipe":
                if len(parts) < 3:
                    console.print(
                        "[#a1a1aa]Usage:[/#a1a1aa] /pipe <backend1,backend2> <prompt>\n"
                        "[dim]Example: /pipe cli:agy,cli:claude Write a Python binary search and review it[/dim]\n"
                    )
                    continue
                _run_interactive_pipe(parts[1].strip(), parts[2].strip())
                continue

            else:
                console.print(f"[#a1a1aa]Unknown command '{cmd}'. Type /help for options.[/#a1a1aa]\n")
                continue

        # Standard prompt execution
        target = active_backend
        try:
            if auto_mode and is_pro():
                scan_data = scan_all_backends()
                target, reason = _resolve_auto_backend(user_input, scan_data)
                console.print(f"[dim]↳ auto-routed to {target} ({reason})[/dim]")

            console.print(f"[dim]● {target}[/dim]\n")
            execute_backend(target, user_input, stream=True, render_markdown=True)
            console.print()
        except RunnerError as exc:
            console.print(f"\n[#ef4444]✕ {exc}[/#ef4444]\n")


def _run_interactive_pipe(chain_str: str, prompt: str) -> None:
    """Execute a multi-step pipeline inside the interactive session."""
    steps = [s.strip() for s in chain_str.split(",") if s.strip()]
    if len(steps) < 2:
        console.print("[#ef4444]Pipeline requires at least 2 comma-separated backends (e.g. cli:agy,cli:claude).[/#ef4444]\n")
        return
    if len(steps) > 2 and not is_pro():
        console.print("[#a1a1aa]3+ step pipelines require Pro. Run /activate OPIPE-DEV-PRO.[/#a1a1aa]\n")
        return

    current_payload = prompt
    total = len(steps)
    try:
        for idx, backend_id in enumerate(steps, start=1):
            is_final = idx == total
            step_prompt = (
                current_payload
                if idx == 1
                else (
                    f"Original request:\n{prompt}\n\n"
                    f"Previous stage ({steps[idx - 2]}) output:\n{current_payload}\n\n"
                    "Refine, verify, or complete the response based on the above output."
                )
            )
            if not is_final:
                console.print(f"[dim]● step {idx}/{total} · {backend_id} (capturing...)[/dim]")
                captured = execute_backend(backend_id, step_prompt, stream=False, render_markdown=False)
                preview = captured[:120].replace("\n", " ") + ("..." if len(captured) > 120 else "")
                console.print(f"[dim]  ↳ {len(captured)} chars · {preview}[/dim]")
                current_payload = captured
            else:
                console.print(f"[dim]● step {idx}/{total} · {backend_id}[/dim]\n")
                execute_backend(backend_id, step_prompt, stream=True, render_markdown=True)
                console.print()
    except RunnerError as exc:
        console.print(f"\n[#ef4444]✕ {exc}[/#ef4444]\n")
