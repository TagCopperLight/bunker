# Reporting

How bunker records run outcomes to the journal and exposes target state for other tools. Part of [BUNKER](../BUNKER.md).

## Requirements

1. Every target backup writes one structured journal entry with a stable topic and severity level.
2. Exit codes distinguish a complete success from a partial or total failure.
3. Configured targets and their latest snapshot state are inspectable as JSON without parsing human output.
4. Bunker stays independent of any notification or monitoring system.

## Design

### Journal entries

After each target finishes during a backup run, bunker writes one entry to the systemd journal:

- `BUNKER_TOPIC=backup/<target>`
- `PRIORITY`: `6` (info) on success, `3` (error) on failure.
- Message text: a concise first-line summary (snapshot ID, data added and duration on success; the failure step and reason on failure) followed by a multiline body with full snapshot details (full ID, repository, file counts, processed bytes, paths and dump status) or full failure context.

When a target that failed on an earlier run succeeds next time, its `info` entry on the same `backup/<target>` topic replaces the error state for any journal monitor. Setting `BUNKER_NO_JOURNAL` disables journal socket writes (for tests), and if the systemd journal is unavailable (such as inside a minimal test environment), bunker writes the summary line to stderr instead of failing.

### Exit codes

- `0`: every requested target succeeded.
- Non-zero: configuration or ownership validation failed, or at least one target failed (after bunker has attempted all remaining targets in the run).

### Status inspection

Bunker provides a status view listing configured repositories (primary and fallbacks), every discovered target (name, source file, paths, whether it uses a dump) and—when querying repositories—each target's latest snapshot ID, timestamp and source host.

Human output prints a short table; `--json` emits the same structure as JSON for scripts, dashboards or external health checks.

### Detecting silent failures

Bunker does not schedule itself or send alerts. A system timer triggers backup runs, and an external monitor watching `BUNKER_TOPIC` with a due window matching the timer catches both explicit target failures and a machine whose backups stopped running altogether.

## Choices

- **Journal topics over built-in alerting.** Emitting `BUNKER_TOPIC` matches the convention used by other host tools, so one journal monitor covers everything without coupling bunker to a specific notification server.
- **One topic per target, not one per run.** Per-target topics keep a single broken dump visible without hiding that the rest of the machine's targets are still backing up cleanly.
