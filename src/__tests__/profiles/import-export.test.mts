import { test } from "node:test";
import assert from "node:assert";
import {
  exportProfileToJSON,
  exportAllProfilesToJSON,
  importProfileFromJSON,
  importProfilesFromJSON,
  resolveProfileNameConflict,
  mergeProfilesIntelligently,
  type ExportedProfile,
} from "../../lib/profiles/import-export.ts";
import type { Profile, CatalogV2 } from "../../lib/profiles/types.ts";

const now = new Date().toISOString();

const mockProfile: Profile = {
  id: "test-profile",
  name: "Test Profile",
  type: "workflow",
  workflowType: "dev",
  apps: [
    {
      id: "app1",
      repo: "owner/app1",
      url: "https://github.com/owner/app1",
      version: "1.0.0",
      assetName: "app1",
      assetUrl: "https://github.com/owner/app1/releases/download/v1.0.0/app1",
      checkedAt: now,
      error: "",
    } as any,
  ],
  settings: { updateCheckInterval: "daily" },
  metadata: { created: now, modified: now, appCount: 1 },
};

test("Import/Export: Exports single profile to JSON", () => {
  const json = exportProfileToJSON(mockProfile);
  const parsed = JSON.parse(json) as ExportedProfile;

  assert.strictEqual(parsed.id, "test-profile", "Should preserve profile ID");
  assert.strictEqual(parsed.name, "Test Profile", "Should preserve profile name");
  assert.ok(parsed.exported_at, "Should add export timestamp");
  assert.strictEqual(parsed.exported_version, 2, "Should set export version");
  assert.strictEqual(parsed.apps.length, 1, "Should preserve apps");
});

test("Import/Export: Exports all profiles to JSON", () => {
  const catalog: CatalogV2 = {
    version: 2,
    activeProfile: "test-profile",
    profiles: {
      "test-profile": mockProfile,
    },
  };

  const json = exportAllProfilesToJSON(catalog);
  const parsed = JSON.parse(json) as { version: number; exported_at: string; profiles: ExportedProfile[] };

  assert.strictEqual(parsed.version, 2, "Should preserve catalog version");
  assert.ok(parsed.exported_at, "Should add export timestamp");
  assert.strictEqual(parsed.profiles.length, 1, "Should export all profiles");
  assert.strictEqual(parsed.profiles[0].id, "test-profile", "Should preserve profile data");
});

test("Import/Export: Imports profile from JSON", () => {
  const json = exportProfileToJSON(mockProfile);
  const imported = importProfileFromJSON(json);

  assert.strictEqual(imported.id, mockProfile.id, "Should preserve ID");
  assert.strictEqual(imported.name, mockProfile.name, "Should preserve name");
  assert.strictEqual(imported.type, mockProfile.type, "Should preserve type");
  assert.strictEqual(imported.apps.length, 1, "Should preserve apps");
});

test("Import/Export: Imports multiple profiles from JSON", () => {
  const profile2: Profile = {
    ...mockProfile,
    id: "profile2",
    name: "Profile 2",
  };

  const json = JSON.stringify({
    version: 2,
    profiles: [mockProfile, profile2],
  });

  const imported = importProfilesFromJSON(json);

  assert.strictEqual(imported.length, 2, "Should import 2 profiles");
  assert.strictEqual(imported[0].id, mockProfile.id, "Should preserve first profile");
  assert.strictEqual(imported[1].id, profile2.id, "Should preserve second profile");
});

test("Import/Export: Rejects invalid profile format", () => {
  const invalidJSON = JSON.stringify({ invalid: "data" });

  assert.throws(
    () => importProfileFromJSON(invalidJSON),
    /Invalid profile export format/,
    "Should reject invalid format",
  );
});

test("Import/Export: Rejects invalid profile type", () => {
  const invalidJSON = JSON.stringify({
    ...mockProfile,
    type: "invalid",
  });

  assert.throws(
    () => importProfileFromJSON(invalidJSON),
    /type must be 'workflow' or 'platform'/,
    "Should reject invalid type",
  );
});

test("Import/Export: Resolves name conflicts", () => {
  const existing = new Set(["Test Profile"]);

  const resolved1 = resolveProfileNameConflict("Test Profile", existing);
  assert.strictEqual(resolved1, "Test Profile (imported)", "Should add (imported) suffix");

  existing.add(resolved1);

  const resolved2 = resolveProfileNameConflict("Test Profile", existing);
  assert.strictEqual(resolved2, "Test Profile (imported 2)", "Should add numeric suffix");

  existing.add(resolved2);

  const resolved3 = resolveProfileNameConflict("Test Profile", existing);
  assert.strictEqual(resolved3, "Test Profile (imported 3)", "Should increment suffix");
});

test("Import/Export: Merges profiles intelligently", () => {
  const existing = new Map<string, Profile>([
    [
      "existing",
      {
        ...mockProfile,
        id: "existing",
        apps: [
          {
            ...mockProfile.apps[0],
            id: "existing-app",
            url: "https://github.com/owner/existing",
          },
        ] as any,
      },
    ],
  ]);

  const imported: ExportedProfile[] = [
    {
      ...mockProfile,
      exported_at: now,
      exported_version: 2,
    },
  ];

  const merged = mergeProfilesIntelligently(existing, imported);

  assert.strictEqual(merged.size, 2, "Should have 2 profiles after merge");

  const profiles = Array.from(merged.values());
  const importedProfile = profiles.find((p) => p.name.includes("imported"));

  assert.ok(importedProfile, "Should add imported profile with conflict resolution");
  assert.ok(importedProfile?.name.includes("imported"), "Should rename conflicting profile");
});

test("Import/Export: Deduplicates apps by URL", () => {
  const existing = new Map<string, Profile>([
    [
      "existing",
      {
        ...mockProfile,
        id: "existing",
        apps: mockProfile.apps,
      },
    ],
  ]);

  const imported: ExportedProfile[] = [
    {
      ...mockProfile,
      id: "new",
      name: "New Profile",
      apps: mockProfile.apps,
      exported_at: now,
      exported_version: 2,
    },
  ];

  const merged = mergeProfilesIntelligently(existing, imported);
  const newProfile = Array.from(merged.values()).find((p) => p.id.startsWith("new"));

  assert.strictEqual(newProfile?.apps.length, 0, "Should deduplicate apps by URL");
});

test("Import/Export: Handles ID conflicts", () => {
  const existing = new Map<string, Profile>([
    [
      "test-profile",
      {
        ...mockProfile,
      },
    ],
  ]);

  const imported: ExportedProfile[] = [
    {
      ...mockProfile,
      exported_at: now,
      exported_version: 2,
    },
  ];

  const merged = mergeProfilesIntelligently(existing, imported);

  const importedProfile = Array.from(merged.values()).find(
    (p) => p.id.startsWith("imported-") && p.name.includes("imported"),
  );

  assert.ok(importedProfile, "Should generate new ID for conflicting profile");
  assert.notStrictEqual(importedProfile?.id, "test-profile", "Should not use conflicting ID");
});
