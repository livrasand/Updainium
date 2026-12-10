import test from "node:test";
import assert from "node:assert/strict";
import { getEligibleUpdates, resolveInstalledForSource } from "../src/lib/updateAll.ts";

const appImageSource = {
  id: "app-1",
  repo: "owner/app",
  url: "https://github.com/owner/app",
  version: "2.0.0",
  assetName: "app-2.0.0-x86_64.AppImage",
  assetUrl: "https://host/app.AppImage",
  checkedAt: "2026-12-01T00:00:00.000Z",
  error: "",
  verificationStatus: "verified",
  lastKnownInstalledVersion: "1.0.0",
  installedVersionSource: "detected",
  installedPath: "/home/alice/.local/share/updainium/apps/app-1/app-1.0.0.AppImage",
};

test("an installed AppImage uses its saved version before detection runs", () => {
  assert.equal(resolveInstalledForSource(appImageSource), "1.0.0");
  assert.deepEqual(getEligibleUpdates([appImageSource]).map((source) => source.id), ["app-1"]);
});

test("an explicit missing installed version still hides updates", () => {
  assert.equal(resolveInstalledForSource(appImageSource, { "app-1": null }), null);
  assert.deepEqual(getEligibleUpdates([appImageSource], { "app-1": null }), []);
});
