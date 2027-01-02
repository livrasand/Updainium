import type {
  InstalledVersionConfidence,
  InstalledVersionDetectionMetadata,
  TrackedSource,
} from "./catalog.ts";
import type { PackageManagerName } from "./packageManagers/types.ts";
import { compareVersions, resolveInstalledVersion } from "./versionComparison.ts";

export type InstalledVersionDetection = InstalledVersionDetectionMetadata & {
  version: string;
};

type DetectionCandidate = InstalledVersionDetection & { exact?: boolean };

export type InstalledVersionOrigin = "detected" | "manual" | "upToDate" | "unknown";

export function getInstalledVersion(
  source: TrackedSource,
  detected: string | null | undefined,
): string | null {
  return resolveInstalledVersion(source, detected ?? null);
}

export function applyDetectedVersion(
  source: TrackedSource,
  version: string | null | undefined,
  detection?: InstalledVersionDetectionMetadata | null,
): TrackedSource {
  const normalized = (version ?? "").trim();
  if (!normalized) return source;
  if (source.installedVersionSource === "manual") return source;
  return {
    ...source,
    lastKnownInstalledVersion: normalized,
    installedVersionSource: "detected",
    installedVersionDetection: detection
      ? { source: detection.source, confidence: detection.confidence }
      : undefined,
    installedVersionDetectedAt: detection?.detectedAt ?? source.installedVersionDetectedAt,
  };
}

export function applyManualVersion(source: TrackedSource, version: string): TrackedSource {
  const normalized = version.trim();
  if (!normalized) return source;
  return {
    ...source,
    lastKnownInstalledVersion: normalized,
    installedVersionSource: "manual",
    installedVersionDetection: undefined,
    installedVersionDetectedAt: undefined,
  };
}

export function clearInstalledVersion(source: TrackedSource): TrackedSource {
  const {
    lastKnownInstalledVersion: _l,
    installedVersionSource: _s,
    installedVersionDetection: _d,
    installedVersionDetectedAt: _t,
    ...rest
  } = source;
  return rest as TrackedSource;
}

export function markUpToDate(source: TrackedSource): TrackedSource {
  if (!source.version || source.version === "Unversioned release") return source;
  return {
    ...source,
    lastKnownInstalledVersion: source.version,
    installedVersionSource: "manual",
    installedVersionDetection: undefined,
    installedVersionDetectedAt: undefined,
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

export const DEFAULT_INSTALLED_VERSION_CACHE_MS = 3_600_000;
export const DEFAULT_INSTALLED_VERSION_TIMEOUT_MS = 5000;

export type InstalledDetectionDependencies = {
  invoke: <T = unknown>(command: string, args?: Record<string, unknown>) => Promise<T>;
  packageManagers?: PackageManagerName[];
  timeoutMs?: number;
  cacheTtlMs?: number;
  debug?: boolean | (() => boolean);
  now?: () => number;
  logger?: (message: string) => void;
  cacheFingerprint?: (identifier: string) => Promise<string | null | undefined>;
};

type InstalledVersionCacheEntry = {
  detection: InstalledVersionDetection | null;
  createdAt: number;
  fingerprint?: string | null;
};

type PendingInstalledVersionDetection = {
  generation: number;
  promise: Promise<InstalledVersionDetection | null>;
};

const installedVersionCache = new Map<string, InstalledVersionCacheEntry>();
const pendingInstalledVersionDetections = new Map<string, PendingInstalledVersionDetection>();
let installedVersionCacheGeneration = 0;

export function clearInstalledVersionCache(): void {
  installedVersionCache.clear();
  installedVersionCacheGeneration += 1;
}

function installedVersionDebug(
  dependencies: InstalledDetectionDependencies,
  message: string,
): void {
  const enabled =
    typeof dependencies.debug === "function" ? dependencies.debug() : dependencies.debug;
  if (!enabled) return;
  const logger = dependencies.logger ?? ((detail: string) => console.debug(detail));
  logger(`[installed-version] ${message}`);
}

function installedVersionCacheKey(
  source: TrackedSource,
  packageName: string,
  managers: PackageManagerName[],
): string {
  return JSON.stringify([
    source.id,
    source.repo,
    source.appIdentifier ?? "",
    packageName,
    [...managers].sort(),
  ]);
}

async function installedVersionFingerprint(
  source: TrackedSource,
  dependencies: InstalledDetectionDependencies,
  timeoutMs: number,
): Promise<string | null | undefined> {
  if (!source.appIdentifier) return null;
  try {
    const pending =
      dependencies.cacheFingerprint?.(source.appIdentifier) ??
      dependencies.invoke<string | null>("get_installed_app_cache_fingerprint", {
        identifier: source.appIdentifier,
      });
    return (await withTimeout(Promise.resolve(pending), timeoutMs)) ?? null;
  } catch {
    return undefined;
  }
}

async function readInstalledVersionCache(
  key: string,
  source: TrackedSource,
  dependencies: InstalledDetectionDependencies,
  timeoutMs: number,
): Promise<{ hit: boolean; detection: InstalledVersionDetection | null }> {
  const entry = installedVersionCache.get(key);
  if (!entry) return { hit: false, detection: null };
  const now = dependencies.now?.() ?? Date.now();
  const cacheTtlMs = Math.max(
    0,
    dependencies.cacheTtlMs ?? DEFAULT_INSTALLED_VERSION_CACHE_MS,
  );
  if (cacheTtlMs === 0 || now - entry.createdAt >= cacheTtlMs) {
    installedVersionCache.delete(key);
    installedVersionDebug(dependencies, `cache expired for ${source.id}`);
    return { hit: false, detection: null };
  }
  const fingerprint = await installedVersionFingerprint(source, dependencies, timeoutMs);
  if (fingerprint !== undefined) {
    if (entry.fingerprint !== undefined && fingerprint !== entry.fingerprint) {
      installedVersionCache.delete(key);
      installedVersionDebug(dependencies, `cache invalidated for ${source.id}`);
      return { hit: false, detection: null };
    }
    if (entry.fingerprint === undefined) entry.fingerprint = fingerprint;
  }
  installedVersionDebug(dependencies, `cache hit for ${source.id}`);
  return { hit: true, detection: entry.detection };
}

function withTimeout<T>(promise: Promise<T>, timeoutMs: number): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = setTimeout(
      () => reject(new Error("Installed version detection timed out")),
      timeoutMs,
    );
    promise.then(
      (value) => {
        clearTimeout(timer);
        resolve(value);
      },
      (error) => {
        clearTimeout(timer);
        reject(error);
      },
    );
  });
}

const confidenceRank: Record<InstalledVersionConfidence, number> = {
  low: 0,
  medium: 1,
  high: 2,
};

export function selectInstalledVersion(
  candidates: DetectionCandidate[],
): InstalledVersionDetection | null {
  const selected = [...candidates]
    .filter((candidate) => candidate.version.trim())
    .sort((left, right) => {
      const exactOrder = Number(right.exact !== false) - Number(left.exact !== false);
      if (exactOrder !== 0) return exactOrder;
      const confidenceOrder =
        (confidenceRank[right.confidence] ?? 0) - (confidenceRank[left.confidence] ?? 0);
      if (confidenceOrder !== 0) return confidenceOrder;
      return compareVersions(right.version, left.version);
    })[0];
  if (!selected) return null;
  const { exact: _exact, ...detection } = selected;
  return { ...detection, version: detection.version.trim() };
}

async function queryInstalledVersion(
  source: TrackedSource,
  dependencies: InstalledDetectionDependencies,
): Promise<InstalledVersionDetection | null> {
  const timeoutMs = Math.max(1, dependencies.timeoutMs ?? DEFAULT_INSTALLED_VERSION_TIMEOUT_MS);
  const packageName = source.repo.split("/").pop()?.trim() || "";
  const tasks: Array<Promise<DetectionCandidate[]>> = [];

  const managers = dependencies.packageManagers ?? [];
  if (packageName && managers.length > 0) {
    tasks.push(
      (async () => {
        const results = await Promise.allSettled(
          managers.map(async (manager): Promise<DetectionCandidate | null> => {
            installedVersionDebug(dependencies, `query ${manager} for ${source.id}`);
            const version = await withTimeout(
              dependencies.invoke<string | null>(
                "detect_package_manager",
                { manager, packageName },
              ),
              timeoutMs,
            );
            const normalized = version?.trim();
            if (!normalized) return null;
            return {
              version: normalized,
              source: manager,
              confidence: "high",
              exact: true,
            };
          }),
        );
        const firstError = results.find((result) => result.status === "rejected");
        if (
          results.length > 0 &&
          results.every((result) => result.status === "rejected") &&
          firstError?.status === "rejected"
        ) {
          throw firstError.reason;
        }
        return results.flatMap((result) =>
          result.status === "fulfilled" && result.value ? [result.value] : [],
        );
      })(),
    );
  }

  if (source.appIdentifier) {
    installedVersionDebug(dependencies, `query system source for ${source.id}`);
    tasks.push(
      withTimeout(
        dependencies.invoke<InstalledVersionDetection | null>(
          "get_installed_app_version_details",
          { identifier: source.appIdentifier },
        ),
        timeoutMs,
      ).then((detection) => {
        if (!detection || typeof detection.version !== "string") return [];
        return [{ ...detection, exact: true }];
      }),
    );
  }

  if (tasks.length === 0) return null;
  const settled = await Promise.allSettled(tasks);
  const candidates = settled.flatMap((result) =>
    result.status === "fulfilled" ? result.value : [],
  );
  const firstError = settled.find((result) => result.status === "rejected");
  if (candidates.length === 0 && firstError?.status === "rejected") {
    throw firstError.reason;
  }
  return selectInstalledVersion(candidates);
}

export async function detectInstalledVersion(
  source: TrackedSource,
  dependencies: InstalledDetectionDependencies,
): Promise<InstalledVersionDetection | null> {
  const timeoutMs = Math.max(
    1,
    dependencies.timeoutMs ?? DEFAULT_INSTALLED_VERSION_TIMEOUT_MS,
  );
  const cacheTtlMs = Math.max(
    0,
    dependencies.cacheTtlMs ?? DEFAULT_INSTALLED_VERSION_CACHE_MS,
  );
  const packageName = source.repo.split("/").pop()?.trim() || "";
  const managers = dependencies.packageManagers ?? [];
  const key = installedVersionCacheKey(source, packageName, managers);
  if (cacheTtlMs > 0) {
    const cached = await readInstalledVersionCache(
      key,
      source,
      dependencies,
      timeoutMs,
    );
    if (cached.hit) return cached.detection;
  }

  const generation = installedVersionCacheGeneration;
  const pending = pendingInstalledVersionDetections.get(key);
  if (pending?.generation === generation) return pending.promise;

  const promise = (async () => {
    const startedAt = dependencies.now?.() ?? Date.now();
    try {
      const detection = await queryInstalledVersion(source, dependencies);
      const completedAt = dependencies.now?.() ?? Date.now();
      const detected = detection
        ? {
            ...detection,
            detectedAt: detection.detectedAt ?? new Date(completedAt).toISOString(),
          }
        : null;
      const fingerprint = await installedVersionFingerprint(
        source,
        dependencies,
        Math.max(1, timeoutMs - (completedAt - startedAt)),
      );
      if (cacheTtlMs > 0 && generation === installedVersionCacheGeneration) {
        installedVersionCache.set(key, {
          detection: detected,
          createdAt: completedAt,
          fingerprint,
        });
        installedVersionDebug(dependencies, `cache stored for ${source.id}`);
      }
      return detected;
    } catch (error) {
      installedVersionDebug(
        dependencies,
        `detection failed for ${source.id}: ${error instanceof Error ? error.message : String(error)}`,
      );
      throw error;
    }
  })();
  pendingInstalledVersionDetections.set(key, { generation, promise });
  try {
    return await promise;
  } finally {
    if (pendingInstalledVersionDetections.get(key)?.promise === promise) {
      pendingInstalledVersionDetections.delete(key);
    }
  }
}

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

    if (working.appIdentifier || dependencies.packageManagers?.length) {
      try {
        const detection = await detectInstalledVersion(working, dependencies);
        const normalized = detection?.version.trim() ?? "";
        if (normalized) {
          return {
            source: applyDetectedVersion(working, normalized, detection),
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
  if (!source.appIdentifier && !dependencies.packageManagers?.length) {
    return { source, ok: true, installedVersion: null, detected: false };
  }
  try {
    const detection = await detectInstalledVersion(source, dependencies);
    const installedVersion = detection?.version ?? null;
    const nextSource =
      detection && source.installedVersionSource !== "manual"
        ? applyDetectedVersion(source, installedVersion, detection)
        : source;
    return {
      source: nextSource,
      ok: true,
      installedVersion,
      detected: Boolean(installedVersion?.trim()),
    };
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    return { source, ok: false, installedVersion: null, detected: false, error: message };
  }
}

export const detectInstalledApp = checkInstalledFlow;
export const detectInstalledApplication = checkInstalledFlow;
export const checkInstalledApp = checkInstalledFlow;
