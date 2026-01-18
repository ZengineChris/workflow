mod cli;
mod config;
mod error;
mod session;
mod sync;
mod taskwarrior;
mod worktree;

use clap::Parser;
use cli::{Cli, Commands, ConfigAction, SyncSource};
use error::Result;

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("Error: {}", e);
        std::process::exit(1);
    }
}

async fn run() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Sync { source } => {
            let config = config::load_config()?;
            match source {
                SyncSource::GitHub => sync::sync_github(&config).await?,
                SyncSource::Azure => sync::sync_azure(&config).await?,
                SyncSource::All => sync::sync_all(&config).await?,
            }
        }
        Commands::Link { task_filter } => {
            worktree::link_task(&task_filter).await?;
        }
        Commands::Start { task_filter } => {
            let worktree_path = worktree::link_task(&task_filter).await?;
            session::start_session(&task_filter, &worktree_path)?;
        }
        Commands::Switch { task_filter } => {
            session::switch_to_session(&task_filter)?;
        }
        Commands::Push { task_filter } => {
            let config = config::load_config()?;
            sync::push_changes(&config, task_filter.as_deref()).await?;
        }
        Commands::Status => {
            sync::show_status().await?;
        }
        Commands::Config { action } => match action {
            ConfigAction::Init => {
                let path = config::init_config()?;
                println!("Created configuration at: {}", path.display());
                println!("Edit the file to configure your sources.");
            }
            ConfigAction::Show => {
                let config = config::load_config()?;
                println!("{}", toml::to_string_pretty(&config)?);
            }
            ConfigAction::Edit => {
                let path = config::get_config_file_path()?;
                let editor = std::env::var("EDITOR").unwrap_or_else(|_| "vi".to_string());
                std::process::Command::new(&editor)
                    .arg(&path)
                    .status()?;
            }
        },
    }

    Ok(())
}
