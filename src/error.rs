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

    #[error("Project not found: {0}")]
    ProjectNotFound(String),

    #[error("Task not found: {0}")]
    TaskNotFound(String),

    #[error("Invalid input for {field}: {reason}")]
    InvalidInput { field: String, reason: String },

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
}
