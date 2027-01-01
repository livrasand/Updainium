import type { LogEntry } from "./types";

export type LogViewFilter = {
  dateFrom: string;
  dateTo: string;
  operations: string[];
  results: string[];
  search: string;
};

export function filterLogEntries(logs: LogEntry[], filter: LogViewFilter): LogEntry[] {
  let result = logs;

  if (filter.dateFrom) {
    const from = new Date(filter.dateFrom).getTime();
    result = result.filter((log) => new Date(log.timestamp).getTime() >= from);
  }

  if (filter.dateTo) {
    const to = new Date(filter.dateTo).getTime();
    result = result.filter((log) => new Date(log.timestamp).getTime() <= to);
  }

  if (filter.operations.length > 0) {
    result = result.filter((log) => filter.operations.includes(log.operation));
  }

  if (filter.results.length > 0) {
    result = result.filter((log) => filter.results.includes(log.result));
  }

  if (filter.search) {
    const query = filter.search.toLowerCase();
    result = result.filter((log) => {
      const text = `${log.appName} ${log.errorMessage || ""} ${log.notes || ""}`.toLowerCase();
      return text.includes(query);
    });
  }

  return result;
}
