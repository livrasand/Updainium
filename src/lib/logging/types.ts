export type LogOperation = "check" | "download" | "install" | "update" | "uninstall" | "error";
export type LogSource = "user" | "automatic";
export type LogResult = "success" | "failure" | "skipped";

export interface LogEntry {
  timestamp: string;
  operation: LogOperation;
  source: LogSource;
  appId: string;
  appName: string;
  installedVersion?: string;
  availableVersion?: string;
  updateMethod?: string;
  downloadSize?: number;
  downloadDuration?: number;
  checksumValid?: boolean;
  result: LogResult;
  errorMessage?: string;
  notes?: string;
  metadata?: Record<string, unknown>;
}

export interface LogStats {
  totalEntries: number;
  successCount: number;
  failureCount: number;
  skippedCount: number;
  successRate: number;
  lastEntry?: LogEntry;
  oldestEntry?: LogEntry;
}

export interface LogFilter {
  dateFrom?: string;
  dateTo?: string;
  operation?: LogOperation[];
  result?: LogResult[];
  searchQuery?: string;
}

export interface LogExportOptions {
  format: "csv" | "json";
  appId?: string;
  filter?: LogFilter;
}
