import os from "node:os";
import path from "node:path";

export const VERSION = "0.1.4";

const ANSI_RE = /\x1b\[[0-9;]*m/g;

function rgb(r, g, b, bold = false) {
  return (text) => {
    if (!process.stdout.isTTY && process.env.FORCE_COLOR !== "1") {
      return String(text);
    }
    const prefix = bold ? `\x1b[1;38;2;${r};${g};${b}m` : `\x1b[38;2;${r};${g};${b}m`;
    return `${prefix}${text}\x1b[0m`;
  };
}

export const c = {
  bright: rgb(244, 244, 245, true),   // #f4f4f5 bold
  text: rgb(228, 228, 231),           // #e4e4e7
  textBold: rgb(228, 228, 231, true), // #e4e4e7 bold
  silver: rgb(212, 212, 216),         // #d4d4d8
  muted: rgb(161, 161, 170),          // #a1a1aa
  mutedBold: rgb(161, 161, 170, true),
  dim: rgb(113, 113, 122),            // #71717a
  subtle: rgb(82, 82, 91),            // #52525b
  border: rgb(63, 63, 70),            // #3f3f46
  green: rgb(34, 197, 94),            // #22c55e
  red: rgb(239, 68, 68),              // #ef4444
};

export function stripAnsi(str) {
  return String(str).replace(ANSI_RE, "");
}

export function visibleLength(str) {
  return stripAnsi(str).length;
}

export function truncate(str, max) {
  const s = String(str ?? "");
  if (max <= 0) return "";
  if (visibleLength(s) <= max) return s;
  const plain = stripAnsi(s);
  if (max <= 1) return plain.slice(0, max);
  return plain.slice(0, max - 1) + "…";
}

export function padRight(str, width) {
  const s = String(str ?? "");
  const len = visibleLength(s);
  if (len >= width) return s;
  return s + " ".repeat(width - len);
}

export function getTerminalWidth(maxCap = 100) {
  const cols = process.stdout.columns || 88;
  return Math.max(48, Math.min(cols, maxCap));
}

export function renderBox(lines, maxWidth = 86) {
  const contentWidths = lines.map((l) => visibleLength(l));
  const innerWidth = Math.min(maxWidth, Math.max(20, ...contentWidths));
  const top = c.border(`╭${"─".repeat(innerWidth + 4)}╮`);
  const bottom = c.border(`╰${"─".repeat(innerWidth + 4)}╯`);
  const out = [top];
  for (const line of lines) {
    const trimmed = visibleLength(line) > innerWidth ? truncate(line, innerWidth) : line;
    out.push(`${c.border("│")}  ${padRight(trimmed, innerWidth)}  ${c.border("│")}`);
  }
  out.push(bottom);
  return out.join("\n");
}

export function renderTable(headers, rows, { title = null, colMaxWidths = [] } = {}) {
  const termW = getTerminalWidth(110);
  const numCols = headers.length;
  const gap = 2;

  const widths = headers.map((h, i) => {
    let w = visibleLength(h);
    for (const row of rows) {
      w = Math.max(w, visibleLength(row[i] ?? ""));
    }
    if (colMaxWidths[i]) {
      w = Math.min(w, colMaxWidths[i]);
    }
    return w;
  });

  const totalGap = gap * Math.max(0, numCols - 1);
  const totalWidth = widths.reduce((a, b) => a + b, 0) + totalGap;
  if (totalWidth > termW && numCols > 1) {
    const excess = totalWidth - termW;
    const lastIdx = numCols - 1;
    widths[lastIdx] = Math.max(14, widths[lastIdx] - excess);
  }

  const lines = [];
  if (title) {
    lines.push(c.textBold(title));
  }

  const headerLine = headers
    .map((h, i) => padRight(c.mutedBold(truncate(h, widths[i])), widths[i]))
    .join(" ".repeat(gap));
  lines.push(" " + headerLine);

  const ruleWidth = widths.reduce((a, b) => a + b, 0) + totalGap + 2;
  lines.push(" " + c.border("─".repeat(Math.min(termW, ruleWidth))));

  for (const row of rows) {
    const formatted = row
      .map((cell, i) => {
        const text = String(cell ?? "");
        const fitted = visibleLength(text) > widths[i] ? truncate(text, widths[i]) : text;
        return padRight(fitted, widths[i]);
      })
      .join(" ".repeat(gap));
    lines.push(" " + formatted);
  }

  return lines.join("\n");
}

export function shortenCwd() {
  try {
    const cwd = process.cwd();
    const home = os.homedir();
    const rel = path.relative(home, cwd);
    if (rel === "") return "~";
    if (!rel.startsWith("..") && !path.isAbsolute(rel)) {
      return `~/${rel.split(path.sep).join("/")}`;
    }
    return cwd.split(path.sep).join("/");
  } catch {
    return ".";
  }
}

export function renderMinimalHeader({
  activeBackend,
  autoMode = false,
  scanData = null,
  compact = false,
  tierLabel = "Free",
  pinnedModel = null,
}) {
  const cwdStr = shortenCwd();
  const logoLines = [
    [c.muted("  ╭───╮ ╭───╮  "), `${c.bright("OmniPipe")} ${c.dim(`v${VERSION} · ${tierLabel}`)}`],
    [c.muted("  │ ◯ ├─┤ ◯ │  "), c.dim("Unified AI Agent Router & Multiplexer")],
    [c.muted("  ╰───╯ ╰───╯  "), `${c.dim("cwd:")} ${c.muted(cwdStr)}`],
  ];

  console.log();
  for (const [glyph, meta] of logoLines) {
    console.log(`${glyph}  ${meta}`);
  }

  if (compact) {
    console.log();
    return;
  }

  const readyIds = scanData?.available_ids || [];
  const readyStr = readyIds.length > 0 ? readyIds.join(", ") : "none configured";
  const autoStr = autoMode ? "on" : "off";
  const modelStr = pinnedModel ? ` · model: ${c.textBold(pinnedModel)}` : "";

  const panelLines = [
    `${c.dim("target")}    ${c.textBold(activeBackend)}${modelStr}  ${c.dim(`(auto-route: ${autoStr})`)}`,
    `${c.dim("ready")}     ${c.muted(readyStr)}`,
    `${c.dim("commands")}  ${c.muted("/use · /model · /add-cli · /auth · /pipe · /scan · /auto · /app · /clear · /help · /exit")}`,
  ];

  console.log();
  console.log(renderBox(panelLines, getTerminalWidth(96) - 6));
  console.log();
}
