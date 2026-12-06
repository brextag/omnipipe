import { spawn } from "node:child_process";
import {
  CLOUD_PROVIDERS_SPEC,
  findBinary,
  getApiKey,
  getBackendModel,
  loadConfig,
} from "./detector.js";

export class RunnerError extends Error {
  constructor(message) {
    super(message);
    this.name = "RunnerError";
  }
}

export const PRIVATE_KEYWORDS = [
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
];

export function resolveAutoBackend(prompt, scanData) {
  const available = scanData.available_ids || [];
  if (available.length === 0) {
    throw new RunnerError(
      "No available backends detected. Configure an API key with `opipe auth` or install Ollama / a CLI agent."
    );
  }

  const promptLower = prompt.toLowerCase();
  const isPrivate = PRIVATE_KEYWORDS.some((kw) => promptLower.includes(kw));
  const isShort = prompt.trim().length < 220;

  const localOllama = available.filter((b) => b.startsWith("ollama:"));
  const localCli = available.filter((b) => b.startsWith("cli:"));
  const cloudApis = available.filter((b) => b.startsWith("api:"));

  if (isPrivate) {
    if (localOllama.length > 0) return [localOllama[0], "private content -> local ollama"];
    if (localCli.length > 0) return [localCli[0], "private content -> local cli"];
  }

  if (isShort) {
    if (localOllama.length > 0) return [localOllama[0], "short prompt -> local ollama"];
    if (cloudApis.includes("api:groq")) return ["api:groq", "short prompt -> groq"];
    if (cloudApis.includes("api:gemini")) return ["api:gemini", "short prompt -> gemini-2.5-flash"];
  }

  for (const preferred of [
    "api:gemini",
    "api:anthropic",
    "api:openai",
    "api:groq",
    "cli:agy",
    "cli:claude",
  ]) {
    if (available.includes(preferred)) {
      return [preferred, `complex prompt (${prompt.length} chars) -> ${preferred}`];
    }
  }

  return [available[0], `first available (${available[0]})`];
}

export async function executeBackend(
  backendId,
  prompt,
  { stream = true, modelOverride = null } = {}
) {
  let cleanId = String(backendId || "").trim();
  let inlineModel = null;
  if (cleanId.includes("@")) {
    const idx = cleanId.indexOf("@");
    inlineModel = cleanId.slice(idx + 1).trim() || null;
    cleanId = cleanId.slice(0, idx).trim();
  }

  if (!cleanId.includes(":")) {
    throw new RunnerError(
      `Invalid backend ID '${cleanId}'. Expected format: 'ollama:<model>', 'api:<provider>', or 'cli:<agent>'.`
    );
  }

  const effectiveModel = modelOverride || inlineModel || getBackendModel(cleanId);
  const sepIdx = cleanId.indexOf(":");
  const prefix = cleanId.slice(0, sepIdx).toLowerCase().trim();
  const target = cleanId.slice(sepIdx + 1).trim();

  if (prefix === "ollama") {
    return runOllama(effectiveModel || target, prompt, { stream });
  }
  if (prefix === "api") {
    return runCloudApi(target.toLowerCase(), prompt, { stream, modelOverride: effectiveModel });
  }
  if (prefix === "cli") {
    return runCliAgent(target.toLowerCase(), prompt, { stream, modelOverride: effectiveModel });
  }

  throw new RunnerError(
    `Unknown backend prefix '${prefix}' in '${cleanId}'. Use 'ollama:', 'api:', or 'cli:'.`
  );
}

async function runOllama(modelName, prompt, { stream = true } = {}) {
  if (!modelName) {
    throw new RunnerError("Ollama model name cannot be empty (e.g., 'ollama:llama3.2').");
  }

  const url = "http://localhost:11434/api/generate";
  const payload = { model: modelName, prompt, stream: true };

  let resp;
  try {
    resp = await fetch(url, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
      signal: AbortSignal.timeout(120000),
    });
  } catch (err) {
    if (err?.name === "TimeoutError" || err?.name === "AbortError") {
      throw new RunnerError("Connection to local Ollama server timed out.");
    }
    throw new RunnerError(
      "Could not connect to local Ollama server at http://localhost:11434. Is `ollama serve` running?"
    );
  }

  if (resp.status === 404) {
    throw new RunnerError(
      `Ollama model '${modelName}' not found locally. Run \`ollama pull ${modelName}\` first.`
    );
  }
  if (!resp.ok) {
    const body = await resp.text().catch(() => "");
    throw new RunnerError(`Ollama HTTP ${resp.status}: ${body}`);
  }

  const chunks = [];
  const reader = resp.body?.getReader();
  if (!reader) {
    return "";
  }

  const decoder = new TextDecoder("utf-8");
  let buffer = "";

  while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    buffer += decoder.decode(value, { stream: true });
    const lines = buffer.split(/\r?\n/);
    buffer = lines.pop() ?? "";

    for (const line of lines) {
      if (!line.trim()) continue;
      let data;
      try {
        data = JSON.parse(line);
      } catch {
        continue;
      }
      if (data.error) {
        throw new RunnerError(`Ollama error: ${data.error}`);
      }
      const token = data.response || "";
      if (token) {
        chunks.push(token);
        if (stream) process.stdout.write(token);
      }
      if (data.done) {
        buffer = "";
        break;
      }
    }
  }

  if (buffer.trim()) {
    try {
      const data = JSON.parse(buffer);
      if (data.response) {
        chunks.push(data.response);
        if (stream) process.stdout.write(data.response);
      }
    } catch {
      // Ignore trailing partial line
    }
  }

  if (stream && chunks.length > 0) {
    process.stdout.write("\n");
  }

  return chunks.join("").trim();
}

async function runCloudApi(provider, prompt, { stream = true, modelOverride = null } = {}) {
  if (!(provider in CLOUD_PROVIDERS_SPEC)) {
    const valid = Object.keys(CLOUD_PROVIDERS_SPEC).join(", ");
    throw new RunnerError(`Unsupported cloud API provider '${provider}'. Supported: ${valid}`);
  }

  const [apiKey] = getApiKey(provider);
  if (!apiKey) {
    const envVar = CLOUD_PROVIDERS_SPEC[provider].envVar;
    throw new RunnerError(
      `No API key configured for 'api:${provider}'. Run \`opipe auth ${provider} <YOUR_KEY>\` or set \`${envVar}\`.`
    );
  }

  const resolvedModel = modelOverride || CLOUD_PROVIDERS_SPEC[provider].defaultModel;
  let output = "";

  if (provider === "gemini") {
    output = await callGemini(apiKey, prompt, resolvedModel);
  } else if (provider === "openai") {
    output = await callOpenAICompatible({
      apiKey,
      prompt,
      url: "https://api.openai.com/v1/chat/completions",
      model: resolvedModel,
      providerLabel: "OpenAI",
    });
  } else if (provider === "groq") {
    output = await callOpenAICompatible({
      apiKey,
      prompt,
      url: "https://api.groq.com/openai/v1/chat/completions",
      model: resolvedModel,
      providerLabel: "Groq",
    });
  } else if (provider === "anthropic") {
    output = await callAnthropic(apiKey, prompt, resolvedModel);
  }

  if (stream) {
    console.log(output);
  }
  return output.trim();
}

async function extractJsonError(resp) {
  const raw = await resp.text().catch(() => "");
  try {
    const data = JSON.parse(raw);
    if (data && typeof data === "object") {
      if (data.error && typeof data.error === "object") {
        return String(data.error.message || JSON.stringify(data.error));
      }
      if (typeof data.error === "string") {
        return data.error;
      }
    }
  } catch {
    // Fall back to raw text
  }
  return raw.slice(0, 300) || `HTTP ${resp.status}`;
}

async function callGemini(apiKey, prompt, model) {
  const url = `https://generativelanguage.googleapis.com/v1beta/models/${encodeURIComponent(model)}:generateContent?key=${encodeURIComponent(apiKey)}`;
  let resp;
  try {
    resp = await fetch(url, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ contents: [{ parts: [{ text: prompt }] }] }),
      signal: AbortSignal.timeout(60000),
    });
  } catch (err) {
    if (err?.name === "TimeoutError" || err?.name === "AbortError") {
      throw new RunnerError("Request to Google Gemini API timed out.");
    }
    throw new RunnerError(`Network error contacting Google Gemini API: ${err?.message || err}`);
  }

  if (resp.status === 400 || resp.status === 401 || resp.status === 403) {
    const detail = await extractJsonError(resp);
    throw new RunnerError(`Gemini API authentication/request error (HTTP ${resp.status}): ${detail}`);
  }
  if (!resp.ok) {
    const detail = await extractJsonError(resp);
    throw new RunnerError(`Gemini API error (HTTP ${resp.status}): ${detail}`);
  }

  const data = await resp.json();
  const candidates = data.candidates || [];
  if (candidates.length === 0) {
    throw new RunnerError("Gemini API returned an empty response (no candidates).");
  }
  const parts = candidates[0]?.content?.parts || [];
  return parts.map((p) => p.text || "").join("").trim();
}

async function callOpenAICompatible({ apiKey, prompt, url, model, providerLabel }) {
  let resp;
  try {
    resp = await fetch(url, {
      method: "POST",
      headers: {
        Authorization: `Bearer ${apiKey}`,
        "Content-Type": "application/json",
      },
      body: JSON.stringify({
        model,
        messages: [{ role: "user", content: prompt }],
      }),
      signal: AbortSignal.timeout(60000),
    });
  } catch (err) {
    if (err?.name === "TimeoutError" || err?.name === "AbortError") {
      throw new RunnerError(`Request to ${providerLabel} API timed out.`);
    }
    throw new RunnerError(`Network error contacting ${providerLabel} API: ${err?.message || err}`);
  }

  if (resp.status === 401 || resp.status === 403) {
    const detail = await extractJsonError(resp);
    throw new RunnerError(`${providerLabel} API key rejected (HTTP ${resp.status}): ${detail}`);
  }
  if (!resp.ok) {
    const detail = await extractJsonError(resp);
    throw new RunnerError(`${providerLabel} API error (HTTP ${resp.status}): ${detail}`);
  }

  const data = await resp.json();
  const choices = data.choices || [];
  if (choices.length === 0) {
    throw new RunnerError(`${providerLabel} API returned no choices.`);
  }
  return String(choices[0]?.message?.content || "").trim();
}

async function callAnthropic(apiKey, prompt, model) {
  let resp;
  try {
    resp = await fetch("https://api.anthropic.com/v1/messages", {
      method: "POST",
      headers: {
        "x-api-key": apiKey,
        "anthropic-version": "2023-06-01",
        "Content-Type": "application/json",
      },
      body: JSON.stringify({
        model,
        max_tokens: 4096,
        messages: [{ role: "user", content: prompt }],
      }),
      signal: AbortSignal.timeout(60000),
    });
  } catch (err) {
    if (err?.name === "TimeoutError" || err?.name === "AbortError") {
      throw new RunnerError("Request to Anthropic API timed out.");
    }
    throw new RunnerError(`Network error contacting Anthropic API: ${err?.message || err}`);
  }

  if (resp.status === 401 || resp.status === 403) {
    const detail = await extractJsonError(resp);
    throw new RunnerError(`Anthropic API key rejected (HTTP ${resp.status}): ${detail}`);
  }
  if (!resp.ok) {
    const detail = await extractJsonError(resp);
    throw new RunnerError(`Anthropic API error (HTTP ${resp.status}): ${detail}`);
  }

  const data = await resp.json();
  const blocks = data.content || [];
  return blocks
    .filter((b) => b.type === "text")
    .map((b) => b.text || "")
    .join("")
    .trim();
}

function buildCliArgs(agentName, prompt, modelOverride, customMeta) {
  const args = [];
  if (agentName === "agy" || agentName === "claude" || agentName === "fcc-claude" || agentName.includes("claude")) {
    if (modelOverride) args.push("--model", modelOverride);
    const flag = customMeta && typeof customMeta === "object" && customMeta.flag !== undefined ? String(customMeta.flag) : "-p";
    if (flag) args.push(flag);
    args.push(prompt);
    return args;
  }
  if (agentName === "codex") {
    if (modelOverride) args.push("--model", modelOverride);
    args.push(prompt);
    return args;
  }
  if (agentName === "ollama") {
    return ["run", modelOverride || "llama3.2", prompt];
  }
  if (agentName === "opencode") {
    args.push("run");
    if (modelOverride) args.push("--model", modelOverride);
    args.push(prompt);
    return args;
  }

  if (modelOverride) args.push("--model", modelOverride);
  const flag = customMeta && typeof customMeta === "object" && customMeta.flag !== undefined ? String(customMeta.flag) : "-p";
  if (flag && flag.toLowerCase() !== "none") {
    args.push(flag);
  }
  args.push(prompt);
  return args;
}

function quoteWinCmdArg(arg) {
  const s = String(arg);
  if (/[\s"&|<>^()%!]/.test(s) || s.length === 0) {
    return `"${s.replace(/"/g, '\\"')}"`;
  }
  return s;
}

function runCliAgent(agentName, prompt, { stream = true, modelOverride = null } = {}) {
  const customClis = loadConfig().custom_clis || {};
  const customMeta = customClis[agentName] || null;
  const targetBin = customMeta && typeof customMeta === "object" && customMeta.binary ? String(customMeta.binary) : agentName;

  const binaryPath = findBinary(targetBin) || findBinary(agentName);
  if (!binaryPath) {
    throw new RunnerError(
      `CLI agent binary '${targetBin}' was not found on your system PATH. Run \`opipe scan\` or register it with \`opipe add-cli <name>\`.`
    );
  }

  const args = buildCliArgs(agentName, prompt, modelOverride, customMeta);
  const isWinBatch = process.platform === "win32" && /\.(cmd|bat)$/i.test(binaryPath);

  return new Promise((resolve, reject) => {
    let child;
    try {
      if (isWinBatch) {
        const quotedCmd = [quoteWinCmdArg(binaryPath), ...args.map(quoteWinCmdArg)].join(" ");
        child = spawn(quotedCmd, [], {
          shell: true,
          stdio: ["ignore", "pipe", "pipe"],
          windowsHide: true,
        });
      } else {
        child = spawn(binaryPath, args, {
          shell: false,
          stdio: ["ignore", "pipe", "pipe"],
          windowsHide: true,
        });
      }
    } catch (err) {
      reject(new RunnerError(`OS error launching CLI agent '${agentName}': ${err?.message || err}`));
      return;
    }

    const stdoutChunks = [];
    const stderrChunks = [];
    let settled = false;

    const timer = setTimeout(() => {
      if (!settled) {
        settled = true;
        try {
          child.kill();
        } catch {
          // Ignore kill errors
        }
        reject(new RunnerError(`CLI agent '${agentName}' timed out after 300 seconds.`));
      }
    }, 300000);

    child.stdout?.setEncoding("utf8");
    child.stderr?.setEncoding("utf8");

    child.stdout?.on("data", (chunk) => {
      stdoutChunks.push(chunk);
      if (stream) process.stdout.write(chunk);
    });

    child.stderr?.on("data", (chunk) => {
      stderrChunks.push(chunk);
      if (stream) process.stdout.write(chunk);
    });

    child.on("error", (err) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      reject(new RunnerError(`Executable for CLI agent '${agentName}' could not be launched: ${err?.message || err}`));
    });

    child.on("close", (code) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);

      const stdout = stdoutChunks.join("").trim();
      const stderr = stderrChunks.join("").trim();

      if (stream) {
        const combined = (stdoutChunks.join("") + stderrChunks.join("")).trim();
        if (code !== 0 && !combined) {
          reject(new RunnerError(`CLI agent '${agentName}' exited with code ${code}.`));
          return;
        }
        resolve(combined);
        return;
      }

      if (code !== 0 && !stdout) {
        reject(new RunnerError(`CLI agent '${agentName}' failed: ${stderr || `exit code ${code}`}`));
        return;
      }
      resolve(stdout || stderr);
    });
  });
}
