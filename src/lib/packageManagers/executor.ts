import { invoke } from "@tauri-apps/api/core";
import type { PackageManagerName } from "./types";

export class PackageManagerExecutor {
  update(manager: PackageManagerName, packageName: string): Promise<string> {
    return invoke<string>("update_package_manager", { manager, packageName });
  }
}

export const executor = new PackageManagerExecutor();
