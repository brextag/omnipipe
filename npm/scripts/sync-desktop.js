import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const npmRoot = path.resolve(__dirname, "..");

const desktopDir = path.resolve(npmRoot, "..", "omnipipe-desktop");
const exeName = process.platform === "win32" ? "omnipipe-desktop.exe" : "omnipipe-desktop";
const sourcePath = path.join(desktopDir, "target", "release", exeName);
const nativeDir = path.join(npmRoot, "native");
const destPath = path.join(nativeDir, exeName);

if (!fs.existsSync(sourcePath)) {
  console.error(`Error: Compiled desktop binary not found at ${sourcePath}`);
  console.error("Run `cargo build --release` inside `omnipipe-desktop/` first.");
  process.exit(1);
}

fs.mkdirSync(nativeDir, { recursive: true });
fs.copyFileSync(sourcePath, destPath);
if (process.platform !== "win32") {
  fs.chmodSync(destPath, 0o755);
}

const binStat = fs.statSync(destPath);
const binSizeMb = (binStat.size / (1024 * 1024)).toFixed(2);
console.log(`Synced ${exeName} -> ${destPath} (${binSizeMb} MB)`);

const desktopSrcOut = path.join(npmRoot, "desktop-src");
fs.rmSync(desktopSrcOut, { recursive: true, force: true });
fs.mkdirSync(path.join(desktopSrcOut, "src"), { recursive: true });

const filesToCopy = [
  ["Cargo.toml", "Cargo.toml"],
  ["Cargo.lock", "Cargo.lock"],
  [path.join("src", "main.rs"), path.join("src", "main.rs")],
  [path.join("src", "backend.rs"), path.join("src", "backend.rs")],
];

for (const [relSrc, relDest] of filesToCopy) {
  const from = path.join(desktopDir, relSrc);
  const to = path.join(desktopSrcOut, relDest);
  if (!fs.existsSync(from)) {
    console.error(`Error: Desktop source file not found at ${from}`);
    process.exit(1);
  }
  fs.copyFileSync(from, to);
  const sizeKb = (fs.statSync(to).size / 1024).toFixed(1);
  console.log(`Synced ${relSrc} -> ${to} (${sizeKb} KB)`);
}
