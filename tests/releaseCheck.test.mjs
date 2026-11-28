import test from "node:test";
import assert from "node:assert/strict";
import { checkSourceFlow, pickRelease } from "../src/lib/releaseCheck.ts";

const source = {
  id: "source-1",
  repo: "github.com/owner/repo",
  url: "https://github.com/owner/repo",
  version: "",
  assetName: "",
  assetUrl: "",
  checkedAt: "",
  error: "",
};

const platform = { os: "linux", arch: "x86_64" };

test("checkSourceFlow updates a tracked source when a matching release exists", async () => {
  const releasePayload = {
    tag_name: "v1.2.3",
    published_at: "2026-11-16T00:00:00.000Z",
    body: "Release notes",
    assets: [
      { name: "app-1.2.3-x86_64.AppImage", browser_download_url: "https://host/app.AppImage", digest: "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef" },
    ],
  };

  const result = await checkSourceFlow(source, platform, {
    fetchReleaseMetadata: async () => releasePayload,
    fetchRepositoryIcon: async () => "https://icon",
    now: () => "2026-11-17T00:00:00.000Z",
  });

  assert.equal(result.ok, true);
  assert.equal(result.source.version, "v1.2.3");
  assert.equal(result.source.assetName, "app-1.2.3-x86_64.AppImage");
  assert.equal(result.source.assetUrl, "https://host/app.AppImage");
  assert.equal(result.source.releaseNotes, "Release notes");
  assert.equal(result.source.iconUrl, "https://icon");
  assert.equal(result.source.error, "");
  assert.equal(result.source.checkedAt, "2026-11-17T00:00:00.000Z");
});

test("checkSourceFlow records a useful error when no compatible asset exists", async () => {
  const releasePayload = {
    tag_name: "v1.2.3",
    assets: [{ name: "app-1.2.3.dmg", browser_download_url: "https://host/app.dmg" }],
  };

  const result = await checkSourceFlow(source, platform, {
    fetchReleaseMetadata: async () => releasePayload,
    now: () => "2026-11-17T00:00:00.000Z",
  });

  assert.equal(result.ok, false);
  assert.match(result.error ?? "", /No release asset matched/);
  assert.equal(result.source.checkedAt, "2026-11-17T00:00:00.000Z");
  assert.match(result.source.error, /No release asset matched/);
});

test("checkSourceFlow keeps going when icon lookup fails", async () => {
  const releasePayload = {
    tag_name: "v1.0.0",
    assets: [{ name: "tool-linux-x86_64", browser_download_url: "https://host/tool" }],
  };

  const result = await checkSourceFlow(source, platform, {
    fetchReleaseMetadata: async () => releasePayload,
    fetchRepositoryIcon: async () => {
      throw new Error("icon failed");
    },
    now: () => "2026-11-17T00:00:00.000Z",
  });

  assert.equal(result.ok, true);
  assert.equal(result.source.version, "v1.0.0");
  assert.equal(result.source.iconUrl, undefined);
});

test("checkSourceFlow records metadata fetch failures", async () => {
  const result = await checkSourceFlow(source, platform, {
    fetchReleaseMetadata: async () => {
      throw new Error("network down");
    },
    now: () => "2026-11-17T00:00:00.000Z",
  });

  assert.equal(result.ok, false);
  assert.equal(result.error, "network down");
  assert.equal(result.source.error, "network down");
});

test("pickRelease passes a single payload through unchanged", () => {
  const single = { tag_name: "v1.0.0", prerelease: false };
  assert.equal(pickRelease(single, "stable"), single);
  assert.equal(pickRelease(single, "pre-release"), single);
});

test("pickRelease stable channel skips prereleases and picks latest", () => {
  const payload = [
    { tag_name: "v2.0.0-rc.1", prerelease: true, published_at: "2026-11-20T00:00:00.000Z" },
    { tag_name: "v1.2.3", prerelease: false, published_at: "2026-11-15T00:00:00.000Z" },
    { tag_name: "v1.2.2", prerelease: false, published_at: "2026-11-10T00:00:00.000Z" },
  ];
  const picked = pickRelease(payload, "stable");
  assert.equal(picked.tag_name, "v1.2.3");
});

test("pickRelease pre-release channel picks latest prerelease", () => {
  const payload = [
    { tag_name: "v2.0.0", prerelease: false, published_at: "2026-11-20T00:00:00.000Z" },
    { tag_name: "v2.0.0-beta.1", prerelease: true, published_at: "2026-11-18T00:00:00.000Z" },
    { tag_name: "v1.2.3-alpha", prerelease: true, published_at: "2026-11-10T00:00:00.000Z" },
  ];
  const picked = pickRelease(payload, "pre-release");
  assert.equal(picked.tag_name, "v2.0.0-beta.1");
});

test("pickRelease pre-release channel falls back to latest release when no prerelease", () => {
  const payload = [
    { tag_name: "v2.0.0", prerelease: false, published_at: "2026-11-20T00:00:00.000Z" },
    { tag_name: "v1.2.3", prerelease: false, published_at: "2026-11-15T00:00:00.000Z" },
  ];
  const picked = pickRelease(payload, "pre-release");
  assert.equal(picked.tag_name, "v2.0.0");
});

test("pickRelease ignores drafts", () => {
  const payload = [
    { tag_name: "v2.0.0", prerelease: true, draft: true, published_at: "2026-11-20T00:00:00.000Z" },
    { tag_name: "v1.2.3", prerelease: true, published_at: "2026-11-10T00:00:00.000Z" },
  ];
  const picked = pickRelease(payload, "pre-release");
  assert.equal(picked.tag_name, "v1.2.3");
});
