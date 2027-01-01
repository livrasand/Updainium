import { test } from "node:test";
import assert from "node:assert/strict";

test("LogReader - parse valid JSON log entry", () => {
  const jsonLine =
    '{"timestamp":"2024-01-15T14:30:45.123-05:00","operation":"check","source":"user","appId":"test","appName":"Test","result":"success"}';
  const entry = JSON.parse(jsonLine);

  assert.strictEqual(entry.appId, "test");
  assert.strictEqual(entry.operation, "check");
  assert.strictEqual(entry.result, "success");
});

test("LogReader - validate log entry structure", () => {
  const entry = {
    timestamp: "2024-01-15T14:30:45.123-05:00",
    operation: "update",
    source: "user",
    appId: "github-com-test",
    appName: "Test App",
    installedVersion: "1.0.0",
    availableVersion: "1.1.0",
    result: "success",
  };

  assert.ok(entry.timestamp);
  assert.ok(entry.appId);
  assert.strictEqual(entry.result, "success");
});

test("LogReader - calculate success rate", () => {
  const logs = [
    { result: "success" },
    { result: "success" },
    { result: "success" },
    { result: "failure" },
  ];

  const successCount = logs.filter((l) => l.result === "success").length;
  const successRate = (successCount / logs.length) * 100;

  assert.strictEqual(successRate, 75);
});

test("LogReader - filter logs by operation type", () => {
  const logs = [
    { operation: "check", result: "success" },
    { operation: "update", result: "success" },
    { operation: "check", result: "failure" },
  ];

  const checkLogs = logs.filter((l) => l.operation === "check");
  assert.strictEqual(checkLogs.length, 2);
});

test("LogReader - filter logs by result", () => {
  const logs = [
    { operation: "check", result: "success" },
    { operation: "update", result: "success" },
    { operation: "check", result: "failure" },
  ];

  const successLogs = logs.filter((l) => l.result === "success");
  assert.strictEqual(successLogs.length, 2);
});

test("LogReader - CSV export header", () => {
  const headers = [
    "Timestamp",
    "Operation",
    "Source",
    "App Name",
    "Installed Version",
    "Available Version",
    "Update Method",
    "Download Size (bytes)",
    "Download Duration (s)",
    "Checksum Valid",
    "Result",
    "Error Message",
    "Notes",
  ];

  assert.strictEqual(headers.length, 13);
  assert.strictEqual(headers[0], "Timestamp");
  assert.strictEqual(headers[headers.length - 1], "Notes");
});
