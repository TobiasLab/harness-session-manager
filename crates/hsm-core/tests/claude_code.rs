//! End-to-end tests against a synthetic Claude Code config directory.

use std::path::Path;

use hsm_core::accounts::Registry;
use hsm_core::model::{Session, SessionState};
use hsm_core::provider::ClaudeCode;
use serde_json::json;

const A: &str = "aaaaaaaa-0000-0000-0000-000000000001";
const ORG_A: &str = "0a0a0a0a-0000-0000-0000-000000000001";
const B: &str = "bbbbbbbb-0000-0000-0000-000000000002";
const ORG_B: &str = "0b0b0b0b-0000-0000-0000-000000000002";

const S1: &str = "11111111-1111-1111-1111-111111111111";
const S2: &str = "22222222-2222-2222-2222-222222222222";
const S3: &str = "33333333-3333-3333-3333-333333333333";
const S4: &str = "44444444-4444-4444-4444-444444444444";

fn write(path: &Path, contents: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

fn jsonl(records: &[serde_json::Value]) -> String {
    records.iter().map(|r| r.to_string() + "\n").collect()
}

fn dead_pid() -> i32 {
    let mut child = std::process::Command::new("true").spawn().unwrap();
    let pid = child.id() as i32;
    child.wait().unwrap();
    pid
}

/// Builds a config dir with:
/// - S1: account A, main checkout, live and busy
/// - S2: account B, in a worktree, user-named, live but its process is dead
/// - S3: no owner record (older Claude Code)
/// - S4: background job only, no transcript yet
fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();

    write(
        &root.join(".claude.json"),
        &json!({"oauthAccount": {
            "accountUuid": A, "organizationUuid": ORG_A,
            "emailAddress": "a@example.com", "displayName": "A", "organizationName": "Org A"
        }})
        .to_string(),
    );

    let user = |ts: &str, cwd: &str| {
        json!({"type": "user", "timestamp": ts, "cwd": cwd, "gitBranch": "main",
               "message": {"role": "user", "content": "hello"}})
    };
    let proj = root.join("projects/-home-u-proj");
    let mut s1 = jsonl(&[
        json!({"type": "session-owner", "accountUuid": A, "organizationUuid": ORG_A}),
        user("2026-11-01T10:00:00.000Z", "/home/u/proj"),
        json!({"type": "user", "timestamp": "2026-11-01T10:01:00.000Z", "toolUseResult": {"x": 1},
               "message": {"content": [{"type": "tool_result"}]}}),
        json!({"type": "user", "isMeta": true, "timestamp": "2026-11-01T10:02:00.000Z"}),
        json!({"type": "user", "isSidechain": true, "timestamp": "2026-11-01T10:03:00.000Z"}),
        json!({"type": "ai-title", "aiTitle": "Old title"}),
        json!({"type": "ai-title", "aiTitle": "New title"}),
        json!({"type": "last-prompt", "lastPrompt": "fix it"}),
        json!({"type": "pr-link", "prNumber": 7, "prRepository": "u/proj", "prUrl": "https://example.com/7"}),
        json!({"type": "pr-link", "prNumber": 7, "prRepository": "u/proj", "prUrl": "https://example.com/7"}),
        user("2026-11-01T11:00:00.000Z", "/home/u/proj"),
    ]);
    s1.push_str("{this line is not json\n");
    write(&proj.join(format!("{S1}.jsonl")), &s1);
    write(
        &proj.join(S1).join("subagents/agent-x.jsonl"),
        &jsonl(&[user("2026-11-02T00:00:00Z", "/x")]),
    );

    write(
        &root.join(format!("projects/-home-u-proj--claude-worktrees-feat/{S2}.jsonl")),
        &jsonl(&[
            json!({"type": "session-owner", "accountUuid": B, "organizationUuid": ORG_B}),
            user("2026-11-03T09:00:00.000Z", "/home/u/proj"),
            json!({"type": "relocated", "relocatedCwd": "/home/u/proj/.claude/worktrees/feat"}),
            user("2026-11-03T09:30:00.000Z", "/home/u/proj/.claude/worktrees/feat/src"),
            json!({"type": "agent-name", "agentName": "My session"}),
            json!({"type": "ai-title", "aiTitle": "Generated"}),
        ]),
    );

    write(
        &proj.join(format!("{S3}.jsonl")),
        &jsonl(&[
            user("2026-10-01T09:00:00.000Z", "/home/u/proj"),
            json!({"type": "last-prompt", "lastPrompt": "old\nprompt"}),
        ]),
    );

    let me = std::process::id() as i32;
    write(
        &root.join(format!("sessions/{me}.json")),
        &json!({"pid": me, "sessionId": S1, "kind": "interactive", "status": "busy",
                "name": "11111111", "startedAt": 1795884895293_i64, "updatedAt": 1795885271707_i64})
        .to_string(),
    );
    write(&root.join(format!("sessions/{me}.deadbeef.key")), "not json, never read");
    let dead = dead_pid();
    write(
        &root.join(format!("sessions/{dead}.json")),
        &json!({"pid": dead, "sessionId": S2, "kind": "interactive", "status": "idle"}).to_string(),
    );

    write(
        &root.join("jobs/44444444/state.json"),
        &json!({"sessionId": S4, "state": "done", "name": "job one", "cwd": "/home/u/other",
                "createdAt": "2026-11-05T08:00:00Z", "updatedAt": "2026-11-05T09:00:00Z",
                "providerEnv": {"SECRET_TOKEN": "hunter2"}})
        .to_string(),
    );
    write(&root.join("jobs/empty/tmp/.keep"), "");

    dir
}

fn find<'a>(sessions: &'a [Session], id: &str) -> &'a Session {
    sessions.iter().find(|s| s.id == id).unwrap_or_else(|| panic!("session {id} missing"))
}

fn provider(root: &Path) -> ClaudeCode {
    ClaudeCode::new(root, root.join(".claude.json"))
}

#[test]
fn parses_transcripts() {
    let dir = fixture();
    let sessions = provider(dir.path()).discover().unwrap();
    assert_eq!(sessions.len(), 4, "subagent transcripts must be skipped");

    let s1 = find(&sessions, S1);
    assert_eq!(s1.title.as_deref(), Some("New title"));
    assert_eq!(s1.last_prompt.as_deref(), Some("fix it"));
    assert_eq!(s1.prompt_count, 2, "tool results, meta and sidechain records are not prompts");
    assert_eq!(s1.owner.as_ref().unwrap().key.account_uuid, A);
    assert_eq!(s1.project.as_deref(), Some("/home/u/proj"));
    assert_eq!(s1.worktree, None);
    assert_eq!(s1.git_branch.as_deref(), Some("main"));
    assert_eq!(s1.pull_requests.len(), 1, "duplicate PR links collapse");
    assert_eq!(s1.created_at.unwrap().to_string(), "2026-11-01T10:00:00Z");

    let s2 = find(&sessions, S2);
    assert_eq!(s2.title.as_deref(), Some("My session"), "user-assigned name beats AI title");
    assert_eq!(s2.cwd.as_deref(), Some("/home/u/proj/.claude/worktrees/feat/src"));
    assert_eq!(s2.project.as_deref(), Some("/home/u/proj"));
    assert_eq!(s2.worktree.as_deref(), Some("feat"));
    assert_eq!(s2.owner.as_ref().unwrap().key.account_uuid, B);

    let s3 = find(&sessions, S3);
    assert!(s3.owner.is_none());
    assert_eq!(s3.title.as_deref(), Some("old\nprompt"));
}

#[test]
fn merges_live_processes_and_jobs() {
    let dir = fixture();
    let sessions = provider(dir.path()).discover().unwrap();

    let s1 = find(&sessions, S1);
    assert_eq!(s1.state, SessionState::Busy);
    let live = s1.live.as_ref().unwrap();
    assert_eq!(live.kind.as_deref(), Some("interactive"));
    assert_eq!(s1.name, None, "a name that is just the ID prefix is ignored");

    let s2 = find(&sessions, S2);
    assert_eq!(s2.state, SessionState::Ended, "dead PIDs are not live");
    assert!(s2.live.is_none());

    let s4 = find(&sessions, S4);
    assert_eq!(s4.title.as_deref(), Some("job one"));
    assert_eq!(s4.job.as_ref().unwrap().state.as_deref(), Some("done"));
    assert_eq!(s4.project.as_deref(), Some("/home/u/other"));
    assert!(s4.is_substantive());
    assert!(s4.transcript_path.is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn reused_pid_is_not_live() {
    let dir = fixture();
    let me = std::process::id() as i32;
    write(
        &dir.path().join(format!("sessions/{me}.json")),
        &json!({"pid": me, "sessionId": S1, "status": "busy", "procStart": "1"}).to_string(),
    );
    let sessions = provider(dir.path()).discover().unwrap();
    assert_eq!(find(&sessions, S1).state, SessionState::Ended);
}

#[test]
fn attributes_sessions_to_accounts() {
    let dir = fixture();
    let claude = provider(dir.path());
    let registry_path = dir.path().join("hsm/accounts.json");
    let mut registry = Registry::load(&registry_path).unwrap();

    let collected = hsm_core::collect(&[&claude], &mut registry);
    assert!(collected.warnings.is_empty(), "{:?}", collected.warnings);
    let snap = &collected.snapshot;
    assert_eq!(snap.current_account.as_ref().unwrap().account_uuid, A);
    assert_eq!(snap.accounts.len(), 2, "logged-in account plus owner seen only in a transcript");
    assert_eq!(
        find(&snap.sessions, S1).owner.as_ref().unwrap().name.as_deref(),
        Some("a@example.com")
    );
    assert_eq!(
        find(&snap.sessions, S2).owner.as_ref().unwrap().name.as_deref(),
        Some("unknown bbbbbbbb")
    );
    assert_eq!(snap.sessions.first().unwrap().id, S1, "newest first");

    let json = serde_json::to_string(snap).unwrap();
    assert!(!json.contains("hunter2"), "job environment must never be emitted");

    // Label account B by UUID prefix; the label persists across loads.
    let mut registry = Registry::load(&registry_path).unwrap();
    let key = registry.find("bbbb").first().unwrap().key.clone();
    registry.set_label(&key, Some("work".into())).unwrap();
    registry.save().unwrap();

    let mut registry = Registry::load(&registry_path).unwrap();
    assert_eq!(registry.find("WORK").len(), 1, "labels match case-insensitively");
    assert_eq!(registry.find("a@example.com").len(), 1);
    let collected = hsm_core::collect(&[&claude], &mut registry);
    assert_eq!(
        find(&collected.snapshot.sessions, S2).owner.as_ref().unwrap().name.as_deref(),
        Some("work")
    );

    // Logging in as B later fills in B's profile but keeps the label.
    write(
        &dir.path().join(".claude.json"),
        &json!({"oauthAccount": {"accountUuid": B, "organizationUuid": ORG_B, "emailAddress": "b@example.com"}})
            .to_string(),
    );
    let collected = hsm_core::collect(&[&claude], &mut registry);
    let b = collected.snapshot.accounts.iter().find(|a| a.key.account_uuid == B).unwrap();
    assert_eq!(b.email.as_deref(), Some("b@example.com"));
    assert_eq!(b.label.as_deref(), Some("work"));
    assert!(b.first_seen.is_some());
}

#[test]
fn missing_config_dir_is_empty_not_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let claude = provider(&dir.path().join("nope"));
    assert!(claude.discover().unwrap().is_empty());
    assert!(claude.current_account().unwrap().is_none());
}

#[test]
fn invalid_utf8_line_does_not_end_the_scan() {
    let dir = tempfile::tempdir().unwrap();
    let mut bytes =
        jsonl(&[json!({"type": "user", "timestamp": "2026-11-01T10:00:00Z"})]).into_bytes();
    bytes.extend_from_slice(b"\xff\xfe torn write, not UTF-8 or JSON\n");
    bytes.extend_from_slice(
        jsonl(&[
            json!({"type": "session-owner", "accountUuid": A, "organizationUuid": ORG_A}),
            json!({"type": "ai-title", "aiTitle": "After the bad line"}),
            json!({"type": "user", "timestamp": "2026-11-01T11:00:00Z"}),
        ])
        .as_bytes(),
    );
    let path = dir.path().join(format!("projects/-p/{S1}.jsonl"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();

    let sessions = provider(dir.path()).discover().unwrap();
    let s = find(&sessions, S1);
    assert_eq!(s.title.as_deref(), Some("After the bad line"));
    assert!(s.owner.is_some());
    assert_eq!(s.prompt_count, 2);
}

#[test]
fn duplicate_transcripts_keep_the_most_recent() {
    let dir = tempfile::tempdir().unwrap();
    let record = |ts: &str, title: &str| {
        jsonl(&[
            json!({"type": "user", "timestamp": ts, "cwd": "/p"}),
            json!({"type": "ai-title", "aiTitle": title}),
        ])
    };
    write(
        &dir.path().join(format!("projects/-a/{S1}.jsonl")),
        &record("2026-11-02T00:00:00Z", "new"),
    );
    write(
        &dir.path().join(format!("projects/-b/{S1}.jsonl")),
        &record("2026-11-01T00:00:00Z", "old"),
    );

    for _ in 0..5 {
        let sessions = provider(dir.path()).discover().unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].title.as_deref(), Some("new"));
    }
}

#[test]
fn foreground_process_wins_over_background_worker() {
    let dir = tempfile::tempdir().unwrap();
    let me = std::process::id() as i32;
    let parent = std::os::unix::process::parent_id() as i32;
    write(
        &dir.path().join(format!("sessions/{me}.json")),
        &json!({"pid": me, "sessionId": S1, "kind": "bg", "status": "idle"}).to_string(),
    );
    write(
        &dir.path().join(format!("sessions/{parent}.json")),
        &json!({"pid": parent, "sessionId": S1, "kind": "interactive", "status": "busy"})
            .to_string(),
    );

    let sessions = provider(dir.path()).discover().unwrap();
    let s = find(&sessions, S1);
    assert_eq!(s.state, SessionState::Busy);
    assert_eq!(s.live.as_ref().unwrap().pid, parent);
}

/// A config dir with session S1 driven by a background job in `job_state`,
/// plus a live process with `live_status` when one is given.
fn job_session(job_state: &str, live_status: Option<&str>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write(
        &dir.path().join("jobs/11111111/state.json"),
        &json!({"sessionId": S1, "state": job_state, "detail": "Which database should I use?",
                "providerEnv": {"SECRET_TOKEN": "hunter2"}})
        .to_string(),
    );
    if let Some(status) = live_status {
        let me = std::process::id() as i32;
        write(
            &dir.path().join(format!("sessions/{me}.json")),
            &json!({"pid": me, "sessionId": S1, "kind": "bg", "status": status}).to_string(),
        );
    }
    dir
}

#[test]
fn blocked_job_needs_input_unless_its_process_is_busy() {
    let session = |job_state, live_status| {
        let dir = job_session(job_state, live_status);
        find(&provider(dir.path()).discover().unwrap(), S1).clone()
    };

    assert_eq!(session("blocked", Some("idle")).state, SessionState::NeedsInput);
    assert_eq!(
        session("blocked", Some("busy")).state,
        SessionState::Busy,
        "the job state lags the live status"
    );
    let exited = session("blocked", None);
    assert_eq!(exited.state, SessionState::NeedsInput, "still waits after the process exited");
    assert!(exited.live.is_none());
    assert_eq!(session("done", Some("idle")).state, SessionState::Idle);
    assert_eq!(session("done", None).state, SessionState::Ended);
}

#[test]
fn busy_worker_behind_an_idle_foreground_process_makes_the_session_busy() {
    let dir = job_session("blocked", Some("busy"));
    let parent = std::os::unix::process::parent_id() as i32;
    write(
        &dir.path().join(format!("sessions/{parent}.json")),
        &json!({"pid": parent, "sessionId": S1, "kind": "interactive", "status": "idle"})
            .to_string(),
    );

    let sessions = provider(dir.path()).discover().unwrap();
    let s = find(&sessions, S1);
    assert_eq!(s.live.as_ref().unwrap().pid, parent, "the foreground process is shown");
    assert_eq!(s.state, SessionState::Busy, "the worker is busy, so the job state lags");
}

#[test]
fn newest_job_describes_a_session_with_several_jobs() {
    let dir = tempfile::tempdir().unwrap();
    // Directory order must not matter, so each session gets its newer job
    // under the name that sorts first once and last once.
    for (session, older, newer) in [(S1, "aaaaaaaa", "zzzzzzzz"), (S2, "yyyyyyyy", "bbbbbbbb")] {
        write(
            &dir.path().join(format!("jobs/{older}/state.json")),
            &json!({"sessionId": session, "state": "blocked", "detail": "Old question?",
                    "cliVersion": "2.1.300", "updatedAt": "2026-11-05T09:00:00Z"})
            .to_string(),
        );
        write(
            &dir.path().join(format!("jobs/{newer}/state.json")),
            &json!({"sessionId": session, "state": "done", "detail": "Finished",
                    "cliVersion": "2.1.337", "updatedAt": "2026-11-06T09:00:00Z"})
            .to_string(),
        );
    }

    let sessions = provider(dir.path()).discover().unwrap();
    for (session, newer) in [(S1, "zzzzzzzz"), (S2, "bbbbbbbb")] {
        let s = find(&sessions, session);
        let job = s.job.as_ref().unwrap();
        assert_eq!(job.id, newer);
        assert_eq!(job.detail.as_deref(), Some("Finished"));
        assert_eq!(s.state, SessionState::Ended, "the old job's question was dealt with");
        assert_eq!(s.harness_version.as_deref(), Some("2.1.337"));
    }
}

#[test]
fn job_detail_is_exposed_but_not_its_environment() {
    let dir = job_session("blocked", None);
    let sessions = provider(dir.path()).discover().unwrap();
    let job = find(&sessions, S1).job.as_ref().unwrap();
    assert_eq!(job.detail.as_deref(), Some("Which database should I use?"));

    let json = serde_json::to_string(&sessions).unwrap();
    assert!(!json.contains("SECRET_TOKEN") && !json.contains("hunter2"));
}

#[test]
fn harness_version_prefers_transcript_then_live_process_then_job() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let me = std::process::id() as i32;
    let parent = std::os::unix::process::parent_id() as i32;

    // S1: the last record with a version wins over the live process; a
    // record whose `version` is not a string is still read.
    write(
        &root.join(format!("projects/-p/{S1}.jsonl")),
        &jsonl(&[
            json!({"type": "user", "timestamp": "2026-11-01T10:00:00Z", "version": "2.1.330"}),
            json!({"type": "assistant", "timestamp": "2026-11-01T10:01:00Z", "version": "2.1.337"}),
            json!({"type": "ai-title", "aiTitle": "Versioned", "version": 3}),
            json!({"type": "last-prompt", "lastPrompt": "hi"}),
        ]),
    );
    write(
        &root.join(format!("sessions/{me}.json")),
        &json!({"pid": me, "sessionId": S1, "status": "idle", "version": "2.1.400"}).to_string(),
    );
    // S2: a transcript without versions falls back to the live process.
    write(
        &root.join(format!("projects/-p/{S2}.jsonl")),
        &jsonl(&[json!({"type": "user", "timestamp": "2026-11-01T10:00:00Z"})]),
    );
    write(
        &root.join(format!("sessions/{parent}.json")),
        &json!({"pid": parent, "sessionId": S2, "status": "idle", "version": "2.1.401"})
            .to_string(),
    );
    write(
        &root.join("jobs/22222222/state.json"),
        &json!({"sessionId": S2, "state": "working", "cliVersion": "2.1.300"}).to_string(),
    );
    // S3: only a job.
    write(
        &root.join("jobs/33333333/state.json"),
        &json!({"sessionId": S3, "state": "done", "cliVersion": "2.1.301"}).to_string(),
    );

    let sessions = provider(root).discover().unwrap();
    let s1 = find(&sessions, S1);
    assert_eq!(s1.harness_version.as_deref(), Some("2.1.337"));
    assert_eq!(s1.title.as_deref(), Some("Versioned"));
    assert_eq!(find(&sessions, S2).harness_version.as_deref(), Some("2.1.401"));
    assert_eq!(find(&sessions, S3).harness_version.as_deref(), Some("2.1.301"));
}

#[test]
fn old_top_level_subagent_files_are_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let rec = jsonl(&[json!({"type": "user", "timestamp": "2026-11-01T00:00:00Z"})]);
    write(&dir.path().join(format!("projects/-p/{S1}.jsonl")), &rec);
    write(&dir.path().join("projects/-p/agent-1234abcd.jsonl"), &rec);
    let sessions = provider(dir.path()).discover().unwrap();
    assert_eq!(sessions.len(), 1);
}
