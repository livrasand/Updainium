import test from "node:test";
import assert from "node:assert/strict";
import {
  extractVersionNumbers,
  compareVersions,
  resolveInstalledVersion,
  hasUpdate,
  versionsEqual,
  isInstalledVersionCurrent,
  getReleaseChannel,
} from "../src/lib/versionComparison.ts";

test("extractVersionNumbers handles dotted and spaced versions", () => {
  assert.deepEqual(extractVersionNumbers("v1.2.3"), [1, 2, 3]);
  assert.deepEqual(extractVersionNumbers("2026.11.20"), [2026, 11, 20]);
  assert.equal(extractVersionNumbers("no digits"), null);
});

test("resolveInstalledVersion prefers manual versions over detected ones", () => {
  const source = {
    id: "app",
    version: "2.0.0",
    lastKnownInstalledVersion: "1.5.0",
    installedVersionSource: "manual",
  };
  assert.equal(resolveInstalledVersion(source, "1.9.0"), "1.5.0");
  assert.equal(resolveInstalledVersion({ ...source, installedVersionSource: "detected" }, "1.9.0"), "1.9.0");
  assert.equal(resolveInstalledVersion({ ...source, installedVersionSource: undefined, lastKnownInstalledVersion: undefined }, null), null);
});

test("hasUpdate compares numeric version parts", () => {
  assert.equal(hasUpdate("1.2.3", "1.2.4"), true);
  assert.equal(hasUpdate("1.2.3", "1.2.3"), false);
  assert.equal(hasUpdate("1.2.3", "1.1.9"), false);
  assert.equal(hasUpdate("1.2", "1.2.1"), true);
  assert.equal(hasUpdate("", "1.0.0"), false);
  assert.equal(hasUpdate("1.0.0", ""), false);
});

test("versionsEqual and isInstalledVersionCurrent handle missing values", () => {
  assert.equal(versionsEqual("1.2.3", "v1.2.3"), true);
  assert.equal(versionsEqual("1.2.3", "1.2.4"), false);
  assert.equal(isInstalledVersionCurrent("1.2.3", "1.2.3"), true);
  assert.equal(isInstalledVersionCurrent("", "1.2.3"), false);
});

test("getReleaseChannel classifies stable and pre-release versions", () => {
  assert.equal(getReleaseChannel("v1.2.3"), "stable");
  assert.equal(getReleaseChannel("1.2.3"), "stable");
  assert.equal(getReleaseChannel("v1.2.3-beta.1"), "pre-release");
  assert.equal(getReleaseChannel("v1.2.3-alpha"), "pre-release");
  assert.equal(getReleaseChannel("v1.2.3-rc.2"), "pre-release");
  assert.equal(getReleaseChannel("v1.2.3-nightly.20261120"), "pre-release");
  assert.equal(getReleaseChannel("v1.2.3-canary"), "canary");
});

test("hasUpdate does not offer canary to a pre-release installed channel", () => {
  assert.equal(hasUpdate("v1.0.0-beta.1", "v1.0.0-canary", "pre-release", "canary"), false);
  assert.equal(hasUpdate("v1.0.0-beta.1", "v1.0.1-beta.2", "pre-release", "pre-release"), true);
});

test("hasUpdate does not offer pre-release to a stable installed channel", () => {
  assert.equal(hasUpdate("v1.2.3", "v1.2.4-beta.1", "stable", "pre-release"), false);
});

test("compareVersions normalizes prefixes, trailing zeros, and build metadata", () => {
  assert.equal(compareVersions("v1.8.1", "1.8.1.0"), 0);
  assert.equal(compareVersions("1.0.0+build1", "1.0.0+build2"), 0);
  assert.equal(compareVersions("1.0.0+build1", "1.0.0"), 0);
  assert.equal(compareVersions("1.0.0-beta+build1", "1.0.0-beta+build2"), 0);
  assert.equal(getReleaseChannel("1.0.0+build-canary"), "stable");
});

test("compareVersions orders beta and rc identifiers correctly", () => {
  assert.equal(compareVersions("1.0.0-alpha", "1.0.0-beta"), -1);
  assert.equal(compareVersions("1.0.0-beta.2", "1.0.0-beta.10"), -1);
  assert.equal(compareVersions("1.0.0-rc.1", "1.0.0"), -1);
  assert.equal(compareVersions("1.0.0", "1.0.0-rc.1"), 1);
});

test("hasUpdate handles prereleases and ignores build metadata", () => {
  assert.equal(hasUpdate("1.0.0-beta", "1.0.0"), true);
  assert.equal(hasUpdate("1.0.0-alpha", "1.0.0-beta"), true);
  assert.equal(hasUpdate("1.0.0+build1", "1.0.0+build2"), false);
});
