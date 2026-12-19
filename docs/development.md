# Development

## Setup

Install frontend dependencies once:

```bash
npm install
```

## Common workflows

### Build the frontend

```bash
npm run build
```

### Rebuild and restart the daemon

The safest workflow after runtime changes:

```bash
npm run redeploy:daemon
```

This script:
1. builds the frontend
2. reinstalls the `medium` binary
3. stops the old daemon
4. removes stale socket state if needed
5. starts the daemon again
6. prints `medium status`

### Debugging the sprite/bubble webviews

Build (or `cargo install --path .`) with `--features devtools` to enable
right-click "Inspect Element" and the devtools keyboard shortcut in every
window. Without it, the only way to see what's actually in the DOM or what an
event payload actually contained is screenshotting the window or temporarily
hacking debug text into it — both of which cost real time chasing bugs in the
sprite/bubble layer.

### Unit vs. integration tests

Every source file's `#[cfg(test)]` module is named either `unit_tests` (pure
logic, no real I/O — safe to run on every keystroke) or `integration_tests`
(binds a real Unix socket, writes real files, or shells out to a real
subprocess — slower, and exercises a full round-trip rather than one
function). Nothing mixes both in one file; where a file needed both it
would get two submodules instead of a rename.

Run just one tier by name substring:

```bash
cargo test --lib --bins unit_tests          # fast, no I/O
cargo test --lib --bins integration_tests   # slower, real sockets/files/subprocesses
```

New tests should follow this naming so the split stays meaningful — a test
that binds a socket or writes to a tempdir belongs in `integration_tests`
even if it lives in a file that's mostly unit tests otherwise.

## Key implementation files

**Frontend:**
- `src/ghosts.ts` — loader for bundled ghost manifests
- `src/main.ts` — sprite rendering and bubble coordination

**Daemon (Rust):**
- `src-tauri/src/main.rs` — CLI entrypoint
- `src-tauri/src/manifest.rs` — manifest schema and validation
- `src-tauri/src/ghost_manager.rs` — ghost window lifecycle and sizing

**Import system:**
- `src-tauri/src/cli/import.rs` — importer dispatch and extension point
- `src-tauri/src/cli/import/aseprite.rs` — Aseprite importer implementation
- `src-tauri/src/cli/validate.rs` — manifest validation command

**Utilities:**
- `scripts/redeploy-daemon.sh` — rebuild and daemon restart helper

## Repository layout

```text
medium/
  src/                 Frontend app and bundled ghost assets
    assets/ghosts/     Bundled ghost folders and ghost.toml manifests
  src-tauri/           Rust daemon, CLI, IPC, MCP bridge, validation logic
  scripts/             Developer helper scripts
  skills/medium-rituals/
  docs/                Documentation
  templates/           Configuration templates
```
