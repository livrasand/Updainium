import type { TrackedSource } from "#lib/catalog";
import type { UpdateSource } from "./types";
import { UpdatePreferencesManager } from "./preferences.ts";

export class UpdateMethodStorage {
  private static readonly STORAGE_PREFIX = "upd_method_";

  static savePreferredMethod(sourceId: string, method: UpdateSource): void {
    try {
      const key = `${this.STORAGE_PREFIX}${sourceId}`;
      localStorage.setItem(key, JSON.stringify({ method, savedAt: new Date().toISOString() }));
    } catch (error) {
      console.error("Failed to save preferred update method:", error);
    }
  }

  static loadPreferredMethod(sourceId: string): UpdateSource | null {
    try {
      const key = `${this.STORAGE_PREFIX}${sourceId}`;
      const stored = localStorage.getItem(key);
      if (!stored) return null;

      const parsed = JSON.parse(stored);
      return parsed.method === "github" ? "source" : (parsed.method as UpdateSource);
    } catch (error) {
      console.error("Failed to load preferred update method:", error);
      return null;
    }
  }

  static clearPreferredMethod(sourceId: string): void {
    try {
      const key = `${this.STORAGE_PREFIX}${sourceId}`;
      localStorage.removeItem(key);
    } catch (error) {
      console.error("Failed to clear preferred update method:", error);
    }
  }

  static applyStoredPreference(source: TrackedSource): TrackedSource {
    const stored = this.loadPreferredMethod(source.id);
    if (!stored) return source;

    return UpdatePreferencesManager.setPreferredMethod(source, stored);
  }

  static saveUpdateHistory(source: TrackedSource): void {
    try {
      const key = `${this.STORAGE_PREFIX}history_${source.id}`;
      const history = source.updateMethodHistory || [];
      localStorage.setItem(key, JSON.stringify(history));
    } catch (error) {
      console.error("Failed to save update history:", error);
    }
  }

  static loadUpdateHistory(sourceId: string): TrackedSource["updateMethodHistory"] | null {
    try {
      const key = `${this.STORAGE_PREFIX}history_${sourceId}`;
      const stored = localStorage.getItem(key);
      if (!stored) return null;

      return JSON.parse(stored);
    } catch (error) {
      console.error("Failed to load update history:", error);
      return null;
    }
  }

  static migrateFromSource(source: TrackedSource): TrackedSource {
    const stored = this.loadPreferredMethod(source.id);
    const history = this.loadUpdateHistory(source.id);

    let result = source;

    if (stored && !source.preferredUpdateMethod) {
      result = UpdatePreferencesManager.setPreferredMethod(result, stored);
    }

    if (history && !source.updateMethodHistory) {
      result = { ...result, updateMethodHistory: history };
    }

    return result;
  }
}
