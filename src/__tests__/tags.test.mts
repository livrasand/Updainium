import { test } from "node:test";
import assert from "node:assert/strict";
import { TAG_FALLBACK_COLOR, TAG_PALETTE, getTagColor, pickRandomTagColor } from "../lib/tags.ts";

test("getTagColor returns the saved color for a known tag", () => {
  assert.equal(getTagColor("work", { work: "#EF5350" }), "#EF5350");
});

test("getTagColor falls back for an unknown tag", () => {
  assert.equal(getTagColor("unknown", {}), TAG_FALLBACK_COLOR);
});

test("pickRandomTagColor always returns a palette color", () => {
  for (let i = 0; i < 50; i++) {
    assert.ok(TAG_PALETTE.includes(pickRandomTagColor()));
  }
});

test("palette has 16 unique colors", () => {
  assert.equal(TAG_PALETTE.length, 16);
  assert.equal(new Set(TAG_PALETTE).size, 16);
});
