import test from "node:test";
import assert from "node:assert/strict";
import { PACKAGEKIT_ROLE_KEYS } from "../src/lib/packagekit.ts";

test("PackageKit role keys match the camelCase fields serialized by the Rust backend", () => {
  assert.deepEqual(Object.keys(PACKAGEKIT_ROLE_KEYS).sort(), [
    "getDetails",
    "getPackages",
    "getUpdates",
    "installFiles",
    "installPackages",
    "removePackages",
    "resolve",
    "searchName",
    "updatePackages",
  ]);
});
