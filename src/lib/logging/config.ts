import { invoke } from "@tauri-apps/api/core";
import { getSetting } from "../settings.svelte.ts";

export type LogVerbosity = "info" | "debug" | "trace";

export function isLoggingEnabled(): boolean {
  return getSetting("plugins.logging.enabled") !== false;
}

export function getLogVerbosity(): LogVerbosity {
  const value = getSetting("plugins.logging.verbosity");
  return value === "debug" || value === "trace" ? value : "info";
}

export function getUtcOffsetMinutes(): number | null {
  const value = getSetting("plugins.logging.utcOffsetMinutes");
  return typeof value === "number" ? value : null;
}

export function applyLoggingConfig(): Promise<void> {
  const autoClear = getSetting("plugins.logging.autoClearEnabled") === true;
  return invoke("log_configure", {
    config: {
      maxFileSizeMb: Number(getSetting("plugins.logging.maxFileSizeMb") ?? 5),
      maxRotatedFiles: Number(getSetting("plugins.logging.maxRotatedFiles") ?? 5),
      autoClearDays: autoClear ? Number(getSetting("plugins.logging.autoClearDays") ?? 30) : null,
      utcOffsetMinutes: getUtcOffsetMinutes(),
    },
  });
}
