import test from "node:test";
import assert from "node:assert/strict";
import { checkSourceFlow, pickRelease, selectReleaseAsset } from "../src/lib/releaseCheck.ts";
import { githubProvider } from "../src/lib/providers/github.ts";
import { gitlabProvider } from "../src/lib/providers/gitlab.ts";
import { giteaProvider } from "../src/lib/providers/gitea.ts";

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

test("checkSourceFlow caches the icon URL and refreshes it after one hour", async () => {
  let nowMs = Date.parse("2026-11-17T00:00:00.000Z");
  let iconCalls = 0;
  const releasePayload = {
    tag_name: "v1.0.0",
    assets: [{ name: "tool-linux-x86_64", browser_download_url: "https://host/tool" }],
  };
  const dependencies = {
    fetchReleaseMetadata: async () => releasePayload,
    fetchRepositoryIcon: async () => {
      iconCalls += 1;
      return `https://icon/${iconCalls}`;
    },
    now: () => new Date(nowMs).toISOString(),
    nowMs: () => nowMs,
    iconCacheTtlMs: 3600000,
  };
  const cachedSource = {
    ...source,
    iconUrl: "https://icon/old",
    iconCheckedAt: new Date(nowMs - 1000).toISOString(),
  };
  const cached = await checkSourceFlow(cachedSource, platform, dependencies);
  assert.equal(iconCalls, 0);
  assert.equal(cached.source.iconUrl, "https://icon/old");

  nowMs += 3600001;
  const refreshed = await checkSourceFlow(cached.source, platform, dependencies);
  assert.equal(iconCalls, 1);
  assert.equal(refreshed.source.iconUrl, "https://icon/1");
  assert.equal(refreshed.source.iconCheckedAt, new Date(nowMs).toISOString());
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

test("pickRelease stable channel rejects a lone prerelease payload", () => {
  const single = { tag_name: "v2.0.0-beta.1", prerelease: true };
  assert.throws(() => pickRelease(single, "stable"));
  assert.throws(() => pickRelease([single], "stable"));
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

test("checkSourceFlow follows a custom regular expression pattern", async () => {
  const releasePayload = {
    tag_name: "v1.6.3",
    assets: [
      { name: "termix_linux_arm64_deb.deb", browser_download_url: "https://host/arm.deb" },
      { name: "termix_linux_x64_deb.deb", browser_download_url: "https://host/x64.deb" },
      { name: "termix_linux_x64_full_deb.deb", browser_download_url: "https://host/full.deb" },
    ],
  };
  const result = await checkSourceFlow(
    {
      ...source,
      assetExtension: ".deb",
      assetArchitecture: "x86_64",
      assetPattern: "^termix_linux_x64_deb\\.deb$",
      assetPatternMode: "regex",
    },
    platform,
    { fetchReleaseMetadata: async () => releasePayload },
  );
  assert.equal(result.ok, true);
  assert.equal(result.source.assetName, "termix_linux_x64_deb.deb");
});

test("checkSourceFlow follows an exact filename pattern", async () => {
  const assets = [
    { name: "termix_linux_x64_full_deb.deb", browser_download_url: "https://host/full.deb" },
    { name: "termix_linux_x64_deb.deb", browser_download_url: "https://host/x64.deb" },
  ];
  const result = await checkSourceFlow(
    {
      ...source,
      assetPattern: "Termix_Linux_X64_Deb.deb",
      assetPatternMode: "exact",
    },
    platform,
    { fetchReleaseMetadata: async () => ({ tag_name: "v1.6.3", assets }) },
  );
  assert.equal(result.ok, true);
  assert.equal(result.source.assetName, "termix_linux_x64_deb.deb");
});

test("a custom pattern never overrides the selected architecture", () => {
  const assets = [
    { name: "termix_linux_arm64_deb.deb", browser_download_url: "https://host/arm.deb" },
    { name: "termix_linux_x64_deb.deb", browser_download_url: "https://host/x64.deb" },
  ];
  assert.equal(
    selectReleaseAsset(
      { ...source, assetPattern: ".*_linux_arm64_deb\\.deb$", assetPatternMode: "regex", assetArchitecture: "x86_64" },
      assets,
      platform,
    ),
    undefined,
  );
  assert.equal(
    selectReleaseAsset(
      { ...source, assetPattern: "termix_linux_x64_deb.deb", assetPatternMode: "exact", assetArchitecture: "aarch64" },
      assets,
      platform,
    ),
    undefined,
  );
});

test("an invalid custom pattern fails instead of falling back", async () => {
  const result = await checkSourceFlow(
    { ...source, assetPattern: "termix(", assetPatternMode: "regex" },
    platform,
    {
      fetchReleaseMetadata: async () => ({
        tag_name: "v1.6.3",
        assets: [{ name: "termix_linux_x64_deb.deb", browser_download_url: "https://host/x64.deb" }],
      }),
    },
  );
  assert.equal(result.ok, false);
  assert.match(result.error ?? "", /valid regular expression/);
});

test("pickRelease ignores drafts", () => {
  const payload = [
    { tag_name: "v2.0.0", prerelease: true, draft: true, published_at: "2026-11-20T00:00:00.000Z" },
    { tag_name: "v1.2.3", prerelease: true, published_at: "2026-11-10T00:00:00.000Z" },
  ];
  const picked = pickRelease(payload, "pre-release");
  assert.equal(picked.tag_name, "v1.2.3");
});

test("checkSourceFlow falls back to an earlier release when the latest has no matching asset", async () => {
  const payload = [
    {
      tag_name: "v1.18.1",
      published_at: "2026-08-12T13:11:17Z",
      draft: false,
      prerelease: false,
      assets: [
        { name: "LocalSend-1.18.1-android-arm64v8.apk", browser_download_url: "https://host/android.apk" },
      ],
    },
    {
      tag_name: "v1.18.2",
      published_at: "2026-08-21T14:02:01Z",
      draft: false,
      prerelease: false,
      assets: [
        { name: "LocalSend-1.18.2-linux-x86-64.deb", browser_download_url: "https://host/linux.deb" },
      ],
    },
  ];

  const result = await checkSourceFlow(
    { ...source, assetExtension: ".deb", assetPattern: "linux-x86-64", assetPatternMode: "regex", assetArchitecture: "x86_64" },
    platform,
    { fetchReleaseMetadata: async () => payload },
  );

  assert.equal(result.ok, true);
  assert.equal(result.source.version, "v1.18.2");
  assert.equal(result.source.assetName, "LocalSend-1.18.2-linux-x86-64.deb");
});

test("checkSourceFlow stable channel ignores prereleases while falling back", async () => {
  const payload = [
    {
      tag_name: "v2.0.0-beta.1",
      published_at: "2026-09-01T00:00:00Z",
      prerelease: true,
      assets: [{ name: "app-2.0.0-linux.deb", browser_download_url: "https://host/beta.deb" }],
    },
    {
      tag_name: "v1.2.3",
      published_at: "2026-08-01T00:00:00Z",
      prerelease: false,
      assets: [{ name: "app-1.2.3.dmg", browser_download_url: "https://host/app.dmg" }],
    },
    {
      tag_name: "v1.2.2",
      published_at: "2026-07-01T00:00:00Z",
      prerelease: false,
      assets: [{ name: "app-1.2.2-linux.deb", browser_download_url: "https://host/stable.deb" }],
    },
  ];

  const result = await checkSourceFlow(
    { ...source, assetExtension: ".deb" },
    platform,
    { fetchReleaseMetadata: async () => payload },
  );

  assert.equal(result.ok, true);
  assert.equal(result.source.version, "v1.2.2");
  assert.equal(result.source.assetName, "app-1.2.2-linux.deb");
});

test("checkSourceFlow falls back to an earlier GitLab release with linked assets", async () => {
  const payload = [
    {
      tag_name: "v2.0.0",
      released_at: "2026-09-01T00:00:00Z",
      description: "macOS only",
      assets: {
        links: [{ name: "app-2.0.0.dmg", direct_asset_url: "https://host/app.dmg" }],
      },
    },
    {
      tag_name: "v1.9.0",
      released_at: "2026-08-01T00:00:00Z",
      description: "Linux build",
      assets: {
        links: [{ name: "app-1.9.0-linux-x86_64.deb", direct_asset_url: "https://host/app.deb" }],
      },
    },
  ];

  const result = await checkSourceFlow(
    { ...source, url: "https://gitlab.com/owner/repo", assetExtension: ".deb" },
    platform,
    { fetchReleaseMetadata: async () => payload },
  );

  assert.equal(result.ok, true);
  assert.equal(result.source.version, "v1.9.0");
  assert.equal(result.source.assetName, "app-1.9.0-linux-x86_64.deb");
  assert.equal(result.source.releaseNotes, "Linux build");
});

test("checkSourceFlow falls back to an earlier Gitea release and skips drafts", async () => {
  const payload = [
    {
      tag_name: "v2.0.0",
      published_at: "2026-10-01T00:00:00Z",
      draft: false,
      prerelease: false,
      assets: [{ name: "app-2.0.0.dmg", browser_download_url: "https://host/app.dmg" }],
    },
    {
      tag_name: "v1.9.1",
      published_at: "2026-09-15T00:00:00Z",
      draft: true,
      prerelease: false,
      assets: [{ name: "app-1.9.1-linux.deb", browser_download_url: "https://host/draft.deb" }],
    },
    {
      tag_name: "v1.9.0",
      published_at: "2026-09-01T00:00:00Z",
      draft: false,
      prerelease: false,
      assets: [{ name: "app-1.9.0-linux.deb", browser_download_url: "https://host/stable.deb" }],
    },
  ];

  const result = await checkSourceFlow(
    { ...source, url: "https://codeberg.org/owner/repo", assetExtension: ".deb" },
    platform,
    { fetchReleaseMetadata: async () => payload },
  );

  assert.equal(result.ok, true);
  assert.equal(result.source.version, "v1.9.0");
  assert.equal(result.source.assetName, "app-1.9.0-linux.deb");
});

test("selectReleaseAsset keeps the installed package format instead of switching to AppImage", () => {
  const assets = [
    { name: "app_1.2.3_amd64.AppImage", browser_download_url: "https://host/a.AppImage" },
    { name: "app_1.2.3_amd64.deb", browser_download_url: "https://host/a.deb" },
  ];
  assert.equal(selectReleaseAsset(source, assets, platform, "deb")?.name, "app_1.2.3_amd64.deb");
  assert.equal(selectReleaseAsset(source, assets, platform, null)?.name, "app_1.2.3_amd64.AppImage");
  assert.equal(selectReleaseAsset(source, assets, platform)?.name, "app_1.2.3_amd64.AppImage");
});

test("selectReleaseAsset honors explicit installation mode and reports missing portable assets", async () => {
  const windowsPlatform = { os: "windows", arch: "x86_64", packageFormat: ".exe" };
  const assets = [
    { name: "app-setup.exe", browser_download_url: "https://host/setup" },
    { name: "app-portable.zip", browser_download_url: "https://host/portable" },
  ];
  assert.equal(selectReleaseAsset({ ...source, installMode: "portable" }, assets, windowsPlatform)?.name, "app-portable.zip");
  assert.equal(selectReleaseAsset({ ...source, installMode: "standard" }, assets, windowsPlatform)?.name, "app-setup.exe");

  const linuxPlatform = { os: "linux", arch: "x86_64", packageFormat: ".deb" };
  const result = await checkSourceFlow({ ...source, installMode: "portable" }, linuxPlatform, {
    fetchReleaseMetadata: async () => ({
      tag_name: "v1.0.0",
      published_at: "2026-11-16T00:00:00.000Z",
      assets: [{ name: "app.deb", browser_download_url: "https://host/app.deb" }],
    }),
  });
  assert.equal(result.ok, false);
  assert.match(result.source.error, /portable/i);
});
