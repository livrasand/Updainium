import { appConfigDir, BaseDirectory } from "@tauri-apps/api/path";
import { exists, mkdir, readTextFile, writeTextFile } from "@tauri-apps/plugin-fs";
import type { TrackedSource } from "../catalog.ts";
import { resolveProfileNameConflict } from "./import-export.ts";
import { performMigration, validateMigration } from "./migration.ts";
import {
  type Catalog,
  type CatalogV1,
  type CatalogV2,
  type Profile,
  isCatalogV1,
  isCatalogV2,
  validateCatalogV2,
} from "./types.ts";

const CATALOG_FILENAME = "catalog.json";

export type CatalogFileAdapter = {
  read(): Promise<string | null>;
  write(text: string): Promise<void>;
};

const tauriCatalogFile: CatalogFileAdapter = {
  async read() {
    try {
      const fileExists = await exists(CATALOG_FILENAME, { baseDir: BaseDirectory.AppConfig });
      if (!fileExists) return null;
      return await readTextFile(CATALOG_FILENAME, { baseDir: BaseDirectory.AppConfig });
    } catch {
      return null;
    }
  },
  async write(text) {
    const dir = await appConfigDir();
    await mkdir(dir, { recursive: true });
    await writeTextFile(CATALOG_FILENAME, text, { baseDir: BaseDirectory.AppConfig });
  },
};

async function readSettingsSources(): Promise<TrackedSource[]> {
  const settings = await import("../settings.svelte.ts");
  await settings.loadSettings();
  return settings.getSettings().sources;
}

let catalogFile: CatalogFileAdapter = tauriCatalogFile;
let readLegacySources: () => Promise<TrackedSource[]> = readSettingsSources;
let migrate: (oldCatalog: CatalogV1) => CatalogV2 = performMigration;
let catalogCache: CatalogV2 | null = null;
let loaded = false;
let loadPromise: Promise<CatalogV2> | undefined;
let saveQueue: Promise<void> = Promise.resolve();

export function useCatalogStorage(
  file: CatalogFileAdapter,
  legacySources: () => Promise<TrackedSource[]>,
  migrator: (oldCatalog: CatalogV1) => CatalogV2 = performMigration,
): void {
  catalogFile = file;
  readLegacySources = legacySources;
  migrate = migrator;
  resetCatalogCache();
}

export function resetCatalogCache(): void {
  catalogCache = null;
  loaded = false;
  loadPromise = undefined;
}

async function readCatalogFile(): Promise<Catalog | null> {
  const text = await catalogFile.read();
  if (text === null) return null;
  try {
    return JSON.parse(text) as Catalog;
  } catch {
    return null;
  }
}

async function writeCatalogFile(catalog: CatalogV2): Promise<void> {
  await catalogFile.write(JSON.stringify(catalog, null, 2));
}

function createDefaultCatalog(apps: TrackedSource[] = []): CatalogV2 {
  const now = new Date().toISOString();
  const defaultProfile: Profile = {
    id: crypto.randomUUID(),
    name: "Default",
    type: "workflow",
    workflowType: "custom",
    apps,
    settings: {
      updateCheckInterval: undefined,
      notificationsEnabled: true,
    },
    metadata: {
      created: now,
      modified: now,
      appCount: apps.length,
      description: "Default profile",
    },
  };

  return {
    version: 2,
    activeProfile: defaultProfile.id,
    profiles: {
      [defaultProfile.id]: defaultProfile,
    },
  };
}

async function createCatalogFromLegacySettings(): Promise<CatalogV2> {
  return createDefaultCatalog(await readLegacySources());
}

export async function loadCatalog(): Promise<CatalogV2> {
  if (loaded && catalogCache) return catalogCache;
  if (loadPromise) return loadPromise;

  loadPromise = (async () => {
    const fileData = await readCatalogFile();

    let catalog: CatalogV2;

    if (!fileData) {
      catalog = await createCatalogFromLegacySettings();
    } else if (isCatalogV2(fileData)) {
      if (!validateCatalogV2(fileData)) {
        catalog = await createCatalogFromLegacySettings();
      } else {
        catalog = fileData;
      }
    } else if (isCatalogV1(fileData)) {
      const v1 = fileData as CatalogV1;
      const migrated = migrate(v1);
      catalog = validateMigration(v1, migrated).valid ? migrated : await createCatalogFromLegacySettings();
    } else {
      catalog = await createCatalogFromLegacySettings();
    }

    try {
      await writeCatalogFile(catalog);
    } catch {
      // File write may fail, but we continue with in-memory catalog
    }

    catalogCache = catalog;
    loaded = true;
    return catalog;
  })();

  return loadPromise;
}

export async function saveCatalog(catalog: CatalogV2): Promise<void> {
  if (!validateCatalogV2(catalog)) {
    throw new Error("Invalid catalog V2 structure");
  }

  catalogCache = catalog;

  const snapshot = JSON.parse(JSON.stringify(catalog)) as CatalogV2;
  const next = saveQueue.then(async () => {
    await writeCatalogFile(snapshot);
  });
  saveQueue = next.catch(() => {});
  return next;
}

export async function getActiveProfile(): Promise<Profile> {
  const catalog = await loadCatalog();
  const profile = catalog.profiles[catalog.activeProfile];
  if (!profile) {
    throw new Error(`Active profile ${catalog.activeProfile} not found`);
  }
  return profile;
}

export async function setActiveProfile(profileId: string): Promise<void> {
  const catalog = await loadCatalog();
  if (!(profileId in catalog.profiles)) {
    throw new Error(`Profile ${profileId} not found`);
  }
  catalog.activeProfile = profileId;
  await saveCatalog(catalog);
}

export async function getProfile(profileId: string): Promise<Profile | null> {
  const catalog = await loadCatalog();
  return catalog.profiles[profileId] || null;
}

export async function getAllProfiles(): Promise<Profile[]> {
  const catalog = await loadCatalog();
  return Object.values(catalog.profiles);
}

export async function getAppsInProfile(profileId: string): Promise<TrackedSource[]> {
  const profile = await getProfile(profileId);
  if (!profile) throw new Error(`Profile ${profileId} not found`);
  return profile.apps;
}

export async function updateProfileApps(profileId: string, apps: TrackedSource[]): Promise<void> {
  const catalog = await loadCatalog();
  const profile = catalog.profiles[profileId];
  if (!profile) throw new Error(`Profile ${profileId} not found`);

  profile.apps = apps;
  profile.metadata.appCount = apps.length;
  profile.metadata.modified = new Date().toISOString();

  await saveCatalog(catalog);
}

export async function getTagColors(): Promise<Record<string, string>> {
  const catalog = await loadCatalog();
  return catalog.tagColors ?? {};
}

export async function updateTagColors(tagColors: Record<string, string>): Promise<void> {
  const catalog = await loadCatalog();
  catalog.tagColors = tagColors;
  await saveCatalog(catalog);
}

export async function addAppToProfile(profileId: string, app: TrackedSource): Promise<void> {
  const catalog = await loadCatalog();
  const profile = catalog.profiles[profileId];
  if (!profile) throw new Error(`Profile ${profileId} not found`);

  const exists = profile.apps.some((a) => a.id === app.id);
  if (!exists) {
    profile.apps.push(app);
    profile.metadata.appCount = profile.apps.length;
    profile.metadata.modified = new Date().toISOString();
    await saveCatalog(catalog);
  }
}

export async function removeAppFromProfile(profileId: string, appId: string): Promise<void> {
  const catalog = await loadCatalog();
  const profile = catalog.profiles[profileId];
  if (!profile) throw new Error(`Profile ${profileId} not found`);

  const initialLength = profile.apps.length;
  profile.apps = profile.apps.filter((a) => a.id !== appId);

  if (profile.apps.length < initialLength) {
    profile.metadata.appCount = profile.apps.length;
    profile.metadata.modified = new Date().toISOString();
    await saveCatalog(catalog);
  }
}

export async function restoreProfilesFromBackup(
  backupProfiles: Profile[],
  activeProfileId: string | undefined,
  mode: "merge" | "replace",
): Promise<void> {
  const catalog = await loadCatalog();
  if (mode === "replace") catalog.profiles = {};

  const names = new Set(Object.values(catalog.profiles).map((profile) => profile.name));
  const now = new Date().toISOString();

  for (const profile of backupProfiles) {
    const existing = catalog.profiles[profile.id];
    if (existing) {
      const urls = new Set(existing.apps.map((app) => app.url));
      existing.apps.push(...profile.apps.filter((app) => !urls.has(app.url)));
      existing.metadata.appCount = existing.apps.length;
      existing.metadata.modified = now;
      continue;
    }

    const name = names.has(profile.name) ? resolveProfileNameConflict(profile.name, names) : profile.name;
    names.add(name);
    catalog.profiles[profile.id] = {
      ...profile,
      name,
      apps: [...profile.apps],
      settings: { ...profile.settings },
      metadata: { ...profile.metadata, appCount: profile.apps.length },
    };
  }

  if (mode === "replace" && activeProfileId && catalog.profiles[activeProfileId]) {
    catalog.activeProfile = activeProfileId;
  } else if (!catalog.profiles[catalog.activeProfile]) {
    catalog.activeProfile = Object.keys(catalog.profiles)[0];
  }

  await saveCatalog(catalog);
}

export async function backupCatalog(): Promise<CatalogV2> {
  const catalog = await loadCatalog();
  return JSON.parse(JSON.stringify(catalog));
}

export async function restoreFromBackup(backup: CatalogV2): Promise<void> {
  if (!validateCatalogV2(backup)) {
    throw new Error("Invalid backup catalog");
  }
  await saveCatalog(backup);
}

export async function exportToGistContent(): Promise<string> {
  const catalog = await loadCatalog();
  return JSON.stringify(catalog, null, 2);
}

export async function importFromGistContent(content: string): Promise<CatalogV2> {
  const parsed = JSON.parse(content) as unknown;

  if (!isCatalogV2(parsed)) {
    throw new Error("Invalid catalog format in Gist");
  }

  if (!validateCatalogV2(parsed)) {
    throw new Error("Catalog validation failed");
  }

  return parsed;
}
