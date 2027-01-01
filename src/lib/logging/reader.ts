import { readTextFile } from "@tauri-apps/plugin-fs";
import { appDataDir } from "@tauri-apps/api/path";
import { invoke } from "@tauri-apps/api/core";
import type { LogEntry, LogFilter, LogStats } from "./types";

export const GLOBAL_LOG_ID = "__global__";

export class LogReader {
  private logsDir: string;

  constructor(logsDir: string) {
    this.logsDir = logsDir;
  }

  static async create(): Promise<LogReader> {
    const dataDir = await appDataDir();
    const logsDir = `${dataDir}logs`;
    return new LogReader(logsDir);
  }

  private getAppLogPath(appId: string): string {
    if (appId === GLOBAL_LOG_ID) return this.getGlobalLogPath();
    return `${this.logsDir}/apps/${appId}.log`;
  }

  private getGlobalLogPath(): string {
    return `${this.logsDir}/global.log`;
  }

  private parseLogEntry(line: string): LogEntry | null {
    try {
      const json = JSON.parse(line);
      return {
        timestamp: json.timestamp,
        operation: json.operation,
        source: json.source,
        appId: json.appId,
        appName: json.appName,
        installedVersion: json.installedVersion,
        availableVersion: json.availableVersion,
        updateMethod: json.updateMethod,
        downloadSize: json.downloadSize,
        downloadDuration: json.downloadDuration,
        checksumValid: json.checksumValid,
        result: json.result,
        errorMessage: json.errorMessage,
        notes: json.notes,
        metadata: json.metadata,
      };
    } catch {
      return null;
    }
  }

  private dateInRange(timestamp: string, dateFrom?: string, dateTo?: string): boolean {
    if (!dateFrom && !dateTo) return true;

    const entryTime = new Date(timestamp).getTime();
    if (dateFrom && entryTime < new Date(dateFrom).getTime()) return false;
    if (dateTo && entryTime > new Date(dateTo).getTime()) return false;

    return true;
  }

  private matchesFilter(entry: LogEntry, filter: LogFilter): boolean {
    if (filter.dateFrom || filter.dateTo) {
      if (!this.dateInRange(entry.timestamp, filter.dateFrom, filter.dateTo)) {
        return false;
      }
    }

    if (filter.operation && filter.operation.length > 0) {
      if (!filter.operation.includes(entry.operation)) {
        return false;
      }
    }

    if (filter.result && filter.result.length > 0) {
      if (!filter.result.includes(entry.result)) {
        return false;
      }
    }

    if (filter.searchQuery) {
      const query = filter.searchQuery.toLowerCase();
      const searchText = `${entry.appName} ${entry.errorMessage || ""} ${entry.notes || ""}`.toLowerCase();
      if (!searchText.includes(query)) {
        return false;
      }
    }

    return true;
  }

  async readAppLogs(appId: string, limit = 50): Promise<LogEntry[]> {
    try {
      const logPath = this.getAppLogPath(appId);
      const content = await readTextFile(logPath);
      const lines = content.split("\n").filter((line) => line.trim());

      const entries = lines.map((line) => this.parseLogEntry(line)).filter((e) => e !== null) as LogEntry[];

      return entries.slice(-limit).reverse();
    } catch {
      return [];
    }
  }

  async readGlobalLog(limit = 50): Promise<LogEntry[]> {
    try {
      const logPath = this.getGlobalLogPath();
      const content = await readTextFile(logPath);
      const lines = content.split("\n").filter((line) => line.trim());

      const entries = lines.map((line) => this.parseLogEntry(line)).filter((e) => e !== null) as LogEntry[];

      return entries.slice(-limit).reverse();
    } catch {
      return [];
    }
  }

  async filterLogs(appId: string, filter: LogFilter): Promise<LogEntry[]> {
    const logs = await this.readAppLogs(appId, 1000);
    return logs.filter((entry) => this.matchesFilter(entry, filter)).reverse();
  }

  async getLogStats(appId: string): Promise<LogStats> {
    try {
      const logPath = this.getAppLogPath(appId);
      const content = await readTextFile(logPath);
      const lines = content.split("\n").filter((line) => line.trim());

      const entries = lines.map((line) => this.parseLogEntry(line)).filter((e) => e !== null) as LogEntry[];

      if (entries.length === 0) {
        return {
          totalEntries: 0,
          successCount: 0,
          failureCount: 0,
          skippedCount: 0,
          successRate: 0,
        };
      }

      const successCount = entries.filter((e) => e.result === "success").length;
      const failureCount = entries.filter((e) => e.result === "failure").length;
      const skippedCount = entries.filter((e) => e.result === "skipped").length;

      return {
        totalEntries: entries.length,
        successCount,
        failureCount,
        skippedCount,
        successRate: (successCount / entries.length) * 100,
        lastEntry: entries[entries.length - 1],
        oldestEntry: entries[0],
      };
    } catch {
      return {
        totalEntries: 0,
        successCount: 0,
        failureCount: 0,
        skippedCount: 0,
        successRate: 0,
      };
    }
  }

  async clearLogs(appId: string): Promise<void> {
    try {
      const logPath = this.getAppLogPath(appId);
      await invoke("remove_file", { path: logPath });
    } catch {
      // File may not exist
    }
  }

  async deleteOldLogs(appId: string, daysOld: number): Promise<void> {
    try {
      const logs = await this.readAppLogs(appId, 10000);
      const cutoffTime = Date.now() - daysOld * 24 * 60 * 60 * 1000;
      const recentLogs = logs.filter((entry) => new Date(entry.timestamp).getTime() > cutoffTime);

      const logPath = this.getAppLogPath(appId);
      if (recentLogs.length === 0) {
        await invoke("remove_file", { path: logPath });
      }
    } catch {
      // Handle error
    }
  }
}
