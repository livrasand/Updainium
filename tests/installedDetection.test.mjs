import test, { beforeEach } from "node:test";
import assert from "node:assert/strict";
import {
  applyManualVersion,
  checkInstalledFlow,
  clearInstalledVersionCache,
  detectInstalledVersion,
  selectInstalledVersion,
} from "../src/lib/installedDetection.ts";

beforeEach(() => clearInstalledVersionCache());

function makeSource(overrides = {}) {
  return {
    id: "app",
    repo: "owner/app",
    url: "https://github.com/owner/app",
    appIdentifier: "com.example.app",
    version: "2.0.0",
    assetName: "app.zip",
    checkedAt: "",
    error: "",
    ...overrides,
  };
}

test("selectInstalledVersion prioriza coincidencias exactas", () => {
  const selected = selectInstalledVersion([
    { version: "9.0.0", source: "fuzzy", confidence: "high", exact: false },
    { version: "1.0.0", source: "executable", confidence: "medium", exact: true },
  ]);
  assert.equal(selected?.source, "executable");
});

test("selectInstalledVersion prioriza confianza y luego versión más nueva", () => {
  const confident = selectInstalledVersion([
    { version: "9.0.0", source: "executable", confidence: "medium", exact: true },
    { version: "1.0.0", source: "homebrew", confidence: "high", exact: true },
  ]);
  assert.equal(confident?.source, "homebrew");

  const newest = selectInstalledVersion([
    { version: "1.8.1", source: "homebrew", confidence: "high", exact: true },
    { version: "1.10.0", source: "macos-app-bundle", confidence: "high", exact: true },
  ]);
  assert.equal(newest?.version, "1.10.0");
});

test("detectInstalledVersion consulta las fuentes a la vez", async () => {
  let active = 0;
  let maxActive = 0;
  const commands = [];
  const invoke = async (command, args = {}) => {
    commands.push(command);
    active += 1;
    maxActive = Math.max(maxActive, active);
    await new Promise((resolve) => setTimeout(resolve, 10));
    active -= 1;
    if (command === "get_installed_app_version_details") {
      return { version: "1.8.1", source: "macos-app-bundle", confidence: "high" };
    }
    if (command === "detect_package_manager") {
      return args.manager === "homebrew" ? "1.8.1" : null;
    }
    throw new Error(`Unexpected command: ${command}`);
  };

  const result = await detectInstalledVersion(makeSource(), {
    invoke,
    packageManagers: ["homebrew"],
  });
  assert.equal(maxActive, 2);
  assert.equal(result?.version, "1.8.1");
  assert.equal(result?.source, "homebrew");
  assert.ok(commands.includes("get_installed_app_version_details"));
  assert.ok(commands.includes("detect_package_manager"));
});

test("detectInstalledVersion conserva una fuente válida si otra se bloquea", async () => {
  const invoke = async (command) => {
    if (command === "get_installed_app_version_details") {
      return new Promise(() => {});
    }
    if (command === "detect_package_manager") return "1.2.0";
    return null;
  };
  const result = await detectInstalledVersion(makeSource(), {
    invoke,
    packageManagers: ["homebrew"],
    timeoutMs: 20,
  });
  assert.equal(result?.version, "1.2.0");
  assert.equal(result?.source, "homebrew");
});

test("detectInstalledVersion conserva gestores que responden si otro se bloquea", async () => {
  const invoke = async (command, args = {}) => {
    if (command === "detect_package_manager") {
      if (args.manager === "homebrew") return "1.2.0";
      return new Promise(() => {});
    }
    return null;
  };
  const result = await detectInstalledVersion(makeSource(), {
    invoke,
    packageManagers: ["homebrew", "apt"],
    timeoutMs: 20,
  });
  assert.equal(result?.version, "1.2.0");
  assert.equal(result?.source, "homebrew");
});

test("detectInstalledVersion termina cuando todas las fuentes se bloquean", async () => {
  const invoke = () => new Promise(() => {});
  await assert.rejects(
    detectInstalledVersion(makeSource(), {
      invoke,
      packageManagers: ["homebrew"],
      timeoutMs: 20,
    }),
    /timed out/,
  );
});

test("detectInstalledVersion informa el tiempo de espera sin identificador", async () => {
  await assert.rejects(
    detectInstalledVersion(makeSource({ appIdentifier: undefined }), {
      invoke: () => new Promise(() => {}),
      packageManagers: ["homebrew"],
      timeoutMs: 20,
    }),
    /timed out/,
  );
});

test("checkInstalledFlow conserva la versión manual", async () => {
  const source = makeSource({
    installedVersionSource: "manual",
    lastKnownInstalledVersion: "1.0.0",
  });
  const result = await checkInstalledFlow(source, {
    invoke: async (command) => {
      if (command === "get_installed_app_version_details") {
        return { version: "2.0.0", source: "macos-app-bundle", confidence: "high" };
      }
      return null;
    },
    packageManagers: [],
  });
  assert.equal(result.source.lastKnownInstalledVersion, "1.0.0");
  assert.equal(result.source.installedVersionSource, "manual");
  assert.equal(result.source.installedVersionDetection, undefined);
});

test("checkInstalledFlow guarda origen y confianza", async () => {
  const result = await checkInstalledFlow(makeSource(), {
    invoke: async (command) => {
      if (command === "get_installed_app_version_details") {
        return {
          version: "1.8.1",
          source: "macos-app-bundle",
          confidence: "high",
          detectedAt: "2026-01-02T03:04:05.000Z",
        };
      }
      return null;
    },
    packageManagers: [],
  });
  assert.deepEqual(result.source.installedVersionDetection, {
    source: "macos-app-bundle",
    confidence: "high",
  });
  assert.equal(result.source.installedVersionDetectedAt, "2026-01-02T03:04:05.000Z");
});

test("detectInstalledVersion reutiliza la caché durante una hora", async () => {
  let now = 1000;
  let detections = 0;
  const logs = [];
  const dependencies = {
    invoke: async (command) => {
      if (command === "get_installed_app_version_details") {
        detections += 1;
        return { version: "1.8.1", source: "macos-app-bundle", confidence: "high" };
      }
      return null;
    },
    packageManagers: [],
    now: () => now,
    debug: true,
    logger: (message) => logs.push(message),
  };
  const first = await detectInstalledVersion(makeSource(), dependencies);
  now += 1000;
  const second = await detectInstalledVersion(makeSource(), dependencies);
  assert.equal(first?.version, "1.8.1");
  assert.equal(second?.version, "1.8.1");
  assert.equal(first?.detectedAt, new Date(1000).toISOString());
  assert.equal(second?.detectedAt, first?.detectedAt);
  assert.equal(detections, 1);
  assert.ok(logs.some((message) => message.includes("cache hit")));
});

test("detectInstalledVersion expira la caché", async () => {
  let now = 1000;
  let detections = 0;
  const dependencies = {
    invoke: async (command) => {
      if (command === "get_installed_app_version_details") {
        detections += 1;
        return { version: "1.8.1", source: "macos-app-bundle", confidence: "high" };
      }
      return null;
    },
    packageManagers: [],
    now: () => now,
    cacheTtlMs: 3600000,
  };
  await detectInstalledVersion(makeSource(), dependencies);
  now += 3600001;
  await detectInstalledVersion(makeSource(), dependencies);
  assert.equal(detections, 2);
});

test("detectInstalledVersion invalida la caché cuando cambia el archivo", async () => {
  let fingerprint = "file-1";
  let detections = 0;
  const dependencies = {
    invoke: async (command) => {
      if (command === "get_installed_app_version_details") {
        detections += 1;
        return { version: `1.${detections}.0`, source: "executable", confidence: "medium" };
      }
      return null;
    },
    packageManagers: [],
    cacheFingerprint: async () => fingerprint,
  };
  await detectInstalledVersion(makeSource(), dependencies);
  fingerprint = "file-2";
  const result = await detectInstalledVersion(makeSource(), dependencies);
  assert.equal(detections, 2);
  assert.equal(result?.version, "1.2.0");
});

test("clearInstalledVersionCache obliga a una nueva consulta", async () => {
  let detections = 0;
  const dependencies = {
    invoke: async (command) => {
      if (command === "get_installed_app_version_details") {
        detections += 1;
        return { version: "1.8.1", source: "macos-app-bundle", confidence: "high" };
      }
      return null;
    },
    packageManagers: [],
  };
  await detectInstalledVersion(makeSource(), dependencies);
  clearInstalledVersionCache();
  await detectInstalledVersion(makeSource(), dependencies);
  assert.equal(detections, 2);
});

test("applyManualVersion limpia la fecha de detección", () => {
  const source = applyManualVersion(
    makeSource({ installedVersionDetectedAt: "2026-01-02T03:04:05.000Z" }),
    "1.0.0",
  );
  assert.equal(source.installedVersionDetectedAt, undefined);
});
