mod cmd;
mod table;

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};

use hsm_core::Collected;
use hsm_core::accounts::Registry;
use hsm_core::provider::ClaudeCode;

#[derive(Parser)]
#[command(
    name = "hsm",
    version = env!("HSM_VERSION"),
    about = "Session manager for AI coding harnesses"
)]
struct Cli {
    /// Claude Code config directory [default: $CLAUDE_CONFIG_DIR or ~/.claude]
    #[arg(long, global = true, value_name = "DIR")]
    claude_dir: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// List sessions (the default command)
    Ls(cmd::ls::Args),
    /// List known accounts
    Accounts {
        /// Print JSON instead of a table
        #[arg(long)]
        json: bool,
    },
    /// Manage known accounts
    Account {
        #[command(subcommand)]
        command: AccountCommand,
    },
    /// Print the JSON Schema of hsm's JSON output
    Schema {
        #[arg(value_enum, default_value_t = SchemaKind::Ls)]
        kind: SchemaKind,
    },
}

#[derive(Subcommand)]
enum AccountCommand {
    /// Give an account a short label, e.g. "work"
    Label {
        /// Label, email, or account/organization UUID prefix
        account: String,
        label: String,
    },
    /// Remove an account's label
    Unlabel {
        /// Label, email, or account/organization UUID prefix
        account: String,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum SchemaKind {
    Ls,
    Accounts,
}

/// Shared setup for commands that read sessions.
pub struct App {
    claude: ClaudeCode,
    registry: Registry,
}

impl App {
    fn new(claude_dir: Option<PathBuf>) -> Result<Self> {
        let claude = ClaudeCode::locate(claude_dir)?;
        let path = Registry::default_path().context("could not determine hsm config directory")?;
        let (registry, warning) = Registry::load_or_recover(path);
        if let Some(warning) = warning {
            eprintln!("hsm: warning: account registry: {warning}");
        }
        Ok(Self { claude, registry })
    }

    pub fn collect(&mut self) -> Collected {
        let collected = hsm_core::collect(&[&self.claude], &mut self.registry);
        for warning in &collected.warnings {
            eprintln!("hsm: warning: {warning}");
        }
        collected
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let command = cli.command.unwrap_or(Command::Ls(cmd::ls::Args::default()));
    match command {
        Command::Schema { kind } => {
            let schema = match kind {
                SchemaKind::Ls => schemars::schema_for!(hsm_core::model::Snapshot),
                SchemaKind::Accounts => schemars::schema_for!(hsm_core::model::AccountsOutput),
            };
            println!("{}", serde_json::to_string_pretty(&schema)?);
            Ok(())
        }
        Command::Ls(args) => cmd::ls::run(&mut App::new(cli.claude_dir)?, args),
        Command::Accounts { json } => cmd::accounts::list(&mut App::new(cli.claude_dir)?, json),
        Command::Account { command } => {
            let mut ctx = App::new(cli.claude_dir)?;
            match command {
                AccountCommand::Label { account, label } => {
                    cmd::accounts::set_label(&mut ctx, &account, Some(label))
                }
                AccountCommand::Unlabel { account } => {
                    cmd::accounts::set_label(&mut ctx, &account, None)
                }
            }
        }
    }
}
