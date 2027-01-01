import { registerIpcHandler, type IpcHandler } from "../ipc.ts";
import { exportProfileToJSON } from "./import-export.ts";
import { profileManager } from "./manager.ts";
import type { PlatformType, Profile, ProfileType, WorkflowType } from "./types.ts";

type Args = Record<string, unknown> | null;

function textArg(args: Args, key: string): string {
  const value = args?.[key];
  if (typeof value !== "string" || !value.trim()) throw new Error(`Missing '${key}'.`);
  return value;
}

function summary(profile: Profile) {
  return {
    id: profile.id,
    name: profile.name,
    type: profile.type,
    workflowType: profile.workflowType ?? null,
    platform: profile.platform ?? null,
    appCount: profile.apps.length,
  };
}

async function findProfile(name: string): Promise<Profile> {
  const profile = await profileManager.findByName(name);
  if (!profile) throw new Error(`Profile '${name}' not found.`);
  return profile;
}

export function registerProfileCliHandlers(onActiveChanged: () => Promise<void>): void {
  const handlers: Record<string, IpcHandler> = {
    profile_list: async () => {
      const profiles = await profileManager.getProfiles();
      const active = await profileManager.getActiveProfile();
      return { activeProfileId: active.id, profiles: profiles.map(summary) };
    },
    profile_current: async () => summary(await profileManager.getActiveProfile()),
    profile_info: async (args) => {
      const profile = await findProfile(textArg(args, "name"));
      return {
        ...summary(profile),
        description: profile.metadata.description ?? null,
        created: profile.metadata.created,
        modified: profile.metadata.modified,
      };
    },
    profile_switch: async (args) => {
      const profile = await findProfile(textArg(args, "name"));
      await profileManager.switchProfile(profile.id);
      await onActiveChanged();
      return summary(profile);
    },
    profile_create: async (args) => {
      const type = textArg(args, "type");
      if (type !== "workflow" && type !== "platform") throw new Error("Type must be 'workflow' or 'platform'.");
      const created = await profileManager.createProfile(textArg(args, "name"), type as ProfileType, {
        workflowType: args?.workflowType as WorkflowType | undefined,
        platform: args?.platform as PlatformType | undefined,
      });
      return summary(created);
    },
    profile_rename: async (args) => {
      const profile = await findProfile(textArg(args, "oldName"));
      return summary(await profileManager.renameProfile(profile.id, textArg(args, "newName")));
    },
    profile_delete: async (args) => {
      const profile = await findProfile(textArg(args, "name"));
      const wasActive = (await profileManager.getActiveProfile()).id === profile.id;
      await profileManager.deleteProfile(profile.id);
      if (wasActive) await onActiveChanged();
      return { deleted: profile.name };
    },
    profile_export: async (args) => {
      const profile = await findProfile(textArg(args, "name"));
      return { content: exportProfileToJSON(profile) };
    },
    profile_import: async (args) => summary(await profileManager.importProfile(textArg(args, "content"))),
  };

  for (const [command, handler] of Object.entries(handlers)) {
    registerIpcHandler(command, handler);
  }
}
