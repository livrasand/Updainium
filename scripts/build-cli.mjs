import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

// Builds the `upd` CLI and places it where the Tauri bundler expects the
// external binary: src-tauri/binaries/upd-<target-triple>[.exe].
// Usage: node scripts/build-cli.mjs [target-triple]  (defaults to the host)
// The universal-apple-darwin target builds both architectures and lipo's
// them; the per-architecture binaries are kept alongside because the Tauri
// bundler merges them itself for universal macOS builds.

const target = process.argv[2] || process.env.CLI_TARGET_TRIPLE || "";
const srcTauri = path.resolve("src-tauri");
const workspaceRoot = path.dirname(srcTauri);

const isUniversal = target === "universal-apple-darwin";
const buildTargets = isUniversal
  ? ["aarch64-apple-darwin", "x86_64-apple-darwin"]
  : [target || hostTriple()];

for (const buildTarget of buildTargets) {
  const result = spawnSync("cargo", ["build", "--release", "-p", "upd", "--target", buildTarget], {
    cwd: srcTauri,
    stdio: "inherit",
  });
  if (result.status !== 0) {
    process.exit(result.status ?? 1);
  }
}

const outputDirectory = path.join(srcTauri, "binaries");
fs.mkdirSync(outputDirectory, { recursive: true });

for (const buildTarget of buildTargets) {
  const executableName = `upd${buildTarget.startsWith("x86_64-pc-windows") ? ".exe" : ""}`;
  const builtBinary = path.join(srcTauri, "target", buildTarget, "release", executableName);
  const outputBinary = path.join(outputDirectory, `upd-${buildTarget}${executableName.endsWith(".exe") ? ".exe" : ""}`);
  fs.copyFileSync(builtBinary, outputBinary);
  fs.chmodSync(outputBinary, 0o755);
  console.log(`upd CLI ready at ${path.relative(workspaceRoot, outputBinary)}`);
}

if (isUniversal) {
  const lipoOutput = path.join(srcTauri, "target", "universal-apple-darwin", "release", "upd");
  fs.mkdirSync(path.dirname(lipoOutput), { recursive: true });
  const lipo = spawnSync(
    "lipo",
    [
      "-create",
      path.join(srcTauri, "target", "aarch64-apple-darwin", "release", "upd"),
      path.join(srcTauri, "target", "x86_64-apple-darwin", "release", "upd"),
      "-output",
      lipoOutput,
    ],
    { stdio: "inherit" },
  );
  if (lipo.status !== 0) {
    process.exit(lipo.status ?? 1);
  }
  fs.chmodSync(lipoOutput, 0o755);
  const universalCopy = path.join(outputDirectory, "upd-universal-apple-darwin");
  fs.copyFileSync(lipoOutput, universalCopy);
  fs.chmodSync(universalCopy, 0o755);
  console.log(`upd CLI ready at ${path.relative(workspaceRoot, universalCopy)}`);
}

function hostTriple() {
  const detection = spawnSync("rustc", ["-vV"], { encoding: "utf8" });
  if (detection.status !== 0) {
    throw new Error("rustc -vV failed; pass a target triple explicitly.");
  }
  const match = detection.stdout.match(/^host: (.+)$/m);
  if (!match) {
    throw new Error("Could not detect the host triple; pass a target triple explicitly.");
  }
  return match[1].trim();
}
