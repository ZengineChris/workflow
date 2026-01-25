use clap::{Parser, Subcommand};
use std::path::PathBuf;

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

    /// Link a task to a git worktree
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

    /// Show issue/PR body and comments
    Show {
        /// Task filter (remote_id, taskwarrior filter, or omit for current session)
        task_filter: Option<String>,

        /// Show only the body, not comments
        #[arg(long)]
        body_only: bool,

        /// Show only comments, not body
        #[arg(long)]
        comments_only: bool,

        /// Fetch fresh content from remote (bypass cache)
        #[arg(long, short)]
        refresh: bool,
    },

    /// Edit issue/PR body in $EDITOR
    Edit {
        /// Task filter (remote_id, taskwarrior filter, or omit for current session)
        task_filter: Option<String>,

        /// Push changes immediately after saving
        #[arg(long)]
        push: bool,
    },

    /// Add a comment to an issue/PR
    Comment {
        /// Task filter (remote_id, taskwarrior filter, or omit for current session)
        task_filter: Option<String>,

        /// Comment text (if omitted, opens $EDITOR)
        #[arg(short, long)]
        message: Option<String>,
    },

    /// Git worktree management
    Worktree {
        #[command(subcommand)]
        action: WorktreeAction,
    },

    /// Finish a task: rebase, squash commits, and create conventional commit
    Finish {
        /// Task filter (remote_id, taskwarrior filter, or omit for current session)
        task_filter: Option<String>,

        /// Commit type for conventional commit
        #[arg(short = 't', long, value_enum)]
        commit_type: Option<CommitType>,

        /// Scope for conventional commit (e.g., "auth", "api")
        #[arg(short, long)]
        scope: Option<String>,

        /// Skip AI message generation
        #[arg(long)]
        no_ai: bool,

        /// Show what would happen without making changes
        #[arg(long)]
        dry_run: bool,

        /// Base branch to rebase onto
        #[arg(long, default_value = "main")]
        base: String,

        /// Clean up worktree and tmux session after finishing
        #[arg(long)]
        cleanup: bool,
    },

    /// Clean up a task's worktree and tmux session
    Cleanup {
        /// Task filter (remote_id, taskwarrior filter, or omit for current session)
        task_filter: Option<String>,

        /// Force cleanup even if worktree has uncommitted changes
        #[arg(short, long)]
        force: bool,

        /// Also mark the Taskwarrior task as completed
        #[arg(long)]
        complete_task: bool,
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

#[derive(Subcommand)]
pub enum WorktreeAction {
    /// Create a new worktree for a task
    Add {
        /// pm project name
        project: String,

        /// Path to main repository (e.g., ~/projects/myapp/main)
        main_repo_path: PathBuf,

        /// Task level (feature, fix, chore, etc.)
        #[arg(short, long, value_enum)]
        level: Level,

        /// Task ID/reference (e.g., JIRA-123, GitHub issue number)
        #[arg(short, long)]
        id: String,

        /// Task name (will be converted to snake_case for paths, kebab-case for branches)
        #[arg(short, long)]
        name: String,

        /// Existing remote branch to checkout (for PRs with existing branches)
        #[arg(long)]
        branch: Option<String>,

        /// Base branch to create worktree from (e.g., "main", "master")
        #[arg(long)]
        base: Option<String>,
    },

    /// List worktrees (from Taskwarrior tasks with worktree_path)
    List {
        /// Filter by pm project name
        #[arg(short, long)]
        project: Option<String>,

        /// Output format
        #[arg(short, long, value_enum, default_value = "table")]
        format: OutputFormat,
    },

    /// Remove a worktree and optionally complete the task
    Remove {
        /// Task filter (remote_id or taskwarrior filter)
        task_filter: String,

        /// Force removal even if worktree has uncommitted changes
        #[arg(short, long)]
        force: bool,

        /// Also mark the Taskwarrior task as completed
        #[arg(long)]
        complete_task: bool,
    },
}

#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum Level {
    Feature,
    Fix,
    Chore,
    Docs,
    Refactor,
    Test,
    Perf,
    Style,
    Ci,
}

/// Conventional commit type
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum CommitType {
    Feat,
    Fix,
    Chore,
    Docs,
    Refactor,
    Test,
    Perf,
    Style,
    Ci,
}

impl CommitType {
    pub fn as_str(&self) -> &'static str {
        match self {
            CommitType::Feat => "feat",
            CommitType::Fix => "fix",
            CommitType::Chore => "chore",
            CommitType::Docs => "docs",
            CommitType::Refactor => "refactor",
            CommitType::Test => "test",
            CommitType::Perf => "perf",
            CommitType::Style => "style",
            CommitType::Ci => "ci",
        }
    }
}

impl Level {
    pub fn as_str(&self) -> &'static str {
        match self {
            Level::Feature => "feature",
            Level::Fix => "fix",
            Level::Chore => "chore",
            Level::Docs => "docs",
            Level::Refactor => "refactor",
            Level::Test => "test",
            Level::Perf => "perf",
            Level::Style => "style",
            Level::Ci => "ci",
        }
    }
}

#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum OutputFormat {
    /// Table format with columns
    Table,
    /// Simple list format
    Simple,
    /// JSON format for scripting
    Json,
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
