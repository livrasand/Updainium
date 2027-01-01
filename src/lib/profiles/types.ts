import type { TrackedSource } from "../catalog.ts";
import type { UpdateCheckInterval } from "../updateSchedule.ts";

export type WorkflowType = "dev" | "prod" | "utils" | "gaming" | "custom";
export type PlatformType = "macos" | "linux" | "windows";
export type ProfileType = "workflow" | "platform";

export interface ProfileSettings {
  updateCheckInterval?: UpdateCheckInterval;
  notificationsEnabled?: boolean;
  plugins?: string[];
  installDebWithCommand?: boolean;
  installRpmWithCommand?: string;
  installAlpineWithCommand?: string;
  portableDir?: string;
  startOnLogin?: boolean;
  trayIcon?: boolean;
  gistUrl?: string;
  updateChannel?: "stable" | "pre-release";
  preferredAssetExtension?: string;
  lastCheckedAt?: number;
  notifiedSignature?: string;
}

export interface ProfileMetadata {
  created: string;
  modified: string;
  appCount: number;
  description?: string;
}

export interface Profile {
  id: string;
  name: string;
  type: ProfileType;
  workflowType?: WorkflowType;
  platform?: PlatformType;
  apps: TrackedSource[];
  settings: ProfileSettings;
  metadata: ProfileMetadata;
}

export interface MigrationInfo {
  from: number;
  timestamp: string;
  status: "completed" | "failed";
}

export interface CatalogV1 {
  apps: TrackedSource[];
  settings?: Record<string, unknown>;
}

export interface CatalogV2 {
  version: 2;
  activeProfile: string;
  profiles: Record<string, Profile>;
  tagColors?: Record<string, string>;
  osProfileApplied?: boolean;
  migration?: MigrationInfo;
  backupMetadata?: {
    lastBackupTime?: string;
    gistId?: string;
    lastBackupStatus?: "success" | "failed";
  };
}

export type Catalog = CatalogV1 | CatalogV2;

export function isCatalogV2(catalog: unknown): catalog is CatalogV2 {
  if (typeof catalog !== "object" || catalog === null) return false;
  const obj = catalog as Record<string, unknown>;
  return obj.version === 2 && typeof obj.profiles === "object" && obj.profiles !== null;
}

export function isCatalogV1(catalog: unknown): catalog is CatalogV1 {
  if (typeof catalog !== "object" || catalog === null) return false;
  const obj = catalog as Record<string, unknown>;
  return Array.isArray(obj.apps) && !("version" in obj);
}

export function migrateV1ToV2(v1: CatalogV1, existingSettings?: Record<string, unknown>): CatalogV2 {
  const now = new Date().toISOString();
  const defaultProfile: Profile = {
    id: crypto.randomUUID(),
    name: "Default",
    type: "workflow",
    workflowType: "custom",
    apps: v1.apps || [],
    settings: {
      notificationsEnabled: existingSettings?.notificationsEnabled as boolean | undefined,
      plugins: existingSettings?.plugins as string[] | undefined,
    },
    metadata: {
      created: now,
      modified: now,
      appCount: (v1.apps || []).length,
      description: "Default profile (migrated from single catalog)",
    },
  };

  return {
    version: 2,
    activeProfile: defaultProfile.id,
    profiles: {
      [defaultProfile.id]: defaultProfile,
    },
    migration: {
      from: 1,
      timestamp: now,
      status: "completed",
    },
  };
}

export function validateProfile(profile: unknown): profile is Profile {
  if (typeof profile !== "object" || profile === null) return false;
  const p = profile as Record<string, unknown>;
  return (
    typeof p.id === "string" &&
    typeof p.name === "string" &&
    (p.type === "workflow" || p.type === "platform") &&
    Array.isArray(p.apps) &&
    typeof p.settings === "object" &&
    typeof p.metadata === "object"
  );
}

export function validateCatalogV2(catalog: unknown): catalog is CatalogV2 {
  if (!isCatalogV2(catalog)) return false;
  const v2 = catalog as CatalogV2;
  if (typeof v2.activeProfile !== "string") return false;
  if (!(v2.activeProfile in v2.profiles)) return false;
  return Object.values(v2.profiles).every(validateProfile);
}
