For a new release, update the version in the following files:

- `package.json` (`version`)
- `package-lock.json` (`version` and `packages[""].version`)
- `src-tauri/Cargo.toml` (`package.version`)
- `src-tauri/Cargo.lock` (`updainium` package `version`)
- `src-tauri/tauri.conf.json`:
  - `version`
  - `bundle.windows.wix.version`: must be numeric-only `major.minor.patch.build` (with the 4th segment `<= 65535`) for Windows MSI builds—for example, `1.7.0.1` for `1.7.0-beta.1`, or `1.7.0` (or omitted) for stable releases without a pre-release suffix.
- `src-tauri/linux/com.livrasand.updainium.metainfo.xml` (`<releases>` entry `version`, `date`, and `type`)
- `src/lib/registry.ts` (`APP_VERSION`)
- Flatpak:
  - `packaging/flatpak/com.livrasand.updainium.json` has no version of its own: the release workflow reads `src-tauri/tauri.conf.json` to name the bundles `Updainium_<version>_x86_64.flatpak` and `Updainium_<version>_aarch64.flatpak`, and pins `branch: stable`.
  - Run `packaging/flatpak/generate-sources.sh` (and commit `cargo-sources.json` / `node-sources.json`) whenever `src-tauri/Cargo.lock` or `package-lock.json` changes, since the Flatpak build runs offline with `--locked`.
  - Update the versioned Flatpak download links (`releases/download/v<version>/Updainium_<version>_<arch>.flatpak`) in `README.md` and the translated `README.*.md` files.
