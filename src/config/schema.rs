use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub github: Option<GitHubConfig>,

    #[serde(default)]
    pub azure: Option<AzureConfig>,

    #[serde(default)]
    pub sync: SyncConfig,

    #[serde(default)]
    pub finish: FinishConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitHubConfig {
    /// Command to retrieve GitHub token (e.g., "pass show github/pat")
    pub token_command: String,

    /// GitHub username for filtering
    pub username: String,

    /// Repositories to sync
    #[serde(default)]
    pub repos: Vec<GitHubRepo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitHubRepo {
    /// Repository owner
    pub owner: String,

    /// Repository name
    pub repo: String,

    /// Linked pm project name
    pub pm_project: String,

    /// Whether to sync issues
    #[serde(default = "default_true")]
    pub sync_issues: bool,

    /// Whether to sync pull requests
    #[serde(default = "default_true")]
    pub sync_prs: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AzureConfig {
    /// Azure DevOps organization name
    pub organization: String,

    /// Command to retrieve Azure PAT (e.g., "pass show azure/pat")
    pub token_command: String,

    /// WIQL queries for fetching work items
    #[serde(default)]
    pub queries: Vec<AzureQuery>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AzureQuery {
    /// Azure DevOps project name
    pub project: String,

    /// Linked pm project name
    pub pm_project: String,

    /// WIQL query string
    pub query: String,

    /// Whether to fetch linked PR state for each work item
    #[serde(default)]
    pub include_linked_prs: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncConfig {
    /// Strategy for resolving conflicts
    #[serde(default)]
    pub conflict_strategy: ConflictStrategy,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ConflictStrategy {
    /// Most recently updated version wins
    #[default]
    NewestWins,
    /// Remote version always wins
    RemoteWins,
    /// Local version always wins
    LocalWins,
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            conflict_strategy: ConflictStrategy::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FinishConfig {
    /// Optional AI command (receives context via stdin, outputs commit message)
    #[serde(default)]
    pub ai_command: Option<String>,

    /// Base branch for rebasing
    #[serde(default = "default_base_branch")]
    pub default_base_branch: String,

    /// Editor override (defaults to $EDITOR or nvim)
    #[serde(default)]
    pub editor: Option<String>,
}

fn default_base_branch() -> String {
    "main".to_string()
}

impl Default for FinishConfig {
    fn default() -> Self {
        Self {
            ai_command: None,
            default_base_branch: default_base_branch(),
            editor: None,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            github: None,
            azure: None,
            sync: SyncConfig::default(),
            finish: FinishConfig::default(),
        }
    }
}

fn default_true() -> bool {
    true
}

impl Config {
    /// Generate example configuration content
    pub fn example_toml() -> &'static str {
        r#"# Workflow CLI Configuration

[github]
token_command = "pass show github/pat"
username = "YourGitHubUsername"

[[github.repos]]
owner = "YourOrg"
repo = "your-repo"
pm_project = "your-project"  # Links to pm project
sync_issues = true
sync_prs = true

[azure]
organization = "your-org"
token_command = "pass show azure/pat"

[[azure.queries]]
project = "YourProject"
pm_project = "your-project"
# WIQL query for work items assigned to you
query = """
SELECT [System.Id], [System.Title], [System.State]
FROM workitems
WHERE [System.AssignedTo] = @Me AND [System.State] <> 'Closed'
"""
include_linked_prs = true  # Fetch PR state for each work item

[sync]
conflict_strategy = "newest_wins"  # or "remote_wins", "local_wins"

[finish]
# Optional AI command (receives context via stdin, outputs commit message)
# ai_command = "ollama run codellama"
# Base branch for rebasing
default_base_branch = "main"
# Editor override (defaults to $EDITOR or nvim)
# editor = "nvim"
"#
    }
}
