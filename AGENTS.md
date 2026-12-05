# Agent Guidance

## Project

hsm (harness session manager) is a Rust CLI and TUI for finding and managing AI coding harness sessions across
projects, worktrees, background jobs, accounts and machines. Claude Code is the first supported harness. Linux and macOS
are first-class targets. hsm runs locally and only reads harness data on the user's device; it does not call external
services unless a feature explicitly requires it.

## Priorities

Apply these priorities in order:

1. Correct behavior.
2. Simple code that is easy to understand.
3. The smallest change that solves the current problem.
4. Clear tests for important behavior.
5. Reuse and abstraction only when a concrete need exists.

Short, direct code is preferred. Do not make a solution generic, extensible, or configurable without a current
requirement. Avoid speculative helpers, compatibility layers, factories, service classes, and framework-like internal
APIs.

## Working Style

- Read the relevant code before changing it.
- Preserve established naming and structure unless they cause a real problem.
- Keep related logic together until splitting it makes the code easier to follow.
- Prefer plain data and functions over traits and indirection.
- Prefer explicit control flow over clever expressions or hidden behavior.
- Do not add a dependency for something small that the standard library or existing dependencies handle clearly.
- Do not leave dead code, unused assets, placeholder abstractions, or commented-out implementations.
- Explain non-obvious tradeoffs in documentation, not obvious code behavior in comments.
- Ask one focused question when a requirement materially affects the design. Otherwise, make the smallest reasonable
  choice and proceed.

## Architecture

- `crates/hsm-core` owns the data model, harness providers, and the account registry. It has no terminal or CLI code.
- `crates/hsm` is the binary. It owns argument parsing, table output, and (later) the ratatui TUI. Keep command
  functions thin; logic that a front-end other than the terminal would need belongs in `hsm-core`.
- Each harness is a provider that turns the harness's private on-disk state into the normalized model. Keep
  harness-specific parsing inside its provider module.
- The JSON output (`hsm ls --json`, `hsm accounts --json`) is the public API for other front-ends: the macOS menu-bar
  app, shell plugins such as Noctalia, and scripts. Front-ends talk to hsm only through the CLI and this JSON.
- Do not add a daemon, socket server, or async runtime until a concrete feature needs one.

## JSON Contract

- The model types in `crates/hsm-core/src/model.rs` define the contract. `hsm schema` prints its JSON Schema.
- The schemas are checked in under `schema/`, and `crates/hsm-core/tests/schema.rs` fails when the contract changes.
  After an intended change, regenerate them with `UPDATE_SCHEMA=1 cargo test -p hsm-core --test schema`.
- Adding an optional field is not a breaking change. Removing or renaming a field, changing its type, or changing
  the meaning of a value is breaking and requires bumping `SCHEMA_VERSION`.
- Use camelCase field names and kebab-case enum values. Timestamps are RFC 3339 strings in UTC.
- Never write anything except the requested JSON to stdout when `--json` is set. Warnings go to stderr.

## Harness Data

- Harness stores (for Claude Code: `~/.claude/projects`, `sessions`, `jobs`, `~/.claude.json`) are undocumented
  internals that change between versions. Parse them leniently: ignore unknown fields, skip malformed lines, and treat
  missing directories as empty.
- hsm never writes to, moves, or deletes harness files except through an explicit, user-invoked action.
- Never read files that hold secrets, such as `sessions/*.key`. Deserialize only whitelisted fields from files that
  contain secrets, such as job `providerEnv`, so they cannot reach output by accident.
- hsm's own state lives under its config directory (`$HSM_CONFIG_DIR`, `$XDG_CONFIG_HOME/hsm`, or `~/.config/hsm`).
  Write it atomically.
- When a harness format is unclear, inspect real local data for structure (record types and keys), not content, and
  document what was learned in the provider's module documentation.

## Rust

- Prefer modules containing data types and free functions over object-oriented service layers.
- Use `thiserror` for errors in `hsm-core` and `anyhow` in the binary. Return useful errors without exposing secrets.
- Keep platform-specific behavior behind `cfg` attributes, and verify that macOS behavior is not broken by Linux
  workarounds (and the reverse).
- Keep `unsafe` to small, documented calls into `libc`, each with a `SAFETY` comment.
- Follow `rustfmt.toml` and keep Clippy clean.

## Tests

- Test providers end to end against synthetic config directories built in the test (see
  `crates/hsm-core/tests/claude_code.rs`).
- Never commit real transcripts, account data, or other files copied from a user's machine as fixtures.
- Add a regression test with every bug fix to parsing or attribution.

## Dependencies

- Prefer existing dependencies and platform APIs.
- Before adding a crate, check its maintenance, license, platform support, and effect on build time and binary size.
- Commit `Cargo.lock`.
- Keep harness-specific code replaceable, but do not build a plugin framework prematurely.

## Documentation

Update `README.md` when changing commands, behavior users rely on, what hsm reads, or development setup. Update
`docs/plan.md` when a roadmap step is finished or reordered, a decision changes, or a fact about a harness is verified
or disproved. Keep documentation factual and current; remove obsolete instructions instead of appending contradictory
notes.

## Verification

Run the checks relevant to the change. Before considering a change complete, run:

```sh
cargo fmt --check
cargo test
cargo clippy --all-targets --all-features -- -D warnings
```

For changes to discovery or output, also run `cargo run -- ls` and `cargo run -- ls --json` against real local data
with `HSM_CONFIG_DIR` pointed at a temporary directory, so development runs do not write to the real account registry.

Do not claim a check passed unless it was run. If a platform cannot be tested, state that clearly.

## Security And Git

- Never commit API keys, tokens, cookies, transcripts, account registries, or other user data without explicit
  approval.
- Keep generated build output out of Git.
- Do not revert unrelated worktree changes.
- Do not commit or push unless explicitly requested.
- Keep commits focused and describe behavior rather than implementation trivia.
- Write commit messages as Conventional Commits (`feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `chore:`), in the
  imperative, describing behavior.

## Feature Workflow

- Use `main` as the only long-lived branch.
- Never implement a new feature directly on `main`.
- Before starting feature work, create a branch from the latest `origin/main` named
  `feat/<short-kebab-case-description>`. Use `fix/<short-kebab-case-description>` for bug fixes.
- Keep the feature branch focused on that feature and its required documentation and tests.
- Once the feature is verified and the user deems it finished, commit and push when requested, then open a pull request
  targeting `main`. Rebase-merge it after the required checks pass and the user authorizes the merge.
- After merging, return to `main` and update it with `git pull --ff-only`, preserving unrelated local changes.
