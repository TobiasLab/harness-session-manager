//! Core library for hsm, a session manager for AI coding harnesses.

pub mod accounts;
pub mod error;
pub mod model;
pub mod provider;

use jiff::Timestamp;

use accounts::Registry;
use model::{SCHEMA_VERSION, Snapshot};
use provider::Provider;

pub use error::{Error, Result};

/// A snapshot plus non-fatal problems hit while building it.
pub struct Collected {
    pub snapshot: Snapshot,
    pub warnings: Vec<String>,
}

/// Gathers sessions from every provider and attributes them to accounts.
///
/// Side effect: the logged-in account and any newly seen session owners are
/// recorded in `registry` (and saved), which is how hsm learns the names of
/// accounts that are later logged out.
pub fn collect(providers: &[&dyn Provider], registry: &mut Registry) -> Collected {
    let now = Timestamp::now();
    let mut warnings = Vec::new();
    let mut current_account = None;
    let mut sessions = Vec::new();

    for provider in providers {
        match provider.current_account() {
            Ok(Some(account)) => {
                registry.observe_login(&account, now);
                current_account.get_or_insert(account.key);
            }
            Ok(None) => {}
            Err(e) => warnings.push(format!("reading current account: {e}")),
        }
        match provider.discover() {
            Ok(found) => sessions.extend(found),
            Err(e) => warnings.push(format!("discovering sessions: {e}")),
        }
    }

    for owner in sessions.iter().filter_map(|s| s.owner.as_ref()) {
        registry.ensure_known(&owner.key);
    }
    for owner in sessions.iter_mut().filter_map(|s| s.owner.as_mut()) {
        owner.name = registry.get(&owner.key).map(|a| a.name());
    }
    sessions.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then_with(|| a.id.cmp(&b.id)));

    if let Err(e) = registry.save() {
        warnings.push(format!("saving account registry: {e}"));
    }

    Collected {
        snapshot: Snapshot {
            schema_version: SCHEMA_VERSION,
            generated_at: now,
            host: hostname(),
            current_account,
            accounts: registry.accounts().to_vec(),
            sessions,
        },
        warnings,
    }
}

pub fn hostname() -> Option<String> {
    let mut buf = [0u8; 256];
    // SAFETY: buf is valid for buf.len() bytes; gethostname NUL-terminates
    // on success when the name fits.
    let rc = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) };
    if rc != 0 {
        return None;
    }
    let len = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    Some(String::from_utf8_lossy(&buf[..len]).into_owned())
}
