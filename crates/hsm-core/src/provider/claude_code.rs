//! Claude Code provider.
//!
//! Reads Claude Code's on-disk stores (all undocumented, so parsing is
//! deliberately lenient: unknown fields are ignored and malformed lines are
//! skipped):
//!
//! - `projects/<encoded-cwd>/<session-id>.jsonl`: transcripts. Most records
//!   (`user`, `assistant`, `system`, `attachment`, `api-request`) carry the
//!   `version` of Claude Code that wrote them, and one transcript can span
//!   several. hsm takes the last string `version` of any record type.
//! - `sessions/<pid>.json`: live processes, with `status` (`busy` or `idle`)
//!   and `version` (the `.key` files beside them hold secrets and are never
//!   read)
//! - `jobs/<job-id>/state.json`: background jobs. `state` is `working`,
//!   `blocked` (waiting for the user) or `done`. Claude Code derives it from
//!   the session's last assistant message, so it lags the live process's
//!   `status`; `detail` is a one-line status to match. `updatedAt` also
//!   changes without a state change, so it does not date the state.
//! - `.claude.json` (global config): the account currently logged in

use std::cmp::Reverse;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use rayon::prelude::*;
use serde::Deserialize;

use crate::error::{Error, Result};
use crate::model::{
    Account, AccountKey, Harness, Job, LiveProcess, Owner, PullRequest, Session, SessionState,
};

const WORKTREE_MARKER: &str = "/.claude/worktrees/";

#[derive(Debug, Clone)]
pub struct ClaudeCode {
    /// Usually `~/.claude`, or `$CLAUDE_CONFIG_DIR`.
    pub config_dir: PathBuf,
    /// Usually `~/.claude.json`, or `$CLAUDE_CONFIG_DIR/.claude.json`.
    pub global_config: PathBuf,
}

impl ClaudeCode {
    pub fn new(config_dir: impl Into<PathBuf>, global_config: impl Into<PathBuf>) -> Self {
        Self { config_dir: config_dir.into(), global_config: global_config.into() }
    }

    /// Locates Claude Code's config: an explicit directory, else
    /// `$CLAUDE_CONFIG_DIR`, else the defaults under the home directory.
    pub fn locate(explicit: Option<PathBuf>) -> Result<Self> {
        let dir = explicit
            .or_else(|| std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from))
            .filter(|d| !d.as_os_str().is_empty());
        match dir {
            Some(dir) => {
                let global = dir.join(".claude.json");
                Ok(Self::new(dir, global))
            }
            None => {
                let home = dirs::home_dir().ok_or(Error::NoHome)?;
                Ok(Self::new(home.join(".claude"), home.join(".claude.json")))
            }
        }
    }

    /// The account currently logged in, from the global config.
    pub fn current_account(&self) -> Result<Option<Account>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Global {
            oauth_account: Option<OAuthAccount>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct OAuthAccount {
            account_uuid: Option<String>,
            organization_uuid: Option<String>,
            email_address: Option<String>,
            display_name: Option<String>,
            organization_name: Option<String>,
        }

        let bytes = match std::fs::read(&self.global_config) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(source) => return Err(Error::Io { path: self.global_config.clone(), source }),
        };
        let global: Global = serde_json::from_slice(&bytes)
            .map_err(|source| Error::Json { path: self.global_config.clone(), source })?;
        Ok(global.oauth_account.and_then(|a| {
            let mut account = Account::unknown(AccountKey {
                account_uuid: a.account_uuid?,
                organization_uuid: a.organization_uuid?,
            });
            account.email = a.email_address;
            account.display_name = a.display_name;
            account.organization_name = a.organization_name;
            Some(account)
        }))
    }

    /// Discovers every session across transcripts, live processes and jobs.
    pub fn discover(&self) -> Result<Vec<Session>> {
        let config_dir = self.config_dir.display().to_string();
        let parsed: Vec<Session> = self
            .transcript_paths()
            .par_iter()
            .filter_map(|path| parse_transcript(path, &config_dir))
            .collect();
        // The same session ID can have transcripts in more than one project
        // directory; keep the most recently active one.
        let mut sessions: HashMap<String, Session> = HashMap::new();
        for s in parsed {
            match sessions.entry(s.id.clone()) {
                Entry::Occupied(mut e) => {
                    let key =
                        |s: &Session| (s.updated_at, s.prompt_count, s.transcript_path.clone());
                    if key(&s) > key(e.get()) {
                        e.insert(s);
                    }
                }
                Entry::Vacant(e) => {
                    e.insert(s);
                }
            }
        }

        // Several processes can share a session; use the most relevant one:
        // foreground before background, then busy before idle.
        let mut live = self.live_processes();
        live.sort_by_key(|(id, l)| (id.clone(), Reverse(live_rank(&l.process)), l.process.pid));
        // A session is busy when any of its processes is, not only the one
        // shown: an idle foreground client can be attached to a busy worker.
        let busy: HashSet<String> = live
            .iter()
            .filter(|(_, l)| l.process.status.as_deref() == Some("busy"))
            .map(|(id, _)| id.clone())
            .collect();
        for (session_id, live) in live {
            let session = sessions.entry(session_id.clone()).or_insert_with(|| {
                Session::new(session_id, Harness::ClaudeCode, config_dir.clone())
            });
            if session.live.is_some() {
                continue;
            }
            if session.cwd.is_none() {
                set_cwd(session, live.cwd);
            }
            if session.name.is_none() {
                // Unnamed sessions report their job ID as the name; skip that.
                session.name =
                    live.process.name.clone().filter(|n| !session.id.starts_with(n.as_str()));
            }
            session.updated_at = session.updated_at.max(live.updated_at);
            session.created_at = session.created_at.or(live.process.started_at);
            session.harness_version = session.harness_version.take().or(live.version);
            session.live = Some(live.process);
        }

        // Several jobs can point at one session; the most recently updated
        // one describes it.
        let mut jobs = self.jobs();
        jobs.sort_by_key(|(_, j)| Reverse((j.job.updated_at, j.job.id.clone())));
        for (session_id, job) in jobs {
            let session = sessions.entry(session_id.clone()).or_insert_with(|| {
                Session::new(session_id, Harness::ClaudeCode, config_dir.clone())
            });
            if session.job.is_some() {
                continue;
            }
            if session.cwd.is_none() {
                set_cwd(session, job.cwd);
            }
            if session.name.is_none() {
                session.name = job.job.name.clone();
            }
            session.updated_at = session.updated_at.max(job.job.updated_at);
            session.created_at = session.created_at.or(job.job.created_at);
            session.harness_version = session.harness_version.take().or(job.cli_version);
            session.job = Some(job.job);
        }

        let mut sessions: Vec<Session> = sessions.into_values().collect();
        for s in &mut sessions {
            s.title =
                s.name.clone().or_else(|| s.ai_title.clone()).or_else(|| s.last_prompt.clone());
            s.state = session_state(busy.contains(&s.id), s.live.as_ref(), s.job.as_ref());
        }
        Ok(sessions)
    }

    /// Top-level `*.jsonl` files in each project directory. Subagent
    /// transcripts (per-session `subagents/` directories, and top-level
    /// `agent-*.jsonl` files in older versions) and `memory/` are skipped.
    fn transcript_paths(&self) -> Vec<PathBuf> {
        let Ok(projects) = std::fs::read_dir(self.config_dir.join("projects")) else {
            return Vec::new();
        };
        projects
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|e| std::fs::read_dir(e.path()).ok())
            .flat_map(|files| files.flatten())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|ext| ext == "jsonl") && p.is_file())
            .filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("agent-")))
            .collect()
    }

    fn live_processes(&self) -> Vec<(String, LiveEntry)> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Raw {
            pid: i32,
            session_id: Option<String>,
            cwd: Option<String>,
            kind: Option<String>,
            status: Option<String>,
            entrypoint: Option<String>,
            name: Option<String>,
            version: Option<String>,
            proc_start: Option<String>,
            started_at: Option<serde_json::Value>,
            updated_at: Option<serde_json::Value>,
        }

        read_json_files(&self.config_dir.join("sessions"))
            .filter_map(|(_, bytes)| serde_json::from_slice::<Raw>(&bytes).ok())
            .filter(|r| pid_alive(r.pid, r.proc_start.as_deref()))
            .filter_map(|r| {
                let entry = LiveEntry {
                    cwd: r.cwd,
                    version: r.version,
                    updated_at: r.updated_at.as_ref().and_then(parse_time_value),
                    process: LiveProcess {
                        pid: r.pid,
                        kind: r.kind,
                        status: r.status,
                        entrypoint: r.entrypoint,
                        name: r.name,
                        started_at: r.started_at.as_ref().and_then(parse_time_value),
                    },
                };
                Some((r.session_id?, entry))
            })
            .collect()
    }

    fn jobs(&self) -> Vec<(String, JobEntry)> {
        // Only whitelisted fields are read: `providerEnv` and others may hold
        // secrets and must never reach hsm's output.
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Raw {
            session_id: Option<String>,
            state: Option<String>,
            detail: Option<String>,
            name: Option<String>,
            cwd: Option<String>,
            cli_version: Option<String>,
            created_at: Option<serde_json::Value>,
            updated_at: Option<serde_json::Value>,
        }

        let Ok(dirs) = std::fs::read_dir(self.config_dir.join("jobs")) else {
            return Vec::new();
        };
        dirs.flatten()
            .filter_map(|dir| {
                let id = dir.file_name().to_string_lossy().into_owned();
                let bytes = std::fs::read(dir.path().join("state.json")).ok()?;
                let raw: Raw = serde_json::from_slice(&bytes).ok()?;
                let job = Job {
                    id,
                    state: raw.state,
                    detail: raw.detail,
                    name: raw.name,
                    created_at: raw.created_at.as_ref().and_then(parse_time_value),
                    updated_at: raw.updated_at.as_ref().and_then(parse_time_value),
                };
                let entry = JobEntry { cwd: raw.cwd, cli_version: raw.cli_version, job };
                Some((raw.session_id?, entry))
            })
            .collect()
    }
}

struct LiveEntry {
    cwd: Option<String>,
    version: Option<String>,
    updated_at: Option<Timestamp>,
    process: LiveProcess,
}

fn live_rank(p: &LiveProcess) -> u8 {
    let foreground = p.kind.as_deref() != Some("bg");
    let busy = p.status.as_deref() == Some("busy");
    u8::from(foreground) * 2 + u8::from(busy)
}

struct JobEntry {
    cwd: Option<String>,
    cli_version: Option<String>,
    job: Job,
}

/// A busy process wins over a blocked job because the job state lags: after
/// the user answers, the job stays `blocked` until Claude Code reclassifies
/// it from the next assistant message, which was seen to take minutes. A
/// blocked job whose process has exited still waits on the user.
fn session_state(busy: bool, live: Option<&LiveProcess>, job: Option<&Job>) -> SessionState {
    let status = live.map(|l| l.status.as_deref());
    let job_state = job.and_then(|j| j.state.as_deref());
    match (status, job_state) {
        _ if busy => SessionState::Busy,
        (_, Some("blocked")) => SessionState::NeedsInput,
        (Some(Some("idle")), _) => SessionState::Idle,
        (Some(_), _) => SessionState::Running,
        (None, _) => SessionState::Ended,
    }
}

/// The transcript fields hsm cares about. Everything else, including large
/// message bodies, is skipped by serde without being materialized.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(rename = "type")]
    ty: Option<String>,
    timestamp: Option<String>,
    /// Read as any value so that a record type using `version` for something
    /// other than a string cannot make the whole record unreadable.
    version: Option<serde_json::Value>,
    cwd: Option<String>,
    git_branch: Option<String>,
    ai_title: Option<String>,
    agent_name: Option<String>,
    last_prompt: Option<String>,
    account_uuid: Option<String>,
    organization_uuid: Option<String>,
    relocated_cwd: Option<String>,
    continued_in_session_id: Option<String>,
    pr_number: Option<serde_json::Value>,
    pr_repository: Option<String>,
    pr_url: Option<String>,
    #[serde(default)]
    is_sidechain: bool,
    #[serde(default)]
    is_meta: bool,
    #[serde(default)]
    is_compact_summary: bool,
    tool_use_result: Option<serde::de::IgnoredAny>,
}

/// Parses one transcript. Returns `None` if the file cannot be opened.
pub(crate) fn parse_transcript(path: &Path, config_dir: &str) -> Option<Session> {
    let file = File::open(path).ok()?;
    let file_id = path.file_stem()?.to_string_lossy().into_owned();
    let mut s = Session::new(file_id, Harness::ClaudeCode, config_dir.to_owned());
    s.transcript_path = Some(path.display().to_string());

    let mut cwd = None;
    // Split on raw bytes so a line that is not valid UTF-8 is skipped like
    // any other malformed line instead of ending the scan.
    for line in BufReader::new(file).split(b'\n') {
        let Ok(line) = line else { break };
        let Ok(r) = serde_json::from_slice::<Record>(&line) else { continue };

        if let Some(ts) = r.timestamp.as_deref().and_then(|t| t.parse::<Timestamp>().ok()) {
            s.created_at = Some(s.created_at.map_or(ts, |c| c.min(ts)));
            s.updated_at = Some(s.updated_at.map_or(ts, |u| u.max(ts)));
        }
        if let Some(serde_json::Value::String(v)) = r.version {
            s.harness_version = Some(v);
        }
        if r.is_sidechain {
            continue;
        }
        if let Some(c) = r.cwd.or(r.relocated_cwd) {
            cwd = Some(c);
        }
        if let Some(b) = r.git_branch.filter(|b| !b.is_empty()) {
            s.git_branch = Some(b);
        }
        match r.ty.as_deref() {
            Some("ai-title") => s.ai_title = r.ai_title.or(s.ai_title.take()),
            Some("agent-name") => s.name = r.agent_name.or(s.name.take()),
            Some("last-prompt") => s.last_prompt = r.last_prompt.or(s.last_prompt.take()),
            Some("continued-in") => s.continued_in = r.continued_in_session_id,
            Some("session-owner") if s.owner.is_none() => {
                if let (Some(account_uuid), Some(organization_uuid)) =
                    (r.account_uuid, r.organization_uuid)
                {
                    s.owner = Some(Owner {
                        key: AccountKey { account_uuid, organization_uuid },
                        name: None,
                    });
                }
            }
            Some("pr-link") => {
                let pr = PullRequest {
                    number: r.pr_number.as_ref().and_then(|v| {
                        v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                    }),
                    repository: r.pr_repository,
                    url: r.pr_url,
                };
                if !s.pull_requests.contains(&pr) {
                    s.pull_requests.push(pr);
                }
            }
            Some("user") if !r.is_meta && !r.is_compact_summary && r.tool_use_result.is_none() => {
                s.prompt_count += 1;
            }
            _ => {}
        }
    }
    set_cwd(&mut s, cwd);
    if s.updated_at.is_none() {
        s.updated_at = std::fs::metadata(path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| Timestamp::try_from(t).ok());
    }
    Some(s)
}

/// Sets the working directory and derives project root and worktree name.
fn set_cwd(s: &mut Session, cwd: Option<String>) {
    let Some(cwd) = cwd else { return };
    match cwd.split_once(WORKTREE_MARKER) {
        Some((root, rest)) => {
            s.project = Some(root.to_owned());
            s.worktree = rest.split('/').next().filter(|w| !w.is_empty()).map(str::to_owned);
        }
        None => {
            s.project = Some(cwd.clone());
            s.worktree = None;
        }
    }
    s.cwd = Some(cwd);
}

fn read_json_files(dir: &Path) -> impl Iterator<Item = (PathBuf, Vec<u8>)> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "json"))
        .filter_map(|p| std::fs::read(&p).ok().map(|b| (p, b)))
}

/// Timestamps appear both as ISO strings and as epoch milliseconds.
fn parse_time_value(v: &serde_json::Value) -> Option<Timestamp> {
    match v {
        serde_json::Value::String(s) => s.parse().ok(),
        serde_json::Value::Number(n) => Timestamp::from_millisecond(n.as_i64()?).ok(),
        _ => None,
    }
}

/// Whether `pid` is alive and, where checkable, still the same process
/// (guards against PID reuse by comparing the kernel start time).
fn pid_alive(pid: i32, proc_start: Option<&str>) -> bool {
    if pid <= 0 {
        return false;
    }
    // SAFETY: signal 0 performs only an existence and permission check.
    let rc = unsafe { libc::kill(pid, 0) };
    let alive = rc == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
    if !alive {
        return false;
    }
    #[cfg(target_os = "linux")]
    if let (Some(expected), Some(actual)) = (proc_start, linux_start_time(pid)) {
        return expected == actual;
    }
    let _ = proc_start;
    true
}

/// Field 22 (`starttime`) of `/proc/<pid>/stat`.
#[cfg(target_os = "linux")]
fn linux_start_time(pid: i32) -> Option<String> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let after_comm = &stat[stat.rfind(')')? + 1..];
    after_comm.split_whitespace().nth(19).map(str::to_owned)
}
