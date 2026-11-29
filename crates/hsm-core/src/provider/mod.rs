//! Harness providers: each one turns a harness's private on-disk state into
//! the normalized [`crate::model`] types.

pub mod claude_code;

use crate::error::Result;
use crate::model::{Account, Harness, Session};

pub use claude_code::ClaudeCode;

pub trait Provider: Send + Sync {
    fn harness(&self) -> Harness;
    /// The account currently logged in to this harness, if any.
    fn current_account(&self) -> Result<Option<Account>>;
    /// Every session this harness knows about.
    fn discover(&self) -> Result<Vec<Session>>;
}

impl Provider for ClaudeCode {
    fn harness(&self) -> Harness {
        Harness::ClaudeCode
    }

    fn current_account(&self) -> Result<Option<Account>> {
        ClaudeCode::current_account(self)
    }

    fn discover(&self) -> Result<Vec<Session>> {
        ClaudeCode::discover(self)
    }
}
