//! Account registry behavior: persistence, merging, recovery and labels.

use hsm_core::accounts::{LabelError, Registry};
use hsm_core::model::{Account, AccountKey};
use jiff::Timestamp;

fn key(n: u8) -> AccountKey {
    AccountKey {
        account_uuid: format!("{n:08x}-0000-0000-0000-000000000000"),
        organization_uuid: format!("{n:08x}-1111-1111-1111-111111111111"),
    }
}

fn login(n: u8, email: &str) -> Account {
    let mut account = Account::unknown(key(n));
    account.email = Some(email.into());
    account
}

fn at(s: &str) -> Timestamp {
    s.parse().unwrap()
}

#[test]
fn concurrent_processes_merge_instead_of_overwriting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("accounts.json");
    let mut seed = Registry::load(&path).unwrap();
    seed.observe_login(&login(1, "a@example.com"), at("2026-11-01T00:00:00Z"));
    seed.ensure_known(&key(2));
    seed.save().unwrap();

    // Two processes load the same state, then each changes something.
    let mut poller = Registry::load(&path).unwrap();
    let mut labeler = Registry::load(&path).unwrap();
    labeler.set_label(&key(2), Some("work".into())).unwrap();
    labeler.save().unwrap();
    poller.observe_login(&login(1, "a@example.com"), at("2026-11-02T00:00:00Z"));
    poller.save().unwrap();

    let merged = Registry::load(&path).unwrap();
    assert_eq!(merged.get(&key(2)).unwrap().label.as_deref(), Some("work"), "label survives");
    assert_eq!(merged.get(&key(1)).unwrap().last_seen, Some(at("2026-11-02T00:00:00Z")));
    assert_eq!(poller.get(&key(2)).unwrap().label.as_deref(), Some("work"), "saver sees merge");
}

#[test]
fn recent_logins_are_not_rewritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("accounts.json");
    let mut registry = Registry::load(&path).unwrap();
    registry.observe_login(&login(1, "a@example.com"), at("2026-11-01T00:00:00Z"));
    registry.save().unwrap();
    std::fs::remove_file(&path).unwrap();

    registry.observe_login(&login(1, "a@example.com"), at("2026-11-01T00:01:00Z"));
    registry.save().unwrap();
    assert!(!path.exists(), "a login seen a minute ago is not written again");

    registry.observe_login(&login(1, "new@example.com"), at("2026-11-01T00:01:00Z"));
    registry.save().unwrap();
    assert!(path.exists(), "a changed profile is written immediately");
}

#[test]
fn registry_file_version_is_independent_of_the_output_contract() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("accounts.json");
    let mut registry = Registry::load(&path).unwrap();
    registry.ensure_known(&key(1));
    registry.save().unwrap();

    let file: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(file["schemaVersion"], 1);
}

#[test]
fn corrupt_registry_is_moved_aside() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("accounts.json");
    std::fs::write(&path, "{ truncated").unwrap();

    assert!(Registry::load(&path).is_err());
    let (mut registry, warning) = Registry::load_or_recover(&path);
    assert!(warning.unwrap().contains("moved it to"));
    assert!(registry.accounts().is_empty());
    let backups: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".corrupt-"))
        .collect();
    assert_eq!(backups.len(), 1, "the broken file is kept for manual recovery");

    registry.observe_login(&login(1, "a@example.com"), Timestamp::now());
    registry.save().unwrap();
    assert_eq!(Registry::load(&path).unwrap().accounts().len(), 1);
}

#[test]
fn labels_are_validated() {
    let dir = tempfile::tempdir().unwrap();
    let mut registry = Registry::load(dir.path().join("accounts.json")).unwrap();
    registry.ensure_known(&key(1));
    registry.ensure_known(&key(2));

    assert!(matches!(registry.set_label(&key(1), Some("  ".into())), Err(LabelError::Empty)));
    assert!(matches!(registry.set_label(&key(1), Some("None".into())), Err(LabelError::Reserved)));
    assert!(matches!(
        registry.set_label(&key(3), Some("x".into())),
        Err(LabelError::UnknownAccount)
    ));

    registry.set_label(&key(1), Some(" work ".into())).unwrap();
    assert_eq!(registry.get(&key(1)).unwrap().label.as_deref(), Some("work"), "trimmed");
    assert!(matches!(
        registry.set_label(&key(2), Some("WORK".into())),
        Err(LabelError::Taken { .. })
    ));
    registry.set_label(&key(1), Some("work".into())).unwrap();
    registry.set_label(&key(1), None).unwrap();
    registry.set_label(&key(2), Some("work".into())).unwrap();
}
