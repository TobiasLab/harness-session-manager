pub mod accounts;
pub mod ls;

use anyhow::{Result, bail};
use hsm_core::accounts::Registry;
use hsm_core::model::Account;

/// Resolves a selector to exactly one account.
pub fn resolve_account<'r>(registry: &'r Registry, selector: &str) -> Result<&'r Account> {
    match registry.find(selector).as_slice() {
        [one] => Ok(one),
        [] => bail!("no known account matches '{selector}' (see `hsm accounts`)"),
        many => {
            let names: Vec<_> = many.iter().map(|a| a.name()).collect();
            bail!("'{selector}' matches several accounts: {}", names.join(", "))
        }
    }
}
