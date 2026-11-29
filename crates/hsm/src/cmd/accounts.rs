use std::collections::HashMap;

use anyhow::Result;
use hsm_core::model::{AccountsOutput, SCHEMA_VERSION};

use crate::App;
use crate::table;

pub fn list(app: &mut App, json: bool) -> Result<()> {
    let collected = app.collect();
    let snapshot = collected.snapshot;

    if json {
        let out = AccountsOutput {
            schema_version: SCHEMA_VERSION,
            current_account: snapshot.current_account,
            accounts: snapshot.accounts,
        };
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }

    let mut counts = HashMap::new();
    let mut unowned = 0;
    for s in snapshot.sessions.iter().filter(|s| s.is_substantive()) {
        match &s.owner {
            Some(o) => *counts.entry(o.key.clone()).or_insert(0) += 1,
            None => unowned += 1,
        }
    }

    let rows: Vec<Vec<String>> = snapshot
        .accounts
        .iter()
        .map(|a| {
            let current = snapshot.current_account.as_ref() == Some(&a.key);
            vec![
                if current { "*".into() } else { String::new() },
                a.label.clone().unwrap_or_default(),
                a.email.clone().unwrap_or_else(|| "(never seen logged in)".into()),
                counts.get(&a.key).copied().unwrap_or(0).to_string(),
                table::ago(a.last_seen, snapshot.generated_at),
                a.key.short().to_owned(),
                a.organization_name.clone().unwrap_or_default(),
            ]
        })
        .collect();
    if rows.is_empty() {
        eprintln!("No accounts known yet. Log in to Claude Code, then run hsm again.");
    } else {
        print!(
            "{}",
            table::render(
                &["", "LABEL", "EMAIL", "SESSIONS", "LAST SEEN", "ID", "ORGANIZATION"],
                &rows,
                table::terminal_width(),
            )
        );
    }
    if unowned > 0 {
        println!("\n{unowned} older session(s) have no owner record (`hsm ls --account none`).");
    }
    Ok(())
}

pub fn set_label(app: &mut App, selector: &str, label: Option<String>) -> Result<()> {
    // Collect first so accounts seen only in transcripts can be labeled.
    app.collect();
    let account = super::resolve_account(&app.registry, selector)?;
    let key = account.key.clone();
    let before = account.name();
    app.registry.set_label(&key, label)?;
    app.registry.save()?;
    match app.registry.get(&key).and_then(|a| a.label.as_deref()) {
        Some(l) => println!("Labeled {before} as '{l}'."),
        None => println!("Removed label from {before}."),
    }
    Ok(())
}
