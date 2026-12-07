import { spawn } from "node:child_process";
import { loadConfig, saveConfig } from "./detector.js";
import { clearLicense, getLicenseStatus } from "./license.js";
import { c, renderTable } from "./ui.js";

export const API_BASE = String(process.env.OMNIPIPE_API_URL || "https://omnipipe.vercel.app")
  .trim()
  .replace(/\/+$/, "");

export const ACCOUNT_DASHBOARD_URL = `${API_BASE}/account.html`;

export function getSavedAccount() {
  const cfg = loadConfig();
  const acc = cfg.account;
  if (!acc || typeof acc !== "object" || !acc.token) return null;
  return acc;
}

export function clearSavedAccount() {
  const cfg = loadConfig();
  if (cfg.account) {
    delete cfg.account;
    saveConfig(cfg);
  }
}

export function openUrlInBrowser(url) {
  try {
    if (process.platform === "win32") {
      const child = spawn("cmd.exe", ["/c", "start", "", url], {
        detached: true,
        stdio: "ignore",
        windowsHide: true,
      });
      child.unref();
      return true;
    }
    const opener = process.platform === "darwin" ? "open" : "xdg-open";
    const child = spawn(opener, [url], {
      detached: true,
      stdio: "ignore",
    });
    child.unref();
    return true;
  } catch {
    return false;
  }
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export async function fetchAccountStatus() {
  const saved = getSavedAccount();
  if (!saved) {
    return { authenticated: false, account: null };
  }

  const res = await fetch(`${API_BASE}/api/me`, {
    method: "GET",
    headers: { Authorization: `Bearer ${saved.token}` },
    signal: AbortSignal.timeout(10000),
  });

  if (res.status === 401) {
    clearSavedAccount();
    return { authenticated: false, expired: true, account: null };
  }

  const data = await res.json();
  if (!res.ok || !data.authenticated) {
    throw new Error(data.error || `HTTP ${res.status}`);
  }

  const cfg = loadConfig();
  cfg.account = {
    token: saved.token,
    user_id: data.user?.id || saved.user_id || null,
    email: data.user?.email || saved.email || null,
    subscription_status: data.subscriptionStatus || "free",
    is_pro: Boolean(data.isPro),
    synced_at: new Date().toISOString(),
  };
  saveConfig(cfg);

  return { authenticated: true, account: cfg.account };
}

export async function logoutAccount() {
  const saved = getSavedAccount();
  if (!saved) {
    return { ok: true, wasSignedIn: false };
  }

  try {
    await fetch(`${API_BASE}/api/cli/revoke`, {
      method: "POST",
      headers: { Authorization: `Bearer ${saved.token}` },
      signal: AbortSignal.timeout(6000),
    });
  } catch {
    // Best-effort remote revoke; always remove local token
  }

  clearSavedAccount();
  return { ok: true, wasSignedIn: true, email: saved.email || null };
}

export async function loginWithBrowser() {
  const startRes = await fetch(`${API_BASE}/api/cli/start`, {
    method: "POST",
    signal: AbortSignal.timeout(10000),
  });
  const startData = await startRes.json();
  if (!startRes.ok || !startData.code || !startData.loginUrl) {
    throw new Error(startData.error || `Could not start login (${startRes.status})`);
  }

  const opened = openUrlInBrowser(startData.loginUrl);
  console.log(`\n ${c.muted("One-time verification code:")} ${c.bright(startData.code)}`);
  if (opened) {
    console.log(` ${c.dim("Opened browser to:")} ${c.text(startData.loginUrl)}`);
  } else {
    console.log(` ${c.dim("Open this URL in your browser:")} ${c.text(startData.loginUrl)}`);
  }
  console.log(` ${c.dim("Waiting for approval in browser (Ctrl+C to cancel)...")}\n`);

  const deadline = Date.now() + 5 * 60 * 1000;
  while (Date.now() < deadline) {
    await sleep(2000);
    const pollRes = await fetch(
      `${API_BASE}/api/cli/poll?code=${encodeURIComponent(startData.code)}`,
      { signal: AbortSignal.timeout(10000) }
    );
    const pollData = await pollRes.json().catch(() => ({}));

    if (pollRes.status === 404 || pollData.status === "expired") {
      throw new Error("Login code expired before approval. Please run `opipe login` again.");
    }
    if (!pollRes.ok) {
      throw new Error(pollData.error || `Polling failed (${pollRes.status})`);
    }
    if (pollData.status === "approved" && pollData.token) {
      const cfg = loadConfig();
      cfg.account = {
        token: pollData.token,
        user_id: pollData.user?.id || null,
        email: pollData.user?.email || null,
        subscription_status: pollData.subscriptionStatus || "free",
        is_pro: Boolean(pollData.isPro),
        synced_at: new Date().toISOString(),
      };
      saveConfig(cfg);
      return cfg.account;
    }
  }

  throw new Error("Login timed out after 5 minutes.");
}

export async function printAccountSummary() {
  let saved = getSavedAccount();
  let statusNote = "";

  if (saved) {
    try {
      const live = await fetchAccountStatus();
      if (!live.authenticated) {
        saved = null;
        statusNote = " (session expired or revoked)";
      } else {
        saved = live.account;
      }
    } catch (err) {
      statusNote = ` (cached; ${err?.message || err})`;
    }
  }

  const cfg = loadConfig();
  const tier = getLicenseStatus();
  const localLic =
    cfg.license?.active && cfg.license?.key
      ? `${cfg.license.key} (${cfg.license.mode || "local"})`
      : "None";

  const rows = [
    [
      c.muted("Cloud Account"),
      saved
        ? `${c.green("●")} ${c.bright(saved.email || "Signed-in user")}${c.dim(statusNote)}`
        : `${c.dim("Not signed in")}${c.dim(statusNote)}`,
    ],
    [
      c.muted("Cloud Plan"),
      saved ? (saved.is_pro ? c.green("Pro") : c.text("Free")) : c.dim("—"),
    ],
    [
      c.muted("Effective Tier"),
      tier.active ? c.green(tier.tier) : c.text(tier.tier),
    ],
    [c.muted("Local License"), c.dim(localLic)],
    [c.muted("Web Dashboard"), c.dim(ACCOUNT_DASHBOARD_URL)],
  ];

  console.log();
  console.log(renderTable(["OmniPipe Account", "Status"], rows));
  console.log(
    `\n ${c.dim("Actions:")} ${c.text("opipe account open")} ${c.dim("·")} ${c.text("opipe login")} ${c.dim("·")} ${c.text("opipe logout")} ${c.dim("·")} ${c.text("opipe account clear-license")}\n`
  );
}

export async function runAccountAction(action = "status") {
  const act = String(action || "status").trim().toLowerCase();

  if (!act || act === "status" || act === "show" || act === "info") {
    await printAccountSummary();
    return;
  }

  if (act === "open" || act === "web" || act === "dashboard") {
    const opened = openUrlInBrowser(ACCOUNT_DASHBOARD_URL);
    if (opened) {
      console.log(`${c.green("✓ Opened web account:")} ${c.text(ACCOUNT_DASHBOARD_URL)}\n`);
    } else {
      console.log(`${c.muted("Open in browser:")} ${c.text(ACCOUNT_DASHBOARD_URL)}\n`);
    }
    return;
  }

  if (act === "login" || act === "signin") {
    const acc = await loginWithBrowser();
    console.log(
      `${c.green("✓ Signed in as")} ${c.bright(acc.email || "user")} ${c.dim(`(${acc.is_pro ? "Pro" : "Free"})`)}\n`
    );
    return;
  }

  if (act === "logout" || act === "signout") {
    const res = await logoutAccount();
    if (res.wasSignedIn) {
      console.log(`${c.muted("✓ Signed out")} ${c.dim(res.email ? `(${res.email})` : "")}\n`);
    } else {
      console.log(c.muted("Already signed out.\n"));
    }
    return;
  }

  if (act === "refresh" || act === "sync") {
    await printAccountSummary();
    return;
  }

  if (act === "clear-license" || act === "deactivate") {
    const res = clearLicense();
    if (res.cleared) {
      console.log(`${c.muted("✓ Removed local license override")} ${c.dim(`(${res.key})`)}\n`);
    } else {
      console.log(c.muted("No local license override is set.\n"));
    }
    return;
  }

  console.log(
    `${c.red(`✕ Unknown account action '${act}'.`)} ${c.dim(
      "Use: status, open, login, logout, refresh, or clear-license"
    )}\n`
  );
  process.exitCode = 1;
}
