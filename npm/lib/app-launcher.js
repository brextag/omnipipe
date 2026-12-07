import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawn, spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { findBinary } from "./detector.js";
import { VERSION, c } from "./ui.js";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const npmRoot = path.resolve(__dirname, "..");

function getExeName() {
  return process.platform === "win32" ? "omnipipe-desktop.exe" : "omnipipe-desktop";
}

function getCacheBinDir() {
  return path.join(os.homedir(), ".omnipipe", "bin");
}

function getCachedBinaryPath() {
  return path.join(getCacheBinDir(), getExeName());
}

function getCachedVersionFile() {
  return path.join(getCacheBinDir(), ".version");
}

function isCachedVersionValid() {
  const binPath = getCachedBinaryPath();
  const verFile = getCachedVersionFile();
  if (!fs.existsSync(binPath) || !fs.existsSync(verFile)) return false;
  try {
    return fs.readFileSync(verFile, "utf-8").trim() === VERSION;
  } catch {
    return false;
  }
}

export function findDesktopBinary() {
  const exeName = getExeName();
  const bundled = path.join(npmRoot, "native", exeName);
  if (fs.existsSync(bundled)) {
    return bundled;
  }

  if (isCachedVersionValid()) {
    return getCachedBinaryPath();
  }

  const devCandidates = [
    path.resolve(npmRoot, "..", "omnipipe-desktop", "target", "release", exeName),
    path.resolve(npmRoot, "..", "omnipipe-desktop", "target", "debug", exeName),
  ];

  for (const candidate of devCandidates) {
    if (fs.existsSync(candidate)) {
      return candidate;
    }
  }
  return null;
}

export function buildDesktopBinary() {
  const srcDir = path.join(npmRoot, "desktop-src");
  const srcManifest = path.join(srcDir, "Cargo.toml");
  if (!fs.existsSync(srcManifest)) {
    console.log(
      c.red(
        `✕ OmniPipe Desktop Rust source was not found at ${srcManifest}. Try reinstalling with \`npm install -g omnipipe\`.`
      )
    );
    return null;
  }

  const cargoBin = findBinary("cargo");
  if (!cargoBin) {
    console.log(c.red("✕ Rust (`cargo`) is required to build OmniPipe Desktop on " + process.platform + "."));
    console.log(
      c.muted(
        "  Install Rust with: curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh  (https://rustup.rs)"
      )
    );
    console.log(c.muted("  Then restart your terminal and run `opipe app` again."));
    return null;
  }

  const buildRoot = path.join(os.homedir(), ".omnipipe", "build");
  const stagedSrc = path.join(buildRoot, "src");
  const targetDir = path.join(buildRoot, "target");
  const cacheBinDir = getCacheBinDir();
  const exeName = getExeName();

  console.log(
    c.muted("● Building OmniPipe Desktop from Rust source (first run only; cached in ~/.omnipipe/bin/)...")
  );

  try {
    fs.rmSync(stagedSrc, { recursive: true, force: true });
    fs.mkdirSync(stagedSrc, { recursive: true });
    fs.cpSync(srcDir, stagedSrc, {
      recursive: true,
      force: true,
      filter: (p) => path.basename(p) !== "target",
    });
    fs.mkdirSync(targetDir, { recursive: true });
  } catch (err) {
    console.log(c.red(`✕ Failed preparing build directory ${buildRoot}: ${err?.message || err}`));
    return null;
  }

  const stagedManifest = path.join(stagedSrc, "Cargo.toml");
  const res = spawnSync(cargoBin, ["build", "--release", "--manifest-path", stagedManifest], {
    cwd: stagedSrc,
    stdio: "inherit",
    env: {
      ...process.env,
      CARGO_TARGET_DIR: targetDir,
    },
  });

  if (res.status !== 0) {
    console.log(c.red("✕ Cargo build failed. Make sure Xcode Command Line Tools / C toolchain and Rust are installed."));
    return null;
  }

  const builtBin = path.join(targetDir, "release", exeName);
  if (!fs.existsSync(builtBin)) {
    console.log(c.red(`✕ Build completed but binary not found at ${builtBin}.`));
    return null;
  }

  try {
    fs.mkdirSync(cacheBinDir, { recursive: true });
    const destBin = getCachedBinaryPath();
    fs.copyFileSync(builtBin, destBin);
    if (process.platform !== "win32") {
      fs.chmodSync(destBin, 0o755);
    }
    fs.writeFileSync(getCachedVersionFile(), VERSION, "utf-8");
    console.log(c.muted(`✓ Built OmniPipe Desktop -> ${destBin}`));
    return destBin;
  } catch (err) {
    console.log(c.red(`✕ Failed saving built binary to ${cacheBinDir}: ${err?.message || err}`));
    return null;
  }
}

export function launchDesktopApp({ rebuild = false } = {}) {
  let exe = rebuild ? null : findDesktopBinary();

  if (!exe) {
    exe = buildDesktopBinary();
    if (!exe) {
      return false;
    }
  }

  const child = spawn(exe, [], {
    cwd: process.cwd(),
    detached: true,
    stdio: "ignore",
    windowsHide: false,
  });
  child.unref();
  console.log(`${c.muted("✓ Launched OmniPipe Desktop")} ${c.dim(`(${path.basename(exe)})`)}`);
  return true;
}
