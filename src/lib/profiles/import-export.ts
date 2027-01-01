import type { Profile, CatalogV2 } from "./types.ts";

export interface ExportedProfile extends Profile {
  exported_at: string;
  exported_version: number;
}

export function exportProfileToJSON(profile: Profile): string {
  const exported: ExportedProfile = {
    ...profile,
    exported_at: new Date().toISOString(),
    exported_version: 2,
  };
  return JSON.stringify(exported, null, 2);
}

export function exportAllProfilesToJSON(catalog: CatalogV2): string {
  const exported = {
    version: 2,
    exported_at: new Date().toISOString(),
    profiles: Object.values(catalog.profiles).map((profile) => ({
      ...profile,
      exported_at: new Date().toISOString(),
      exported_version: 2,
    })),
  };
  return JSON.stringify(exported, null, 2);
}

export function importProfileFromJSON(json: string): ExportedProfile {
  const parsed = JSON.parse(json) as unknown;

  if (
    typeof parsed !== "object" ||
    parsed === null ||
    !("id" in parsed) ||
    !("name" in parsed) ||
    !("type" in parsed) ||
    !("apps" in parsed) ||
    !("settings" in parsed) ||
    !("metadata" in parsed)
  ) {
    throw new Error("Invalid profile export format");
  }

  const profile = parsed as ExportedProfile;

  if (typeof profile.id !== "string" || !profile.id.trim()) {
    throw new Error("Profile must have a valid id");
  }

  if (typeof profile.name !== "string" || !profile.name.trim()) {
    throw new Error("Profile must have a valid name");
  }

  if (profile.type !== "workflow" && profile.type !== "platform") {
    throw new Error("Profile type must be 'workflow' or 'platform'");
  }

  if (!Array.isArray(profile.apps)) {
    throw new Error("Profile apps must be an array");
  }

  if (typeof profile.settings !== "object" || profile.settings === null) {
    throw new Error("Profile settings must be an object");
  }

  if (typeof profile.metadata !== "object" || profile.metadata === null) {
    throw new Error("Profile metadata must be an object");
  }

  return profile;
}

export function importProfilesFromJSON(json: string): ExportedProfile[] {
  const parsed = JSON.parse(json) as unknown;

  if (typeof parsed !== "object" || parsed === null || !("profiles" in parsed)) {
    throw new Error("Invalid profiles export format");
  }

  const data = parsed as { profiles: unknown };

  if (!Array.isArray(data.profiles)) {
    throw new Error("Profiles must be an array");
  }

  return data.profiles.map((item, index) => {
    try {
      return importProfileFromJSON(JSON.stringify(item));
    } catch (error) {
      throw new Error(
        `Invalid profile at index ${index}: ${error instanceof Error ? error.message : String(error)}`,
      );
    }
  });
}

export function resolveProfileNameConflict(
  name: string,
  existingNames: Set<string>,
  suffix: number = 1,
): string {
  const candidateName = suffix === 1 ? `${name} (imported)` : `${name} (imported ${suffix})`;

  if (!existingNames.has(candidateName)) {
    return candidateName;
  }

  return resolveProfileNameConflict(name, existingNames, suffix + 1);
}

export function mergeProfilesIntelligently(
  existing: Map<string, Profile>,
  imported: ExportedProfile[],
): Map<string, Profile> {
  const result = new Map(existing);
  const existingNames = new Set(result.values().map((p) => p.name));
  const existingUrls = new Set<string>();

  for (const profile of result.values()) {
    for (const app of profile.apps) {
      existingUrls.add(app.url);
    }
  }

  for (const importedProfile of imported) {
    let profileId = importedProfile.id;
    let profileName = importedProfile.name;

    if (result.has(profileId)) {
      profileId = `imported-${crypto.randomUUID()}`;
    }

    if (existingNames.has(profileName)) {
      profileName = resolveProfileNameConflict(profileName, existingNames);
    }

    const mergedApps = [...importedProfile.apps];
    for (const app of importedProfile.apps) {
      if (existingUrls.has(app.url)) {
        mergedApps.splice(mergedApps.indexOf(app), 1);
      } else {
        existingUrls.add(app.url);
      }
    }

    const mergedProfile: Profile = {
      ...importedProfile,
      id: profileId,
      name: profileName,
      apps: mergedApps,
      metadata: {
        ...importedProfile.metadata,
        created: new Date().toISOString(),
        modified: new Date().toISOString(),
        appCount: mergedApps.length,
      },
    };

    result.set(profileId, mergedProfile);
    existingNames.add(profileName);
  }

  return result;
}
