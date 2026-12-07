"""Cloud account login, logout, and live session status for OmniPipe CLI."""

from __future__ import annotations

from datetime import datetime, timezone
import json
import os
import time
from typing import Any
import urllib.error
import urllib.parse
import urllib.request
import webbrowser

from opipe.detector import load_config, save_config
from opipe.license import clear_license, get_license_status

API_BASE = os.environ.get("OMNIPIPE_API_URL", "https://omnipipe.vercel.app").strip().rstrip("/")
ACCOUNT_DASHBOARD_URL = f"{API_BASE}/account.html"


def open_account_dashboard() -> bool:
    """Open the OmniPipe web account dashboard in the default browser."""
    try:
        return bool(webbrowser.open(ACCOUNT_DASHBOARD_URL))
    except Exception:
        return False


def get_saved_account() -> dict[str, Any] | None:
    """Return the saved cloud account dict from ~/.omnipipe/config.json if present."""
    config = load_config()
    acc = config.get("account")
    if isinstance(acc, dict) and acc.get("token"):
        return acc
    return None


def clear_saved_account() -> None:
    """Remove saved cloud account credentials locally."""
    config = load_config()
    if "account" in config:
        config.pop("account", None)
        save_config(config)


def _http_json(url: str, method: str = "GET", headers: dict[str, str] | None = None, body: dict | None = None) -> tuple[int, dict[str, Any]]:
    data = json.dumps(body).encode("utf-8") if body is not None else None
    req_headers = dict(headers or {})
    if data is not None:
        req_headers.setdefault("Content-Type", "application/json")
    req = urllib.request.Request(url, data=data, headers=req_headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=10) as resp:
            raw = resp.read().decode("utf-8")
            return resp.status, (json.loads(raw) if raw else {})
    except urllib.error.HTTPError as exc:
        raw = exc.read().decode("utf-8", errors="replace")
        try:
            return exc.code, (json.loads(raw) if raw else {})
        except Exception:
            return exc.code, {"error": raw or f"HTTP {exc.code}"}


def fetch_account_status() -> dict[str, Any]:
    """Refresh account plan status from /api/me using the saved CLI token."""
    saved = get_saved_account()
    if not saved:
        return {"authenticated": False, "account": None}

    status, data = _http_json(
        f"{API_BASE}/api/me",
        method="GET",
        headers={"Authorization": f"Bearer {saved['token']}"},
    )
    if status == 401:
        clear_saved_account()
        return {"authenticated": False, "expired": True, "account": None}
    if status >= 400 or not data.get("authenticated"):
        raise RuntimeError(data.get("error") or f"HTTP {status}")

    config = load_config()
    user = data.get("user") or {}
    config["account"] = {
        "token": saved["token"],
        "user_id": user.get("id") or saved.get("user_id"),
        "email": user.get("email") or saved.get("email"),
        "subscription_status": data.get("subscriptionStatus", "free"),
        "is_pro": bool(data.get("isPro")),
        "synced_at": datetime.now(timezone.utc).isoformat(),
    }
    save_config(config)
    return {"authenticated": True, "account": config["account"]}


def logout_account() -> tuple[bool, str | None]:
    """Revoke saved CLI token on server (best effort) and clear local account."""
    saved = get_saved_account()
    if not saved:
        return False, None
    try:
        _http_json(
            f"{API_BASE}/api/cli/revoke",
            method="POST",
            headers={"Authorization": f"Bearer {saved['token']}"},
        )
    except Exception:
        pass
    email = saved.get("email")
    clear_saved_account()
    return True, email


def login_with_browser(print_fn=None) -> dict[str, Any]:
    """Run browser-based CLI login flow and save token into ~/.omnipipe/config.json."""
    status, start_data = _http_json(f"{API_BASE}/api/cli/start", method="POST")
    code = start_data.get("code")
    login_url = start_data.get("loginUrl")
    if status >= 400 or not code or not login_url:
        raise RuntimeError(start_data.get("error") or f"Could not start login (HTTP {status})")

    opened = False
    try:
        opened = webbrowser.open(login_url)
    except Exception:
        opened = False

    if print_fn:
        print_fn(code, login_url, opened)

    deadline = time.monotonic() + 300.0
    poll_url = f"{API_BASE}/api/cli/poll?code={urllib.parse.quote(code)}"
    while time.monotonic() < deadline:
        time.sleep(2.0)
        p_status, poll_data = _http_json(poll_url, method="GET")
        if p_status == 404 or poll_data.get("status") == "expired":
            raise RuntimeError("Login code expired before approval. Please run `opipe login` again.")
        if p_status >= 400:
            raise RuntimeError(poll_data.get("error") or f"Polling failed (HTTP {p_status})")
        if poll_data.get("status") == "approved" and poll_data.get("token"):
            user = poll_data.get("user") or {}
            config = load_config()
            config["account"] = {
                "token": poll_data["token"],
                "user_id": user.get("id"),
                "email": user.get("email"),
                "subscription_status": poll_data.get("subscriptionStatus", "free"),
                "is_pro": bool(poll_data.get("isPro")),
                "synced_at": datetime.now(timezone.utc).isoformat(),
            }
            save_config(config)
            return config["account"]

    raise RuntimeError("Login timed out after 5 minutes.")


def print_account_summary(console: Any) -> None:
    """Render a clean summary of cloud account status, tier, and local license override."""
    from rich import box
    from rich.table import Table

    saved = get_saved_account()
    status_note = ""
    if saved:
        try:
            live = fetch_account_status()
            if not live.get("authenticated"):
                saved = None
                status_note = " (session expired or revoked)"
            else:
                saved = live["account"]
        except Exception as exc:
            status_note = f" (cached; {exc})"

    cfg = load_config()
    tier = get_license_status()
    lic = cfg.get("license") if isinstance(cfg.get("license"), dict) else {}
    local_lic = f"{lic['key']} ({lic.get('mode', 'local')})" if lic.get("active") and lic.get("key") else "None"

    table = Table(
        box=box.SIMPLE,
        header_style="bold #a1a1aa",
        border_style="#3f3f46",
        pad_edge=False,
    )
    table.add_column("OmniPipe Account", style="#a1a1aa", no_wrap=True)
    table.add_column("Status")

    if saved:
        email = saved.get("email") or "Signed-in user"
        table.add_row("Cloud Account", f"[#22c55e]●[/#22c55e] [bold #f4f4f5]{email}[/bold #f4f4f5][dim]{status_note}[/dim]")
        cloud_plan = "[#22c55e]Pro[/#22c55e]" if saved.get("is_pro") else "[#e4e4e7]Free[/#e4e4e7]"
    else:
        table.add_row("Cloud Account", f"[dim]Not signed in{status_note}[/dim]")
        cloud_plan = "[dim]—[/dim]"

    eff_tier = f"[#22c55e]{tier['tier']}[/#22c55e]" if tier.get("active") else f"[#e4e4e7]{tier['tier']}[/#e4e4e7]"
    table.add_row("Cloud Plan", cloud_plan)
    table.add_row("Effective Tier", eff_tier)
    table.add_row("Local License", f"[dim]{local_lic}[/dim]")
    table.add_row("Web Dashboard", f"[dim]{ACCOUNT_DASHBOARD_URL}[/dim]")

    console.print()
    console.print(table)
    console.print(
        "[dim]Actions:[/dim] opipe account open [dim]·[/dim] opipe login [dim]·[/dim] opipe logout [dim]·[/dim] opipe account clear-license\n"
    )


def run_account_action(action: str, console: Any) -> bool:
    """Execute an account manager action ('status', 'open', 'login', 'logout', 'refresh', 'clear-license')."""
    act = (action or "status").strip().lower()

    if act in ("", "status", "show", "info"):
        print_account_summary(console)
        return True

    if act in ("open", "web", "dashboard"):
        opened = open_account_dashboard()
        verb = "✓ Opened web account:" if opened else "Open in browser:"
        console.print(f"[#22c55e]{verb}[/#22c55e] {ACCOUNT_DASHBOARD_URL}\n")
        return True

    if act in ("login", "signin"):
        def _on_start(code: str, login_url: str, opened: bool) -> None:
            console.print(f"\n[#a1a1aa]One-time verification code:[/#a1a1aa] [bold #f4f4f5]{code}[/bold #f4f4f5]")
            console.print(f"[dim]{'Opened' if opened else 'Open'}:[/dim] {login_url}")
            console.print("[dim]Waiting for browser approval...[/dim]\n")

        acc = login_with_browser(print_fn=_on_start)
        plan = "Pro" if acc.get("is_pro") else "Free"
        console.print(f"[#22c55e]✓ Signed in as[/#22c55e] [bold #f4f4f5]{acc.get('email') or 'user'}[/bold #f4f4f5] [dim]({plan})[/dim]\n")
        return True

    if act in ("logout", "signout"):
        was_signed_in, email = logout_account()
        if was_signed_in:
            note = f" ({email})" if email else ""
            console.print(f"[#a1a1aa]✓ Signed out{note}[/#a1a1aa]\n")
        else:
            console.print("[#a1a1aa]Already signed out.[/#a1a1aa]\n")
        return True

    if act in ("refresh", "sync"):
        print_account_summary(console)
        return True

    if act in ("clear-license", "deactivate"):
        cleared, key = clear_license()
        if cleared:
            console.print(f"[#a1a1aa]✓ Removed local license override[/#a1a1aa] [dim]({key})[/dim]\n")
        else:
            console.print("[#a1a1aa]No local license override is set.[/#a1a1aa]\n")
        return True

    console.print(
        f"[#ef4444]✕ Unknown account action '{act}'.[/#ef4444] "
        "[dim]Use: status, open, login, logout, refresh, or clear-license[/dim]\n"
    )
    return False
