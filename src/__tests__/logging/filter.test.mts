import { test } from "node:test";
import assert from "node:assert/strict";
import { filterLogEntries, type LogViewFilter } from "../../lib/logging/filter.ts";
import type { LogEntry } from "../../lib/logging/types.ts";

const none: LogViewFilter = { dateFrom: "", dateTo: "", operations: [], results: [], search: "" };

const logs: LogEntry[] = [
  {
    timestamp: "2027-01-10T10:00:00.000-05:00",
    operation: "download",
    source: "user",
    appId: "app-a",
    appName: "Alpha",
    result: "success",
  } as LogEntry,
  {
    timestamp: "2027-01-12T10:00:00.000-05:00",
    operation: "update",
    source: "user",
    appId: "app-a",
    appName: "Alpha",
    result: "failure",
    errorMessage: "Disk full",
  } as LogEntry,
  {
    timestamp: "2027-01-20T10:00:00.000-05:00",
    operation: "uninstall",
    source: "user",
    appId: "app-a",
    appName: "Alpha",
    result: "success",
    notes: "Removed by user",
  } as LogEntry,
];

test("no filters keeps every entry", () => {
  assert.equal(filterLogEntries(logs, none).length, 3);
});

test("date range includes entries inside the range only", () => {
  const result = filterLogEntries(logs, { ...none, dateFrom: "2027-01-11", dateTo: "2027-01-15" });
  assert.deepEqual(result.map((log) => log.operation), ["update"]);
});

test("operation filter keeps only selected operations", () => {
  const result = filterLogEntries(logs, { ...none, operations: ["download", "uninstall"] });
  assert.deepEqual(result.map((log) => log.operation), ["download", "uninstall"]);
});

test("result filter keeps only selected results", () => {
  const result = filterLogEntries(logs, { ...none, results: ["failure"] });
  assert.deepEqual(result.map((log) => log.operation), ["update"]);
});

test("search matches error message and notes case-insensitively", () => {
  assert.equal(filterLogEntries(logs, { ...none, search: "DISK" })[0].operation, "update");
  assert.equal(filterLogEntries(logs, { ...none, search: "removed by" })[0].operation, "uninstall");
});

test("search matches app name", () => {
  assert.equal(filterLogEntries(logs, { ...none, search: "alpha" }).length, 3);
});

test("combined filters must all match", () => {
  const result = filterLogEntries(logs, { ...none, operations: ["update", "uninstall"], results: ["success"] });
  assert.deepEqual(result.map((log) => log.operation), ["uninstall"]);
});

test("does not change the input array", () => {
  const copy = [...logs];
  filterLogEntries(logs, { ...none, results: ["failure"] });
  assert.deepEqual(logs, copy);
});
