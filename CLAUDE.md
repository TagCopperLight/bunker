# bunker

bunker backs up and restores a machine's declared targets through restic. Each target lives in its own small TOML file with its paths and optional dump and restore commands, while bunker handles dumps, empty-data guards, per-target snapshots, safe restores with fallback repositories, and journal reporting.

## Docs

Read the doc for the area you touch before changing it, and update it in the same change.

- [docs/BUNKER.md](docs/BUNKER.md): requirements, concepts, every command.
- [docs/features/](docs/features/): one design doc per area (TARGETS, BACKUP, RESTORE, REPORTING). `src/` mirrors them.
- [docs/internals.md](docs/internals.md): surprising behaviour of restic, Linux permissions, staging and journald that the code relies on. Check it before simplifying a workaround, and add to it when you find a new one.

The docs describe what is built. A planned feature doesn't go in them.

## Security model

bunker runs as root on servers and executes shell commands declared in target files. Requirements 4 and 7 in BUNKER.md are the contract: credentials stay in `0600` files (never inline in URLs or argv), and when running as root bunker refuses any config, target, credential file or parent folder writable by another user before any command or restic call runs.

## No comments

`lint/comments.py` fails CI on any comment in Rust, Python, shell, TOML, YAML or Dockerfiles. Write code that reads without them, and put the why in the docs (design in `docs/features/`, tool quirks in `docs/internals.md`). `lint/comments.py --fix` strips them.

## Tests

`./ci.sh` runs everything CI runs: the comment lint, fmt, clippy with `-D warnings`, unit tests and the Docker e2e scenarios. Run it before saying something works.

- **Unit tests** live in `tests/`, mirroring `src/`, compiled as child modules of their source files through `#[cfg(test)] #[path = "../tests/..."] mod tests;` (`autotests = false`). Shared helpers live in `tests/support.rs`.
- **e2e scenarios** are Markdown stories in `e2e/scenarios/`. `e2e/run.py` runs each one in a Docker container with real `restic` and `bunker`'s musl binary: in a `console` block, `$ ` lines are commands, the lines after are the exact expected output, and `[exit N]` marks a failing exit code. `e2e/run.py 01-backup` runs one by name.

## Releases

A release is a commit `Release X.Y.Z.` that bumps the version in `Cargo.toml` and `Cargo.lock`, tagged `vX.Y.Z` and pushed with main. `release.yml` waits for that commit's CI run and publishes its musl binary and `SHA256SUMS`. Only release when asked.
