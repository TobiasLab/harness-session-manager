//! Fails when the JSON contract changes, so every change is reviewed.
//!
//! The checked-in schemas under `schema/` are the same output as `hsm schema ls` and
//! `hsm schema accounts`. Regenerate them with `UPDATE_SCHEMA=1 cargo test -p hsm-core --test schema`.

use std::path::PathBuf;

use hsm_core::model::{AccountsOutput, SCHEMA_VERSION, Snapshot};
use schemars::{Schema, schema_for};

fn check(file: &str, schema: Schema) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schema").join(file);
    if std::env::var("UPDATE_SCHEMA").as_deref() == Ok("1") {
        let text = serde_json::to_string_pretty(&schema).unwrap() + "\n";
        std::fs::write(&path, text).unwrap();
        return;
    }

    let text = std::fs::read_to_string(&path).unwrap_or_else(|err| {
        panic!("cannot read {}: {err}; regenerate it with UPDATE_SCHEMA=1", path.display())
    });
    let checked_in: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(
        *schema.as_value() == checked_in,
        "the JSON contract changed: schema/{file} does not match the model types.\n\
         Regenerate it with: UPDATE_SCHEMA=1 cargo test -p hsm-core --test schema\n\
         Adding an optional field is not breaking. Removing or renaming a field, changing its type, or \
         changing the meaning of a value is breaking and requires bumping SCHEMA_VERSION \
         (currently {SCHEMA_VERSION}) in crates/hsm-core/src/model.rs."
    );
}

#[test]
fn ls_schema_matches_checked_in_file() {
    check("ls.schema.json", schema_for!(Snapshot));
}

#[test]
fn accounts_schema_matches_checked_in_file() {
    check("accounts.schema.json", schema_for!(AccountsOutput));
}
