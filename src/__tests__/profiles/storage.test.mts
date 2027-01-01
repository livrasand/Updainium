import { test } from "node:test";
import assert from "node:assert/strict";
import {
  addAppToProfile,
  getActiveProfile,
  getAllProfiles,
  getAppsInProfile,
  getProfile,
  loadCatalog,
  removeAppFromProfile,
  restoreProfilesFromBackup,
  saveCatalog,
  setActiveProfile,
  updateProfileApps,
  useCatalogStorage,
  type CatalogFileAdapter,
} from "../../lib/profiles/storage.ts";
import type { CatalogV2, Profile } from "../../lib/profiles/types.ts";
import type { TrackedSource } from "../../lib/catalog.ts";
import { createBackup, parseBackup } from "../../lib/backup.ts";
import { performMigration } from "../../lib/profiles/migration.ts";

const now = "2027-01-01T00:00:00.000Z";

function source(id: string): TrackedSource {
  return {
    id,
    repo: `owner/${id}`,
    url: `https://github.com/owner/${id}`,
    version: "1.0.0",
    assetName: "app.zip",
    assetUrl: `https://github.com/owner/${id}/releases/download/app.zip`,
    checkedAt: now,
    error: "",
  };
}

function profile(id: string, name: string, apps: TrackedSource[] = []): Profile {
  return {
    id,
    name,
    type: "workflow",
    workflowType: "custom",
    apps,
    settings: {},
    metadata: { created: now, modified: now, appCount: apps.length },
  };
}

function catalogJson(profiles: Profile[], activeProfile: string): string {
  const catalog: CatalogV2 = {
    version: 2,
    activeProfile,
    profiles: Object.fromEntries(profiles.map((item) => [item.id, item])),
  };
  return JSON.stringify(catalog);
}

function setup(initialText: string | null, legacy: TrackedSource[] = []) {
  const file = { text: initialText as string | null };
  const adapter: CatalogFileAdapter = {
    async read() {
      return file.text;
    },
    async write(text) {
      file.text = text;
    },
  };
  useCatalogStorage(adapter, async () => legacy);
  return file;
}

function savedCatalog(file: { text: string | null }): CatalogV2 {
  return JSON.parse(file.text ?? "null") as CatalogV2;
}

test("first launch seeds the Default profile with the existing apps", async () => {
  const file = setup(null, [source("a"), source("b")]);

  const catalog = await loadCatalog();
  const active = catalog.profiles[catalog.activeProfile];

  assert.equal(active.name, "Default");
  assert.deepEqual(active.apps.map((app) => app.id), ["a", "b"]);
  assert.equal(savedCatalog(file).activeProfile, catalog.activeProfile);
});

test("an existing V2 catalog loads without using the legacy apps", async () => {
  setup(catalogJson([profile("p1", "Dev", [source("x")])], "p1"), [source("legacy")]);

  const catalog = await loadCatalog();

  assert.equal(catalog.activeProfile, "p1");
  assert.deepEqual(catalog.profiles.p1.apps.map((app) => app.id), ["x"]);
});

test("a V1 catalog file becomes a Default profile and keeps its settings", async () => {
  setup(JSON.stringify({ apps: [source("v1")], settings: { notificationsEnabled: false } }));

  const catalog = await loadCatalog();
  const active = catalog.profiles[catalog.activeProfile];

  assert.equal(active.name, "Default");
  assert.deepEqual(active.apps.map((app) => app.id), ["v1"]);
  assert.equal(active.settings.notificationsEnabled, false);
});

test("an unreadable catalog file falls back to the legacy apps", async () => {
  setup("{not json", [source("s")]);

  const catalog = await loadCatalog();

  assert.deepEqual(catalog.profiles[catalog.activeProfile].apps.map((app) => app.id), ["s"]);
});

test("updateProfileApps writes the new list to the catalog file", async () => {
  const file = setup(catalogJson([profile("p1", "Dev")], "p1"));

  await updateProfileApps("p1", [source("new")]);

  const saved = savedCatalog(file);
  assert.deepEqual(saved.profiles.p1.apps.map((app) => app.id), ["new"]);
  assert.equal(saved.profiles.p1.metadata.appCount, 1);
});

test("saveCatalog rejects an invalid catalog", async () => {
  setup(null);
  await loadCatalog();

  await assert.rejects(saveCatalog({ version: 2, activeProfile: "x", profiles: {} } as unknown as CatalogV2));
});

test("merge restore adds new profiles, skips known URLs and keeps the active profile", async () => {
  const file = setup(catalogJson([profile("p1", "Dev", [source("a")])], "p1"));

  await restoreProfilesFromBackup(
    [profile("p2", "Prod", [source("b")]), profile("p1", "Dev", [source("a"), source("c")])],
    "p2",
    "merge",
  );

  const saved = savedCatalog(file);
  assert.equal(saved.activeProfile, "p1");
  assert.deepEqual(saved.profiles.p2.apps.map((app) => app.id), ["b"]);
  assert.deepEqual(saved.profiles.p1.apps.map((app) => app.id).sort(), ["a", "c"]);
});

test("merge restore renames a profile whose name already exists", async () => {
  const file = setup(catalogJson([profile("p1", "Dev")], "p1"));

  await restoreProfilesFromBackup([profile("p9", "Dev")], undefined, "merge");

  assert.equal(savedCatalog(file).profiles.p9.name, "Dev (imported)");
});

test("replace restore keeps only the backup profiles and their active profile", async () => {
  const file = setup(catalogJson([profile("p1", "Dev", [source("a")])], "p1"));

  await restoreProfilesFromBackup([profile("p2", "Prod", [source("b")])], "p2", "replace");

  const saved = savedCatalog(file);
  assert.deepEqual(Object.keys(saved.profiles), ["p2"]);
  assert.equal(saved.activeProfile, "p2");
});

test("replace restore picks the first profile when the backup active id is unknown", async () => {
  const file = setup(catalogJson([profile("p1", "Dev")], "p1"));

  await restoreProfilesFromBackup([profile("p2", "Prod")], "missing", "replace");

  assert.equal(savedCatalog(file).activeProfile, "p2");
});

test("a backup keeps every profile and the active profile id", () => {
  const backup = createBackup(
    {
      sources: [source("a")],
      backgroundEnabled: true,
      profiles: [profile("p1", "Dev", [source("a")]), profile("p2", "Prod")],
      activeProfileId: "p1",
    },
    false,
  );

  const parsed = parseBackup(JSON.stringify(backup));

  assert.equal(parsed.profiles?.length, 2);
  assert.equal(parsed.activeProfileId, "p1");
  assert.deepEqual(parsed.sources.map((app) => app.id), ["a"]);
});

test("an older backup without profiles parses with no profile data", () => {
  const backup = createBackup({ sources: [source("a")], backgroundEnabled: false }, false);

  const parsed = parseBackup(JSON.stringify(backup));

  assert.equal(parsed.profiles, undefined);
  assert.equal(parsed.activeProfileId, undefined);
});

test("storage helpers read profiles and switch the active one", async () => {
  const file = setup(catalogJson([profile("p1", "Dev", [source("a")]), profile("p2", "Prod")], "p1"));

  assert.equal((await getAllProfiles()).length, 2);
  assert.equal((await getProfile("p2"))?.name, "Prod");
  assert.equal(await getProfile("missing"), null);
  assert.deepEqual((await getAppsInProfile("p1")).map((app) => app.id), ["a"]);

  await setActiveProfile("p2");
  assert.equal((await getActiveProfile()).id, "p2");
  assert.equal(savedCatalog(file).activeProfile, "p2");

  await assert.rejects(setActiveProfile("missing"));
  await assert.rejects(getAppsInProfile("missing"));
});

test("storage helpers add and remove one app at a time", async () => {
  const file = setup(catalogJson([profile("p1", "Dev")], "p1"));

  await addAppToProfile("p1", source("a"));
  await addAppToProfile("p1", source("a"));
  await addAppToProfile("p1", source("b"));
  await removeAppFromProfile("p1", "a");

  const saved = savedCatalog(file).profiles.p1;
  assert.deepEqual(saved.apps.map((app) => app.id), ["b"]);
  assert.equal(saved.metadata.appCount, 1);
});

test("a successful V1 migration keeps the file apps and ignores the legacy sources", async () => {
  setup(JSON.stringify({ apps: [source("a")] }), [source("legacy")]);

  const catalog = await loadCatalog();

  assert.deepEqual(catalog.profiles[catalog.activeProfile].apps.map((app) => app.id), ["a"]);
});

test("a migration that fails validation falls back to the legacy sources", async () => {
  const file = { text: JSON.stringify({ apps: [source("a")] }) as string | null };
  const adapter: CatalogFileAdapter = {
    async read() {
      return file.text;
    },
    async write(text) {
      file.text = text;
    },
  };
  useCatalogStorage(adapter, async () => [source("x"), source("y")], (old) => ({
    ...performMigration(old),
    activeProfile: "missing",
  }));

  const catalog = await loadCatalog();

  assert.deepEqual(catalog.profiles[catalog.activeProfile].apps.map((app) => app.id), ["x", "y"]);
});
