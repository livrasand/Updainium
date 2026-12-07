import type { TrackedSource } from "./catalog.ts";
import { resolveInstalledVersion } from "./versionComparison.ts";

export type InstalledVersionOrigin = "detected" | "manual" | "upToDate" | "unknown";

export function getInstalledVersion(
  source: TrackedSource,
  detected: string | null | undefined,
): string | null {
  return resolveInstalledVersion(source, detected ?? null);
}

export function applyDetectedVersion(source: TrackedSource, version: string | null | undefined): TrackedSource {
  const normalized = (version ?? "").trim();
  if (!normalized) return source;
  if (source.installedVersionSource === "manual") return source;
  return {
    ...source,
    lastKnownInstalledVersion: normalized,
    installedVersionSource: "detected",
  };
}

export function applyManualVersion(source: TrackedSource, version: string): TrackedSource {
  const normalized = version.trim();
  if (!normalized) return source;
  return {
    ...source,
    lastKnownInstalledVersion: normalized,
    installedVersionSource: "manual",
  };
}

export function clearInstalledVersion(source: TrackedSource): TrackedSource {
  const { lastKnownInstalledVersion: _l, installedVersionSource: _s, ...rest } = source;
  return rest as TrackedSource;
}

export function markUpToDate(source: TrackedSource): TrackedSource {
  if (!source.version || source.version === "Unversioned release") return source;
  return {
    ...source,
    lastKnownInstalledVersion: source.version,
    installedVersionSource: "manual",
  };
}

export function installedVersionOrigin(
  source: TrackedSource,
  detected: string | null | undefined,
): InstalledVersionOrigin {
  if (source.installedVersionSource === "manual" && source.lastKnownInstalledVersion) return "manual";
  if (typeof detected === "string" && detected.trim()) return "detected";
  if (source.lastKnownInstalledVersion) return "manual";
  if (detected === null) return "unknown";
  return "unknown";
}

export function installedVersionStatus(
  source: TrackedSource,
  detected: string | null | undefined,
): InstalledVersionOrigin {
  const resolved = getInstalledVersion(source, detected);
  if (!resolved) return "unknown";
  if (source.installedVersionSource === "manual") return "manual";
  if (typeof detected === "string" && detected.trim()) return "detected";
  return "manual";
}

const INSTALL_WATCH_ATTEMPTS = 24;
const INSTALL_WATCH_INTERVAL_MS = 2500;

const ASSET_EXTENSION_PATTERN =
  /\.(deb|rpm|appimage|dmg|pkg|msi|exe|zip|7z|tgz|tar\.gz|tar\.xz|tar\.zst|zst|snap|flatpakref)$/i;

const UNHELPFUL_ASSET_TOKENS =
  /^(v?\d+|\d+(?:\.\d+)+|\d*x\d+|x86|x64|x86_64|amd64|arm|arm64|aarch64|i386|i686|linux|windows|macos|darwin|osx|deb|rpm|appimage|dmg|pkg|msi|exe|setup|installer|install|universal|full|portable|stable|release)$/i;

export function appNameCandidates(source: TrackedSource): string[] {
  const candidates: string[] = [];
  const add = (value: string | undefined): void => {
    const name = (value ?? "").trim();
    if (name.length < 2) return;
    if (candidates.some((candidate) => candidate.toLowerCase() === name.toLowerCase())) return;
    candidates.push(name);
  };

  add(source.repo.split("/").at(-1));

  const stem = (source.assetName ?? "").replace(ASSET_EXTENSION_PATTERN, "");
  add(stem);
  for (const token of stem.split(/[^a-z0-9]+/i)) {
    if (token.length < 2 || UNHELPFUL_ASSET_TOKENS.test(token)) continue;
    add(token);
  }
  return candidates;
}

export type InstalledDetectionDependencies = {
  invoke: <T = unknown>(command: string, args?: Record<string, unknown>) => Promise<T>;
};

export type InstallWatchDependencies = InstalledDetectionDependencies & {
  appNames?: string[];
  attempts?: number;
  intervalMs?: number;
  sleep?: (ms: number) => Promise<void>;
  isCancelled?: () => boolean;
};

export type InstallWatchResult = {
  source: TrackedSource;
  detected: boolean;
  installedVersion: string | null;
  identifier?: string;
  attempts: number;
  cancelled: boolean;
  error?: string;
};

export async function watchForInstalledVersion(
  source: TrackedSource,
  dependencies: InstallWatchDependencies,
): Promise<InstallWatchResult> {
  const attempts = Math.max(1, dependencies.attempts ?? INSTALL_WATCH_ATTEMPTS);
  const intervalMs = Math.max(0, dependencies.intervalMs ?? INSTALL_WATCH_INTERVAL_MS);
  const sleep =
    dependencies.sleep ??
    ((ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms)));
  const appNames = dependencies.appNames ?? appNameCandidates(source);
  const isCancelled = dependencies.isCancelled ?? (() => false);

  let working: TrackedSource = { ...source };
  let lastError: string | undefined;
  let completedAttempts = 0;

  for (let attempt = 1; attempt <= attempts; attempt += 1) {
    if (isCancelled()) {
      return {
        source: working,
        detected: false,
        installedVersion: null,
        identifier: working.appIdentifier,
        attempts: completedAttempts,
        cancelled: true,
        error: lastError,
      };
    }

    completedAttempts = attempt;

    if (!working.appIdentifier) {
      for (const appName of appNames) {
        try {
          const identifier = await dependencies.invoke<string | null>(
            "identify_installed_app_identifier",
            { appName },
          );
          if (identifier?.trim()) {
            working = { ...working, appIdentifier: identifier.trim() };
            break;
          }
        } catch (error) {
          lastError = error instanceof Error ? error.message : String(error);
        }
      }
    }

    if (working.appIdentifier) {
      try {
        const version = await dependencies.invoke<string | null>("get_installed_app_version", {
          identifier: working.appIdentifier,
        });
        const normalized = (version ?? "").trim();
        if (normalized) {
          return {
            source: applyDetectedVersion(working, normalized),
            detected: true,
            installedVersion: normalized,
            identifier: working.appIdentifier,
            attempts: attempt,
            cancelled: false,
          };
        }
      } catch (error) {
        lastError = error instanceof Error ? error.message : String(error);
      }
    }

    if (attempt < attempts) await sleep(intervalMs);
  }

  return {
    source: working,
    detected: false,
    installedVersion: null,
    identifier: working.appIdentifier,
    attempts: completedAttempts,
    cancelled: false,
    error: lastError,
  };
}

export type InstalledDetectionResult = {
  source: TrackedSource;
  ok: boolean;
  installedVersion: string | null;
  detected: boolean;
  error?: string;
};

export async function checkInstalledFlow(
  source: TrackedSource,
  dependencies: InstalledDetectionDependencies,
): Promise<InstalledDetectionResult> {
  if (!source.appIdentifier) {
    return { source, ok: true, installedVersion: null, detected: false };
  }
  try {
    const installedVersion = await dependencies.invoke<string | null>("get_installed_app_version", {
      identifier: source.appIdentifier,
    });
    const nextSource =
      installedVersion && installedVersion.trim() && source.installedVersionSource !== "manual"
        ? applyDetectedVersion(source, installedVersion)
        : source;
    return { source: nextSource, ok: true, installedVersion: installedVersion ?? null, detected: Boolean(installedVersion?.trim()) };
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    return { source, ok: false, installedVersion: null, detected: false, error: message };
  }
}

export const detectInstalledApp = checkInstalledFlow;
export const detectInstalledApplication = checkInstalledFlow;
export const checkInstalledApp = checkInstalledFlow;
