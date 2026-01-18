use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "wf")]
#[command(about = "Workflow CLI - Sync Azure DevOps and GitHub into Taskwarrior")]
#[command(version)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Sync tasks from remote sources
    Sync {
        /// Source to sync: github, azure, or all
        #[arg(default_value = "all")]
        source: SyncSource,
    },

    /// Link a task to a git worktree via tm
    Link {
        /// Task filter (remote_id or taskwarrior filter)
        task_filter: String,
    },

    /// Link task to worktree and create tmux session
    Start {
        /// Task filter (remote_id or taskwarrior filter)
        task_filter: String,
    },

    /// Switch to an existing task's tmux session
    Switch {
        /// Task filter (remote_id or taskwarrior filter)
        task_filter: String,
    },

    /// Push local task changes to remote sources
    Push {
        /// Optional task filter; if omitted, pushes all modified tasks
        task_filter: Option<String>,
    },

    /// Show sync status
    Status,

    /// Configuration management
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
}

#[derive(Subcommand)]
pub enum ConfigAction {
    /// Initialize configuration file
    Init,

    /// Show current configuration
    Show,

    /// Edit configuration file
    Edit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncSource {
    GitHub,
    Azure,
    All,
}

impl std::str::FromStr for SyncSource {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "github" | "gh" => Ok(SyncSource::GitHub),
            "azure" | "ado" => Ok(SyncSource::Azure),
            "all" => Ok(SyncSource::All),
            _ => Err(format!("Invalid source: {}. Use github, azure, or all", s)),
        }
    }
}
