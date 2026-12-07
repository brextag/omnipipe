import readline from "node:readline";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
import {
  CLOUD_PROVIDERS_SPEC,
  addCustomCli,
  findBinary,
  getBackendModel,
  getDefaultBackend,
  listModelsForBackend,
  maskKey,
  scanAllBackends,
  setApiKey,
  setBackendModel,
  setDefaultBackend,
} from "./detector.js";
import { activateLicense, getLicenseStatus, isPro } from "./license.js";
import {
  fetchAccountStatus,
  getSavedAccount,
  loginWithBrowser,
  logoutAccount,
  runAccountAction,
} from "./account.js";
import { RunnerError, executeBackend, resolveAutoBackend } from "./runners.js";
import { launchDesktopApp } from "./app-launcher.js";
import { c, getTerminalWidth, renderMinimalHeader, renderTable } from "./ui.js";

export const SLASH_COMMANDS = [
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
];

export function launchNewWindow() {
  const scriptPath = fileURLToPath(new URL("../bin/opipe.js", import.meta.url));
  if (process.platform === "win32") {
    const child = spawn("cmd.exe", ["/c", "start", "OmniPipe", process.execPath, scriptPath, "tui"], {
      detached: true,
      stdio: "ignore",
    });
    child.unref();
    console.log(c.dim("Opened OmniPipe in a new terminal window."));
  } else {
    return runInteractiveShell();
  }
}

export async function printScanTable({ showHeader = true } = {}) {
  const data = await scanAllBackends();
  const defaultId = data.default_backend || data.available_ids[0] || "none";
  const tierInfo = getLicenseStatus();

  if (showHeader) {
    renderMinimalHeader({
      activeBackend: defaultId,
      scanData: data,
      compact: true,
      tierLabel: tierInfo.tier,
      pinnedModel: getBackendModel(defaultId),
    });
  }

  const rows = [];
  for (const item of data.cli_agents) {
    const status = item.available ? c.green("● ready") : c.subtle("○ missing");
    const isDef = item.id === data.default_backend ? c.bright("default") : "";
    rows.push([
      c.bright(item.id),
      c.dim(item.type === "Custom CLI" ? "custom" : "cli"),
      c.muted(item.name),
      status,
      isDef,
      c.dim(item.detail),
    ]);
  }

  if (data.ollama_models.length > 0) {
    for (const item of data.ollama_models) {
      const isDef = item.id === data.default_backend ? c.bright("default") : "";
      rows.push([
        c.bright(item.id),
        c.dim("ollama"),
        c.muted(item.name),
        c.green("● online"),
        isDef,
        c.dim(item.detail),
      ]);
    }
  } else {
    rows.push([
      c.bright("ollama:*"),
      c.dim("ollama"),
      c.muted("Local Daemon"),
      c.subtle("○ offline"),
      "",
      c.dim("localhost:11434"),
    ]);
  }

  for (const item of data.cloud_apis) {
    const status = item.available ? c.green("● configured") : c.subtle("○ unset");
    const isDef = item.id === data.default_backend ? c.bright("default") : "";
    rows.push([
      c.bright(item.id),
      c.dim("api"),
      c.muted(item.name),
      status,
      isDef,
      c.dim(item.detail),
    ]);
  }

  console.log(
    renderTable(["Backend", "Type", "Engine", "Status", "Default", "Source / Path"], rows, {
      colMaxWidths: [20, 8, 28, 14, 9, 44],
    })
  );
  console.log();

  const totalReady = data.available_ids.length;
  const defaultLabel = data.default_backend || "none";
  const tierLabel = tierInfo.active ? "pro" : "free";
  console.log(
    `${c.dim("ready:")} ${c.text(totalReady)}  ${c.dim("·")}  ` +
      `${c.dim("default:")} ${c.text(defaultLabel)}  ${c.dim("·")}  ` +
      `${c.dim("tier:")} ${c.text(tierLabel)}\n`
  );
  return data;
}

export async function printModelsTable(backendId) {
  const baseId = backendId.split("@", 1)[0].trim();
  const currentModel = getBackendModel(baseId);
  const models = await listModelsForBackend(baseId);

  console.log();
  if (models.length > 0) {
    const rows = models.map(([mId, mDesc]) => [
      c.bright(mId),
      c.muted(mDesc),
      mId === currentModel ? c.green("● active") : "",
    ]);
    console.log(
      renderTable(["Model ID", "Name / Tier", "Active"], rows, {
        title: `Available Models for ${baseId}`,
      })
    );
  } else {
    console.log(
      c.muted(`No pre-listed models for ${baseId}. Pass any valid model ID to \`/model <name>\`.`)
    );
  }

  const curDisplay = currentModel || "default";
  console.log(
    `\n${c.dim("active:")} ${c.text(curDisplay)}  ${c.dim("·")}  ` +
      `${c.dim("switch:")} ${c.muted("/model <Model ID>")}  ${c.dim("·")}  ` +
      `${c.dim("reset:")} ${c.muted("/model reset")}\n`
  );
}

export function printHelpTable() {
  const rows = [
    ["/scan", "List detected CLI agents, local Ollama models, and API keys"],
    ["/app", "Launch the native Rust OmniPipe Desktop app"],
    ["/use <id> [model]", "Switch active backend (e.g. /use cli:fcc-claude, /use cli:agy)"],
    ["/add-cli <name> [flag]", "Register a custom CLI tool (e.g. /add-cli fcc-claude -p)"],
    ["/model <name>", "Switch model on current backend (e.g. /model gemini-2.5-pro, /model reset)"],
    ["/auth <provider> <key>", "Save API key for gemini, openai, anthropic, or groq"],
    ["/pipe <A,B> <prompt>", "Pipe output across backends (e.g. /pipe cli:agy,cli:claude Review this)"],
    ["/auto", "Toggle Pro smart routing on/off"],
    ["/account [action]", "Manage OmniPipe account (status, open, login, logout, clear-license)"],
    ["/login", "Sign in to your OmniPipe cloud account via browser"],
    ["/whoami", "Show signed-in account and plan status"],
    ["/logout", "Sign out of this terminal session"],
    ["/activate <key>", "Activate OmniPipe Pro license (or OPIPE-DEV-PRO)"],
    ["/clear", "Clear screen"],
    ["/exit", "Quit OmniPipe"],
  ].map(([cmd, desc]) => [c.text(cmd), c.dim(desc)]);

  console.log();
  console.log(renderTable(["Command", "Description"], rows));
  console.log();
}

export async function runPipeChain(chainStr, prompt) {
  const steps = chainStr
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);

  if (steps.length < 2) {
    console.log(c.red("✕ A pipeline requires at least 2 comma-separated backends (e.g. cli:agy,cli:claude)."));
    return false;
  }
  if (steps.length > 2 && !isPro()) {
    console.log(
      `${c.muted(`✕ ${steps.length}-step pipelines require OmniPipe Pro. Activate with`)} ${c.bright("opipe activate OPIPE-DEV-PRO")}`
    );
    return false;
  }

  console.log(c.dim(`pipeline: ${steps.join(" -> ")}\n`));

  let currentPayload = prompt;
  const total = steps.length;

  for (let i = 0; i < total; i++) {
    const idx = i + 1;
    const backendId = steps[i];
    const isFinal = idx === total;

    const stepPrompt =
      idx === 1
        ? currentPayload
        : `Original user request:\n${prompt}\n\nOutput from previous pipeline stage (${steps[i - 1]}):\n${currentPayload}\n\nPlease refine, verify, or complete the response based on the above stage output.`;

    try {
      if (!isFinal) {
        console.log(c.dim(`● step ${idx}/${total} · ${backendId} (capturing...)`));
        const captured = await executeBackend(backendId, stepPrompt, { stream: false });
        const flat = captured.replace(/\r?\n/g, " ");
        const preview = flat.slice(0, 140) + (flat.length > 140 ? "..." : "");
        console.log(c.dim(`  ↳ ${captured.length} chars · ${preview}\n`));
        currentPayload = captured;
      } else {
        console.log(c.dim(`● step ${idx}/${total} · ${backendId}\n`));
        await executeBackend(backendId, stepPrompt, { stream: true });
        console.log();
      }
    } catch (err) {
      const msg = err instanceof RunnerError ? err.message : err?.message || String(err);
      console.log(`\n${c.red(`✕ Pipeline halted at '${backendId}': ${msg}`)}`);
      return false;
    }
  }
  return true;
}

function resolveActiveBackend(scanData) {
  const def = getDefaultBackend();
  if (def) return def;
  if (scanData.available_ids.length > 0) return scanData.available_ids[0];
  return "api:gemini";
}

export async function runInteractiveShell() {
  let scanData = await scanAllBackends();
  let activeBackend = resolveActiveBackend(scanData);
  let autoMode = false;

  const tierInfo = getLicenseStatus();
  renderMinimalHeader({
    activeBackend,
    autoMode,
    scanData,
    tierLabel: tierInfo.tier,
    pinnedModel: getBackendModel(activeBackend),
  });

  // Pre-warm model cache
  let cachedModels = await listModelsForBackend(activeBackend);

  const rl = readline.createInterface({
    input: process.stdin,
    output: process.stdout,
    terminal: Boolean(process.stdin.isTTY),
    completer: (line) => {
      const trimmed = line.trimStart();
      if (!trimmed.startsWith("/")) return [[], line];

      if (!trimmed.includes(" ")) {
        const hits = SLASH_COMMANDS.filter((cmd) => cmd.startsWith(trimmed.toLowerCase()));
        return [hits.length ? hits : SLASH_COMMANDS, trimmed];
      }

      const spaceIdx = trimmed.indexOf(" ");
      const cmd = trimmed.slice(0, spaceIdx).toLowerCase();
      const rest = trimmed.slice(spaceIdx + 1);
      const arg = rest.trim().toLowerCase();

      if (cmd === "/model") {
        const modelIds = [...cachedModels.map(([id]) => id), "reset"];
        const hits = modelIds.filter((m) => !arg || m.toLowerCase().includes(arg));
        return [hits, rest];
      }

      if (cmd === "/use") {
        const allBackends = Array.from(
          new Set([
            ...scanData.available_ids,
            "cli:agy",
            "cli:claude",
            "cli:fcc-claude",
            "cli:codex",
            "cli:opencode",
            "api:gemini",
            "api:openai",
            "api:anthropic",
            "api:groq",
          ])
        );
        const hits = allBackends.filter((b) => !arg || b.toLowerCase().startsWith(arg));
        return [hits, rest];
      }

      if (cmd === "/auth") {
        const providers = Object.keys(CLOUD_PROVIDERS_SPEC);
        const hits = providers.filter((p) => !arg || p.startsWith(arg));
        return [hits, rest];
      }

      if (cmd === "/account") {
        const actions = ["status", "open", "login", "logout", "refresh", "clear-license"];
        const hits = actions.filter((a) => !arg || a.startsWith(arg));
        return [hits, rest];
      }

      return [[], line];
    },
  });

  const askLine = (promptText) =>
    new Promise((resolve) => {
      let resolved = false;
      const onClose = () => {
        if (!resolved) {
          resolved = true;
          resolve(null);
        }
      };
      rl.once("close", onClose);
      rl.question(promptText, (answer) => {
        rl.removeListener("close", onClose);
        if (!resolved) {
          resolved = true;
          resolve(answer);
        }
      });
    });

  rl.on("SIGINT", () => {
    console.log("\n" + c.dim("Goodbye."));
    rl.close();
  });

  while (true) {
    const tierLabel = isPro() ? "pro" : "free";
    const autoLabel = autoMode ? "auto:on" : "auto:off";
    const pinnedModel = getBackendModel(activeBackend);
    const targetDisplay = pinnedModel ? `${activeBackend} (${pinnedModel})` : activeBackend;
    const width = getTerminalWidth(100);
    const ruleLine = c.border("─".repeat(width));

    console.log(
      ` ${c.subtle("target:")} ${c.silver(targetDisplay)} ${c.border("·")} ${c.dim(autoLabel)} ${c.border("·")} ${c.dim(tierLabel)} ${c.border("·")} ${c.subtle("/model · /help")}`
    );
    console.log(ruleLine);

    const rawInput = await askLine(`${c.muted("❯")} `);
    if (rawInput === null) {
      break;
    }
    console.log(ruleLine);

    const userInput = rawInput.trim();
    if (!userInput) continue;

    if (userInput.startsWith("/")) {
      const firstSpace = userInput.indexOf(" ");
      const cmd = (firstSpace === -1 ? userInput : userInput.slice(0, firstSpace)).toLowerCase();
      const rest = firstSpace === -1 ? "" : userInput.slice(firstSpace + 1).trim();
      const args = rest ? rest.split(/\s+/) : [];

      if (cmd === "/exit" || cmd === "/quit") {
        console.log(c.dim("Goodbye."));
        rl.close();
        break;
      }

      if (cmd === "/help") {
        printHelpTable();
        continue;
      }

      if (cmd === "/app") {
        launchDesktopApp();
        continue;
      }

      if (cmd === "/clear") {
        console.clear();
        scanData = await scanAllBackends();
        renderMinimalHeader({
          activeBackend,
          autoMode,
          scanData,
          tierLabel: getLicenseStatus().tier,
          pinnedModel: getBackendModel(activeBackend),
        });
        continue;
      }

      if (cmd === "/scan") {
        scanData = await printScanTable({ showHeader: false });
        continue;
      }

      if (cmd === "/use") {
        if (args.length < 1) {
          console.log(
            `${c.muted("Usage:")} /use <backend_id> [model] ${c.dim("(e.g. /use cli:agy gemini-2.5-pro)")}\n`
          );
          continue;
        }
        const rawTarget = args[0];
        const extraModel = args.length >= 2 ? rest.slice(rawTarget.length).trim() : null;
        let newBackend = rawTarget;
        let inlineModel = null;
        if (rawTarget.includes("@")) {
          const atIdx = rawTarget.indexOf("@");
          newBackend = rawTarget.slice(0, atIdx).trim();
          inlineModel = rawTarget.slice(atIdx + 1).trim() || null;
        }

        const prefix = newBackend.split(":", 1)[0];
        if (!newBackend.includes(":") || !["api", "ollama", "cli"].includes(prefix)) {
          console.log(
            c.red(`Invalid backend '${newBackend}'. Expected api:<provider>, ollama:<model>, or cli:<agent>.\n`)
          );
          continue;
        }

        activeBackend = newBackend;
        setDefaultBackend(activeBackend);
        if (extraModel || inlineModel) {
          await setBackendModel(activeBackend, extraModel || inlineModel);
        }
        cachedModels = await listModelsForBackend(activeBackend);
        const curM = getBackendModel(activeBackend);
        const mNote = curM ? ` ${c.dim(`(model: ${curM})`)}` : "";
        console.log(`${c.muted("✓ target set to")} ${c.bright(activeBackend)}${mNote}\n`);
        continue;
      }

      if (cmd === "/add-cli") {
        if (args.length < 1) {
          console.log(`${c.muted("Usage:")} /add-cli <binary_name> [flag] ${c.dim("(e.g. /add-cli fcc-claude -p)")}\n`);
          continue;
        }
        const cliName = args[0];
        const flagVal = args[1] || "-p";
        const backendId = addCustomCli(cliName, null, flagVal);
        scanData = await scanAllBackends();
        const found = findBinary(cliName.replace(/^cli:/, ""));
        const loc = found ? `ready at ${found}` : "saved to config.json";
        console.log(`${c.muted("✓ Added custom CLI")} ${c.bright(backendId)} ${c.dim(`(${loc})`)}\n`);
        continue;
      }

      if (cmd === "/model") {
        if (args.length < 1 || ["list", "ls", "show"].includes(args[0].toLowerCase())) {
          await printModelsTable(activeBackend);
          continue;
        }
        await setBackendModel(activeBackend, rest);
        const curM = getBackendModel(activeBackend);
        if (curM) {
          console.log(`${c.muted(`✓ model for ${activeBackend} set to`)} ${c.bright(curM)}\n`);
        } else {
          console.log(c.muted(`✓ model for ${activeBackend} reset to default\n`));
        }
        continue;
      }

      if (cmd === "/auth") {
        if (args.length < 2) {
          console.log(`${c.muted("Usage:")} /auth <provider> <api_key> ${c.dim("(gemini, openai, anthropic, groq)")}\n`);
          continue;
        }
        const provider = args[0].toLowerCase();
        const keyVal = args[1].replace(/^["']|["']$/g, "");
        if (!(provider in CLOUD_PROVIDERS_SPEC)) {
          const valid = Object.keys(CLOUD_PROVIDERS_SPEC).join(", ");
          console.log(c.red(`Unknown provider '${provider}'. Choose from: ${valid}\n`));
          continue;
        }
        setApiKey(provider, keyVal);
        scanData = await scanAllBackends();
        console.log(`${c.muted("✓ key saved for")} ${c.bright(`api:${provider}`)} ${c.dim(`(${maskKey(keyVal)})`)}\n`);
        continue;
      }

      if (cmd === "/auto") {
        if (!isPro()) {
          console.log(`${c.muted("Auto-routing requires Pro. Run")} ${c.bright("/activate OPIPE-DEV-PRO")}\n`);
          continue;
        }
        autoMode = !autoMode;
        console.log(c.muted(`✓ auto-routing ${autoMode ? "enabled" : "disabled"}\n`));
        continue;
      }

      if (cmd === "/account") {
        try {
          await runAccountAction(args[0] || "status");
        } catch (err) {
          console.log(c.red(`✕ ${err?.message || err}\n`));
        }
        continue;
      }

      if (cmd === "/login") {
        try {
          const acc = await loginWithBrowser();
          console.log(
            `${c.green("✓ Signed in as")} ${c.bright(acc.email || "user")} ${c.dim(`(${acc.is_pro ? "Pro" : "Free"})`)}\n`
          );
        } catch (err) {
          console.log(c.red(`✕ ${err?.message || err}\n`));
        }
        continue;
      }

      if (cmd === "/whoami") {
        const saved = getSavedAccount();
        if (!saved) {
          console.log(`${c.muted("Not signed in.")} Run ${c.bright("/login")}\n`);
          continue;
        }
        try {
          const res = await fetchAccountStatus();
          if (!res.authenticated) {
            console.log(`${c.muted("Session expired or revoked.")} Run ${c.bright("/login")}\n`);
          } else {
            console.log(
              `${c.green("●")} ${c.bright(res.account.email || "user")} ${c.dim(`· ${res.account.is_pro ? "Pro" : "Free"}`)}\n`
            );
          }
        } catch (err) {
          console.log(
            `${c.muted("●")} ${c.bright(saved.email || "user")} ${c.dim(`· cached (${err?.message || err})`)}\n`
          );
        }
        continue;
      }

      if (cmd === "/logout") {
        const res = await logoutAccount();
        console.log(res.wasSignedIn ? c.muted("✓ Signed out.\n") : c.muted("Already signed out.\n"));
        continue;
      }

      if (cmd === "/activate") {
        if (args.length < 1) {
          console.log(`${c.muted("Usage:")} /activate <LICENSE_KEY>\n`);
          continue;
        }
        const [ok, msg] = await activateLicense(args[0]);
        console.log((ok ? c.muted(msg) : c.red(msg)) + "\n");
        continue;
      }

      if (cmd === "/pipe") {
        if (args.length < 2) {
          console.log(
            `${c.muted("Usage:")} /pipe <backend1,backend2> <prompt>\n${c.dim("Example: /pipe cli:agy,cli:claude Review this code")}\n`
          );
          continue;
        }
        const chainStr = args[0];
        const pipePrompt = rest.slice(chainStr.length).trim();
        await runPipeChain(chainStr, pipePrompt);
        continue;
      }

      console.log(c.muted(`Unknown command '${cmd}'. Type /help for options.\n`));
      continue;
    }

    let target = activeBackend;
    try {
      if (autoMode && isPro()) {
        scanData = await scanAllBackends();
        const [resolved, reason] = resolveAutoBackend(userInput, scanData);
        target = resolved;
        console.log(c.dim(`↳ auto-routed to ${target} (${reason})`));
      }
      console.log(c.dim(`● ${target}\n`));
      await executeBackend(target, userInput, { stream: true });
      console.log();
    } catch (err) {
      const msg = err instanceof RunnerError ? err.message : err?.message || String(err);
      console.log(`\n${c.red(`✕ ${msg}`)}\n`);
    }
  }
}
