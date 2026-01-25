use std::path::PathBuf;
use thiserror::Error;

pub type Result<T> = std::result::Result<T, WfError>;

#[derive(Error, Debug)]
#[allow(dead_code)]
pub enum WfError {
    #[error("Configuration error: {0}")]
    Config(String),

    #[error("Configuration file not found at {0}")]
    ConfigNotFound(String),

    #[error("Taskwarrior error: {0}")]
    Taskwarrior(String),

    #[error("GitHub API error: {0}")]
    GitHub(String),

    #[error("Azure DevOps API error: {0}")]
    Azure(String),

    #[error("Sync error: {0}")]
    Sync(String),

    #[error("Worktree error: {0}")]
    Worktree(String),

    #[error("Session error: {0}")]
    Session(String),

    #[error("Content error: {0}")]
    Content(String),

    #[error("Project not found: {0}")]
    ProjectNotFound(String),

    #[error("Task not found: {0}")]
    TaskNotFound(String),

    #[error("Invalid input for {field}: {reason}")]
    InvalidInput { field: String, reason: String },

    // Git-related errors
    #[error("Git repository not found at {0}")]
    GitRepoNotFound(PathBuf),

    #[error("Invalid main repository path: {0}")]
    InvalidMainRepoPath(PathBuf),

    #[error("Worktree path does not exist: {0}")]
    WorktreePathNotFound(PathBuf),

    #[error("Path is not a valid git worktree: {0}")]
    InvalidWorktreePath(PathBuf),

    #[error("Worktree already exists at {0}")]
    WorktreeAlreadyExists(PathBuf),

    #[error("Failed to create worktree at {path}: {reason}")]
    WorktreeCreationFailed { path: PathBuf, reason: String },

    #[error("Failed to remove worktree at {path}: {reason}")]
    WorktreeRemovalFailed { path: PathBuf, reason: String },

    #[error("Worktree has uncommitted changes at {0}. Use --force to remove anyway.")]
    WorktreeHasChanges(PathBuf),

    #[error("Git error: {0}")]
    Git(#[from] git2::Error),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("TOML parse error: {0}")]
    TomlParse(#[from] toml::de::Error),

    #[error("TOML serialize error: {0}")]
    TomlSerialize(#[from] toml::ser::Error),

    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("Command failed: {0}")]
    Command(String),

    // Finish-related errors
    #[error("No commits to squash: branch is already at {0}")]
    NoCommitsToSquash(String),

    #[error("Worktree has uncommitted changes. Commit or stash them first.")]
    UncommittedChangesForFinish,

    #[error("Rebase conflict detected. Resolve conflicts and try again.")]
    RebaseConflict,

    #[error("Cannot finish on base branch '{0}'. Switch to a feature branch.")]
    CannotFinishOnBaseBranch(String),

    #[error("Editor aborted: empty commit message")]
    EditorAborted,

    #[error("AI command failed: {0}")]
    AiCommandFailed(String),

    #[error("Finish error: {0}")]
    Finish(String),
}
