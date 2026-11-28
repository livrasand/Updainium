import { spawn } from "node:child_process";
import path from "node:path";

const args = process.argv.slice(2);
const [subcommand, ...rest] = args;

const channel = (process.env.RELEASE_CHANNEL || process.env.VITE_RELEASE_CHANNEL || "").toLowerCase();

let cliArgs = [...args];

if (subcommand === "dev") {
  // Development builds always use the dev icon.
  cliArgs = ["dev", "--config", "src-tauri/tauri.dev.conf.json", ...rest];
} else if (subcommand === "build" && (channel === "beta" || channel === "canary")) {
  cliArgs = ["build", "--config", `src-tauri/tauri.${channel}.conf.json`, ...rest];
}

const isWindows = process.platform === "win32";
const bin = isWindows
  ? path.join("node_modules", ".bin", "tauri.cmd")
  : path.join("node_modules", ".bin", "tauri");

const child = spawn(bin, cliArgs, {
  stdio: "inherit",
  shell: false,
  cwd: process.cwd(),
  env: process.env,
});

child.on("exit", (code, signal) => {
  if (signal) process.kill(process.pid, signal);
  process.exit(code ?? 0);
});
