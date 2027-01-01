import { test } from "node:test";
import assert from "node:assert";
import {
  migrateV1ToV2,
  isCatalogV1,
  isCatalogV2,
  validateCatalogV2,
} from "../../lib/profiles/types.ts";
import {
  validateMigration,
  performMigration,
  createBackupBefore,
  restoreV1FromBackup,
  canRollback,
  markMigrationFailed,
} from "../../lib/profiles/migration.ts";

test("Migration: Detects V1 catalog correctly", () => {
  const v1 = {
    apps: [{ id: "test", repo: "owner/repo", url: "https://github.com/owner/repo" }],
    settings: { notificationsEnabled: false },
  };

  assert.strictEqual(isCatalogV1(v1), true, "Should detect V1 catalog");
  assert.strictEqual(isCatalogV2(v1), false, "Should not be V2");
});

test("Migration: Detects V2 catalog correctly", () => {
  const v2 = {
    version: 2,
    activeProfile: "default",
    profiles: {},
  };

  assert.strictEqual(isCatalogV2(v2), true, "Should detect V2 catalog");
  assert.strictEqual(isCatalogV1(v2), false, "Should not be V1");
});

test("Migration: Converts V1 to V2 without data loss", () => {
  const apps = [
    { id: "app1", repo: "owner/repo1", url: "https://github.com/owner/repo1", version: "1.0.0", assetName: "", assetUrl: "", checkedAt: "", error: "" },
    { id: "app2", repo: "owner/repo2", url: "https://github.com/owner/repo2", version: "2.0.0", assetName: "", assetUrl: "", checkedAt: "", error: "" },
  ];
  const v1 = {
    apps,
    settings: { notificationsEnabled: false },
  };

  const v2 = migrateV1ToV2(v1, v1.settings);

  assert.strictEqual(v2.version, 2, "Version should be 2");
  assert.strictEqual(Object.keys(v2.profiles).length, 1, "Should have 1 default profile");

  const defaultProfile = Object.values(v2.profiles)[0];
  assert.strictEqual(defaultProfile.apps.length, 2, "Should preserve all apps");
  assert.strictEqual(defaultProfile.apps[0].id, "app1", "Should preserve first app");
  assert.strictEqual(defaultProfile.apps[1].id, "app2", "Should preserve second app");
  assert.strictEqual(defaultProfile.settings.notificationsEnabled, false, "Should preserve settings");
});

test("Migration: Handles empty V1 catalog", () => {
  const v1 = { apps: [] as any[], settings: {} };
  const v2 = migrateV1ToV2(v1, v1.settings);

  assert.strictEqual(v2.version, 2);
  const defaultProfile = Object.values(v2.profiles)[0];
  assert.strictEqual(defaultProfile.apps.length, 0, "Should have empty apps");
});

test("Migration: Validates successful migration", () => {
  const v1 = {
    apps: [
      { id: "app1", repo: "owner/repo1", url: "https://github.com/owner/repo1", assetName: "", assetUrl: "", checkedAt: "", error: "" },
      { id: "app2", repo: "owner/repo2", url: "https://github.com/owner/repo2", assetName: "", assetUrl: "", checkedAt: "", error: "" },
    ] as any[],
    settings: {},
  };

  const v2 = performMigration(v1);
  const result = validateMigration(v1, v2);

  assert.strictEqual(result.valid, true, "Migration should be valid");
  assert.strictEqual(result.errors.length, 0, "Should have no errors");
});

test("Migration: Detects app count mismatch", () => {
  const v1 = {
    apps: [{ id: "app1", repo: "owner/repo1", url: "https://github.com/owner/repo1", assetName: "", assetUrl: "", checkedAt: "", error: "" }] as any[],
    settings: {},
  };

  const v2 = migrateV1ToV2(v1, {});
  const profile = Object.values(v2.profiles)[0];
  profile.apps = []; // Corrupt the migration

  const result = validateMigration(v1, v2);

  assert.strictEqual(result.valid, false, "Should detect mismatch");
  assert.ok(
    result.errors.some((e) => e.includes("App count mismatch")),
    "Should report app count error",
  );
});

test("Migration: Backup and restore V1", () => {
  const original = {
    apps: [{ id: "app1", repo: "owner/repo1", url: "https://github.com/owner/repo1", assetName: "", assetUrl: "", checkedAt: "", error: "" }] as any[],
    settings: { notificationsEnabled: false },
  };

  const backup = createBackupBefore(original);
  const restored = restoreV1FromBackup(backup);

  assert.deepStrictEqual(restored, original, "Should restore V1 exactly");
});

test("Migration: Tracks migration metadata", () => {
  const v1 = { apps: [] as any[], settings: {} };
  const v2 = migrateV1ToV2(v1, {});

  assert.ok(v2.migration, "Should have migration metadata");
  assert.strictEqual(v2.migration.from, 1, "Should track origin version");
  assert.strictEqual(v2.migration.status, "completed", "Should mark as completed");
  assert.ok(v2.migration.timestamp, "Should have timestamp");
});

test("Migration: Detects rollback capability", () => {
  const v1 = { apps: [] as any[], settings: {} };
  const v2 = migrateV1ToV2(v1, {});

  assert.strictEqual(canRollback(v2), true, "Should be able to rollback");
});

test("Migration: Marks migration as failed", () => {
  const v1 = { apps: [] as any[], settings: {} };
  const v2 = migrateV1ToV2(v1, {});

  markMigrationFailed(v2);

  assert.strictEqual(v2.migration?.status, "failed", "Should mark as failed");
  assert.ok(v2.migration?.timestamp, "Should update timestamp");
});

test("Migration: Preserves profile name on default migration", () => {
  const v1 = { apps: [] as any[], settings: {} };
  const v2 = migrateV1ToV2(v1, {});

  const defaultProfile = Object.values(v2.profiles)[0];
  assert.strictEqual(defaultProfile.name, "Default", "Should name default profile");
  assert.strictEqual(defaultProfile.type, "workflow", "Should be workflow type");
});

test("Migration: Validates V2 structure", () => {
  const v1 = { apps: [], settings: {} };
  const v2 = migrateV1ToV2(v1, {});

  assert.strictEqual(validateCatalogV2(v2), true, "V2 should be valid");
});
