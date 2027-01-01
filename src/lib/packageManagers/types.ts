export enum PackageManagerName {
  HOMEBREW = "homebrew",
  APT = "apt",
  PACMAN = "pacman",
  DNF = "dnf",
  APK = "apk",
  NIX = "nix",
  WINGET = "winget",
  CHOCO = "choco",
  ASDF = "asdf",
  MISE = "mise"
}

export type UpdateSource = PackageManagerName | "source";

export type DetectionResult = {
  packageManager: PackageManagerName;
  version: string | null;
  source: UpdateSource;
  isInstalled: boolean;
};
