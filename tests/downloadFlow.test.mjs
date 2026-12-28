import test from "node:test";
import assert from "node:assert/strict";
import { downloadAndOpenFlow, createDownloadManager } from "../src/lib/downloadFlow.ts";

const source = {
  id: "source-1",
  repo: "github.com/owner/repo",
  url: "https://github.com/owner/repo",
  version: "1.2.3",
  assetName: "app-1.2.3.msi",
  assetUrl: "https://host/app.msi",
  checkedAt: "2026-11-16T00:00:00.000Z",
  error: "",
  sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
};

test("downloadAndOpenFlow downloads and opens the installer", async () => {
  const calls = [];
  const opened = [];
  const progress = [];

  const result = await downloadAndOpenFlow(source, {
    invoke: async (command, args) => {
      calls.push([command, args]);
      if (command === "download_release_asset_resilient") {
        return { path: "/tmp/app.msi", sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", verified: true };
      }
      throw new Error(`unexpected command ${command}`);
    },
    openPath: async (path) => {
      opened.push(path);
    },
    installAppImage: async () => {
      throw new Error("non-AppImage assets must not be installed");
    },
    onProgress: (event) => progress.push(event.phase),
  });

  assert.equal(result.ok, true);
  assert.equal(result.source.downloadPath, "/tmp/app.msi");
  assert.equal(result.source.hashVerified, true);
  assert.deepEqual(opened, ["/tmp/app.msi"]);
  assert.deepEqual(progress, ["downloading", "opening"]);
  assert.equal(calls.length, 1);
});

test("downloadAndOpenFlow installs AppImages before opening them", async () => {
  const opened = [];
  const appImageSource = {
    ...source,
    assetName: "app-1.2.3-x86_64.AppImage",
    assetUrl: "https://host/app.AppImage",
  };

  const result = await downloadAndOpenFlow(appImageSource, {
    invoke: async (command) => {
      if (command === "download_release_asset_resilient") {
        return { path: "/cache/app.AppImage", sha256: source.sha256, verified: true };
      }
      throw new Error(`unexpected command ${command}`);
    },
    openPath: async (path) => {
      opened.push(path);
    },
    installAppImage: async (installing, downloaded) => {
      assert.equal(installing.id, source.id);
      assert.equal(downloaded.path, "/cache/app.AppImage");
      return "/data/apps/source-1/app.AppImage";
    },
  });

  assert.equal(result.ok, true);
  assert.equal(result.source.downloadPath, "/data/apps/source-1/app.AppImage");
  assert.deepEqual(opened, ["/data/apps/source-1/app.AppImage"]);
});

test("downloadAndOpenFlow installs deb and rpm packages and does not open them", async () => {
  const opened = [];
  const installed = [];

  for (const assetName of ["app-1.2.3-amd64.deb", "app-1.2.3-x86_64.rpm"]) {
    const packageSource = { ...source, assetName, assetUrl: `https://host/${assetName}` };
    const result = await downloadAndOpenFlow(packageSource, {
      invoke: async (command) => {
        if (command === "download_release_asset_resilient") {
          return { path: `/cache/${assetName}`, sha256: source.sha256, verified: true };
        }
        throw new Error(`unexpected command ${command}`);
      },
      openPath: async (path) => {
        opened.push(path);
      },
      installPackage: async (installing, downloaded) => {
        assert.equal(installing.assetName, assetName);
        installed.push(downloaded.path);
        return true;
      },
    });

    assert.equal(result.ok, true);
    assert.equal(result.source.downloadPath, `/cache/${assetName}`);
  }

  assert.deepEqual(installed, ["/cache/app-1.2.3-amd64.deb", "/cache/app-1.2.3-x86_64.rpm"]);
  assert.deepEqual(opened, []);
});

test("downloadAndOpenFlow opens a native package when no installer command runs", async () => {
  const opened = [];
  const debSource = { ...source, assetName: "app-1.2.3-amd64.deb", assetUrl: "https://host/app.deb" };

  const result = await downloadAndOpenFlow(debSource, {
    invoke: async (command) => {
      if (command === "download_release_asset_resilient") {
        return { path: "/tmp/app.deb", sha256: source.sha256, verified: true };
      }
      throw new Error(`unexpected command ${command}`);
    },
    openPath: async (path) => {
      opened.push(path);
    },
    installPackage: async () => false,
  });

  assert.equal(result.ok, true);
  assert.deepEqual(opened, ["/tmp/app.deb"]);
});

test("downloadAndOpenFlow prepares and quits a running app before downloading", async () => {
  const runningSource = { ...source, appIdentifier: "com.owner.app" };
  const commands = [];

  const result = await downloadAndOpenFlow(runningSource, {
    invoke: async (command, args) => {
      commands.push(command);
      if (command === "get_running_app_state") {
        return { running: true, launchPath: "/Applications/Repo.app", isSelf: false };
      }
      if (command === "quit_running_app") {
        return true;
      }
      if (command === "download_release_asset_resilient") {
        return { path: "/tmp/app.msi", sha256: source.sha256, verified: true };
      }
      throw new Error(`unexpected ${command}`);
    },
    openPath: async () => {},
    saveResumeSession: () => {},
  });

  assert.equal(result.ok, true);
  assert.deepEqual(commands, ["get_running_app_state", "quit_running_app", "download_release_asset_resilient"]);
});

test("downloadAndOpenFlow records a SHA-256 mismatch and does not open the installer", async () => {
  const opened = [];
  const result = await downloadAndOpenFlow(source, {
    invoke: async (command) => {
      if (command === "download_release_asset_resilient") {
        throw new Error("The downloaded file failed SHA-256 verification. Expected aaaa, got bbbb.");
      }
      throw new Error(`unexpected ${command}`);
    },
    openPath: async (path) => {
      opened.push(path);
    },
  });

  assert.equal(result.ok, false);
  assert.match(result.error ?? "", /Could not download the installer/);
  assert.equal(result.source.hashVerified, undefined);
  assert.deepEqual(opened, []);
});

test("downloadAndOpenFlow updates Updainium itself without trying to quit it", async () => {
  const selfSource = { ...source, appIdentifier: "com.livrasand.updainium" };
  const invoked = [];
  const opened = [];
  const result = await downloadAndOpenFlow(selfSource, {
    invoke: async (command) => {
      invoked.push(command);
      if (command === "get_running_app_state") {
        return { running: true, launchPath: null, isSelf: true };
      }
      if (command === "download_release_asset_resilient") {
        return { path: "/cache/app-1.2.3.msi", sha256: source.sha256, verified: true };
      }
      throw new Error(`unexpected ${command}`);
    },
    openPath: async (path) => {
      opened.push(path);
    },
  });

  assert.equal(result.ok, true);
  assert.ok(!invoked.includes("quit_running_app"));
  assert.deepEqual(opened, ["/cache/app-1.2.3.msi"]);
});

test("downloadAndOpenFlow requires an asset URL", async () => {
  const result = await downloadAndOpenFlow({ ...source, assetUrl: "" }, {
    invoke: async () => {
      throw new Error("should not be called");
    },
    openPath: async () => {},
  });

  assert.equal(result.ok, false);
  assert.match(result.error ?? "", /no downloadable release asset/);
});

test("downloadAndOpenFlow asks the backend to remove the previous installer", async () => {
  let downloadArgs = null;

  const result = await downloadAndOpenFlow(
    { ...source, downloadPath: "/cache/app-1.2.2.msi" },
    {
      invoke: async (command, args) => {
        if (command === "download_release_asset_resilient") {
          downloadArgs = args;
          return {
            path: "/cache/app-1.2.3.msi",
            sha256: source.sha256,
            verified: true,
          };
        }
        throw new Error(`unexpected command ${command}`);
      },
      openPath: async () => {},
    },
  );

  assert.equal(result.ok, true);
  assert.equal(downloadArgs.sourceId, source.id);
  assert.equal(downloadArgs.previousPath, "/cache/app-1.2.2.msi");
});

test("DownloadManager pauses and resumes downloads", async () => {
  const manager = createDownloadManager({
    invoke: async (command) => {
      if (command === "pause_download" || command === "resume_download" || command === "cancel_download") {
        return undefined;
      }
      throw new Error(`unexpected ${command}`);
    },
    openPath: async () => {},
  });

  const states = [];
  const unsub = manager.onStatusChange((id, status) => states.push(status));

  await manager.pause("source-1");
  assert.equal(manager.getState("source-1").status, "paused");
  assert.deepEqual(states, ["paused"]);

  await manager.resume("source-1");
  assert.equal(manager.getState("source-1").status, "downloading");
  assert.deepEqual(states, ["paused", "downloading"]);

  await manager.cancel("source-1");
  assert.equal(manager.getState("source-1").status, "idle");
  assert.deepEqual(states, ["paused", "downloading", "cancelling", "idle"]);

  unsub();
});

test("portable assets use installPortable and skip opening the raw archive", async () => {
  const opened = [];
  const portableSource = {
    ...source,
    assetName: "app-portable.zip",
    assetUrl: "https://host/app-portable.zip",
    installMode: "portable",
    installDirectory: "/portable/app",
  };
  const result = await downloadAndOpenFlow(portableSource, {
    invoke: async (command) => {
      if (command === "download_release_asset_resilient") {
        return { path: "/cache/app-portable.zip", sha256: source.sha256, verified: true };
      }
      throw new Error(`unexpected command ${command}`);
    },
    openPath: async (path) => {
      opened.push(path);
    },
    installPortable: async (item, downloaded) => ({
      installDirectory: item.installDirectory,
      installedPath: `${item.installDirectory}/app.exe`,
    }),
  });
  assert.equal(result.ok, true);
  assert.deepEqual(opened, []);
  assert.equal(result.source.installedPath, "/portable/app/app.exe");
  assert.equal(result.source.downloadPath, "/cache/app-portable.zip");
});

test("automatic mode keeps opening zip downloads without portable extraction", async () => {
  const opened = [];
  let portableCalls = 0;
  const zipSource = {
    ...source,
    assetName: "app-macos.zip",
    assetUrl: "https://host/app-macos.zip",
  };
  const result = await downloadAndOpenFlow(zipSource, {
    invoke: async (command) => {
      if (command === "download_release_asset_resilient") {
        return { path: "/cache/app-macos.zip", sha256: source.sha256, verified: true };
      }
      throw new Error(`unexpected command ${command}`);
    },
    openPath: async (path) => {
      opened.push(path);
    },
    installPortable: async () => {
      portableCalls += 1;
      return false;
    },
  });
  assert.equal(result.ok, true);
  assert.equal(portableCalls, 0);
  assert.deepEqual(opened, ["/cache/app-macos.zip"]);
});
