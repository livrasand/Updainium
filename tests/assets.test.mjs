import test from "node:test";
import assert from "node:assert/strict";
import {
  assetForExtension,
  assetForPattern,
  assetForPlatform,
  assetMatchesArchitecture,
  assetMatchesPattern,
  formats,
  isValidAssetPattern,
  matchingPatternAssets,
} from "../src/lib/assets.ts";

const linux = { os: "linux", arch: "x86_64" };
const linuxArm = { os: "linux", arch: "aarch64" };
const mac = { os: "macos", arch: "aarch64" };
const windows = { os: "windows", arch: "x86_64" };

const asset = (name) => ({ name, browser_download_url: `https://host/${name}` });
const nameOf = (result) => result?.name;

test("extension-based automatic detection still prefers native installer formats", () => {
  const assets = [
    asset("app-linux-x86_64"),
    asset("app_1.2.3_amd64.AppImage"),
    asset("app_1.2.3_arm64.deb"),
  ];
  assert.equal(assetForPlatform(assets, linux), assets[1]);
  assert.equal(assetForPlatform(assets, linuxArm), assets[2]);
});

test("extension-based automatic detection rejects incompatible architectures", () => {
  assert.equal(assetForPlatform([asset("app_1.2.3_arm64.AppImage")], linux), undefined);
  assert.equal(assetForPlatform([asset("app_1.2.3_arm64.AppImage")], { os: "linux", arch: "x86" }), undefined);
});

test("extensionless automatic detection accepts executables identifying the OS and architecture", () => {
  const assets = [
    asset("CHECKSUMS"),
    asset("example.toml"),
    asset("frankenphp-linux-x86_64"),
  ];
  assert.equal(assetForPlatform(assets, linux), assets[2]);
});

test("extensionless automatic detection rejects other operating systems' binaries", () => {
  assert.equal(assetForPlatform([asset("mytool-windows-x86_64")], linux), undefined);
  assert.equal(assetForPlatform([asset("mytool-darwin-aarch64")], linux), undefined);
  assert.equal(assetForPlatform([asset("mytool-darwin-aarch64")], windows), undefined);
  assert.equal(assetForPlatform([asset("mytool-linux-x86_64")], mac), undefined);
});

test("extensionless automatic detection rejects contradicting architecture hints", () => {
  assert.equal(assetForPlatform([asset("mytool-linux-aarch64")], linux), undefined);
  assert.equal(assetForPlatform([asset("mytool-linux-i686")], linux), undefined);
  assert.equal(assetForPlatform([asset("mytool-linux-x86_64")], linuxArm), undefined);
});

test("extensionless automatic detection prefers the binary matching the device architecture", () => {
  const assets = [
    asset("mytool-linux-armv7"),
    asset("mytool-linux-aarch64"),
    asset("mytool-linux-x86_64"),
  ];
  assert.equal(assetForPlatform(assets, linux), assets[2]);
  assert.equal(assetForPlatform(assets, linuxArm), assets[1]);
});

test("extensionless automatic detection accepts binaries without an architecture hint", () => {
  assert.equal(nameOf(assetForPlatform([asset("mytool-linux")], linux)), "mytool-linux");
  assert.equal(nameOf(assetForPlatform([asset("mytool-linux-universal")], linux)), "mytool-linux-universal");
});

test("extensionless automatic detection recognizes macOS and Windows markers", () => {
  assert.equal(nameOf(assetForPlatform([asset("mytool-macos-arm64")], mac)), "mytool-macos-arm64");
  assert.equal(nameOf(assetForPlatform([asset("mytool-darwin-aarch64")], mac)), "mytool-darwin-aarch64");
  assert.equal(nameOf(assetForPlatform([asset("mytool-win64")], windows)), "mytool-win64");
  assert.equal(nameOf(assetForPlatform([asset("mytool-win-x64")], windows)), "mytool-win-x64");
});

test("automatic detection mixes formats and extensionless binaries", () => {
  const assets = [asset("checksum.sha256"), asset("frankenphp-linux-x86_64"), asset("tool.apk")];
  assert.equal(assetForPlatform(assets, linux), assets[1]);
});

test("a single extensionless asset with no markers can still be followed automatically", () => {
  assert.equal(nameOf(assetForPlatform([asset("mytool")], linux)), "mytool");
  assert.equal(nameOf(assetForPlatform([asset("mytool")], mac)), "mytool");
});

test("two extensionless assets without markers remain ambiguous for automatic detection", () => {
  assert.equal(assetForPlatform([asset("mytool"), asset("mytool-mirror")], linux), undefined);
});

test("assets carrying another platform's installer extension are never auto-selected", () => {
  assert.equal(assetForPlatform([asset("mytool.exe")], linux), undefined);
  assert.equal(assetForPlatform([asset("mytool.dmg")], linux), undefined);
});

test("explicit extension filtering keeps matching the requested file", () => {
  const assets = [
    asset("app-setup.exe"),
    asset("app-1.2.3.zip"),
    asset("app-1.2.3-x86_64.zip"),
  ];
  assert.equal(assetForExtension(assets, ".zip", "x86_64", linux), assets[2]);
  assert.equal(assetForExtension(assets, ".zip", "auto", linux), assets[2]);
  assert.equal(assetForExtension(assets, ".zip", "aarch64", linux), assets[1]);
  assert.equal(assetForExtension(assets, "app-1.2.3.zip", "auto", linux), assets[1]);
  assert.equal(nameOf(assetForExtension(assets, ".exe", "auto", linux)), "app-setup.exe");
});

test("explicit extension filtering accepts universal naming and multi-part extensions", () => {
  const assets = [asset("app-universal.zip"), asset("app-aarch64.zip")];
  assert.equal(nameOf(assetForExtension(assets, ".zip", "x86_64", linux)), "app-universal.zip");
  assert.equal(assetForExtension(assets, ".zip", "x86_64", linux), assets[0]);
  const archives = [asset("app-1.2.3-x86_64.tar.gz")];
  assert.equal(assetForExtension(archives, ".tar.gz", "x86_64", linux), archives[0]);
});

test("underscore separated architecture markers are detected", () => {
  const assets = [
    asset("termix_linux_arm64_deb.deb"),
    asset("termix_linux_x64_deb.deb"),
  ];
  assert.equal(assetForExtension(assets, ".deb", "x86_64", linux), assets[1]);
  assert.equal(assetForExtension(assets, ".deb", "aarch64", linux), assets[0]);
  assert.equal(assetForExtension(assets, ".deb", "auto", linux), assets[1]);
  assert.equal(assetForExtension(assets, ".deb", "auto", linuxArm), assets[0]);
  assert.equal(assetForPlatform(assets, linux), assets[1]);
  assert.equal(assetForPlatform(assets, linuxArm), assets[0]);
});

test("underscore separated architecture markers reject incompatible assets", () => {
  assert.equal(assetForExtension([asset("termix_linux_arm64_deb.deb")], ".deb", "x86_64", linux), undefined);
  assert.equal(assetForExtension([asset("termix_linux_x64_deb.deb")], ".deb", "aarch64", linux), undefined);
  assert.equal(assetForPlatform([asset("termix_linux_arm64_deb.deb")], linux), undefined);
  assert.equal(assetForPlatform([asset("termix_linux_x64_deb.deb")], linuxArm), undefined);
});

test("underscore separators do not confuse 32-bit and 64-bit markers", () => {
  const assets = [asset("app_linux_x86_64_deb.deb")];
  assert.equal(assetForExtension(assets, ".deb", "x86", linux), undefined);
  assert.equal(assetForExtension(assets, ".deb", "x86_64", linux), assets[0]);
  assert.equal(assetForPlatform(assets, { os: "linux", arch: "x86" }), undefined);
});

test("exact filename patterns match case-insensitively", () => {
  assert.equal(assetMatchesPattern("Termix_Linux_x64_deb.deb", "termix_linux_x64_deb.deb", "exact"), true);
  assert.equal(assetMatchesPattern("termix_linux_arm64_deb.deb", "termix_linux_x64_deb.deb", "exact"), false);
  assert.equal(assetMatchesPattern("app.deb", "app", "exact"), false);
});

test("regular expression patterns use case-insensitive matching", () => {
  assert.equal(assetMatchesPattern("Termix_Linux_x64_deb.deb", "^termix_linux_x64_deb\\.deb$", "regex"), true);
  assert.equal(assetMatchesPattern("termix_linux_arm64_deb.deb", "_linux_x64_deb\\.deb$", "regex"), false);
  assert.equal(isValidAssetPattern("^termix_linux_x64_deb\\.deb$", "regex"), true);
  assert.equal(isValidAssetPattern("termix(", "regex"), false);
  assert.equal(isValidAssetPattern("termix(", "exact"), true);
});

test("pattern selection keeps architecture and extension filters", () => {
  const assets = [
    asset("termix_linux_arm64_deb.deb"),
    asset("termix_linux_x64_deb.deb"),
    asset("termix_linux_x64_full_deb.deb"),
    asset("termix_linux_x64_appimage.AppImage"),
  ];
  const pattern = "^termix_linux_x64_deb\\.deb$";
  assert.equal(assetForPattern(assets, pattern, "regex", "x86_64", linux), assets[1]);
  assert.equal(assetForPattern(assets, pattern, "regex", "aarch64", linux), undefined);
  assert.equal(assetForPattern(assets, ".*_linux_x64_deb\\.deb$", "regex", "x86_64", linux), assets[1]);
  assert.equal(assetForPattern(assets, "termix_linux_arm64_deb.deb", "exact", "x86_64", linux), undefined);
  assert.equal(assetForPattern(assets, "termix_linux_arm64_deb.deb", "exact", "aarch64", linux), assets[0]);
  assert.equal(assetForPattern(assets, "termix_linux_x64_full_deb.deb", "exact", "x86_64", linux), assets[2]);
  assert.equal(assetForPattern(assets, "termix_linux_x64_appimage.AppImage", "exact", "x86_64", linux, ".deb"), undefined);
});

test("rustdesk regex pattern matches the published Debian asset", () => {
  const assets = [
    asset("rustdesk-1.5.5-aarch64.deb"),
    asset("rustdesk-1.5.5-armv7-sciter.deb"),
    asset("rustdesk-1.5.5-riscv64.deb"),
    asset("rustdesk-1.5.5-x86_64-sciter.deb"),
    asset("rustdesk-1.5.5-x86_64.deb"),
    asset("rustdesk-1.5.5-x86_64.rpm"),
  ];
  const pattern = "^rustdesk-[0-9]+\\.[0-9]+\\.[0-9]+-x86_64\\.deb$";
  assert.equal(assetForPattern(assets, pattern, "regex", "auto", linux), assets[4]);
  assert.equal(assetForPattern(assets, pattern, "regex", "x86_64", linux), assets[4]);
  assert.equal(assetForPattern(assets, pattern, "regex", "aarch64", linux), undefined);
});

test("pattern saved with the exact match type still recovers a regular expression", () => {
  const assets = [
    asset("rustdesk-1.5.5-x86_64.deb"),
    asset("rustdesk-1.5.5-aarch64.deb"),
  ];
  const pattern = "^rustdesk-[0-9]+\\.[0-9]+\\.[0-9]+-x86_64\\.deb$";
  assert.equal(assetForPattern(assets, pattern, "exact", "x86_64", linux), assets[0]);
  assert.equal(assetForPattern(assets, "rustdesk-1.5.5-x86_64.deb", "exact", "x86_64", linux), assets[0]);
  assert.equal(assetForPattern(assets, "missing-1.5.5.deb", "exact", "x86_64", linux), undefined);
});

test("double-escaped regex patterns are collapsed when nothing else matches", () => {
  const assets = [asset("rustdesk-1.5.5-x86_64.deb")];
  const doubleEscaped = "^rustdesk-[0-9]+\\\\.[0-9]+\\\\.[0-9]+-x86_64\\\\.deb$";
  assert.equal(assetForPattern(assets, doubleEscaped, "regex", "x86_64", linux), assets[0]);
  assert.equal(
    assetForPattern(assets, "^rustdesk-[0-9]+\\.[0-9]+\\.[0-9]+-x86_64\\.deb$", "regex", "x86_64", linux),
    assets[0],
  );
});

test("previews every asset selected by a pattern", () => {
  const assets = [
    asset("termix_linux_x64_deb.deb"),
    asset("termix_linux_x64_full_deb.deb"),
    asset("termix_linux_arm64_deb.deb"),
    asset("termix_linux_x64_appimage.AppImage"),
  ];
  const pattern = "^termix_linux_x64_.*\\.deb$";
  assert.deepEqual(
    matchingPatternAssets(assets, pattern, "regex", "x86_64", linux).map(nameOf),
    ["termix_linux_x64_deb.deb", "termix_linux_x64_full_deb.deb"],
  );
  assert.deepEqual(
    matchingPatternAssets(assets, pattern, "regex", "x86_64", linux, ".deb").map(nameOf),
    ["termix_linux_x64_deb.deb", "termix_linux_x64_full_deb.deb"],
  );
  assert.deepEqual(matchingPatternAssets(assets, pattern, "regex", "aarch64", linux), []);
});

test("previews recover a regex saved with the exact match type", () => {
  const assets = [
    asset("rustdesk-1.5.5-x86_64.deb"),
    asset("rustdesk-1.5.5-aarch64.deb"),
  ];
  const pattern = "^rustdesk-[0-9]+\\.[0-9]+\\.[0-9]+-x86_64\\.deb$";
  assert.deepEqual(
    matchingPatternAssets(assets, pattern, "exact", "x86_64", linux).map(nameOf),
    ["rustdesk-1.5.5-x86_64.deb"],
  );
});

test("architecture matching still accepts assets without an architecture hint", () => {
  assert.equal(assetMatchesArchitecture("termix_linux.deb", "x86_64", linux), true);
  assert.equal(assetMatchesArchitecture("termix_linux_x64_deb.deb", "aarch64", linux), false);
  assert.equal(assetMatchesArchitecture("termix_linux_arm64_deb.deb", "x86_64", linux), false);
});

test("every platform keeps at least one native format configured", () => {
  for (const os of ["linux", "macos", "windows"]) {
    assert.ok(formats[os]?.length > 0);
  }
});

test("a preferred package extension wins over AppImage for apps installed as packages", () => {
  const assets = [
    asset("app_1.2.3_amd64.AppImage"),
    asset("app_1.2.3_amd64.deb"),
    asset("app-1.2.3.x86_64.rpm"),
  ];
  assert.equal(assetForPlatform(assets, linux), assets[0]);
  assert.equal(assetForPlatform(assets, linux, ".deb"), assets[1]);
  assert.equal(assetForPlatform(assets, linux, ".rpm"), assets[2]);
});

test("a preferred package extension falls back when the release does not offer it", () => {
  const assets = [asset("app_1.2.3_amd64.AppImage"), asset("app_1.2.3_arm64.deb")];
  assert.equal(assetForPlatform(assets, linux, ".deb"), assets[0]);
  assert.equal(assetForPlatform(assets, linux, ".rpm"), assets[0]);
});

test("portable asset classification distinguishes portable archives and executables from installers", async () => {
  const { isPortableAsset, filterAssetsByInstallMode } = await import("../src/lib/assets.ts");
  assert.equal(isPortableAsset("app-1.2.3-win-x64.zip"), true);
  assert.equal(isPortableAsset("app-1.2.3-portable.exe"), true);
  assert.equal(isPortableAsset("App-x64.exe"), true);
  assert.equal(isPortableAsset("app-setup.exe"), false);
  assert.equal(isPortableAsset("app-1.2.3-installer.exe"), false);
  assert.equal(isPortableAsset("app-1.2.3.msi"), false);
  assert.equal(isPortableAsset("app-1.2.3.AppImage"), false);

  const list = [asset("app-setup.exe"), asset("app-portable.zip"), asset("app.msi")];
  assert.deepEqual(filterAssetsByInstallMode(list, "auto"), list);
  assert.deepEqual(filterAssetsByInstallMode(list, "portable").map((item) => item.name), ["app-portable.zip"]);
  assert.deepEqual(filterAssetsByInstallMode(list, "standard").map((item) => item.name), ["app-setup.exe", "app.msi"]);
});
