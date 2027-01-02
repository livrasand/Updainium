import { isValidAssetPattern, normalizeAssetPatternMode, type Architecture, type AssetPatternMode } from "./assets.ts";
import type { TrackedSource } from "./catalog.ts";

export type SourceInput = {
  url: string;
  appIdentifier?: string;
  launchArguments?: string;
  launchEnvironment?: string;
  extension?: string;
  architecture?: Architecture;
  assetPattern?: string;
  assetPatternMode?: AssetPatternMode;
};

export const extensionPattern = /^\.[a-z0-9]+(?:\.[a-z0-9]+)*$/i;

export function normalizeExtension(input: string | undefined | null): string | undefined {
  const trimmed = (input ?? "").trim();
  if (!trimmed) return undefined;
  const withDot = trimmed.startsWith(".") ? trimmed : `.${trimmed}`;
  return withDot;
}

export function isValidExtension(extension: string): boolean {
  return extensionPattern.test(extension);
}

export function normalizeLaunchArguments(input: string | undefined | null): string | undefined {
  const trimmed = (input ?? "").trim();
  return trimmed ? trimmed : undefined;
}

export function normalizeLaunchEnvironment(input: string | undefined | null): string | undefined {
  const lines = (input ?? "")
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);
  for (const line of lines) {
    const separator = line.indexOf("=");
    if (separator <= 0) {
      throw new Error("Each environment variable must use NAME=value.");
    }
    const name = line.slice(0, separator).trim();
    if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(name)) {
      throw new Error(
        "Environment variable names may contain only letters, numbers, and underscores, and cannot start with a number.",
      );
    }
  }
  return lines.length ? lines.join("\n") : undefined;
}

export function normalizeArchitecture(input: string | undefined | null): Architecture {
  const value = (input ?? "auto").trim().toLowerCase();
  if (value === "auto" || value === "x86_64" || value === "aarch64" || value === "x86" || value === "arm") {
    return value as Architecture;
  }
  return "auto";
}

export function validateSourceUrl(url: string): URL {
  let parsed: URL;
  try {
    parsed = new URL(url.trim());
  } catch {
    throw new Error("Enter a valid HTTPS repository URL.");
  }
  if (parsed.protocol !== "https:" || parsed.username || parsed.password) {
    throw new Error("The source must use a valid HTTPS URL.");
  }
  const parts = parsed.pathname.split("/").filter(Boolean);
  if (parts.length < 2) {
    throw new Error("The URL must point to a public repository.");
  }
  return parsed;
}

export function findDuplicateSource(
  sources: TrackedSource[],
  url: string,
  editingId?: string | null,
): TrackedSource | undefined {
  const normalized = url.trim().toLowerCase();
  return sources.find(
    (source) => source.id !== editingId && source.url.trim().toLowerCase() === normalized,
  );
}

export function validateAddAppInput(
  input: SourceInput,
  existingSources: TrackedSource[],
  editingId?: string | null,
): {
  url: URL;
  extension?: string;
  architecture: Architecture;
  appIdentifier?: string;
  launchArguments?: string;
  launchEnvironment?: string;
  assetPattern?: string;
  assetPatternMode?: AssetPatternMode;
} {
  const url = validateSourceUrl(input.url);
  const extension = normalizeExtension(input.extension);
  if (extension && !isValidExtension(extension)) {
    throw new Error(
      "Enter a valid file extension, such as .AppImage or .zip, or leave the field empty to match the release automatically.",
    );
  }
  const assetPattern = input.assetPattern?.trim() || undefined;
  const assetPatternMode = assetPattern
    ? normalizeAssetPatternMode(input.assetPatternMode)
    : undefined;
  if (assetPattern && assetPatternMode && !isValidAssetPattern(assetPattern, assetPatternMode)) {
    throw new Error("Enter a valid regular expression.");
  }
  const duplicate = findDuplicateSource(existingSources, url.toString(), editingId);
  if (duplicate) {
    throw new Error("This repository is already in your catalog.");
  }
  const appIdentifier = input.appIdentifier?.trim() || undefined;
  const launchArguments = normalizeLaunchArguments(input.launchArguments);
  const launchEnvironment = normalizeLaunchEnvironment(input.launchEnvironment);
  return {
    url,
    extension,
    architecture: normalizeArchitecture(input.architecture),
    appIdentifier,
    launchArguments,
    launchEnvironment,
    assetPattern,
    assetPatternMode,
  };
}

export function removeSourceFromSources(
  sources: TrackedSource[],
  sourceOrId: TrackedSource | string,
): TrackedSource[] {
  const id = typeof sourceOrId === "string" ? sourceOrId : sourceOrId?.id;
  return sources.filter((source) => source.id !== id);
}

export const removeSource = removeSourceFromSources;
export const removeTrackedSource = removeSourceFromSources;
export const removeApp = removeSourceFromSources;
export const removeAppFromCatalog = removeSourceFromSources;
export const removeFromCatalog = removeSourceFromSources;
export const removeSourceFromCatalog = removeSourceFromSources;

export { removeSourceFlow } from "./removeFlow.ts";

export function buildTrackedSource(
  input: SourceInput,
  existingSources: TrackedSource[],
  editingId?: string | null,
  currentSource?: TrackedSource,
): TrackedSource {
  const validated = validateAddAppInput(input, existingSources, editingId);
  const repoPath = validated.url.pathname.split("/").filter(Boolean).slice(0, 2).join("/");
  const repo = `${validated.url.hostname.toLowerCase()}/${repoPath}`;
  const normalizedUrl = validated.url.toString().replace(/\/$/, "");
  return {
    id: editingId ?? crypto.randomUUID(),
    repo,
    url: normalizedUrl,
    appIdentifier: validated.appIdentifier,
    launchArguments: validated.launchArguments,
    launchEnvironment: validated.launchEnvironment,
    assetExtension: validated.extension,
    assetArchitecture: validated.architecture,
    assetPattern: validated.assetPattern,
    assetPatternMode: validated.assetPatternMode,
    version: "",
    assetName: "",
    assetUrl: "",
    checkedAt: "",
    error: "",
    lastKnownInstalledVersion:
      currentSource?.url?.trim().toLowerCase() === normalizedUrl.toLowerCase()
        ? currentSource.lastKnownInstalledVersion
        : undefined,
    installedVersionSource:
      currentSource?.url?.trim().toLowerCase() === normalizedUrl.toLowerCase()
        ? currentSource.installedVersionSource
        : undefined,
    installedVersionDetection:
      currentSource?.url?.trim().toLowerCase() === normalizedUrl.toLowerCase()
        ? currentSource.installedVersionDetection
        : undefined,
    installedVersionDetectedAt:
      currentSource?.url?.trim().toLowerCase() === normalizedUrl.toLowerCase()
        ? currentSource.installedVersionDetectedAt
        : undefined,
    iconUrl:
      currentSource?.url?.trim().toLowerCase() === normalizedUrl.toLowerCase()
        ? currentSource.iconUrl
        : undefined,
    iconCheckedAt:
      currentSource?.url?.trim().toLowerCase() === normalizedUrl.toLowerCase()
        ? currentSource.iconCheckedAt
        : undefined,
  };
}
