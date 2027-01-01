# Package Manager Development

## Run the tests

```bash
npm test
cargo test --manifest-path src-tauri/Cargo.toml package_managers
npm run check
```

## Add a package manager

Adding a manager touches four places.

1. **Name:** add the value to `PackageManagerName` in `src/lib/packageManagers/types.ts`.
2. **Rust spec:** add an arm to `spec()` in `src-tauri/src/package_managers.rs`:
   - `probe`: a command that exits 0 only when the manager exists.
   - `query`: a command that exits 0 only when the app is installed.
   - `update`: the update command. Pass the package name as its own argument.
   - `elevated`: `true` if the update needs administrator rights.
   - `parse`: an existing parser, or a new one with the signature `fn(&str, &str) -> Option<String>`.
3. **Icon:** add the manager's icon to the `iconComponents` map in `src/lib/components/PackageManagerBadge.svelte`.
4. **Tests:** add a parser test and an argument-list test in the `mod tests` block of `package_managers.rs`.

The name is also listed in `allPackageManagers` (derived from the enum), so Settings shows it automatically.

## Rules for new code

- Never build a shell string from user or catalog input. Use argument lists.
- Validate package names with `valid_package_name` before they reach a command.
- Keep parsers tolerant: an empty or unexpected output must return `None`, not panic.
- Do not add a new Tauri command for each manager. Extend `spec()` instead.

## Debugging

- Run a probe or query by hand in a terminal with the same argument list, and check the exit code. Exit code 0 means installed.
- For a failed update, the error shown on the app card is the manager's stderr. Run the same command in a terminal to see more output.
- Detection errors are ignored by design, so a missing manager never shows an error.

## Known gaps

- Only macOS has been tested end to end. Linux and Windows paths are written but not verified.
- winget and asdf/mise version parsing depend on output format and may change between tool versions.
- Query timeouts are enforced by the app; the underlying process may keep running briefly after a timeout.
