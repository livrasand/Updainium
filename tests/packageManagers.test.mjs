import test from "node:test";
import assert from "node:assert/strict";
import { UpdatePreferencesManager } from "../src/lib/packageManagers/preferences.ts";
import { UpdateMethodStorage } from "../src/lib/packageManagers/storage.ts";

const baseSource = { id: "app-1", repo: "owner/app" };

test("recording an update keeps the newest entry first and sets the last method", () => {
  let source = UpdatePreferencesManager.recordUpdateAttempt(baseSource, "homebrew", true);
  source = UpdatePreferencesManager.recordUpdateAttempt(source, "github", false);

  assert.equal(source.lastUpdateMethod, "github");
  assert.equal(source.updateMethodHistory[0].method, "github");
  assert.equal(source.updateMethodHistory[0].success, false);
  assert.equal(source.updateMethodHistory[1].method, "homebrew");
});

test("history is capped at ten entries", () => {
  let source = baseSource;
  for (let index = 0; index < 15; index += 1) {
    source = UpdatePreferencesManager.recordUpdateAttempt(source, "apt", true);
  }
  assert.equal(source.updateMethodHistory.length, 10);
});

test("success rate is computed from history", () => {
  let source = UpdatePreferencesManager.recordUpdateAttempt(baseSource, "apt", true);
  source = UpdatePreferencesManager.recordUpdateAttempt(source, "apt", false);
  assert.equal(UpdatePreferencesManager.getSuccessRate(source), 50);
  assert.equal(UpdatePreferencesManager.getSuccessRate(baseSource), 0);
});

test("last successful method skips failed attempts", () => {
  let source = UpdatePreferencesManager.recordUpdateAttempt(baseSource, "homebrew", true);
  source = UpdatePreferencesManager.recordUpdateAttempt(source, "github", false);
  assert.equal(UpdatePreferencesManager.getLastSuccessfulMethod(source), "homebrew");
  assert.equal(UpdatePreferencesManager.getLastSuccessfulMethod(baseSource), null);
});

test("existing apps without a preference default to the app's own source", () => {
  const preferences = UpdatePreferencesManager.getPreferences(baseSource);
  assert.equal(preferences.preferredUpdateMethod, "source");
  assert.equal(preferences.lastUpdateMethod, "source");
  assert.deepEqual(preferences.updateMethodHistory, []);
});

test("clearing history empties it without touching the preferred method", () => {
  const source = UpdatePreferencesManager.setPreferredMethod(baseSource, "apt");
  const cleared = UpdatePreferencesManager.clearHistory(
    UpdatePreferencesManager.recordUpdateAttempt(source, "apt", true),
  );
  assert.deepEqual(cleared.updateMethodHistory, []);
  assert.equal(cleared.preferredUpdateMethod, "apt");
});

test("stored method is saved, loaded and cleared per app", () => {
  const values = new Map();
  globalThis.localStorage = {
    getItem: (key) => (values.has(key) ? values.get(key) : null),
    setItem: (key, value) => values.set(key, value),
    removeItem: (key) => values.delete(key),
  };

  assert.equal(UpdateMethodStorage.loadPreferredMethod("app-1"), null);
  UpdateMethodStorage.savePreferredMethod("app-1", "winget");
  assert.equal(UpdateMethodStorage.loadPreferredMethod("app-1"), "winget");
  UpdateMethodStorage.clearPreferredMethod("app-1");
  assert.equal(UpdateMethodStorage.loadPreferredMethod("app-1"), null);

  delete globalThis.localStorage;
});
