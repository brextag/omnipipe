#!/usr/bin/env node

import {
  CLOUD_PROVIDERS_SPEC,
  addCustomCli,
  findBinary,
  getBackendModel,
  getDefaultBackend,
  maskKey,
  removeCustomCli,
  scanAllBackends,
  setApiKey,
  setBackendModel,
  setDefaultBackend,
} from "../lib/detector.js";
import { activateLicense, isPro } from "../lib/license.js";
import { RunnerError, executeBackend, resolveAutoBackend } from "../lib/runners.js";
import { launchDesktopApp } from "../lib/app-launcher.js";
import {
  launchNewWindow,
  printModelsTable,
  printScanTable,
  runInteractiveShell,
  runPipeChain,
} from "../lib/tui.js";
import { VERSION, c } from "../lib/ui.js";

function printHelp() {
  console.log(`
 ${c.bright("OmniPipe")} ${c.dim(`v${VERSION}`)} — Minimalist AI agent router and multiplexer

 ${c.mutedBold("Usage:")}
   opipe [command] [options]
   omnipipe [command] [options]

 ${c.mutedBold("Commands:")}
   ${c.text("(no command)")}                  Launch interactive prompt studio
   ${c.text("app")}                           Launch native Rust OmniPipe Desktop app
   ${c.text("tui")} ${c.dim("[-w|--window]")}             Launch interactive prompt studio
   ${c.text("scan")}                          Scan PC for CLI agents, Ollama models, and API keys
   ${c.text("auth")} <provider> <api_key>     Save key for gemini, openai, anthropic, or groq
   ${c.text("add-cli")} <name> ${c.dim("[-b bin] [-f flag]")} Register a custom CLI agent (e.g. fcc-claude)
   ${c.text("remove-cli")} <name>             Remove a custom CLI agent from config.json
   ${c.text("use")} <backend_id> ${c.dim("[-m model]")}   Set default backend (e.g. cli:agy, api:gemini)
   ${c.text("model")} [name] ${c.dim("[-b backend]")}     List models or switch active model
   ${c.text("run")} <prompt> ${c.dim("[-t id] [-m model] [-a]")} Run prompt on target, default, or auto backend
   ${c.text("pipe")} <prompt> ${c.dim("-c b1,b2,...")}    Pipe output sequentially across backends
   ${c.text("activate")} <license_key>        Activate OmniPipe Pro (or OPIPE-DEV-PRO)

 ${c.mutedBold("Options:")}
   -h, --help                    Show help
   -v, --version                 Show version
`);
}

function parseFlags(argv, valueFlags = []) {
  const positional = [];
  const flags = {};
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "-h" || arg === "--help") {
      flags.help = true;
      continue;
    }
    if (arg === "-v" || arg === "--version") {
      flags.version = true;
      continue;
    }
    if (arg.startsWith("-")) {
      const eqIdx = arg.indexOf("=");
      if (eqIdx !== -1) {
        const k = arg.slice(0, eqIdx);
        flags[k] = arg.slice(eqIdx + 1);
      } else if (valueFlags.includes(arg)) {
        if (i + 1 >= argv.length) {
          throw new Error(`Missing value for option ${arg}`);
        }
        flags[arg] = argv[++i];
      } else {
        flags[arg] = true;
      }
    } else {
      positional.push(arg);
    }
  }
  return { positional, flags };
}

async function main() {
  const argv = process.argv.slice(2);

  if (argv.length === 0) {
    await runInteractiveShell();
    return;
  }

  const first = argv[0];
  if (first === "-h" || first === "--help" || first === "help") {
    printHelp();
    return;
  }
  if (first === "-v" || first === "--version") {
    console.log(`omnipipe v${VERSION}`);
    return;
  }
  if (first === "-w" || first === "--window") {
    await launchNewWindow();
    return;
  }

  const sub = first.toLowerCase();
  const rest = argv.slice(1);

  if (sub === "tui") {
    const { flags } = parseFlags(rest);
    if (flags.help) {
      printHelp();
      return;
    }
    if (flags["-w"] || flags["--window"]) {
      await launchNewWindow();
    } else {
      await runInteractiveShell();
    }
    return;
  }

  if (sub === "app") {
    const { flags } = parseFlags(rest);
    if (flags.help) {
      printHelp();
      return;
    }
    const rebuild = Boolean(flags["--rebuild"]);
    const ok = launchDesktopApp({ rebuild });
    if (!ok) process.exit(1);
    return;
  }

  if (sub === "scan") {
    await printScanTable({ showHeader: true });
    return;
  }

  if (sub === "auth") {
    const { positional, flags } = parseFlags(rest);
    if (flags.help || positional.length < 2) {
      console.log(c.red("Usage: opipe auth <provider> <api_key> (gemini, openai, anthropic, groq)"));
      process.exit(flags.help ? 0 : 1);
    }
    const providerClean = positional[0].toLowerCase().trim();
    if (!(providerClean in CLOUD_PROVIDERS_SPEC)) {
      const valid = Object.keys(CLOUD_PROVIDERS_SPEC).join(", ");
      console.log(c.red(`✕ Invalid provider '${positional[0]}'. Choose from: ${valid}`));
      process.exit(1);
    }
    setApiKey(providerClean, positional[1]);
    const backendId = CLOUD_PROVIDERS_SPEC[providerClean].id;
    console.log(
      `${c.muted("✓ Saved key for")} ${c.bright(backendId)} ${c.dim(`(${maskKey(positional[1])} -> ~/.omnipipe/config.json)`)}`
    );
    return;
  }

  if (sub === "add-cli") {
    const { positional, flags } = parseFlags(rest, ["-b", "--binary", "-f", "--flag"]);
    if (flags.help || positional.length < 1) {
      console.log(c.red("Usage: opipe add-cli <name> [--binary <bin>] [--flag <flag>]"));
      process.exit(flags.help ? 0 : 1);
    }
    const name = positional[0];
    const binary = flags["--binary"] || flags["-b"] || null;
    const flag = flags["--flag"] || flags["-f"] || "-p";
    const backendId = addCustomCli(name, binary, flag);
    const resolved = findBinary((binary || name).trim().replace(/^cli:/, ""));
    const statusStr = resolved ? `ready at ${resolved}` : "saved (binary not yet in PATH)";
    console.log(`${c.muted("✓ Added custom CLI")} ${c.bright(backendId)} ${c.dim(`(flag: ${flag} · ${statusStr})`)}`);
    return;
  }

  if (sub === "remove-cli") {
    const { positional, flags } = parseFlags(rest);
    if (flags.help || positional.length < 1) {
      console.log(c.red("Usage: opipe remove-cli <name>"));
      process.exit(flags.help ? 0 : 1);
    }
    const name = positional[0];
    if (removeCustomCli(name)) {
      console.log(`${c.muted("✓ Removed custom CLI")} ${c.bright(`cli:${name.replace(/^cli:/, "")}`)}`);
    } else {
      console.log(c.red(`✕ Custom CLI '${name}' not found in config.json.`));
    }
    return;
  }

  if (sub === "use") {
    const { positional, flags } = parseFlags(rest, ["-m", "--model"]);
    if (flags.help || positional.length < 1) {
      console.log(c.red("Usage: opipe use <backend_id> [--model <model>]"));
      process.exit(flags.help ? 0 : 1);
    }
    const rawId = positional[0].trim();
    let cleanId = rawId;
    let inlineModel = null;
    if (rawId.includes("@")) {
      const idx = rawId.indexOf("@");
      cleanId = rawId.slice(0, idx).trim();
      inlineModel = rawId.slice(idx + 1).trim() || null;
    }
    const prefix = cleanId.split(":", 1)[0];
    if (!cleanId.includes(":") || !["api", "ollama", "cli"].includes(prefix)) {
      console.log(
        c.red(`✕ Invalid backend '${cleanId}'. Expected api:<provider>, ollama:<model>, or cli:<agent>.`)
      );
      process.exit(1);
    }
    setDefaultBackend(cleanId);
    const chosenModel = flags["--model"] || flags["-m"] || inlineModel;
    if (chosenModel) {
      await setBackendModel(cleanId, chosenModel);
    }
    const activeModel = getBackendModel(cleanId);
    const modelSuffix = activeModel ? ` ${c.dim(`(model: ${activeModel})`)}` : "";
    console.log(`${c.muted("✓ Default target set to")} ${c.bright(cleanId)}${modelSuffix}`);
    return;
  }

  if (sub === "model") {
    const { positional, flags } = parseFlags(rest, ["-b", "--backend"]);
    if (flags.help) {
      printHelp();
      return;
    }
    const backendOpt = flags["--backend"] || flags["-b"] || getDefaultBackend() || "cli:agy";
    const targetBackend = backendOpt.trim().split("@", 1)[0];
    const modelName = positional.join(" ").trim();

    if (!modelName || ["list", "ls", "show"].includes(modelName.toLowerCase())) {
      await printModelsTable(targetBackend);
      return;
    }

    await setBackendModel(targetBackend, modelName);
    const saved = getBackendModel(targetBackend);
    if (saved) {
      console.log(`${c.muted("✓ Model for")} ${c.bright(targetBackend)} ${c.muted("set to")} ${c.bright(saved)}`);
    } else {
      console.log(`${c.muted("✓ Reset model for")} ${c.bright(targetBackend)} ${c.muted("to default")}`);
    }
    return;
  }

  if (sub === "run") {
    const { positional, flags } = parseFlags(rest, ["-t", "--to", "-m", "--model"]);
    if (flags.help || positional.length < 1) {
      console.log(c.red('Usage: opipe run "<prompt>" [--to <backend_id>] [--model <model>] [--auto]'));
      process.exit(flags.help ? 0 : 1);
    }
    const prompt = positional.join(" ");
    const to = flags["--to"] || flags["-t"] || null;
    const model = flags["--model"] || flags["-m"] || null;
    const auto = Boolean(flags["--auto"] || flags["-a"]);

    try {
      let targetBackend = to;
      if (auto) {
        if (!isPro()) {
          console.log(
            `${c.muted("✕ Smart --auto routing requires OmniPipe Pro. Activate with")} ${c.bright("opipe activate OPIPE-DEV-PRO")}`
          );
          process.exit(1);
        }
        const scanData = await scanAllBackends();
        const [resolved, reason] = resolveAutoBackend(prompt, scanData);
        targetBackend = resolved;
        console.log(c.dim(`↳ auto-routed to ${targetBackend} (${reason})`));
      }

      if (!targetBackend) {
        targetBackend = getDefaultBackend();
      }
      if (!targetBackend) {
        const scanData = await scanAllBackends();
        if (scanData.available_ids.length > 0) {
          targetBackend = scanData.available_ids[0];
        } else {
          console.log(c.red("✕ No backend configured. Use `opipe use <id>` or pass `--to <id>`."));
          process.exit(1);
        }
      }

      const effectiveModel =
        model || (targetBackend.includes("@") ? targetBackend.split("@", 2)[1] : getBackendModel(targetBackend));
      const baseLabel = targetBackend.split("@", 1)[0];
      const label = effectiveModel ? `${baseLabel} (${effectiveModel})` : targetBackend;
      console.log(c.dim(`● ${label}\n`));
      await executeBackend(targetBackend, prompt, { stream: true, modelOverride: model });
      console.log();
    } catch (err) {
      const msg = err instanceof RunnerError ? err.message : err?.message || String(err);
      console.log(`\n${c.red(`✕ ${msg}`)}`);
      process.exit(1);
    }
    return;
  }

  if (sub === "pipe") {
    const { positional, flags } = parseFlags(rest, ["-c", "--chain"]);
    const chain = flags["--chain"] || flags["-c"];
    if (flags.help || positional.length < 1 || !chain) {
      console.log(c.red('Usage: opipe pipe "<prompt>" --chain <b1,b2,...>'));
      process.exit(flags.help ? 0 : 1);
    }
    const ok = await runPipeChain(String(chain), positional.join(" "));
    if (!ok) process.exit(1);
    return;
  }

  if (sub === "activate") {
    const { positional, flags } = parseFlags(rest);
    if (flags.help || positional.length < 1) {
      console.log(c.red("Usage: opipe activate <license_key>"));
      process.exit(flags.help ? 0 : 1);
    }
    const [ok, message] = await activateLicense(positional[0]);
    if (ok) {
      console.log(c.muted(`✓ ${message}`));
    } else {
      console.log(c.red(`✕ ${message}`));
      process.exit(1);
    }
    return;
  }

  console.log(c.red(`✕ Unknown command '${first}'. Run \`opipe --help\` for usage.`));
  process.exit(1);
}

main().catch((err) => {
  console.error(c.red(`✕ ${err?.message || err}`));
  process.exit(1);
});
