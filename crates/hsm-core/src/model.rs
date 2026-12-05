//! Normalized, harness-independent data model.
//!
//! These types are the public JSON contract consumed by front-ends (TUI,
//! macOS menu-bar app, shell plugins). Bump [`SCHEMA_VERSION`] on any
//! breaking change to their serialized shape.

use jiff::Timestamp;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Version of the JSON output contract. One version covers every `--json`
/// output, so it also moves for an output whose own shape did not change.
pub const SCHEMA_VERSION: u32 = 2;

/// Which AI harness a session belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Harness {
    ClaudeCode,
}

/// Identifies an account login: the same user in two organizations counts as
/// two accounts, because that is how logging in and out presents them.
#[derive(
    Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub struct AccountKey {
    pub account_uuid: String,
    pub organization_uuid: String,
}

impl AccountKey {
    /// Short, stable identifier for display when nothing better is known.
    pub fn short(&self) -> &str {
        self.account_uuid.get(..8).unwrap_or(&self.account_uuid)
    }
}

/// An account hsm knows about, learned from logins it observed or from
/// session ownership records.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    #[serde(flatten)]
    pub key: AccountKey,
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub organization_name: Option<String>,
    /// User-assigned label, e.g. "Work". Takes precedence for display.
    pub label: Option<String>,
    /// When hsm first saw this account logged in.
    #[schemars(with = "Option<String>")]
    pub first_seen: Option<Timestamp>,
    /// When hsm last saw this account logged in.
    #[schemars(with = "Option<String>")]
    pub last_seen: Option<Timestamp>,
}

impl Account {
    pub fn unknown(key: AccountKey) -> Self {
        Self {
            key,
            email: None,
            display_name: None,
            organization_name: None,
            label: None,
            first_seen: None,
            last_seen: None,
        }
    }

    /// Best human-readable name: label, then email, then display name,
    /// then a short UUID.
    pub fn name(&self) -> String {
        self.label
            .clone()
            .or_else(|| self.email.clone())
            .or_else(|| self.display_name.clone())
            .unwrap_or_else(|| format!("unknown {}", self.key.short()))
    }
}

/// The account that owns a session, with its display name resolved from
/// the account registry for convenience.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Owner {
    #[serde(flatten)]
    pub key: AccountKey,
    pub name: Option<String>,
}

/// Coarse activity state, suitable for icons and filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SessionState {
    /// A live process is working.
    Busy,
    /// The session has asked the user something and waits for the answer.
    /// Reported by background jobs, whether or not their process is still
    /// running.
    NeedsInput,
    /// A live process is waiting for the next prompt.
    Idle,
    /// A live process exists but reports some other status.
    Running,
    /// No live process, and nothing is waiting on the user.
    Ended,
}

/// A running harness process attached to a session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LiveProcess {
    pub pid: i32,
    /// Harness-specific kind, e.g. "interactive" or "bg".
    pub kind: Option<String>,
    /// Raw harness status, e.g. "busy" or "idle".
    pub status: Option<String>,
    pub entrypoint: Option<String>,
    pub name: Option<String>,
    #[schemars(with = "Option<String>")]
    pub started_at: Option<Timestamp>,
}

/// A background job that drives a session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    /// Raw job state, e.g. "working", "blocked" or "done".
    pub state: Option<String>,
    /// One-line status: the current activity while working, the question
    /// while blocked, the headline of the result when done.
    pub detail: Option<String>,
    pub name: Option<String>,
    #[schemars(with = "Option<String>")]
    pub created_at: Option<Timestamp>,
    #[schemars(with = "Option<String>")]
    pub updated_at: Option<Timestamp>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PullRequest {
    pub number: Option<u64>,
    pub repository: Option<String>,
    pub url: Option<String>,
}

/// One harness session, merged from every store that knows about it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub harness: Harness,
    /// Version of the harness that last wrote to the session, e.g. "2.1.337".
    pub harness_version: Option<String>,
    /// Best display title: user-assigned name, then AI title, then last prompt.
    pub title: Option<String>,
    /// User-assigned session name.
    pub name: Option<String>,
    /// Title generated by the harness.
    pub ai_title: Option<String>,
    pub last_prompt: Option<String>,
    /// Working directory the session currently lives in.
    pub cwd: Option<String>,
    /// Project root, with worktrees collapsed onto their parent repository.
    pub project: Option<String>,
    /// Worktree name when the session runs inside a harness-managed worktree.
    pub worktree: Option<String>,
    pub git_branch: Option<String>,
    #[schemars(with = "Option<String>")]
    pub created_at: Option<Timestamp>,
    #[schemars(with = "Option<String>")]
    pub updated_at: Option<Timestamp>,
    /// Number of prompts a human typed (excludes tool results and meta records).
    pub prompt_count: u32,
    pub owner: Option<Owner>,
    pub state: SessionState,
    pub live: Option<LiveProcess>,
    pub job: Option<Job>,
    pub pull_requests: Vec<PullRequest>,
    /// Set when this session was continued in another session.
    pub continued_in: Option<String>,
    pub transcript_path: Option<String>,
    /// The harness config directory this session was found in.
    pub config_dir: String,
}

impl Session {
    pub fn new(id: String, harness: Harness, config_dir: String) -> Self {
        Self {
            id,
            harness,
            harness_version: None,
            title: None,
            name: None,
            ai_title: None,
            last_prompt: None,
            cwd: None,
            project: None,
            worktree: None,
            git_branch: None,
            created_at: None,
            updated_at: None,
            prompt_count: 0,
            owner: None,
            state: SessionState::Ended,
            live: None,
            job: None,
            pull_requests: Vec::new(),
            continued_in: None,
            transcript_path: None,
            config_dir,
        }
    }

    /// Whether the session has anything worth showing by default. Background
    /// processes with no job and no prompts (idle spare workers) are not.
    pub fn is_substantive(&self) -> bool {
        let live_foreground = self.live.as_ref().is_some_and(|l| l.kind.as_deref() != Some("bg"));
        self.prompt_count > 0 || self.job.is_some() || live_foreground
    }
}

/// Output of `hsm ls --json`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub schema_version: u32,
    #[schemars(with = "String")]
    pub generated_at: Timestamp,
    pub host: Option<String>,
    /// The account currently logged in, if any.
    pub current_account: Option<AccountKey>,
    pub accounts: Vec<Account>,
    pub sessions: Vec<Session>,
}

/// Output of `hsm accounts --json`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccountsOutput {
    pub schema_version: u32,
    pub current_account: Option<AccountKey>,
    pub accounts: Vec<Account>,
}
