import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const args = process.argv.slice(2);
const [subcommand, ...rest] = args;

const channel = (process.env.RELEASE_CHANNEL || process.env.VITE_RELEASE_CHANNEL || "").toLowerCase();

let cliArgs = [...args];

if (subcommand === "dev") {
  ensureCliBinary();
  cliArgs = ["dev", "--config", "src-tauri/tauri.dev.conf.json", ...rest];
} else if (subcommand === "build" && (channel === "beta" || channel === "canary")) {
  cliArgs = ["build", "--config", `src-tauri/tauri.${channel}.conf.json`, ...rest];
}

const cliEntry = path.join("node_modules", "@tauri-apps", "cli", "tauri.js");

const child = spawn(process.execPath, [cliEntry, ...cliArgs], {
  stdio: "inherit",
  shell: false,
  cwd: process.cwd(),
  env: process.env,
});

child.on("exit", (code, signal) => {
  if (signal) process.kill(process.pid, signal);
  process.exit(code ?? 0);
});

// `tauri.conf.json` declares `binaries/upd` as an external binary, so the dev
// and desktop builds fail without it. Build the CLI for the host the first
// time it is missing; CI and release builds call `npm run cli:build` with an
// explicit target instead.
function ensureCliBinary() {
  const triple = hostTriple();
  const suffix = process.platform === "win32" ? ".exe" : "";
  const binary = path.join("src-tauri", "binaries", `upd-${triple}${suffix}`);
  if (fs.existsSync(binary)) return;

  console.log(`Building the upd CLI for ${triple} (missing ${binary})...`);
  const result = spawnSync(process.execPath, ["scripts/build-cli.mjs", triple], {
    stdio: "inherit",
    cwd: process.cwd(),
    env: process.env,
  });
  if (result.status !== 0) {
    process.exit(result.status ?? 1);
  }
}

function hostTriple() {
  const detection = spawnSync("rustc", ["-vV"], { encoding: "utf8" });
  if (detection.status !== 0) {
    console.error("rustc -vV failed; cannot determine the host target.");
    process.exit(1);
  }
  const match = detection.stdout.match(/^host: (.+)$/m);
  if (!match) {
    console.error("Could not read the host target from rustc -vV.");
    process.exit(1);
  }
  return match[1].trim();
}
