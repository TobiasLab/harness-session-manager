# hsm: harness session manager

One place to see and manage your AI coding harness sessions across projects,
worktrees, background jobs and accounts. Claude Code is supported first.

`hsm` is a CLI (and soon a TUI). Its JSON output is a stable, versioned
contract, so other front-ends (a macOS menu-bar app, a Noctalia shell plugin,
scripts) can build on it.

## Install

```sh
cargo install --locked --git https://github.com/TobiasLab/harness-session-manager hsm
```

Rerun the same command to update. It needs Rust 1.89 or newer. When `git` is
installed at build time, `hsm --version` also shows the commit that was checked
out, e.g. `hsm 0.1.0 (438af26)`.

## Usage

```sh
hsm ls                      # sessions, newest first (also the default command)
hsm ls --live               # only sessions with a running process
hsm ls --account work       # by account label, email or UUID prefix
hsm ls --account none       # older sessions without an owner record
hsm ls --project shakatu    # project path contains text
hsm ls --all                # include sessions with no prompts
hsm ls --json               # machine-readable; see `hsm schema`

hsm accounts                # accounts hsm knows about, with session counts
hsm account label <account> work
hsm account unlabel <account>
```

`--claude-dir DIR` (or `$CLAUDE_CONFIG_DIR`) points at a different Claude Code
config directory.

The `STATE` column of `hsm ls` shows:

| State | Meaning |
|---|---|
| `busy` | a running process is working |
| `needs input` | a background job asked a question and waits for your answer, even if its process has exited |
| `idle` | a running process waits for the next prompt |
| `live` | a running process reports some other status |
| `done`, `working` | no running process; the last state of the session's background job |
| `-` | no running process and no background job |

A ` bg` suffix marks a background session: one driven by a background job or a
background process. In `--json`, `state` holds `busy`, `needs-input`, `idle`,
`running` or `ended`, and `job.detail` holds the job's one-line status, such as
the question it waits on.

## How accounts are attributed

Claude Code writes a `session-owner` record (account and organization UUID)
into every recent transcript, but only remembers the profile (email, name) of
the account logged in right now. Each time hsm runs, it records the logged-in
account in its registry at `~/.config/hsm/accounts.json` (override with
`$HSM_CONFIG_DIR` or `$XDG_CONFIG_HOME`). Once you have run hsm while logged in
to each account, sessions from every account show readable names. Until then,
an unseen account shows as `unknown <uuid>`, and you can name it with
`hsm account label`.

## What hsm reads

All of these are undocumented Claude Code internals, parsed leniently:

| Path under `~/.claude` | Used for |
|---|---|
| `projects/<encoded-cwd>/<id>.jsonl` | transcripts: title, cwd, branch, owner, prompts, PRs, Claude Code version |
| `sessions/<pid>.json` | live processes and their status (`*.key` files hold secrets and are never read) |
| `jobs/<id>/state.json` | background jobs: state and one-line status (only whitelisted fields; never `providerEnv`) |
| `~/.claude.json` | the account currently logged in |

hsm never writes to Claude Code's files.

## Layout

```
crates/hsm-core   model (JSON contract), account registry, providers
crates/hsm        the `hsm` binary
schema/           JSON Schemas of the `--json` output, kept current by a test
docs/plan.md      roadmap, decisions, and the facts they rest on
```

## Development

```sh
cargo fmt --check
cargo test
cargo clippy --all-targets --all-features -- -D warnings
cargo run -- ls
```

`rust-toolchain.toml` pins the toolchain used for development; rustup installs
it on first use.

## License

AGPL-3.0-only. See [`LICENSE`](LICENSE).
