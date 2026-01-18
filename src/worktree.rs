use crate::config;
use crate::error::{Result, WfError};
use crate::taskwarrior;
use serde::Deserialize;
use std::path::PathBuf;
use std::process::Command;

/// pm project configuration (simplified from pm's schema)
#[derive(Debug, Deserialize)]
struct PmConfig {
    projects: Vec<PmProject>,
}

#[derive(Debug, Deserialize)]
struct PmProject {
    name: String,
    local_path: String,
    is_worktree: bool,
    #[serde(default)]
    worktree_branch: Option<String>,
}

/// Load pm configuration
fn load_pm_config() -> Result<PmConfig> {
    let pm_path = config::get_pm_config_path()?;

    if !pm_path.exists() {
        return Err(WfError::Config(format!(
            "pm config not found at {}",
            pm_path.display()
        )));
    }

    let content = std::fs::read_to_string(&pm_path)?;
    let config: PmConfig = toml::from_str(&content)?;
    Ok(config)
}

/// Find a pm project by name
fn find_pm_project(name: &str) -> Result<PmProject> {
    let config = load_pm_config()?;
    config
        .projects
        .into_iter()
        .find(|p| p.name == name)
        .ok_or_else(|| WfError::ProjectNotFound(name.to_string()))
}

/// Get the repository path for a pm project
fn get_repo_path(project: &PmProject) -> PathBuf {
    let base = shellexpand::tilde(&project.local_path).to_string();
    let base_path = PathBuf::from(base);

    if project.is_worktree {
        if let Some(ref branch) = project.worktree_branch {
            return base_path.join(branch);
        }
        // Fallback: look for a subdirectory with .git
        if let Ok(entries) = std::fs::read_dir(&base_path) {
            for entry in entries.flatten() {
                if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    let subdir = entry.path();
                    if subdir.join(".git").exists() {
                        return subdir;
                    }
                }
            }
        }
    }

    base_path
}

/// Link a task to a git worktree via tm
pub async fn link_task(task_filter: &str) -> Result<PathBuf> {
    // Find the task
    let task = find_task(task_filter)?;

    // Check if already linked
    if let Some(ref path) = task.worktree_path {
        let worktree = PathBuf::from(path);
        if worktree.exists() {
            println!("Task already linked to worktree: {}", worktree.display());
            return Ok(worktree);
        }
    }

    // Get pm project
    let pm_project_name = task.pm_project.as_ref().ok_or_else(|| {
        WfError::Worktree("Task has no pm_project set".to_string())
    })?;

    let pm_project = find_pm_project(pm_project_name)?;
    let repo_path = get_repo_path(&pm_project);

    // Get task info for worktree creation
    let remote_id = task.remote_id.as_deref().unwrap_or("unknown");
    let _remote_source = task.remote_source.as_deref().unwrap_or("task");
    let description = &task.description;

    // Determine level based on source/type
    let level = determine_level(&task);

    // Create worktree via tm
    let worktree_path = create_worktree_via_tm(
        &pm_project.name,
        &repo_path,
        &level,
        remote_id,
        description,
        task.remote_url.as_deref(),
        task.api_url.as_deref(),
    )?;

    // Update task with worktree path
    if let Some(uuid) = &task.uuid {
        taskwarrior::update_task(
            uuid,
            &[("worktree_path", &worktree_path.to_string_lossy())],
        )?;
    }

    println!("Linked task to worktree: {}", worktree_path.display());
    Ok(worktree_path)
}

/// Find a task by filter (tries remote_id first, then taskwarrior filter)
fn find_task(filter: &str) -> Result<taskwarrior::Task> {
    // Try finding by remote_id first
    if let Some(task) = taskwarrior::find_task_by_remote_id(filter)? {
        return Ok(task);
    }

    // Try as taskwarrior filter
    let tasks = taskwarrior::export_tasks(Some(filter))?;
    tasks.into_iter().next().ok_or_else(|| {
        WfError::TaskNotFound(filter.to_string())
    })
}

/// Determine tm level based on task type
fn determine_level(task: &taskwarrior::Task) -> String {
    // Check tags for hints
    if task.tags.contains(&"bug".to_string()) || task.tags.contains(&"bugfix".to_string()) {
        return "bugfix".to_string();
    }
    if task.tags.contains(&"feature".to_string()) || task.tags.contains(&"enhancement".to_string()) {
        return "feature".to_string();
    }
    if task.tags.contains(&"pr".to_string()) {
        return "feature".to_string();
    }

    // Default based on source
    match task.remote_source.as_deref() {
        Some("github") => "feature".to_string(),
        Some("azure") => "feature".to_string(),
        _ => "task".to_string(),
    }
}

/// Create worktree using tm CLI
fn create_worktree_via_tm(
    project: &str,
    repo_path: &PathBuf,
    level: &str,
    id: &str,
    name: &str,
    remote_url: Option<&str>,
    api_url: Option<&str>,
) -> Result<PathBuf> {
    let mut cmd = Command::new("tm");
    cmd.arg("add");
    cmd.arg(project);
    cmd.arg(repo_path);
    cmd.arg("--level").arg(level);
    cmd.arg("--id").arg(id);
    cmd.arg("--name").arg(name);

    if let Some(url) = remote_url {
        cmd.arg("--remote-url").arg(url);
    }
    if let Some(url) = api_url {
        cmd.arg("--api-url").arg(url);
    }

    let output = cmd.output()?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(WfError::Worktree(format!(
            "tm add failed: {}",
            stderr
        )));
    }

    // Parse output to get worktree path
    // tm outputs: "Created worktree at: /path/to/worktree"
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        if line.starts_with("Created worktree at:") {
            let path_str = line.trim_start_matches("Created worktree at:").trim();
            return Ok(PathBuf::from(path_str));
        }
    }

    // Fallback: compute expected path
    let name_kebab = name.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect::<String>();
    let name_kebab = name_kebab.trim_matches('-').to_string();

    let worktree_path = repo_path
        .parent()
        .unwrap_or(repo_path)
        .join(format!("{}/{}-{}", level, id, name_kebab));

    Ok(worktree_path)
}
