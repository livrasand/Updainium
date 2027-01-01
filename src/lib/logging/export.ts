import type { LogEntry } from "./types";
import { LogReader } from "./reader";

export async function exportLogsToJSON(appId: string): Promise<string> {
  const reader = await LogReader.create();
  const logs = await reader.readAppLogs(appId, 10000);
  return JSON.stringify(logs, null, 2);
}

export async function exportLogsToCSV(appId: string): Promise<string> {
  const reader = await LogReader.create();
  const logs = await reader.readAppLogs(appId, 10000);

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

  const rows = logs.map((entry) => [
    entry.timestamp,
    entry.operation,
    entry.source,
    entry.appName,
    entry.installedVersion || "",
    entry.availableVersion || "",
    entry.updateMethod || "",
    entry.downloadSize || "",
    entry.downloadDuration || "",
    entry.checksumValid !== undefined ? (entry.checksumValid ? "Yes" : "No") : "",
    entry.result,
    entry.errorMessage || "",
    entry.notes || "",
  ]);

  const csvContent = [
    headers.map((h) => `"${h}"`).join(","),
    ...rows.map((row) => row.map((cell) => `"${cell}"`).join(",")),
  ].join("\n");

  return csvContent;
}

export function downloadFile(content: string, filename: string, mimeType: string): void {
  const blob = new Blob([content], { type: mimeType });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  document.body.appendChild(link);
  link.click();
  document.body.removeChild(link);
  URL.revokeObjectURL(url);
}

export async function downloadAppLogs(
  appId: string,
  appName: string,
  format: "csv" | "json",
): Promise<void> {
  const timestamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, -5);
  const filename = `${appName}-logs-${timestamp}.${format}`;

  if (format === "json") {
    const content = await exportLogsToJSON(appId);
    downloadFile(content, filename, "application/json");
  } else {
    const content = await exportLogsToCSV(appId);
    downloadFile(content, filename, "text/csv");
  }
}
