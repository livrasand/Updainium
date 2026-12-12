export type PackageKitRoles = {
  getPackages: boolean;
  resolve: boolean;
  getDetails: boolean;
  getUpdates: boolean;
  searchName: boolean;
  installFiles: boolean;
  installPackages: boolean;
  removePackages: boolean;
  updatePackages: boolean;
};

export const PACKAGEKIT_ROLE_KEYS: Record<keyof PackageKitRoles, true> = {
  getPackages: true,
  resolve: true,
  getDetails: true,
  getUpdates: true,
  searchName: true,
  installFiles: true,
  installPackages: true,
  removePackages: true,
  updatePackages: true,
};
