import { test } from "node:test";
import assert from "node:assert/strict";
import { ProfileManager } from "../../lib/profiles/manager.ts";
import { exportProfileToJSON } from "../../lib/profiles/import-export.ts";
import { updateProfileApps, useCatalogStorage, type CatalogFileAdapter } from "../../lib/profiles/storage.ts";
import type { CatalogV2, Profile } from "../../lib/profiles/types.ts";
import type { TrackedSource } from "../../lib/catalog.ts";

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

function setup(profiles: Profile[], activeProfile: string) {
  const catalog: CatalogV2 = {
    version: 2,
    activeProfile,
    profiles: Object.fromEntries(profiles.map((item) => [item.id, item])),
  };
  const file = { text: JSON.stringify(catalog) as string | null };
  const adapter: CatalogFileAdapter = {
    async read() {
      return file.text;
    },
    async write(text) {
      file.text = text;
    },
  };
  useCatalogStorage(adapter, async () => []);
  return file;
}

function savedCatalog(file: { text: string | null }): CatalogV2 {
  return JSON.parse(file.text ?? "null") as CatalogV2;
}

test("creates a profile with a unique name", async () => {
  setup([profile("p1", "Dev")], "p1");
  const manager = new ProfileManager();

  const created = await manager.createProfile("Prod", "workflow", { workflowType: "prod" });

  assert.equal(created.name, "Prod");
  assert.equal((await manager.getProfiles()).length, 2);
});

test("rejects an empty or duplicate profile name", async () => {
  setup([profile("p1", "Dev")], "p1");
  const manager = new ProfileManager();

  await assert.rejects(manager.createProfile("   ", "workflow"));
  await assert.rejects(manager.createProfile("Dev", "workflow"));
});

test("renames a profile and rejects a name already in use", async () => {
  setup([profile("p1", "Dev"), profile("p2", "Prod")], "p1");
  const manager = new ProfileManager();

  const renamed = await manager.renameProfile("p1", "Tools");

  assert.equal(renamed.name, "Tools");
  await assert.rejects(manager.renameProfile("p1", "Prod"));
});

test("the last remaining profile cannot be deleted", async () => {
  setup([profile("p1", "Dev")], "p1");
  const manager = new ProfileManager();

  await assert.rejects(manager.deleteProfile("p1"));
  assert.equal((await manager.getProfiles()).length, 1);
});

test("deleting the active profile moves the active profile to another one", async () => {
  setup([profile("p1", "Dev"), profile("p2", "Prod")], "p1");
  const manager = new ProfileManager();

  await manager.deleteProfile("p1");

  assert.equal((await manager.getActiveProfile()).id, "p2");
});

test("switching profile is saved to the catalog file", async () => {
  const file = setup([profile("p1", "Dev"), profile("p2", "Prod")], "p1");
  const manager = new ProfileManager();

  await manager.switchProfile("p2");

  assert.equal(savedCatalog(file).activeProfile, "p2");
});

test("switching profile keeps app changes saved through storage", async () => {
  const file = setup([profile("p1", "Dev"), profile("p2", "Prod")], "p1");
  const manager = new ProfileManager();
  await manager.getProfiles();

  await updateProfileApps("p1", [source("new")]);
  await manager.switchProfile("p2");

  assert.deepEqual(savedCatalog(file).profiles.p1.apps.map((app) => app.id), ["new"]);
});

test("duplicating a profile copies its apps under a new id", async () => {
  setup([profile("p1", "Dev", [source("a"), source("b")])], "p1");
  const manager = new ProfileManager();

  const copy = await manager.duplicateProfile("p1", "Dev copy");

  assert.notEqual(copy.id, "p1");
  assert.equal(copy.name, "Dev copy");
  assert.deepEqual((await manager.getAppsInProfile(copy.id)).map((app) => app.id), ["a", "b"]);
});

test("adding and removing apps updates the app count", async () => {
  const file = setup([profile("p1", "Dev")], "p1");
  const manager = new ProfileManager();

  await manager.addAppToProfile("p1", source("a"));
  await manager.addAppToProfile("p1", source("b"));
  await manager.removeAppFromProfile("p1", "a");

  const saved = savedCatalog(file).profiles.p1;
  assert.deepEqual(saved.apps.map((app) => app.id), ["b"]);
  assert.equal(saved.metadata.appCount, 1);
});

test("importing a profile creates a new id and renames a clashing name", async () => {
  setup([profile("p1", "Dev")], "p1");
  const manager = new ProfileManager();
  const json = JSON.stringify({ ...profile("other-id", "Dev", [source("a")]), exported_at: now, exported_version: 2 });

  const imported = await manager.importProfile(json);

  assert.notEqual(imported.id, "other-id");
  assert.equal(imported.name, "Dev (imported)");
  assert.equal((await manager.getProfiles()).length, 2);
});

test("importing a profile drops apps that are not valid", async () => {
  setup([profile("p1", "Dev")], "p1");
  const manager = new ProfileManager();
  const json = JSON.stringify(profile("x", "Shared", [source("ok"), { nope: true }] as unknown as TrackedSource[]));

  const imported = await manager.importProfile(json);

  assert.deepEqual(imported.apps.map((app) => app.id), ["ok"]);
});

test("importing a file that is not a profile is rejected", async () => {
  setup([profile("p1", "Dev")], "p1");
  const manager = new ProfileManager();

  await assert.rejects(manager.importProfile(JSON.stringify({ format: "updainium-backup" })));
});

test("merging an imported profile adds only the new apps to the target", async () => {
  const file = setup([profile("p1", "Dev", [source("a")])], "p1");
  const manager = new ProfileManager();
  const incoming = profile("p9", "Other", [source("a"), source("b")]);

  const merged = await manager.mergeImportedProfile(exportProfileToJSON(incoming), "p1");

  assert.deepEqual(merged.apps.map((app) => app.id), ["a", "b"]);
  const saved = savedCatalog(file);
  assert.deepEqual(saved.profiles.p1.apps.map((app) => app.id), ["a", "b"]);
  assert.equal(Object.keys(saved.profiles).length, 1);
});

test("first run on a fresh catalog switches to the platform profile", async () => {
  const file = setup([profile("p1", "Default")], "p1");
  const manager = new ProfileManager();

  await manager.applyOsProfileOnFirstRun("linux");

  const saved = savedCatalog(file);
  const active = saved.profiles[saved.activeProfile];
  assert.equal(active.type, "platform");
  assert.equal(active.platform, "linux");
  assert.equal(active.name, "Linux");
  assert.equal(saved.osProfileApplied, true);
});

test("first run reuses an existing platform profile for the system", async () => {
  const file = setup([profile("p1", "Default"), { ...profile("p2", "Windows"), type: "platform", platform: "windows" }], "p1");
  const manager = new ProfileManager();

  await manager.applyOsProfileOnFirstRun("windows");

  assert.equal(savedCatalog(file).activeProfile, "p2");
  assert.equal(Object.keys(savedCatalog(file).profiles).length, 2);
});

test("first run keeps the active profile when the catalog already has apps", async () => {
  const file = setup([profile("p1", "Default", [source("a")])], "p1");
  const manager = new ProfileManager();

  await manager.applyOsProfileOnFirstRun("macos");

  const saved = savedCatalog(file);
  assert.equal(saved.activeProfile, "p1");
  assert.equal(Object.keys(saved.profiles).length, 1);
  assert.equal(saved.osProfileApplied, true);
});

test("first run does nothing after it has already been applied", async () => {
  const file = setup([profile("p1", "Default")], "p1");
  const manager = new ProfileManager();
  await manager.applyOsProfileOnFirstRun("linux");
  const afterFirst = file.text;

  await new ProfileManager().applyOsProfileOnFirstRun("windows");

  assert.equal(file.text, afterFirst);
});
