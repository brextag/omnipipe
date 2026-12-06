import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";

export const CONFIG_DIR = path.join(os.homedir(), ".omnipipe");
export const CONFIG_FILE = path.join(CONFIG_DIR, "config.json");

export const CLI_AGENTS_SPEC = [
  { id: "cli:agy", binary: "agy", name: "Antigravity CLI", headlessArgs: ["-p"] },
  { id: "cli:ollama", binary: "ollama", name: "Ollama CLI", headlessArgs: ["run"] },
  { id: "cli:claude", binary: "claude", name: "Claude Code", headlessArgs: ["-p"] },
  { id: "cli:codex", binary: "codex", name: "OpenAI Codex CLI", headlessArgs: [] },
  { id: "cli:craft-anything", binary: "craft-anything", name: "Craft Anything", headlessArgs: [] },
  { id: "cli:opencode", binary: "opencode", name: "OpenCode CLI", headlessArgs: [] },
  { id: "cli:fcc-claude", binary: "fcc-claude", name: "FCC Claude CLI", headlessArgs: ["-p"] },
];

export const CLOUD_PROVIDERS_SPEC = {
  gemini: {
    id: "api:gemini",
    name: "Google Gemini (gemini-2.5-flash)",
    envVar: "GEMINI_API_KEY",
    defaultModel: "gemini-2.5-flash",
  },
  openai: {
    id: "api:openai",
    name: "OpenAI (gpt-4o-mini)",
    envVar: "OPENAI_API_KEY",
    defaultModel: "gpt-4o-mini",
  },
  anthropic: {
    id: "api:anthropic",
    name: "Anthropic (claude-3-5-sonnet-latest)",
    envVar: "ANTHROPIC_API_KEY",
    defaultModel: "claude-3-5-sonnet-latest",
  },
  groq: {
    id: "api:groq",
    name: "Groq (llama-3.3-70b-versatile)",
    envVar: "GROQ_API_KEY",
    defaultModel: "llama-3.3-70b-versatile",
  },
};

export const KNOWN_BACKEND_MODELS = {
  "cli:claude": [
    ["sonnet", "Claude Sonnet (Default alias)"],
    ["opus", "Claude Opus (Latest alias)"],
    ["haiku", "Claude Haiku (Fast alias)"],
    ["claude-sonnet-4-5", "Claude Sonnet 4.5"],
    ["claude-opus-4-1", "Claude Opus 4.1"],
    ["claude-3-5-sonnet-latest", "Claude 3.5 Sonnet"],
  ],
  "cli:codex": [
    ["o4-mini", "OpenAI o4-mini (Default)"],
    ["o3", "OpenAI o3"],
    ["gpt-4.1", "OpenAI GPT-4.1"],
    ["gpt-4o", "OpenAI GPT-4o"],
  ],
  "api:gemini": [
    ["gemini-2.5-flash", "Gemini 2.5 Flash (Default)"],
    ["gemini-2.5-pro", "Gemini 2.5 Pro"],
    ["gemini-2.0-flash", "Gemini 2.0 Flash"],
  ],
  "api:openai": [
    ["gpt-4o-mini", "GPT-4o Mini (Default)"],
    ["gpt-4o", "GPT-4o"],
    ["gpt-4.1", "GPT-4.1"],
    ["o4-mini", "o4-mini"],
  ],
  "api:anthropic": [
    ["claude-3-5-sonnet-latest", "Claude 3.5 Sonnet (Default)"],
    ["claude-3-7-sonnet-latest", "Claude 3.7 Sonnet"],
    ["claude-3-5-haiku-latest", "Claude 3.5 Haiku"],
  ],
  "api:groq": [
    ["llama-3.3-70b-versatile", "Llama 3.3 70B Versatile (Default)"],
    ["llama-3.1-8b-instant", "Llama 3.1 8B Instant"],
    ["mixtral-8x7b-32768", "Mixtral 8x7B"],
  ],
};

const DEFAULT_CONFIG = () => ({
  api_keys: {},
  default_backend: null,
  models: {},
  custom_clis: {},
  license: {},
});

export function loadConfig() {
  if (!fs.existsSync(CONFIG_FILE)) {
    return DEFAULT_CONFIG();
  }
  try {
    const raw = fs.readFileSync(CONFIG_FILE, "utf-8");
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return DEFAULT_CONFIG();
    }
    return {
      ...parsed,
      api_keys: parsed.api_keys && typeof parsed.api_keys === "object" ? parsed.api_keys : {},
      default_backend: parsed.default_backend ?? null,
      models: parsed.models && typeof parsed.models === "object" ? parsed.models : {},
      custom_clis: parsed.custom_clis && typeof parsed.custom_clis === "object" ? parsed.custom_clis : {},
      license: parsed.license && typeof parsed.license === "object" ? parsed.license : {},
    };
  } catch {
    return DEFAULT_CONFIG();
  }
}

export function saveConfig(config) {
  fs.mkdirSync(CONFIG_DIR, { recursive: true });
  fs.writeFileSync(CONFIG_FILE, JSON.stringify(config, null, 2), "utf-8");
}

export function setApiKey(provider, apiKey) {
  const providerKey = provider.toLowerCase().trim();
  if (!(providerKey in CLOUD_PROVIDERS_SPEC)) {
    const valid = Object.keys(CLOUD_PROVIDERS_SPEC).join(", ");
    throw new Error(`Unsupported provider '${provider}'. Choose from: ${valid}`);
  }
  const config = loadConfig();
  config.api_keys[providerKey] = apiKey.trim();
  saveConfig(config);
}

export function getApiKey(provider) {
  const providerKey = provider.toLowerCase().trim();
  const spec = CLOUD_PROVIDERS_SPEC[providerKey];
  if (!spec) return [null, null];

  const envVal = process.env[spec.envVar];
  if (envVal && envVal.trim()) {
    return [envVal.trim(), `env:${spec.envVar}`];
  }
  const config = loadConfig();
  const cfgVal = config.api_keys?.[providerKey];
  if (cfgVal && String(cfgVal).trim()) {
    return [String(cfgVal).trim(), "config.json"];
  }
  return [null, null];
}

export function maskKey(key) {
  if (!key) return "Not configured";
  const clean = String(key).trim();
  if (clean.length <= 8) return "*".repeat(clean.length);
  return `${clean.slice(0, 4)}...${clean.slice(-4)}`;
}

export function getDefaultBackend() {
  return loadConfig().default_backend || null;
}

export function setDefaultBackend(backendId) {
  const config = loadConfig();
  config.default_backend = backendId.trim();
  saveConfig(config);
}

export function getBackendModel(backendId) {
  const baseId = backendId.split("@", 1)[0].trim();
  const val = loadConfig().models?.[baseId];
  return val && String(val).trim() ? String(val).trim() : null;
}

export async function setBackendModel(backendId, modelName) {
  const baseId = backendId.split("@", 1)[0].trim();
  const config = loadConfig();
  if (!config.models || typeof config.models !== "object") config.models = {};
  if (!modelName || ["default", "reset", "none"].includes(modelName.trim().toLowerCase())) {
    delete config.models[baseId];
  } else {
    config.models[baseId] = await resolveModelAlias(baseId, modelName.trim());
  }
  saveConfig(config);
}

export async function resolveModelAlias(backendId, rawInput) {
  const cleaned = rawInput.trim();
  if (!cleaned) return cleaned;

  const available = await listModelsForBackend(backendId);
  const availMap = new Map(available.map(([id]) => [id.toLowerCase(), id]));

  if (availMap.has(cleaned.toLowerCase())) {
    return availMap.get(cleaned.toLowerCase());
  }

  const hyphenated = cleaned.toLowerCase().split(/\s+/).join("-");
  if (availMap.has(hyphenated)) {
    return availMap.get(hyphenated);
  }

  const tokens = cleaned
    .split(/\s+/)
    .map((t) => t.toLowerCase().replace(/[()]/g, ""))
    .filter(Boolean);

  if (tokens.length > 0 && available.length > 0) {
    for (const [mId, mLabel] of available) {
      const haystackWords = `${mId.toLowerCase()} ${mLabel.toLowerCase()}`
        .replace(/[()]/g, " ")
        .split(/\s+/);
      const idParts = mId.toLowerCase().split("-");
      if (tokens.every((tok) => haystackWords.includes(tok) || idParts.includes(tok))) {
        return mId;
      }
    }
  }

  return /\s/.test(cleaned) ? hyphenated : cleaned;
}

const MODELS_CACHE = new Map();

function runModelListCmd(binPath, args, timeoutMs) {
  const isWinBatch = process.platform === "win32" && /\.(cmd|bat)$/i.test(binPath);
  return spawnSync(binPath, args, {
    encoding: "utf-8",
    timeout: timeoutMs,
    shell: isWinBatch,
    windowsHide: true,
  });
}

export async function listModelsForBackend(backendId, refresh = false) {
  const baseId = backendId.split("@", 1)[0].trim().toLowerCase();
  if (!refresh && MODELS_CACHE.has(baseId)) {
    return MODELS_CACHE.get(baseId);
  }

  let models = [];

  if (baseId === "cli:agy") {
    const binPath = findBinary("agy");
    if (binPath) {
      try {
        const res = runModelListCmd(binPath, ["models"], 10000);
        for (const line of (res.stdout || "").split(/\r?\n/)) {
          const clean = line.trim();
          if (!clean || clean.toLowerCase().startsWith("fetching")) continue;
          if (clean.includes("\t")) {
            const [mId, mLabel] = clean.split("\t", 2);
            models.push([mId.trim(), mLabel.trim()]);
          } else {
            const m = clean.match(/^(\S+)(?:\s+(.*))?$/);
            if (m) models.push([m[1], m[2] || m[1]]);
          }
        }
      } catch {
        // Fallback below
      }
    }
    if (models.length === 0) {
      models = [
        ["gemini-4-argon-medium", "Gemini 4 Argon (Medium)"],
        ["gemini-4-argon-high", "Gemini 4 Argon (High)"],
        ["gemini-4-neon-high", "Gemini 4 Neon (High)"],
        ["gemini-4-carbon-high", "Gemini 4 Carbon (High)"],
        ["gemini-4-hydrogen-high", "Gemini 4 Hydrogen (High)"],
        ["gemini-3.8-flash-high", "Gemini 3.8 Flash (High)"],
        ["claude-sonnet-5-5-high", "Claude Sonnet 5.5 (High)"],
        ["claude-opus-5-5-high", "Claude Opus 5.5 (High)"],
      ];
    }
  } else if (baseId === "cli:opencode") {
    const binPath = findBinary("opencode");
    if (binPath) {
      try {
        const res = runModelListCmd(binPath, ["models"], 8000);
        for (const line of (res.stdout || "").split(/\r?\n/)) {
          const clean = line.trim();
          if (clean && !clean.toLowerCase().startsWith("fetching")) {
            models.push([clean, "OpenCode Model"]);
          }
        }
      } catch {
        // Ignore
      }
    }
  } else if (baseId.startsWith("ollama:") || baseId === "cli:ollama") {
    const ollamaItems = await detectOllamaModels();
    for (const item of ollamaItems) {
      if (item.model) models.push([item.model, item.detail || "Local Ollama"]);
    }
  } else if (baseId in KNOWN_BACKEND_MODELS) {
    models = [...KNOWN_BACKEND_MODELS[baseId]];
  } else if (baseId.includes("claude")) {
    models = [...KNOWN_BACKEND_MODELS["cli:claude"]];
  }

  MODELS_CACHE.set(baseId, models);
  return models;
}

function buildSearchDirs() {
  const home = os.homedir();
  const extraDirs = [
    path.join(home, ".cargo", "bin"),
    path.join(home, ".local", "bin"),
    path.join(home, ".npm-global", "bin"),
    path.join(home, ".bun", "bin"),
    path.join(home, ".volta", "bin"),
    path.join(home, ".opencode", "bin"),
    "/opt/homebrew/bin",
    "/opt/homebrew/sbin",
    "/usr/local/bin",
    "/Applications/Antigravity.app/Contents/Resources/app/bin",
    "/Applications/Ollama.app/Contents/Resources",
    path.join(home, "AppData", "Roaming", "npm"),
    path.join(home, "AppData", "Local", "agy", "bin"),
    path.join(home, "AppData", "Local", "Programs"),
    path.join(home, "AppData", "Local", "Programs", "Ollama"),
    path.join(home, "AppData", "Local", "Programs", "Antigravity"),
    path.join(home, "AppData", "Local", "Programs", "Antigravity", "bin"),
    path.join(home, "AppData", "Local", "Programs", "claude"),
  ];

  const nvmNodeDir = path.join(home, ".nvm", "versions", "node");
  try {
    if (fs.existsSync(nvmNodeDir) && fs.statSync(nvmNodeDir).isDirectory()) {
      for (const entry of fs.readdirSync(nvmNodeDir, { withFileTypes: true })) {
        if (!entry.isDirectory()) continue;
        const binDir = path.join(nvmNodeDir, entry.name, "bin");
        if (fs.existsSync(binDir)) extraDirs.push(binDir);
      }
    }
  } catch {
    // Ignore permission errors
  }

  const programsDir = path.join(home, "AppData", "Local", "Programs");
  try {
    if (fs.existsSync(programsDir) && fs.statSync(programsDir).isDirectory()) {
      for (const entry of fs.readdirSync(programsDir, { withFileTypes: true })) {
        if (!entry.isDirectory()) continue;
        const child = path.join(programsDir, entry.name);
        extraDirs.push(child);
        const binSub = path.join(child, "bin");
        if (fs.existsSync(binSub)) extraDirs.push(binSub);
        const resBin = path.join(child, "resources", "app", "bin");
        if (fs.existsSync(resBin)) extraDirs.push(resBin);
      }
    }
  } catch {
    // Ignore permission errors
  }

  const currentPath = process.env.PATH || "";
  const parts = currentPath.split(path.delimiter).filter(Boolean);
  const norm = (p) => (process.platform === "win32" ? p.toLowerCase() : p);
  const seen = new Set(parts.map(norm));

  for (const d of extraDirs) {
    const key = norm(d);
    if (!seen.has(key) && fs.existsSync(d)) {
      parts.push(d);
      seen.add(key);
    }
  }
  return parts;
}

function isExecutableFile(filePath) {
  try {
    const st = fs.statSync(filePath);
    if (!st.isFile()) return false;
    if (process.platform !== "win32") {
      fs.accessSync(filePath, fs.constants.X_OK);
    }
    return true;
  } catch {
    return false;
  }
}

export function findBinary(binaryName) {
  if (!binaryName) return null;
  const clean = binaryName.trim();
  if (!clean) return null;

  if (path.isAbsolute(clean) || clean.includes("/") || clean.includes("\\")) {
    return isExecutableFile(clean) ? clean : null;
  }

  const dirs = buildSearchDirs();
  const isWin = process.platform === "win32";
  const extensions = isWin
    ? path.extname(clean)
      ? [""]
      : [".exe", ".cmd", ".bat", ".com", ""]
    : [""];

  for (const dir of dirs) {
    for (const ext of extensions) {
      const candidate = path.join(dir, `${clean}${ext}`);
      if (isExecutableFile(candidate)) {
        return candidate;
      }
    }
  }
  return null;
}

export function detectCliAgents() {
  const results = [];
  const seenIds = new Set();

  for (const spec of CLI_AGENTS_SPEC) {
    const binaryPath = findBinary(spec.binary);
    seenIds.add(spec.id);
    results.push({
      id: spec.id,
      type: "CLI Agent",
      binary: spec.binary,
      name: spec.name,
      available: binaryPath !== null,
      path: binaryPath,
      headless_args: spec.headlessArgs,
      detail: binaryPath || "Not found in PATH",
    });
  }

  const customClis = loadConfig().custom_clis || {};
  for (const [rawName, meta] of Object.entries(customClis)) {
    const cleanName = rawName.trim().replace(/^cli:/, "");
    if (!cleanName) continue;
    const cid = `cli:${cleanName}`;
    if (seenIds.has(cid)) continue;
    seenIds.add(cid);

    const binary = meta && typeof meta === "object" && meta.binary ? String(meta.binary) : cleanName;
    const flag = meta && typeof meta === "object" && meta.flag !== undefined ? String(meta.flag) : "-p";
    const binaryPath = findBinary(binary) || (fs.existsSync(binary) ? binary : null);

    results.push({
      id: cid,
      type: "Custom CLI",
      binary,
      name: `Custom CLI (${cleanName})`,
      available: binaryPath !== null,
      path: binaryPath,
      headless_args: flag ? [flag] : [],
      detail: binaryPath || `Not found (${binary})`,
    });
  }

  return results;
}

export function addCustomCli(name, binary = null, flag = "-p") {
  const cleanName = name.trim().replace(/^cli:/, "");
  if (!cleanName) throw new Error("CLI name cannot be empty.");
  const config = loadConfig();
  if (!config.custom_clis || typeof config.custom_clis !== "object") config.custom_clis = {};
  config.custom_clis[cleanName] = {
    binary: (binary || cleanName).trim(),
    flag: String(flag ?? "-p").trim(),
  };
  saveConfig(config);
  return `cli:${cleanName}`;
}

export function removeCustomCli(name) {
  const cleanName = name.trim().replace(/^cli:/, "");
  const config = loadConfig();
  if (config.custom_clis && cleanName in config.custom_clis) {
    delete config.custom_clis[cleanName];
    saveConfig(config);
    return true;
  }
  return false;
}

export async function detectOllamaModels(timeoutMs = 800) {
  const url = "http://localhost:11434/api/tags";
  const models = [];
  try {
    const resp = await fetch(url, { signal: AbortSignal.timeout(timeoutMs) });
    if (!resp.ok) return models;
    const payload = await resp.json();
    for (const item of payload.models || []) {
      const name = item.name || "";
      if (!name) continue;
      const sizeBytes = item.size || 0;
      const sizeGb = sizeBytes ? `${(sizeBytes / 1024 ** 3).toFixed(1)} GB` : "local";
      const paramSize = item.details?.parameter_size || "";
      const meta = paramSize ? `${paramSize} (${sizeGb})`.trim() : sizeGb;
      models.push({
        id: `ollama:${name}`,
        type: "Local Model",
        name: `Ollama (${name})`,
        model: name,
        available: true,
        detail: `http://localhost:11434 [${meta}]`,
      });
    }
  } catch {
    // Offline or unreachable
  }
  return models;
}

export function detectCloudApis() {
  const results = [];
  for (const [provider, spec] of Object.entries(CLOUD_PROVIDERS_SPEC)) {
    const [key, source] = getApiKey(provider);
    const masked = maskKey(key);
    const detail = key ? `${masked} (${source})` : `Missing (${spec.envVar})`;
    results.push({
      id: spec.id,
      type: "Cloud API",
      provider,
      name: spec.name,
      available: key !== null,
      masked_key: masked,
      source,
      detail,
    });
  }
  return results;
}

export async function scanAllBackends() {
  const cli_agents = detectCliAgents();
  const ollama_models = await detectOllamaModels();
  const cloud_apis = detectCloudApis();
  const default_backend = getDefaultBackend();

  const all = [...cli_agents, ...ollama_models, ...cloud_apis];
  const available_ids = all.filter((item) => item.available).map((item) => item.id);

  return {
    cli_agents,
    ollama_models,
    cloud_apis,
    all,
    available_ids,
    default_backend,
  };
}
