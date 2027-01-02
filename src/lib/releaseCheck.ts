import {
  assetForExtension,
  assetForPattern,
  assetForPlatform,
  filterAssetsByInstallMode,
  isValidAssetPattern,
  normalizeAssetPatternMode,
  type Platform,
  type ReleaseAsset,
} from "./assets.ts";
import { giteaProvider } from "./providers/gitea.ts";
import { githubProvider } from "./providers/github.ts";
import { gitlabProvider } from "./providers/gitlab.ts";
import type { TrackedSource } from "./catalog";
import type { Release } from "./providers/types";
import { getUpdateChannel } from "./updateChannels.ts";
import { t } from "./i18n.ts";

export const DEFAULT_ICON_CACHE_MS = 3_600_000;

export function iconCacheDurationMs(value: unknown): number {
  if (value === undefined || value === null || value === "") return DEFAULT_ICON_CACHE_MS;
  const seconds = Number(value);
  return Number.isFinite(seconds) ? Math.max(0, seconds) * 1000 : DEFAULT_ICON_CACHE_MS;
}

export function shouldRefreshSourceIcon(
  source: Pick<TrackedSource, "iconUrl" | "iconCheckedAt">,
  nowMs: number,
  cacheTtlMs = DEFAULT_ICON_CACHE_MS,
): boolean {
  if (cacheTtlMs <= 0 || !source.iconCheckedAt) return true;
  const checkedAt = Date.parse(source.iconCheckedAt);
  return !Number.isFinite(checkedAt) || nowMs - checkedAt >= cacheTtlMs;
}

export type ReleaseCheckDependencies = {
  fetchReleaseMetadata: (apiUrls: string[]) => Promise<unknown>;
  fetchRepositoryIcon?: (apiUrl: string) => Promise<string | null | undefined>;
  now?: () => string;
  nowMs?: () => number;
  iconCacheTtlMs?: number;
};

export type ReleaseCheckResult = {
  source: TrackedSource;
  ok: boolean;
  error?: string;
};

const providers = [githubProvider, gitlabProvider, giteaProvider];

function resolveProvider(input: string | URL): { provider: (typeof providers)[number]; reference: import("./providers/types.ts").SourceReference } {
  let url: URL;
  try {
    url = typeof input === "string" ? new URL(input) : input;
  } catch {
    throw new Error(t("validation.enterValidUrl"));
  }
  if (url.protocol !== "https:" || url.username || url.password) {
    throw new Error(t("validation.httpsUrl"));
  }
  const provider =
    providers.find((candidate) => candidate.match(url)) ?? providers[providers.length - 1];
  const reference = provider.reference(url);
  if (reference.repositoryPath.split("/").length < 2) {
    throw new Error(t("validation.publicRepository"));
  }
  return { provider, reference };
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function publishedAt(item: Record<string, unknown>): number {
  const value =
    item.published_at ?? item.released_at ?? item.created_at;
  return typeof value === "string" ? new Date(value).getTime() : 0;
}

export function selectReleaseAsset(
  source: TrackedSource,
  assets: ReleaseAsset[],
  platform: Platform | null | undefined,
  installedFormat?: string | null,
): ReleaseAsset | undefined {
  if (!platform) return undefined;
  const candidates = filterAssetsByInstallMode(assets, source.installMode);
  if (source.assetPattern) {
    const mode = normalizeAssetPatternMode(source.assetPatternMode);
    if (!isValidAssetPattern(source.assetPattern, mode)) {
      throw new Error(t("errors.invalidAssetPattern"));
    }
    return assetForPattern(
      candidates,
      source.assetPattern,
      mode,
      source.assetArchitecture ?? "auto",
      platform,
      source.assetExtension,
    );
  }
  if (source.assetExtension) {
    return assetForExtension(
      candidates,
      source.assetExtension,
      source.assetArchitecture ?? "auto",
      platform,
    );
  }
  const preferredExtension = installedFormat
    ? `.${installedFormat}`
    : platform.packageFormat;
  return platform ? assetForPlatform(candidates, platform, preferredExtension) : undefined;
}

export function orderedReleases(
  payload: unknown,
  channel: "stable" | "pre-release",
): Record<string, unknown>[] {
  const list = Array.isArray(payload) ? payload : [payload];
  const candidates = list.filter(isRecord).filter((item) => !isDraftRelease(item));
  const byDate = (a: Record<string, unknown>, b: Record<string, unknown>) =>
    publishedAt(b) - publishedAt(a);
  if (channel === "stable") {
    const stable = candidates.filter((item) => !isPrereleaseRelease(item)).sort(byDate);
    if (stable.length === 0) {
      throw new Error(t("errors.noStableRelease"));
    }
    return stable;
  }
  return [
    ...candidates.filter(isPrereleaseRelease).sort(byDate),
    ...candidates.filter((item) => !isPrereleaseRelease(item)).sort(byDate),
  ];
}

export function findReleaseWithAsset(
  source: TrackedSource,
  payload: unknown,
  channel: "stable" | "pre-release",
  platform: Platform | null | undefined,
  normalize: (payload: unknown) => Release,
  installedFormat?: string | null,
): { release: Release; asset: ReleaseAsset } | undefined {
  if (!payload || (Array.isArray(payload) && payload.length === 0)) return undefined;
  for (const candidate of orderedReleases(payload, channel)) {
    const release = normalize(candidate);
    const asset = selectReleaseAsset(source, release.assets ?? [], platform, installedFormat);
    if (asset) return { release, asset };
  }
  return undefined;
}

const isDraftRelease = (item: Record<string, unknown>) => item.draft === true;
const isPrereleaseRelease = (item: Record<string, unknown>) => item.prerelease === true;

function newestRelease(
  candidates: Record<string, unknown>[],
): Record<string, unknown> | undefined {
  return candidates.sort((a, b) => publishedAt(b) - publishedAt(a))[0];
}

export function pickRelease(
  payload: unknown,
  channel: "stable" | "pre-release",
): unknown {
  const list = Array.isArray(payload) ? payload : [payload];
  if (list.length === 0) return payload;

  const candidates = list.filter(isRecord);
  if (candidates.length === 0) return list[0];

  if (channel === "stable") {
    const stable = candidates.filter(
      (item) => !isDraftRelease(item) && !isPrereleaseRelease(item),
    );
    if (stable.length === 0) {
      throw new Error(t("errors.noStableRelease"));
    }
    return newestRelease(stable) ?? list[0];
  }

  const prereleases = candidates.filter(
    (item) => !isDraftRelease(item) && isPrereleaseRelease(item),
  );
  const best = newestRelease(prereleases);
  if (best) return best;

  const fallback = candidates.filter((item) => !isDraftRelease(item));
  return newestRelease(fallback) ?? candidates[0];
}

export async function fetchReleaseNotesForVersion(
  source: TrackedSource,
  version: string | undefined,
  dependencies: Pick<ReleaseCheckDependencies, "fetchReleaseMetadata">,
): Promise<string | undefined> {
  if (!version?.trim()) return undefined;
  const { provider, reference } = resolveProvider(source.url);
  const apiUrls = provider.releaseByTagApiUrls
    ? provider.releaseByTagApiUrls(reference, version)
    : provider.releaseApiUrls(reference);
  try {
    const payload = await dependencies.fetchReleaseMetadata(apiUrls);
    const release = provider.normalize(payload) as Release;
    return release.body ?? undefined;
  } catch {
    return undefined;
  }
}

export async function checkSourceFlow(
  source: TrackedSource,
  platform: Platform | null,
  dependencies: ReleaseCheckDependencies,
): Promise<ReleaseCheckResult> {
  const now = dependencies.now ?? (() => new Date().toISOString());
  try {
    const { provider, reference } = resolveProvider(source.url);
    let iconUrl = source.iconUrl;
    let iconCheckedAt = source.iconCheckedAt;
    if (
      dependencies.fetchRepositoryIcon &&
      shouldRefreshSourceIcon(
        source,
        dependencies.nowMs?.() ?? Date.now(),
        dependencies.iconCacheTtlMs ?? DEFAULT_ICON_CACHE_MS,
      )
    ) {
      try {
        const fetchedIcon = await dependencies.fetchRepositoryIcon(provider.repoApiUrl(reference));
        iconUrl = fetchedIcon || source.iconUrl;
        iconCheckedAt = now();
      } catch {
      }
    }

    const channel = getUpdateChannel(source);
    const apiUrls = provider.releasesApiUrls?.(reference) ?? provider.releaseApiUrls(reference, channel);
    const payload = await dependencies.fetchReleaseMetadata(apiUrls);
    let release = provider.normalize(pickRelease(payload, channel)) as Release;
    let assets = release.assets ?? [];

    let asset = selectReleaseAsset(source, assets, platform);
    if (!asset) {
      const fallback = findReleaseWithAsset(source, payload, channel, platform, provider.normalize);
      if (fallback) {
        release = fallback.release;
        assets = fallback.release.assets ?? [];
        asset = fallback.asset;
      }
    }

    if (!asset) {
      if (source.installMode === "portable" || source.installMode === "standard") {
        const mode = source.installMode === "portable"
          ? t("addApp.installModePortable")
          : t("addApp.installModeStandard");
        throw new Error(t("errors.noAssetForInstallMode", { mode }));
      }
      if (source.assetPattern) {
        const offered = assets
          .slice(0, 5)
          .map((item) => item.name)
          .join(", ");
        const offeredLabel = offered
          ? ` ${t("errors.releaseOffersAssets", { assets: offered })}`
          : "";
        throw new Error(
          t("errors.noAssetMatchesPattern", { pattern: source.assetPattern }) + offeredLabel,
        );
      }
      if (source.assetExtension) {
        const architecture = source.assetArchitecture ?? "auto";
        const availableExtensions = [
          ...new Set(
            assets
              .map((item) => (item.name.match(/\.[^./]+$/)?.[0] ?? "").toLowerCase())
              .filter(Boolean),
          ),
        ].sort();
        const availableLabel = availableExtensions.length
          ? t("errors.releaseOffers", { extensions: availableExtensions.join(", ") })
          : "";
        throw new Error(
          t("errors.noAssetEndsWith", { extension: source.assetExtension, architecture, availableLabel }),
        );
      }
      const supported = platform ? (assets.length ? "see release assets" : "no known formats") : "no platform";
      throw new Error(
        `No release asset matched ${platform?.os ?? "this system"} ${platform?.arch ?? ""} automatically. Preferred formats: ${supported}.`,
      );
    }

    const sameAsset =
      source.assetUrl === asset.browser_download_url &&
      (source.sha256 ?? undefined) === (asset.sha256 ?? undefined);
    const updated: TrackedSource = {
      ...source,
      version: release.tag_name || release.name || t("cards.unversionedRelease"),
      releaseDate: release.published_at ?? undefined,
      releaseNotes: release.body ?? undefined,
      assetName: asset.name,
      assetUrl: asset.browser_download_url,
      sha256: asset.sha256 ?? undefined,
      checkedAt: now(),
      error: "",
      iconUrl: iconUrl ?? source.iconUrl,
      iconCheckedAt,
      downloadPath: sameAsset ? source.downloadPath : undefined,
      downloadedSha256: sameAsset ? source.downloadedSha256 : undefined,
      hashVerified: sameAsset ? source.hashVerified : undefined,
      verificationStatus: sameAsset && source.hashVerified === true
        ? "verified"
        : sameAsset && source.hashVerified === false
          ? "failed"
          : asset.sha256
            ? "pending"
            : "unavailable",
      signatureStatus: source.signatureStatus ?? "unavailable",
    };
    return { source: updated, ok: true };
  } catch (error) {
    const detail = error instanceof Error ? error.message : String(error);
    return {
      source: { ...source, checkedAt: now(), error: detail },
      ok: false,
      error: detail,
    };
  }
}
