import { test } from "node:test";
import assert from "node:assert/strict";
import { downloadAndOpenFlow } from "../lib/downloadFlow.ts";

test("reports install as the failed stage when the package install fails", async () => {
  const source = {
    id: "app",
    repo: "owner/app",
    assetUrl: "https://example.com/app.deb",
    assetName: "app.deb",
  };
  const result = await downloadAndOpenFlow(source as never, {
    invoke: async () => ({ path: "/tmp/app.deb", sha256: "0".repeat(64), verified: false, sizeBytes: 10 }),
    openPath: async () => {},
    installPackage: async () => {
      throw new Error("install rejected");
    },
  } as never);
  assert.equal(result.ok, false);
  assert.equal(result.failedStage, "install");
});
