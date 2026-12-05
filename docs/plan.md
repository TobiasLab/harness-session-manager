# Plan

Where hsm is going, in what order, and why. `AGENTS.md` holds the rules for
working in the repository; this file holds the roadmap and the facts it rests
on. Update it when the order or a decision changes, and remove what is done or
obsolete.

## Goal

Claude Code spreads sessions across projects, worktrees, background jobs,
accounts, machines and the cloud, and gives no single view of them. hsm is that
view: a CLI and TUI first, and a JSON contract that other front-ends (a macOS
menu-bar app, a Noctalia shell plugin, scripts) build on. Other harnesses can
be added later as providers.

## Status

Done:

- `hsm ls` with filters, `hsm ls --json`, `hsm schema`
- `hsm accounts`, `hsm account label` / `unlabel`
- Account attribution through `session-owner` records and hsm's own registry
- Checked-in JSON Schemas with a test that fails when the contract changes
- CI on Linux and macOS

Not verified yet:

- Multi-account behavior on real data. Development so far used a machine that
  has only had one account. Open questions: does resuming account A's session
  while logged in as B work, and does it append a second `session-owner`
  record? hsm currently credits a session to its first owner record.
- macOS beyond what CI covers. The check that a live session's PID was not
  reused exists on Linux only.

## Roadmap

In order. Each step is a branch and pull request of its own.

1. **Model fixes, while changing the contract is still free.**
   - A first-class "needs input" state. Background jobs report `working`,
     `blocked` or `done`; `blocked` means the session is waiting on the user,
     and today hsm shows it as busy. This is the most useful signal for a
     menu-bar front-end.
   - The harness version per session, so format changes can be traced.
   - Cross-check hsm's view of live sessions against `claude agents --json`.
2. **Actions, as thin wrappers over Claude Code's own commands.** `hsm show`,
   `resume`, `attach`, `stop`, `logs`, with session IDs accepted by prefix. hsm
   runs `claude --resume`, `claude attach` and so on in the right directory; it
   does not modify harness files itself.
3. **TUI (ratatui).** Sessions grouped by account and project, filter as you
   type, Enter to resume or attach, a warning before resuming a session owned
   by another account. Running `hsm` with no arguments opens the TUI on a
   terminal and keeps printing the list when piped.
4. **`hsm watch --json`.** A long-running NDJSON stream of session changes, so
   front-ends get updates pushed instead of polling.
5. **Front-ends.** The macOS menu-bar app (SwiftUI `MenuBarExtra`, bundling its
   own `hsm`) and the Noctalia plugin (QML), both on `hsm watch --json`.
6. **Remote machines.** `hsm --host <name> ls` runs hsm over the system `ssh`
   and merges the results, with a version check between the two ends.
7. **Cloud sessions.** Only what Claude Code's CLI exposes (`--cloud`,
   `--teleport`); there is no public API to list them.

Ideas without a place in the order yet:

- Show when a session will expire, and `hsm keep` to save a transcript before
  Claude Code deletes it (see the pruning fact below).
- Releases: tagged builds, a Homebrew tap, an install script, an AUR package,
  `hsm self-update`. Until then, install with `cargo install --git`.
- A second harness. The `Provider` trait has one implementation today.

## Decisions

- **Rust, with ratatui for the TUI.** The author knows Rust best.
- **The CLI is the API.** Front-ends use `--json` output and, later,
  `hsm watch`. No daemon, socket server or async runtime until a feature needs
  one.
- **Accounts are identified by account and organization together**, because
  that is how logging in and out presents them. Names come from hsm's own
  registry, since Claude Code only remembers the account logged in right now.
- **Read-only towards the harness.** hsm reads Claude Code's files and never
  writes them. Actions go through the `claude` command.
- **License: AGPL-3.0-only.**
- **Distribution while young: `cargo install --git`.** Each machine builds its
  own binary; no cross-compiling, signing or release pipeline yet.

## Facts the plan rests on

Observed on Linux with Claude Code 2.1.337 in December 2026. All of this is
undocumented behavior; check it again when it matters.

- Claude Code has official session commands: `claude agents --json [--all]`,
  `attach`, `logs`, `stop`, `rm`, `respawn`, `--resume <id>`,
  `--bg --resume <id>`, `--desktop --resume <id>`, `--cloud`, `--teleport`.
  `claude agents --json` lists id, cwd, kind, name, state, pid and status. It
  has no owner, title or branch, so hsm still reads the transcript files.
- Transcripts older than about 30 days are deleted by Claude Code itself. They
  are not moved to `session-trash`.
- Parsing is fast enough without a cache: 201 MB of transcripts (the largest
  96 MB) take 0.03 to 0.06 s in a release build, because most of the bytes are
  large string values the parser skips.
- Store formats can change often: one machine's transcripts spanned 14 Claude
  Code versions in five weeks.
- A session that moves into a worktree has its transcript file moved to the
  worktree's project folder; no session ID was seen in two folders.
- `procStart` in `sessions/<pid>.json` is field 22 of `/proc/<pid>/stat`.
