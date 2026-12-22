# Contributing to Updainium

Thanks for your interest in improving Updainium. This document explains how to
report bugs, propose features, and submit code that we can merge.

Please read it in full before opening an issue or pull request.

---

## Human-supervised contributions

> [!IMPORTANT]
> **AI-assisted work is welcome when a person supervises it and takes responsibility for it.**
>
> You may use generative AI to generate or refactor code, write tests, review
> changes, draft documentation and translations, or automate repetitive tasks.
> You must review every change, understand it, test it, and be able to maintain
> it. Pay special attention to security: AI-assisted code must be checked for
> injection, path traversal, unsafe deserialization, command execution, secret
> leakage, unsafe dependencies, and other supply-chain risks.
>
> Fully autonomous AI agents and automated accounts must not open issues, submit
> pull requests, post comments, publish reviews, or otherwise submit project
> content on their own. A person must submit and stand behind every contribution.

These rules are not negotiable. See [AI_POLICY.md](AI_POLICY.md) for the full
policy and cybersecurity requirements. Contributions that violate it may be
closed or rejected, and the accounts involved may be blocked.

---

## Project philosophy

Updainium is a fast, reliable, and hackable tool for developers to use, reuse,
share, and modify. It will **never** contain, support, or condone:

- NO AI FEATURES IN THE APP
- NO TELEMETRY
- NO PROPRIETARY "COLLABORATION"
- NO CLA
- NO TERMS OF USE
- NO THIRD PARTY LICENSING AGREEMENTS
- NO SUBSCRIPTIONS
- NO AUTOMATIC INSTALLATION OR UPDATES

Pull requests that add any of the above will be rejected. This is a
hard constraint, not a preference. AI-assisted development is allowed under the
policy above; this constraint applies to AI features shipped in the product, not
to the tools used to write or review the code.

---

## Ways to contribute

You can help in several ways:

- **Bug reports** — open an issue using the bug template.
- **Feature requests** — open an issue describing the problem and your proposed
  solution. Keep scope small and aligned with the philosophy above.
- **Code** — submit a pull request (see the workflow below).
- **Documentation** — corrections and clarifications to the docs are welcome.
- **Translations** — if the project supports a language you can improve, propose
  the change with an issue first.

Before opening a new issue, please search existing issues to avoid duplicates.

---

## Licensing

Updainium is licensed under the **GNU General Public License v3.0 only**
(`GPL-3.0-only`). By submitting a contribution you agree that it is licensed
under the same terms. There is no Contributor License Agreement (CLA) and we do
not ask you to assign copyright.

Do not submit code that you do not have the right to license, or that is copied
from a project whose license is incompatible with the GPL-3.0.

---

## Development setup

Updainium is a [Tauri 2](https://v2.tauri.app/) desktop application with a
[SvelteKit](https://svelte.dev/docs/kit) frontend.

### Prerequisites

- **Node.js 22** and **npm** (the project is built and released with Node 22).
- **Rust** (stable toolchain) via [rustup](https://rustup.rs/).
- The **Tauri system dependencies** for your OS. Follow the platform-specific
  instructions in the [Tauri prerequisites guide](https://v2.tauri.app/start/prerequisites/).

### Install and run

```bash
# Install frontend dependencies
npm ci

# Run the app in development mode (desktop window + hot reload)
npm run tauri dev

# Type-check the frontend
npm run check
```

### Build a local bundle

```bash
# Build the desktop app and installers for your current OS
npm run tauri build
```

Release bundles are produced in CI (see `.github/workflows/release.yml`) for
Linux (`.deb`, `.rpm`, `.AppImage`), Windows (`.msi`, `.exe`), and macOS (`.dmg`).

---

## Project structure

```
src/               SvelteKit frontend (routes, layout, assets)
src/routes/        Application pages (e.g. settings/)
src/lib/           Shared frontend logic (providers, catalog, backups)
src/lib/providers/ Provider modules and shared release normalization
src-tauri/         Rust backend and Tauri configuration
  src/             Rust source
  cli/             The `upd` command-line interface (own crate)
  capabilities/    Tauri capability/permission definitions
  icons/           Application icons
docs/              User and developer documentation
docs/integration/  External integration guide, contract and JSON schemas
.github/workflows/ CI (release pipeline)
static/            Static assets and screenshots
```

---

## Coding conventions

- **Frontend:** TypeScript and Svelte 5. Keep `strict` TypeScript clean — run
  `npm run check` before opening a pull request and make sure it passes.
- **Backend:** Rust, edition 2021. Run `cargo fmt` and `cargo clippy` in
  `src-tauri/` before submitting; keep the code warning-free.
- **Providers:** keep provider modules in `src/lib/providers/`, register them in
  `src/lib/registry.ts`, and update `docs/providers.md` when behavior changes.
- **CLI (`upd`):** see the section below.
- **Style:** match the existing structure, naming, and patterns of the files you
  touch. Prefer small, focused changes over large rewrites.
- **Dependencies:** avoid adding new dependencies unless clearly justified. New
  third-party services are out of scope (see philosophy above).
- **Comments and docs:** write in plain language. AI-assisted writing is allowed when a person reviews it.

---

## Contributing to the CLI (`upd`)

Updainium ships an official command-line interface, the `upd` binary, built as
its own Rust crate in `src-tauri/cli/`. The CLI exists so launchers (Flow
Launcher, PowerToys Run, …) and scripts can query Updainium; it is specified by
the external integration contract in
[docs/integration/contract.md](docs/integration/contract.md), which also hosts
the JSON schemas every response must satisfy.

### The contract comes first

`docs/integration/contract.md` is **normative**. The contract defines the
command set, argument syntax, JSON envelope, error codes and exit codes, and
its compatibility rules (additive changes only, no renumbering, no reuse of
error codes). If your change touches any of those, update the contract and the
schemas in `docs/integration/schemas/` in the same pull request, and open an
issue to agree on the change **before** implementing it. Implementation-only
changes that do not alter the contract (bug fixes, refactors, new internal
tests) do not need that discussion.

Hard rules inherited from the contract:

- Read-only commands (`list`, `search`, `status`, `review`) must never trigger
  network requests; they only project Updainium's persisted state.
- Mutating commands (`add`, `check`) delegate confirmation to the running
  Updainium window through local IPC. The CLI must never install, update, or
  modify applications on its own — no unattended operations, ever.
- No telemetry and no external services.
- JSON output must conform to the schemas: versioned envelope
  (`schemaVersion`), stable field names, machine-readable error codes.

### Layout and workflow

```
src-tauri/cli/        The `upd` crate
  src/args.rs         Argument parsing and global flags
  src/commands.rs     Command implementations
  src/contract.rs     Contract types: error codes, exit codes, envelope
  src/ipc.rs          Client side of the local IPC channel
  src/output.rs       Human-readable and --json rendering
  src/state.rs        Data directory / instance discovery
docs/integration/     Integration guide and normative contract, with
                      examples and JSON schemas
scripts/build-cli.mjs Build script used by CI and the bundler
```

Local commands (cargo commands run from `src-tauri/`, where the Cargo
workspace lives):

```bash
# Run the CLI against your development data directory
cd src-tauri
cargo run -p upd -- list --json
UPDAINIUM_DATA_DIR=/tmp/updainium-test cargo run -p upd -- status

# Build the binary the way the bundler and CI do (host target by default)
npm run cli:build        # from the repository root

# Tests for the CLI crate
cd src-tauri
cargo test -p upd
```

### Validating JSON output against the schemas

The payload schemas in `docs/integration/schemas/` describe the `data` field of
a response; the full output must match `envelope.schema.json`. Because the
schemas cross-reference each other by `$id`, load all of them together. One way
with `ajv` (draft 2020-12 support):

```bash
npm i --no-save ajv     # temporary, not committed
```

```js
// validate-output.mjs — usage: node validate-output.mjs <command>  (upd must be on PATH)
import Ajv from "ajv/dist/2020.js";
import fs from "node:fs";
import { execFileSync } from "node:child_process";

const dir = "docs/integration/schemas/";
const ajv = new Ajv({ strict: false });
for (const file of fs.readdirSync(dir)) ajv.addSchema(JSON.parse(fs.readFileSync(dir + file, "utf8")));
const response = JSON.parse(execFileSync("upd", [process.argv[2], "--json"]));
if (!ajv.getSchema("https://updainium.dev/schemas/v1/envelope.schema.json")(response))
  throw new Error("envelope invalid: " + JSON.stringify(ajv.errors));
if (!ajv.getSchema("https://updainium.dev/schemas/v1/" + process.argv[2] + ".schema.json")(response.data))
  throw new Error("payload invalid: " + JSON.stringify(ajv.errors));
console.log("VALID");
```

The `unknown format "date-time"` warning is harmless: full RFC 3339 checking
needs the optional `ajv-formats` package.

Run `cargo fmt` and `cargo clippy` inside `src-tauri/` as with any Rust change;
the CLI crate is part of the same workspace.

### Dependency and security policy for the CLI

The CLI crate is deliberately minimal: **serde and serde_json only**. Do not
add dependencies (no HTTP clients, no async runtimes, no argument-parsing
frameworks) without discussing it in an issue first — every new dependency is
part of the binary users install. IPC is newline-delimited JSON over a
user-scoped socket/pipe with a bounded payload size; any change to the
transport must keep those guarantees and be reviewed for the injection and
path-traversal risks listed in the AI policy section above.

### Release integration

CI builds `upd` for every target with `scripts/build-cli.mjs`, bundles it via
Tauri's `externalBin`, and ships it inside the portable Windows zip. If you add
a target or change the binary's output location, update
`.github/workflows/release.yml` and `.github/workflows/test.yml` accordingly,
and check the packaging steps still find the binary.

---

## Branching and pull request workflow

The default and protected branch is **`master`**. Direct pushes are restricted,
so all changes go through a pull request.

1. **Fork** the repository (or create a branch if you have write access).
2. **Create a topic branch** off `master` with a descriptive name, e.g.
   `fix/source-scraping` or `feat/settings-page`.
3. **Make your changes** in small, self-contained commits.
4. **Verify locally:** run `npm run check` (and `cargo fmt` / `cargo clippy` for
   Rust changes). Ensure the app builds and runs.
5. **Open a pull request against `master`** and fill in the template. Describe
   *what* changed and *why*, and link any related issue.
6. **Respond to review.** A maintainer will review and may request changes.

### What we look for in a pull request

- A clear description and a focused diff.
- Confirmation that you built and tested the change.
- No telemetry, no third-party integrations, no new terms, no AI features, and no
  unrelated changes. AI-assisted code is allowed when supervised, security-reviewed,
  and disclosed.
- Passing checks on the branch.

### Merge behavior

Every pull request must be reviewed and pass the branch ruleset before it can be
merged. Merge commits, squash merging, and rebase merging are all supported;
rebase to keep history linear when appropriate. Head branches are deleted
automatically after a merge.

---

## Commit messages

Write clear, imperative commit messages that explain the change, for example:

```
fix: handle missing assets in GitHub releases
feat(settings): add preferred file extension per source
docs: clarify offline behavior
```

Keep the subject concise; add a body when the reasoning is not obvious.

---

## Reporting security issues

**Do not open a public issue for a vulnerability.** Follow the process in
[SECURITY.md](SECURITY.md) and report through a GitHub security advisory. Public
issues must not discuss unconfirmed vulnerabilities or exploit details.

---

## Language

We prefer all communications to be in **Spanish**. Issues and pull requests may
be written in Spanish or English; maintainers will respond accordingly.

---

## Questions

If anything here is unclear, open an issue and ask. Please stay respectful and
on-topic — this is a small, human-run project.

Thank you for helping make Updainium better.
