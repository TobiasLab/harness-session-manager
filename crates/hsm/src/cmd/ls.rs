use std::collections::HashSet;

use anyhow::Result;
use hsm_core::accounts::UNOWNED_SELECTOR;
use hsm_core::model::{AccountKey, Session, SessionState};

use crate::App;
use crate::table;

#[derive(clap::Args, Default)]
pub struct Args {
    /// Print JSON (see `hsm schema`) instead of a table
    #[arg(long)]
    json: bool,
    /// Include sessions without any prompts
    #[arg(long, short)]
    all: bool,
    /// Only sessions with a live process
    #[arg(long)]
    live: bool,
    /// Only sessions owned by this account (label, email, UUID prefix, or "none")
    #[arg(long, value_name = "ACCOUNT")]
    account: Option<String>,
    /// Only sessions whose project path contains this text
    #[arg(long, value_name = "TEXT")]
    project: Option<String>,
    /// Show at most this many sessions
    #[arg(long, short = 'n')]
    limit: Option<usize>,
}

enum OwnerFilter {
    Unowned,
    Keys(HashSet<AccountKey>),
}

pub fn run(app: &mut App, args: Args) -> Result<()> {
    let mut collected = app.collect();
    let owner_filter = match args.account.as_deref() {
        None => None,
        Some(sel) if sel.eq_ignore_ascii_case(UNOWNED_SELECTOR) => Some(OwnerFilter::Unowned),
        Some(sel) => {
            let account = super::resolve_account(&app.registry, sel)?;
            Some(OwnerFilter::Keys(HashSet::from([account.key.clone()])))
        }
    };

    let snapshot = &mut collected.snapshot;
    snapshot.sessions.retain(|s| {
        (args.all || s.is_substantive())
            && (!args.live || s.live.is_some())
            && args
                .project
                .as_deref()
                .is_none_or(|p| s.project.as_deref().is_some_and(|sp| sp.contains(p)))
            && match &owner_filter {
                None => true,
                Some(OwnerFilter::Unowned) => s.owner.is_none(),
                Some(OwnerFilter::Keys(keys)) => {
                    s.owner.as_ref().is_some_and(|o| keys.contains(&o.key))
                }
            }
    });
    if let Some(limit) = args.limit {
        snapshot.sessions.truncate(limit);
    }

    if args.json {
        println!("{}", serde_json::to_string_pretty(snapshot)?);
        return Ok(());
    }

    if snapshot.sessions.is_empty() {
        eprintln!("No sessions found.");
        return Ok(());
    }
    let mark_current = snapshot.accounts.len() > 1;
    let rows: Vec<Vec<String>> = snapshot
        .sessions
        .iter()
        .map(|s| {
            vec![
                state_label(s),
                table::ago(s.updated_at, snapshot.generated_at),
                account_label(s, snapshot.current_account.as_ref(), mark_current),
                project_label(s),
                s.git_branch.clone().unwrap_or_default(),
                s.id.chars().take(8).collect(),
                s.title.clone().unwrap_or_default(),
            ]
        })
        .collect();
    print!(
        "{}",
        table::render(
            &["STATE", "UPDATED", "ACCOUNT", "PROJECT", "BRANCH", "ID", "TITLE"],
            &rows,
            table::terminal_width(),
        )
    );
    if mark_current {
        println!("\n* = account currently logged in");
    }
    Ok(())
}

fn state_label(s: &Session) -> String {
    let job_state = s.job.as_ref().and_then(|j| j.state.as_deref());
    let state = match s.state {
        SessionState::Busy => "busy",
        SessionState::NeedsInput => "needs input",
        SessionState::Idle => "idle",
        SessionState::Running => "live",
        SessionState::Ended => job_state.unwrap_or("-"),
    };
    let background =
        s.job.is_some() || s.live.as_ref().is_some_and(|l| l.kind.as_deref() == Some("bg"));
    if background { format!("{state} bg") } else { state.to_owned() }
}

fn account_label(s: &Session, current: Option<&AccountKey>, mark_current: bool) -> String {
    match &s.owner {
        None => "-".into(),
        Some(owner) => {
            let name = owner.name.clone().unwrap_or_else(|| owner.key.short().to_owned());
            if mark_current && current == Some(&owner.key) { format!("{name} *") } else { name }
        }
    }
}

fn project_label(s: &Session) -> String {
    let name = s
        .project
        .as_deref()
        .map(|p| p.rsplit('/').find(|c| !c.is_empty()).unwrap_or(p).to_owned())
        .unwrap_or_else(|| "?".into());
    match &s.worktree {
        Some(wt) => format!("{name}/{wt}"),
        None => name,
    }
}
