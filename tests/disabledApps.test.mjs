import test from "node:test";
import assert from "node:assert/strict";
import { isEligibleForUpdateAll } from "../src/lib/updateAll.ts";
import { isUpdateEligible, getActiveApps } from "../src/lib/updateChannels.ts";

const base = {
  id: "app-1",
  repo: "owner/app",
  url: "https://github.com/owner/app",
  version: "2.0.0",
  assetUrl: "https://host/app.msi",
  verificationStatus: "verified",
  lastKnownInstalledVersion: "1.0.0",
  installedVersionSource: "manual",
};

test("disabled apps are not eligible for update all", () => {
  assert.equal(isEligibleForUpdateAll(base), true);
  assert.equal(isEligibleForUpdateAll({ ...base, disabled: true }), false);
  assert.equal(isEligibleForUpdateAll({ ...base, disabled: false }), true);
});

test("disabled apps never receive update notifications", () => {
  assert.equal(isUpdateEligible(base, base.version), true);
  assert.equal(isUpdateEligible({ ...base, disabled: true }, base.version), false);
});

test("disabled apps are not active", () => {
  const sources = [base, { ...base, id: "app-2", disabled: true }];
  assert.deepEqual(getActiveApps(sources).map((source) => source.id), ["app-1"]);
});
