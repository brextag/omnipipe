import os from "node:os";
import { loadConfig, saveConfig } from "./detector.js";

export const LEMON_SQUEEZY_ACTIVATE_URL = "https://api.lemonsqueezy.com/v1/licenses/activate";
export const DEV_PRO_KEY = "OPIPE-DEV-PRO";

export function isPro() {
  const config = loadConfig();
  const acc = config.account;
  if (acc && typeof acc === "object" && acc.token && acc.is_pro === true) {
    return true;
  }
  const licenseInfo = config.license;
  if (!licenseInfo || typeof licenseInfo !== "object") return false;
  return licenseInfo.active === true && Boolean(licenseInfo.key);
}

export function getLicenseStatus() {
  const config = loadConfig();
  const acc = config.account && typeof config.account === "object" && config.account.token ? config.account : null;
  const licenseInfo = config.license && typeof config.license === "object" ? config.license : {};
  const active = Boolean(acc?.is_pro || (licenseInfo.active && licenseInfo.key));
  return {
    tier: active ? "Pro" : "Free",
    active,
    key: licenseInfo.key || null,
    instance_name: licenseInfo.instance_name || null,
    mode: acc ? `account:${acc.subscription_status || "free"}` : licenseInfo.mode || "free",
    email: acc?.email || null,
  };
}

export async function activateLicense(key, instanceName = null) {
  const cleanKey = String(key || "").trim();
  if (!cleanKey) {
    return [false, "License key cannot be empty."];
  }

  const resolvedInstance = instanceName || os.hostname() || "omnipipe-cli";

  if (cleanKey === DEV_PRO_KEY) {
    const config = loadConfig();
    config.license = {
      active: true,
      key: cleanKey,
      instance_name: resolvedInstance,
      mode: "dev_override",
    };
    saveConfig(config);
    return [true, "OmniPipe Pro activated via developer override key (OPIPE-DEV-PRO)."];
  }

  try {
    const body = new URLSearchParams({
      license_key: cleanKey,
      instance_name: resolvedInstance,
    });

    const response = await fetch(LEMON_SQUEEZY_ACTIVATE_URL, {
      method: "POST",
      headers: {
        Accept: "application/json",
        "Content-Type": "application/x-www-form-urlencoded",
      },
      body,
      signal: AbortSignal.timeout(10000),
    });

    const text = await response.text();
    let data = {};
    try {
      data = text ? JSON.parse(text) : {};
    } catch {
      data = {};
    }

    if (response.status === 200 && data.activated === true) {
      const instanceId = data.instance?.id ?? null;
      const config = loadConfig();
      config.license = {
        active: true,
        key: cleanKey,
        instance_name: resolvedInstance,
        instance_id: instanceId,
        mode: "lemonsqueezy",
      };
      saveConfig(config);
      return [true, "OmniPipe Pro license activated successfully!"];
    }

    const errorMsg = data.error || `Activation failed (HTTP ${response.status}).`;
    return [false, `License activation failed: ${errorMsg}`];
  } catch (err) {
    if (err?.name === "TimeoutError" || err?.name === "AbortError") {
      return [false, "Connection to licensing server timed out. Please check your internet connection."];
    }
    return [false, `Network error while contacting licensing server: ${err?.message || err}`];
  }
}

export function clearLicense() {
  const config = loadConfig();
  const prevKey = config.license?.key || null;
  if (config.license) {
    delete config.license;
    saveConfig(config);
  }
  return { cleared: Boolean(prevKey), key: prevKey };
}
