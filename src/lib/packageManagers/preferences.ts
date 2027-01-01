import type { TrackedSource } from "#lib/catalog";
import type { UpdateSource, PackageManagerName } from "./types";

export type UpdateMethodRecord = {
  method: UpdateSource;
  date: string;
  success: boolean;
};

export interface IUpdatePreferences {
  preferredUpdateMethod: UpdateSource;
  lastUpdateMethod: UpdateSource;
  updateMethodHistory: UpdateMethodRecord[];
}

export class UpdatePreferencesManager {
  private static readonly STORAGE_KEY = "updainium_update_preferences";
  private static readonly HISTORY_LIMIT = 10;

  static getPreferences(source: TrackedSource): IUpdatePreferences {
    return {
      preferredUpdateMethod: (source.preferredUpdateMethod as UpdateSource) || "source",
      lastUpdateMethod: (source.lastUpdateMethod as UpdateSource) || "source",
      updateMethodHistory: source.updateMethodHistory || []
    };
  }

  static setPreferredMethod(
    source: TrackedSource,
    method: UpdateSource
  ): TrackedSource {
    return {
      ...source,
      preferredUpdateMethod: method
    };
  }

  static recordUpdateAttempt(
    source: TrackedSource,
    method: UpdateSource,
    success: boolean
  ): TrackedSource {
    const history = source.updateMethodHistory || [];
    const newEntry: UpdateMethodRecord = {
      method,
      date: new Date().toISOString(),
      success
    };

    const updatedHistory = [newEntry, ...history].slice(0, this.HISTORY_LIMIT);

    return {
      ...source,
      lastUpdateMethod: method,
      updateMethodHistory: updatedHistory
    };
  }

  static getUpdateHistory(source: TrackedSource): UpdateMethodRecord[] {
    return source.updateMethodHistory || [];
  }

  static clearHistory(source: TrackedSource): TrackedSource {
    return {
      ...source,
      updateMethodHistory: []
    };
  }

  static getSuccessRate(source: TrackedSource): number {
    const history = source.updateMethodHistory || [];
    if (history.length === 0) return 0;

    const successful = history.filter((h) => h.success).length;
    return (successful / history.length) * 100;
  }

  static getLastSuccessfulMethod(source: TrackedSource): UpdateSource | null {
    const history = source.updateMethodHistory || [];
    const successful = history.find((h) => h.success);
    return successful?.method || null;
  }
}
