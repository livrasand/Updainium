import { isValidTrackedSource, normalizeSavedSource } from "../catalog.ts";
import type { TrackedSource } from "../catalog.ts";
import type { Profile, ProfileSettings, ProfileType, WorkflowType, PlatformType } from "./types.ts";
import { importProfileFromJSON, resolveProfileNameConflict } from "./import-export.ts";
import {
  loadCatalog,
  saveCatalog,
  getProfile as getProfileFromStorage,
  getAllProfiles as getAllProfilesFromStorage,
  getActiveProfile as getActiveProfileFromStorage,
  setActiveProfile as setActiveProfileFromStorage,
  addAppToProfile as addAppToProfileStorage,
  removeAppFromProfile as removeAppFromProfileStorage,
  updateProfileApps as updateProfileAppsStorage,
} from "./storage.ts";

const PLATFORM_PROFILE_NAMES: Record<PlatformType, string> = {
  macos: "macOS",
  linux: "Linux",
  windows: "Windows",
};

export class ProfileManager {
  private profiles: Map<string, Profile> = new Map();
  private activeProfileId: string = "";
  private loaded = false;

  async load(): Promise<void> {
    if (this.loaded) return;

    const catalog = await loadCatalog();
    this.profiles.clear();
    for (const profile of Object.values(catalog.profiles)) {
      this.profiles.set(profile.id, JSON.parse(JSON.stringify(profile)));
    }
    this.activeProfileId = catalog.activeProfile;
    this.loaded = true;
  }

  private async save(): Promise<void> {
    const catalog = await loadCatalog();
    catalog.profiles = Object.fromEntries(
      Array.from(this.profiles.entries()).map(([id, profile]) => {
        const copy: Profile = JSON.parse(JSON.stringify(profile));
        const current = catalog.profiles[id];
        if (current) {
          copy.apps = current.apps;
          copy.metadata.appCount = current.apps.length;
        }
        return [id, copy];
      }),
    );
    catalog.activeProfile = this.activeProfileId;
    await saveCatalog(catalog);
  }

  private async refresh(): Promise<void> {
    const catalog = await loadCatalog();
    this.profiles.clear();
    for (const profile of Object.values(catalog.profiles)) {
      this.profiles.set(profile.id, JSON.parse(JSON.stringify(profile)));
    }
    this.activeProfileId = catalog.activeProfile;
  }

  async getProfiles(): Promise<Profile[]> {
    await this.load();
    return Array.from(this.profiles.values());
  }

  async getProfile(id: string): Promise<Profile | null> {
    await this.load();
    return this.profiles.get(id) || null;
  }

  async getActiveProfile(): Promise<Profile> {
    await this.load();
    const profile = this.profiles.get(this.activeProfileId);
    if (!profile) throw new Error(`Active profile ${this.activeProfileId} not found`);
    return profile;
  }

  async findByName(name: string): Promise<Profile | null> {
    await this.load();
    for (const profile of this.profiles.values()) {
      if (profile.name === name) return profile;
    }
    return null;
  }

  async createProfile(
    name: string,
    type: ProfileType,
    options?: { workflowType?: WorkflowType; platform?: PlatformType; description?: string },
  ): Promise<Profile> {
    await this.load();

    if (!name || !name.trim()) throw new Error("Profile name cannot be empty");
    if (await this.findByName(name)) throw new Error(`Profile "${name}" already exists`);

    const now = new Date().toISOString();
    const profile: Profile = {
      id: crypto.randomUUID(),
      name: name.trim(),
      type,
      workflowType: options?.workflowType,
      platform: options?.platform,
      apps: [],
      settings: {},
      metadata: {
        created: now,
        modified: now,
        appCount: 0,
        description: options?.description,
      },
    };

    this.profiles.set(profile.id, profile);
    await this.save();
    return profile;
  }

  async updateProfile(id: string, updates: Partial<Profile>): Promise<Profile> {
    await this.load();
    const profile = this.profiles.get(id);
    if (!profile) throw new Error(`Profile ${id} not found`);

    const updated: Profile = {
      ...profile,
      ...updates,
      id: profile.id,
      metadata: {
        ...profile.metadata,
        modified: new Date().toISOString(),
      },
    };

    this.profiles.set(id, updated);
    await this.save();
    return updated;
  }

  async renameProfile(id: string, newName: string): Promise<Profile> {
    await this.load();

    if (!newName || !newName.trim()) throw new Error("New name cannot be empty");

    const profile = this.profiles.get(id);
    if (!profile) throw new Error(`Profile ${id} not found`);

    if (newName !== profile.name && (await this.findByName(newName))) {
      throw new Error(`Profile "${newName}" already exists`);
    }

    profile.name = newName.trim();
    profile.metadata.modified = new Date().toISOString();

    this.profiles.set(id, profile);
    await this.save();
    return profile;
  }

  async deleteProfile(id: string): Promise<void> {
    await this.load();

    if (this.profiles.size <= 1) {
      throw new Error("Cannot delete the last remaining profile");
    }

    const profile = this.profiles.get(id);
    if (!profile) throw new Error(`Profile ${id} not found`);

    this.profiles.delete(id);

    if (this.activeProfileId === id) {
      const remainingId = this.profiles.keys().next().value;
      if (!remainingId) throw new Error("No profiles remaining after deletion");
      this.activeProfileId = remainingId;
    }

    await this.save();
  }

  async applyOsProfileOnFirstRun(platform: PlatformType): Promise<void> {
    await this.load();
    const catalog = await loadCatalog();
    if (catalog.osProfileApplied) return;

    const profiles = Array.from(this.profiles.values());
    const isFreshCatalog = profiles.every((profile) => profile.apps.length === 0);
    catalog.osProfileApplied = true;
    await saveCatalog(catalog);
    if (!isFreshCatalog) return;

    const existing = profiles.find((profile) => profile.type === "platform" && profile.platform === platform);
    const target = existing ?? (await this.createProfile(PLATFORM_PROFILE_NAMES[platform], "platform", { platform }));
    await this.switchProfile(target.id);
  }

  async switchProfile(id: string): Promise<Profile> {
    await this.load();
    const profile = this.profiles.get(id);
    if (!profile) throw new Error(`Profile ${id} not found`);

    this.activeProfileId = id;
    await this.save();
    return profile;
  }

  async getAppsInProfile(profileId: string): Promise<TrackedSource[]> {
    const profile = await this.getProfile(profileId);
    if (!profile) throw new Error(`Profile ${profileId} not found`);
    return profile.apps;
  }

  async addAppToProfile(profileId: string, app: TrackedSource): Promise<void> {
    await addAppToProfileStorage(profileId, app);
    await this.refresh();
  }

  async removeAppFromProfile(profileId: string, appId: string): Promise<void> {
    await removeAppFromProfileStorage(profileId, appId);
    await this.refresh();
  }

  async updateProfileApps(profileId: string, apps: TrackedSource[]): Promise<void> {
    await updateProfileAppsStorage(profileId, apps);
    await this.refresh();
  }

  async getProfileSettings(profileId: string): Promise<ProfileSettings> {
    const profile = await this.getProfile(profileId);
    if (!profile) throw new Error(`Profile ${profileId} not found`);
    return profile.settings;
  }

  async updateProfileSettings(profileId: string, settings: Partial<ProfileSettings>): Promise<void> {
    const profile = await this.getProfile(profileId);
    if (!profile) throw new Error(`Profile ${profileId} not found`);

    await this.load();
    const cachedProfile = this.profiles.get(profileId);
    if (cachedProfile) {
      cachedProfile.settings = { ...cachedProfile.settings, ...settings };
      cachedProfile.metadata.modified = new Date().toISOString();
      await this.save();
    }
  }

  async duplicateProfile(id: string, newName?: string): Promise<Profile> {
    const original = await this.getProfile(id);
    if (!original) throw new Error(`Profile ${id} not found`);

    const name = newName || `${original.name} (copy)`;
    const apps = JSON.parse(JSON.stringify(original.apps));
    const settings = JSON.parse(JSON.stringify(original.settings));

    const duplicated = await this.createProfile(name, original.type, {
      workflowType: original.workflowType,
      platform: original.platform,
      description: original.metadata.description,
    });

    await updateProfileAppsStorage(duplicated.id, apps);
    await this.refresh();
    const cachedProfile = this.profiles.get(duplicated.id);
    if (cachedProfile) {
      cachedProfile.settings = settings;
      await this.save();
    }

    return this.profiles.get(duplicated.id) ?? duplicated;
  }

  async importProfile(json: string): Promise<Profile> {
    const imported = importProfileFromJSON(json);
    await this.load();

    const names = new Set(Array.from(this.profiles.values(), (profile) => profile.name));
    const name = names.has(imported.name)
      ? resolveProfileNameConflict(imported.name, names)
      : imported.name;
    const apps = imported.apps.map(normalizeSavedSource).filter(isValidTrackedSource);
    const now = new Date().toISOString();

    const profile: Profile = {
      id: crypto.randomUUID(),
      name,
      type: imported.type,
      workflowType: imported.workflowType,
      platform: imported.platform,
      apps,
      settings: JSON.parse(JSON.stringify(imported.settings)),
      metadata: {
        created: now,
        modified: now,
        appCount: apps.length,
        description: imported.metadata.description,
      },
    };

    this.profiles.set(profile.id, profile);
    await this.save();
    return profile;
  }

  async mergeImportedProfile(json: string, targetId: string): Promise<Profile> {
    const imported = importProfileFromJSON(json);
    await this.load();
    const target = this.profiles.get(targetId);
    if (!target) throw new Error(`Profile ${targetId} not found`);

    const urls = new Set(target.apps.map((app) => app.url));
    const added = imported.apps
      .map(normalizeSavedSource)
      .filter(isValidTrackedSource)
      .filter((app) => !urls.has(app.url));

    await updateProfileAppsStorage(targetId, [...target.apps, ...added]);
    await this.refresh();
    return this.profiles.get(targetId) ?? target;
  }
}

export const profileManager = new ProfileManager();
