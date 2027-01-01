import type { CatalogV1, CatalogV2 } from "./types.ts";
import { migrateV1ToV2, validateCatalogV2 } from "./types.ts";

export interface ValidationResult {
  valid: boolean;
  errors: string[];
  warnings: string[];
}

export function validateMigration(oldCatalog: CatalogV1, newCatalog: CatalogV2): ValidationResult {
  const errors: string[] = [];
  const warnings: string[] = [];

  if (!validateCatalogV2(newCatalog)) {
    errors.push("New catalog V2 structure is invalid");
    return { valid: false, errors, warnings };
  }

  const oldAppsCount = (oldCatalog.apps || []).length;
  let newAppsCount = 0;

  for (const profile of Object.values(newCatalog.profiles)) {
    newAppsCount += profile.apps.length;
  }

  if (newAppsCount !== oldAppsCount) {
    errors.push(`App count mismatch: V1 had ${oldAppsCount}, V2 has ${newAppsCount}`);
  }

  if (!newCatalog.migration || newCatalog.migration.status !== "completed") {
    warnings.push("Migration metadata not properly set");
  }

  if (!newCatalog.activeProfile || !(newCatalog.activeProfile in newCatalog.profiles)) {
    errors.push("Active profile is not valid");
  }

  return {
    valid: errors.length === 0,
    errors,
    warnings,
  };
}

export function performMigration(oldCatalog: CatalogV1): CatalogV2 {
  return migrateV1ToV2(oldCatalog, oldCatalog.settings as Record<string, unknown>);
}

export function createBackupBefore(catalog: CatalogV1): string {
  return JSON.stringify(catalog);
}

export function restoreV1FromBackup(backupJson: string): CatalogV1 {
  const backup = JSON.parse(backupJson) as CatalogV1;
  if (!Array.isArray(backup.apps)) {
    throw new Error("Backup is not a valid V1 catalog");
  }
  return backup;
}

export function canRollback(catalog: CatalogV2): boolean {
  return (
    !!catalog.migration &&
    catalog.migration.from === 1 &&
    catalog.migration.status === "completed"
  );
}

export function markMigrationFailed(catalog: CatalogV2): CatalogV2 {
  if (catalog.migration) {
    catalog.migration.status = "failed";
    catalog.migration.timestamp = new Date().toISOString();
  }
  return catalog;
}
