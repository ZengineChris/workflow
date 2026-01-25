use crate::error::{Result, WfError};
use chrono::{DateTime, NaiveDateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::HashMap;
use std::process::Command;

/// Custom serde module for Taskwarrior date format (YYYYMMDDTHHMMSSz)
mod taskwarrior_date {
    use super::*;

    const TASKWARRIOR_FORMAT: &str = "%Y%m%dT%H%M%SZ";

    pub fn serialize<S>(date: &Option<DateTime<Utc>>, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match date {
            Some(dt) => {
                let s = dt.format(TASKWARRIOR_FORMAT).to_string();
                serializer.serialize_str(&s)
            }
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D>(deserializer: D) -> std::result::Result<Option<DateTime<Utc>>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let opt: Option<String> = Option::deserialize(deserializer)?;
        match opt {
            Some(s) => {
                // Try Taskwarrior format first (YYYYMMDDTHHMMSSz)
                if let Ok(naive) = NaiveDateTime::parse_from_str(&s, TASKWARRIOR_FORMAT) {
                    return Ok(Some(naive.and_utc()));
                }
                // Fall back to ISO 8601 format
                if let Ok(dt) = DateTime::parse_from_rfc3339(&s) {
                    return Ok(Some(dt.with_timezone(&Utc)));
                }
                // Try parsing as ISO 8601 without timezone
                if let Ok(naive) = NaiveDateTime::parse_from_str(&s, "%Y-%m-%dT%H:%M:%S") {
                    return Ok(Some(naive.and_utc()));
                }
                Err(serde::de::Error::custom(format!("Invalid date format: {}", s)))
            }
            None => Ok(None),
        }
    }
}

/// Taskwarrior task with UDAs for workflow integration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    /// Taskwarrior task ID (short numeric)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,

    /// Taskwarrior UUID
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uuid: Option<String>,

    /// Task description
    pub description: String,

    /// Task status
    #[serde(default = "default_status")]
    pub status: String,

    /// Task project
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,

    /// Task tags
    #[serde(default)]
    pub tags: Vec<String>,

    /// Task priority (H, M, L)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<String>,

    /// Task entry date
    #[serde(default, skip_serializing_if = "Option::is_none", with = "taskwarrior_date")]
    pub entry: Option<DateTime<Utc>>,

    /// Task modified date
    #[serde(default, skip_serializing_if = "Option::is_none", with = "taskwarrior_date")]
    pub modified: Option<DateTime<Utc>>,

    // UDAs for workflow integration
    /// Remote source: "github" or "azure"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_source: Option<String>,

    /// Remote ID (issue number or work item ID)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_id: Option<String>,

    /// Web URL to the item
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_url: Option<String>,

    /// API URL for updates
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_url: Option<String>,

    /// Linked pm project name
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pm_project: Option<String>,

    /// Path to git worktree
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree_path: Option<String>,

    /// Linked PR status (for Azure)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pr_state: Option<String>,

    /// Remote branch name (for PRs with existing branches)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_branch: Option<String>,

    /// Last sync timestamp
    #[serde(default, skip_serializing_if = "Option::is_none", with = "taskwarrior_date")]
    pub last_synced: Option<DateTime<Utc>>,

    /// Additional fields from Taskwarrior
    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

fn default_status() -> String {
    "pending".to_string()
}

impl Task {
    /// Create a new task
    pub fn new(description: String) -> Self {
        Self {
            id: None,
            uuid: None,
            description,
            status: "pending".to_string(),
            project: None,
            tags: Vec::new(),
            priority: None,
            entry: Some(Utc::now()),
            modified: Some(Utc::now()),
            remote_source: None,
            remote_id: None,
            remote_url: None,
            api_url: None,
            pm_project: None,
            worktree_path: None,
            pr_state: None,
            remote_branch: None,
            last_synced: None,
            extra: HashMap::new(),
        }
    }

    /// Builder methods
    pub fn with_remote_source(mut self, source: &str) -> Self {
        self.remote_source = Some(source.to_string());
        self
    }

    pub fn with_remote_id(mut self, id: &str) -> Self {
        self.remote_id = Some(id.to_string());
        self
    }

    pub fn with_remote_url(mut self, url: &str) -> Self {
        self.remote_url = Some(url.to_string());
        self
    }

    pub fn with_api_url(mut self, url: &str) -> Self {
        self.api_url = Some(url.to_string());
        self
    }

    pub fn with_pm_project(mut self, project: &str) -> Self {
        self.pm_project = Some(project.to_string());
        self
    }

    pub fn with_project(mut self, project: &str) -> Self {
        self.project = Some(project.to_string());
        self
    }

    pub fn with_tags(mut self, tags: Vec<String>) -> Self {
        self.tags = tags;
        self
    }

    pub fn with_priority(mut self, priority: &str) -> Self {
        self.priority = Some(priority.to_string());
        self
    }

    #[allow(dead_code)]
    pub fn with_worktree_path(mut self, path: &str) -> Self {
        self.worktree_path = Some(path.to_string());
        self
    }

    pub fn with_pr_state(mut self, state: &str) -> Self {
        self.pr_state = Some(state.to_string());
        self
    }

    pub fn with_remote_branch(mut self, branch: &str) -> Self {
        self.remote_branch = Some(branch.to_string());
        self
    }

    pub fn mark_synced(mut self) -> Self {
        self.last_synced = Some(Utc::now());
        self
    }
}

/// Export tasks from Taskwarrior as JSON
pub fn export_tasks(filter: Option<&str>) -> Result<Vec<Task>> {
    let mut cmd = Command::new("task");
    cmd.arg("rc.json.array=on");

    if let Some(f) = filter {
        // Split filter into separate arguments - Taskwarrior expects each filter
        // component as a separate argument, not a single quoted string
        for arg in f.split_whitespace() {
            cmd.arg(arg);
        }
    }

    cmd.arg("export");

    let output = cmd.output()?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(WfError::Taskwarrior(stderr.to_string()));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    if stdout.trim().is_empty() || stdout.trim() == "[]" {
        return Ok(Vec::new());
    }

    let tasks: Vec<Task> = serde_json::from_str(&stdout)?;
    Ok(tasks)
}

/// Find a task by remote_source and remote_id (only pending tasks)
pub fn find_task_by_remote(source: &str, remote_id: &str) -> Result<Option<Task>> {
    let filter = format!("status:pending remote_source:{} remote_id:{}", source, remote_id);
    let tasks = export_tasks(Some(&filter))?;
    Ok(tasks.into_iter().next())
}

/// Find a task by remote_id (any source)
pub fn find_task_by_remote_id(remote_id: &str) -> Result<Option<Task>> {
    let filter = format!("remote_id:{}", remote_id);
    let tasks = export_tasks(Some(&filter))?;
    Ok(tasks.into_iter().next())
}

/// Import a task into Taskwarrior
pub fn import_task(task: &Task) -> Result<()> {
    let json = serde_json::to_string(task)?;

    let mut cmd = Command::new("task");
    cmd.arg("import");
    cmd.stdin(std::process::Stdio::piped());

    let mut child = cmd.spawn()?;

    if let Some(stdin) = child.stdin.as_mut() {
        use std::io::Write;
        stdin.write_all(json.as_bytes())?;
    }

    let status = child.wait()?;
    if !status.success() {
        return Err(WfError::Taskwarrior("Failed to import task".to_string()));
    }

    Ok(())
}

/// Update an existing task
pub fn update_task(uuid: &str, updates: &[(&str, &str)]) -> Result<()> {
    let mut cmd = Command::new("task");
    cmd.arg(uuid);
    cmd.arg("modify");

    for (key, value) in updates {
        cmd.arg(format!("{}:{}", key, value));
    }

    let output = cmd.output()?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(WfError::Taskwarrior(stderr.to_string()));
    }

    Ok(())
}

/// Mark a task as done
pub fn complete_task(uuid: &str) -> Result<()> {
    let output = Command::new("task")
        .arg(uuid)
        .arg("done")
        .output()?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(WfError::Taskwarrior(stderr.to_string()));
    }

    Ok(())
}

/// Get all tasks with workflow UDAs that have been modified
pub fn get_modified_tasks() -> Result<Vec<Task>> {
    // Get tasks that have remote_source set and status is completed
    let tasks = export_tasks(Some("remote_source.any: status:completed"))?;
    Ok(tasks)
}

/// Get all pending tasks with workflow UDAs
pub fn get_pending_synced_tasks() -> Result<Vec<Task>> {
    let tasks = export_tasks(Some("remote_source.any: status:pending"))?;
    Ok(tasks)
}

/// Check if UDAs are configured in Taskwarrior
pub fn are_udas_configured() -> Result<bool> {
    let output = Command::new("task")
        .arg("_show")
        .output()?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(stdout.contains("uda.remote_source.type"))
}

/// Configure Taskwarrior UDAs
pub fn configure_udas() -> Result<()> {
    let uda_configs = [
        ("uda.remote_source.type", "string"),
        ("uda.remote_source.label", "Source"),
        ("uda.remote_id.type", "string"),
        ("uda.remote_id.label", "Remote ID"),
        ("uda.remote_url.type", "string"),
        ("uda.remote_url.label", "URL"),
        ("uda.api_url.type", "string"),
        ("uda.api_url.label", "API URL"),
        ("uda.pm_project.type", "string"),
        ("uda.pm_project.label", "PM Project"),
        ("uda.worktree_path.type", "string"),
        ("uda.worktree_path.label", "Worktree"),
        ("uda.pr_state.type", "string"),
        ("uda.pr_state.label", "PR State"),
        ("uda.remote_branch.type", "string"),
        ("uda.remote_branch.label", "Remote Branch"),
        ("uda.last_synced.type", "date"),
        ("uda.last_synced.label", "Last Synced"),
    ];

    for (key, value) in uda_configs {
        let output = Command::new("task")
            .arg("rc.confirmation=off")
            .arg("config")
            .arg(key)
            .arg(value)
            .output()?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(WfError::Taskwarrior(format!(
                "Failed to configure {}: {}",
                key, stderr
            )));
        }
    }

    Ok(())
}

/// Generate Taskwarrior UDA configuration
#[allow(dead_code)]
pub fn generate_uda_config() -> &'static str {
    r#"# Workflow CLI UDAs
uda.remote_source.type=string
uda.remote_source.label=Source

uda.remote_id.type=string
uda.remote_id.label=Remote ID

uda.remote_url.type=string
uda.remote_url.label=URL

uda.api_url.type=string
uda.api_url.label=API URL

uda.pm_project.type=string
uda.pm_project.label=PM Project

uda.worktree_path.type=string
uda.worktree_path.label=Worktree

uda.pr_state.type=string
uda.pr_state.label=PR State

uda.remote_branch.type=string
uda.remote_branch.label=Remote Branch

uda.last_synced.type=date
uda.last_synced.label=Last Synced
"#
}
