"""Free vs. Pro tier licensing and Lemon Squeezy license activation."""

from __future__ import annotations

import platform
from typing import Any

import httpx

from opipe.detector import load_config, save_config

LEMON_SQUEEZY_ACTIVATE_URL = "https://api.lemonsqueezy.com/v1/licenses/activate"
DEV_PRO_KEY = "OPIPE-DEV-PRO"


def is_pro() -> bool:
    """Return True if OmniPipe Pro is activated via cloud account or local license key."""
    config = load_config()
    acc = config.get("account")
    if isinstance(acc, dict) and acc.get("token") and acc.get("is_pro") is True:
        return True
    license_info = config.get("license", {})
    if not isinstance(license_info, dict):
        return False
    if license_info.get("active") is True and license_info.get("key"):
        return True
    return False


def get_license_status() -> dict[str, Any]:
    """Return full license and account metadata dictionary."""
    config = load_config()
    acc = config.get("account")
    has_acc = isinstance(acc, dict) and bool(acc.get("token"))
    license_info = config.get("license", {})
    if not isinstance(license_info, dict):
        license_info = {}
    active = bool((has_acc and acc.get("is_pro")) or (license_info.get("active") and license_info.get("key")))
    return {
        "tier": "Pro" if active else "Free",
        "active": active,
        "key": license_info.get("key"),
        "instance_name": license_info.get("instance_name"),
        "mode": f"account:{acc.get('subscription_status', 'free')}" if has_acc else license_info.get("mode", "free"),
        "email": acc.get("email") if has_acc else None,
    }


def activate_license(key: str, instance_name: str | None = None) -> tuple[bool, str]:
    """Activate a Pro license key via local dev override or Lemon Squeezy API."""
    clean_key = key.strip()
    if not clean_key:
        return False, "License key cannot be empty."

    resolved_instance = instance_name or platform.node() or "omnipipe-cli"

    # Local dev/test key override
    if clean_key == DEV_PRO_KEY:
        config = load_config()
        config["license"] = {
            "active": True,
            "key": clean_key,
            "instance_name": resolved_instance,
            "mode": "dev_override",
        }
        save_config(config)
        return True, "OmniPipe Pro activated via developer override key (OPIPE-DEV-PRO)."

    # Call Lemon Squeezy License Activation API
    try:
        with httpx.Client(timeout=10.0) as client:
            response = client.post(
                LEMON_SQUEEZY_ACTIVATE_URL,
                data={
                    "license_key": clean_key,
                    "instance_name": resolved_instance,
                },
                headers={"Accept": "application/json"},
            )
            data = response.json() if response.content else {}

            if response.status_code == 200 and data.get("activated") is True:
                instance_id = (data.get("instance") or {}).get("id")
                config = load_config()
                config["license"] = {
                    "active": True,
                    "key": clean_key,
                    "instance_name": resolved_instance,
                    "instance_id": instance_id,
                    "mode": "lemonsqueezy",
                }
                save_config(config)
                return True, "OmniPipe Pro license activated successfully!"

            error_msg = data.get("error") or f"Activation failed (HTTP {response.status_code})."
            return False, f"License activation failed: {error_msg}"

    except httpx.TimeoutException:
        return False, "Connection to licensing server timed out. Please check your internet connection."
    except httpx.RequestError as exc:
        return False, f"Network error while contacting licensing server: {exc}"
    except Exception as exc:
        return False, f"Unexpected error during license activation: {exc}"


def clear_license() -> tuple[bool, str | None]:
    """Remove any locally stored Pro license key override from config.json."""
    config = load_config()
    license_info = config.get("license")
    prev_key = license_info.get("key") if isinstance(license_info, dict) else None
    if "license" in config:
        config.pop("license", None)
        save_config(config)
    return bool(prev_key), prev_key
