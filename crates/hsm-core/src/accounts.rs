//! hsm's own account registry.
//!
//! Harnesses only remember the account that is logged in right now, and
//! session transcripts only record opaque account UUIDs. The registry
//! remembers every account hsm has seen logged in, so sessions owned by an
//! account that is currently logged out still get a readable name.
//!
//! Several hsm processes may run at once (a menu-bar app polling while the
//! user runs commands). Each process records the changes it makes, and
//! [`Registry::save`] re-reads the file under a lock and replays only those
//! changes, so concurrent updates are merged instead of overwritten.

use std::fs::File;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::model::{Account, AccountKey};

/// Selector reserved by `hsm ls --account` for sessions without an owner.
pub const UNOWNED_SELECTOR: &str = "none";

/// A login seen this recently is not written again, so frequent polling does
/// not rewrite the file on every run.
const LOGIN_REFRESH_SECONDS: i64 = 300;

/// Version of the registry file format, independent of the JSON output
/// contract's `SCHEMA_VERSION`.
const REGISTRY_VERSION: u32 = 1;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegistryFile {
    schema_version: u32,
    accounts: Vec<Account>,
}

#[derive(Debug, Clone)]
enum Change {
    Login(Account, Timestamp),
    Known(AccountKey),
    Label(AccountKey, Option<String>),
}

#[derive(Debug)]
pub struct Registry {
    path: PathBuf,
    accounts: Vec<Account>,
    pending: Vec<Change>,
}

#[derive(Debug, thiserror::Error)]
pub enum LabelError {
    #[error("labels cannot be empty")]
    Empty,
    #[error("'{UNOWNED_SELECTOR}' is reserved for sessions without an owner")]
    Reserved,
    #[error("'{label}' is already the label of {other}")]
    Taken { label: String, other: String },
    #[error("unknown account")]
    UnknownAccount,
}

/// Directory for hsm's own state: `$HSM_CONFIG_DIR`, else
/// `$XDG_CONFIG_HOME/hsm`, else `~/.config/hsm` (on macOS too, like most CLIs).
/// Empty values, and a relative `$XDG_CONFIG_HOME` (per the XDG spec), are
/// ignored.
pub fn config_dir() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(dir) = var("HSM_CONFIG_DIR") {
        return Some(dir);
    }
    if let Some(xdg) = var("XDG_CONFIG_HOME").filter(|p| p.is_absolute()) {
        return Some(xdg.join("hsm"));
    }
    dirs::home_dir().map(|h| h.join(".config").join("hsm"))
}

impl Registry {
    pub fn default_path() -> Option<PathBuf> {
        config_dir().map(|d| d.join("accounts.json"))
    }

    /// Loads the registry, starting empty if the file does not exist yet.
    pub fn load(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        let accounts = read_accounts(&path)?;
        Ok(Self { path, accounts, pending: Vec::new() })
    }

    /// Like [`Registry::load`], but never fails: an unreadable registry is
    /// ignored, and a corrupt one is moved aside so the next save starts
    /// fresh. Returns a warning describing what happened.
    pub fn load_or_recover(path: impl Into<PathBuf>) -> (Self, Option<String>) {
        let path = path.into();
        match read_accounts(&path) {
            Ok(accounts) => (Self { path, accounts, pending: Vec::new() }, None),
            Err(e) => {
                let mut warning = format!("{e}; continuing without saved accounts");
                if matches!(e, Error::Json { .. }) {
                    let backup = path
                        .with_extension(format!("json.corrupt-{}", Timestamp::now().as_second()));
                    if std::fs::rename(&path, &backup).is_ok() {
                        warning = format!("{e}; moved it to {}", backup.display());
                    }
                }
                (Self { path, accounts: Vec::new(), pending: Vec::new() }, Some(warning))
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn accounts(&self) -> &[Account] {
        &self.accounts
    }

    pub fn get(&self, key: &AccountKey) -> Option<&Account> {
        self.accounts.iter().find(|a| &a.key == key)
    }

    /// Records that `seen` is logged in right now, refreshing its profile.
    pub fn observe_login(&mut self, seen: &Account, now: Timestamp) {
        if let Some(existing) = self.get(&seen.key) {
            let differs = |new: &Option<String>, old: &Option<String>| new.is_some() && new != old;
            let profile_changed = differs(&seen.email, &existing.email)
                || differs(&seen.display_name, &existing.display_name)
                || differs(&seen.organization_name, &existing.organization_name);
            let recently_seen = existing
                .last_seen
                .is_some_and(|t| now.as_second() - t.as_second() < LOGIN_REFRESH_SECONDS);
            if !profile_changed && recently_seen {
                return;
            }
        }
        self.record(Change::Login(seen.clone(), now));
    }

    /// Makes sure an account seen only as a session owner is listed, so the
    /// user can label it.
    pub fn ensure_known(&mut self, key: &AccountKey) {
        if self.get(key).is_none() {
            self.record(Change::Known(key.clone()));
        }
    }

    /// Finds accounts matching a selector: a label or email (case-insensitive),
    /// or a prefix of the account or organization UUID.
    pub fn find(&self, selector: &str) -> Vec<&Account> {
        let sel = selector.to_lowercase();
        let eq = |v: &Option<String>| v.as_deref().is_some_and(|v| v.to_lowercase() == sel);
        let exact: Vec<_> = self.accounts.iter().filter(|a| eq(&a.label) || eq(&a.email)).collect();
        if !exact.is_empty() {
            return exact;
        }
        self.accounts
            .iter()
            .filter(|a| {
                a.key.account_uuid.starts_with(&sel) || a.key.organization_uuid.starts_with(&sel)
            })
            .collect()
    }

    /// Sets or clears an account's label. Labels must be non-empty, unique
    /// (case-insensitively), and not the reserved selector `none`.
    pub fn set_label(
        &mut self,
        key: &AccountKey,
        label: Option<String>,
    ) -> std::result::Result<(), LabelError> {
        if self.get(key).is_none() {
            return Err(LabelError::UnknownAccount);
        }
        let label = match label.map(|l| l.trim().to_owned()) {
            None => None,
            Some(l) if l.is_empty() => return Err(LabelError::Empty),
            Some(l) if l.eq_ignore_ascii_case(UNOWNED_SELECTOR) => {
                return Err(LabelError::Reserved);
            }
            Some(l) => {
                let taken = self.accounts.iter().find(|a| {
                    &a.key != key && a.label.as_deref().is_some_and(|o| o.eq_ignore_ascii_case(&l))
                });
                if let Some(other) = taken {
                    let other = other.email.clone().unwrap_or_else(|| other.key.short().to_owned());
                    return Err(LabelError::Taken { label: l, other });
                }
                Some(l)
            }
        };
        self.record(Change::Label(key.clone(), label));
        Ok(())
    }

    /// Writes pending changes: under a lock, re-reads the file, replays this
    /// process's changes onto it, and replaces it atomically.
    pub fn save(&mut self) -> Result<()> {
        if self.pending.is_empty() {
            return Ok(());
        }
        let io = |path: &Path| {
            let path = path.to_owned();
            move |source| Error::Io { path, source }
        };
        if let Some(parent) = self.path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(io(parent))?;
        }
        let lock_path = self.path.with_extension("lock");
        let lock = File::create(&lock_path).map_err(io(&lock_path))?;
        lock.lock().map_err(io(&lock_path))?;

        // If the file on disk is unreadable, keep what this process has.
        let mut accounts = read_accounts(&self.path).unwrap_or_else(|_| self.accounts.clone());
        for change in &self.pending {
            apply(&mut accounts, change);
        }
        let file = RegistryFile { schema_version: REGISTRY_VERSION, accounts };
        let json = serde_json::to_vec_pretty(&file).expect("registry serializes");
        let tmp = self.path.with_extension(format!("json.{}.tmp", std::process::id()));
        std::fs::write(&tmp, json).map_err(io(&tmp))?;
        std::fs::rename(&tmp, &self.path).map_err(io(&self.path))?;

        self.accounts = file.accounts;
        self.pending.clear();
        Ok(())
    }

    fn record(&mut self, change: Change) {
        apply(&mut self.accounts, &change);
        self.pending.push(change);
    }
}

fn read_accounts(path: &Path) -> Result<Vec<Account>> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice::<RegistryFile>(&bytes)
            .map(|f| f.accounts)
            .map_err(|source| Error::Json { path: path.to_owned(), source }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(source) => Err(Error::Io { path: path.to_owned(), source }),
    }
}

fn apply(accounts: &mut Vec<Account>, change: &Change) {
    let index = |key: &AccountKey| accounts.iter().position(|a| &a.key == key);
    match change {
        Change::Login(seen, now) => match index(&seen.key) {
            Some(i) => {
                let existing = &mut accounts[i];
                if seen.email.is_some() {
                    existing.email.clone_from(&seen.email);
                }
                if seen.display_name.is_some() {
                    existing.display_name.clone_from(&seen.display_name);
                }
                if seen.organization_name.is_some() {
                    existing.organization_name.clone_from(&seen.organization_name);
                }
                existing.first_seen.get_or_insert(*now);
                existing.last_seen = Some(existing.last_seen.map_or(*now, |t| t.max(*now)));
            }
            None => {
                let mut account = seen.clone();
                account.label = None;
                account.first_seen = Some(*now);
                account.last_seen = Some(*now);
                accounts.push(account);
            }
        },
        Change::Known(key) => {
            if index(key).is_none() {
                accounts.push(Account::unknown(key.clone()));
            }
        }
        Change::Label(key, label) => {
            if let Some(i) = index(key) {
                accounts[i].label.clone_from(label);
            }
        }
    }
}
