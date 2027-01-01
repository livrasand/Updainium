import { invoke } from "@tauri-apps/api/core";
import { PackageManagerName, type DetectionResult } from "./types";

export const allPackageManagers = Object.values(PackageManagerName);

export class PackageManagerDetector {
  async detect(
    packageName: string,
    managers: PackageManagerName[] = allPackageManagers
  ): Promise<DetectionResult[]> {
    const settled = await Promise.allSettled(
      managers.map(async (manager): Promise<DetectionResult | null> => {
        const version = await invoke<string | null>("detect_package_manager", {
          manager,
          packageName
        });
        if (version === null) return null;
        return { packageManager: manager, version, source: manager, isInstalled: true };
      })
    );

    return settled.flatMap((result) =>
      result.status === "fulfilled" && result.value ? [result.value] : []
    );
  }
}

export const detector = new PackageManagerDetector();
