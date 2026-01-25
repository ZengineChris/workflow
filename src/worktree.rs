use crate::cli::{Level, OutputFormat};
use crate::config;
use crate::error::{Result, WfError};
use crate::git;
use crate::taskwarrior::{self, Task};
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

/// Link a task to a git worktree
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
    let description = &task.description;

    // Determine level based on source/type
    let level = determine_level(&task);

    // Create worktree directly using git module
    let worktree_path = create_worktree_direct(
        &repo_path,
        &level,
        remote_id,
        description,
        task.remote_branch.as_deref(),
        pm_project.worktree_branch.as_deref(),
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

/// Determine level based on task type
/// Valid levels: feature, fix, chore, docs, refactor, test, perf, style, ci
fn determine_level(task: &taskwarrior::Task) -> String {
    // Check tags for hints
    if task.tags.contains(&"bug".to_string()) || task.tags.contains(&"bugfix".to_string()) {
        return "fix".to_string();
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
        _ => "chore".to_string(),
    }
}

/// Sanitize a name for use in git branch names
fn sanitize_branch_name(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    // Collapse multiple dashes and trim
    let mut result = String::new();
    let mut prev_dash = false;
    for c in sanitized.chars() {
        if c == '-' {
            if !prev_dash && !result.is_empty() {
                result.push(c);
            }
            prev_dash = true;
        } else {
            result.push(c);
            prev_dash = false;
        }
    }
    result.trim_matches('-').to_string()
}

/// Create worktree directly using git module (replaces create_worktree_via_tm)
fn create_worktree_direct(
    repo_path: &PathBuf,
    level: &str,
    id: &str,
    name: &str,
    remote_branch: Option<&str>,
    base_branch: Option<&str>,
) -> Result<PathBuf> {
    // Sanitize the name
    let sanitized_name = sanitize_branch_name(name);

    // Compute worktree path
    let worktree_path = git::compute_worktree_path(repo_path, level, id, &sanitized_name)?;

    // Check if worktree already exists
    if worktree_path.exists() {
        return Err(WfError::WorktreeAlreadyExists(worktree_path));
    }

    // Ensure parent directory exists
    if let Some(parent) = worktree_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    // Generate branch name or use provided one
    let branch_name = remote_branch
        .map(|b| b.to_string())
        .unwrap_or_else(|| git::generate_branch_name(level, id, &sanitized_name));

    // Create worktree
    if remote_branch.is_some() {
        // Checkout existing remote branch
        git::checkout_remote_branch_worktree(repo_path, &worktree_path, &branch_name)?;
    } else {
        // Fetch and update base branch if specified
        if let Some(base) = base_branch {
            let _ = git::fetch_and_update_branch(repo_path, base);
        }
        // Create new worktree with new branch
        git::create_worktree(repo_path, &worktree_path, &branch_name, base_branch)?;
    }

    println!("Created worktree at: {}", worktree_path.display());
    println!("Branch: {}", branch_name);

    Ok(worktree_path)
}

/// Clean up a task after its PR was merged
pub fn cleanup_merged_task(task: &Task, pm_project: &str) -> Result<()> {
    // Clean up worktree and session
    cleanup_task(task, pm_project, true)?;

    // Mark task as completed in Taskwarrior
    if let Some(ref uuid) = task.uuid {
        taskwarrior::complete_task(uuid)?;
    }

    Ok(())
}

/// Clean up a task's worktree and tmux session (without completing the task)
pub fn cleanup_task(task: &Task, pm_project: &str, force: bool) -> Result<()> {
    let remote_id = task.remote_id.as_deref().unwrap_or("unknown");

    // Step 1: Kill tmux session if it exists
    // Try multiple session name formats since sesh may name sessions differently
    let mut session_killed = false;

    // Try the canonical format first: {pm_project}/{remote_id}
    let canonical_name = format!("{}/{}", pm_project, remote_id);
    if kill_session(&canonical_name).is_ok() {
        println!("Killed session: {}", canonical_name);
        session_killed = true;
    }

    // Try the worktree directory name (how sesh typically names sessions)
    if !session_killed {
        if let Some(ref worktree_path) = task.worktree_path {
            if let Some(dir_name) = PathBuf::from(worktree_path)
                .file_name()
                .and_then(|n| n.to_str())
            {
                if kill_session(dir_name).is_ok() {
                    println!("Killed session: {}", dir_name);
                    session_killed = true;
                }
            }
        }
    }

    if !session_killed {
        // Only note if we couldn't find any matching session
        eprintln!("Note: No matching session found for '{}'", canonical_name);
    }

    // Step 2: Remove worktree and prune stale entries
    if let Some(ref worktree_path) = task.worktree_path {
        let path = PathBuf::from(worktree_path);

        // remove_worktree handles: path exists, path doesn't exist, corrupt metadata
        match git::remove_worktree(&path, force) {
            Ok(()) => {
                if path.exists() {
                    // Path still exists means removal failed silently, but that's odd
                } else {
                    println!("Removed worktree at: {}", path.display());
                }
            }
            Err(e) => {
                // Log but don't fail - we still want to clear the task's worktree_path
                eprintln!("Warning: worktree cleanup issue: {}", e);
            }
        }

        // Step 3: Clear worktree_path in Taskwarrior
        if let Some(ref uuid) = task.uuid {
            taskwarrior::update_task(uuid, &[("worktree_path", "")])?;
        }
    }

    Ok(())
}

/// Kill a tmux session by name
/// Returns Ok(()) if session was killed, Err if session doesn't exist or couldn't be killed
fn kill_session(session_name: &str) -> Result<()> {
    // Try sesh first (if available)
    let sesh_result = Command::new("sesh")
        .arg("kill")
        .arg(session_name)
        .output();

    if let Ok(output) = sesh_result {
        if output.status.success() {
            return Ok(());
        }
    }

    // Fallback to tmux
    let output = Command::new("tmux")
        .arg("kill-session")
        .arg("-t")
        .arg(session_name)
        .output()?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        // Session not found or no server - return error so caller can try other names
        if stderr.contains("session not found") || stderr.contains("can't find") {
            return Err(WfError::Session(format!(
                "Session not found: {}",
                session_name
            )));
        }
        // No tmux server running - not an error, just means no sessions exist
        if stderr.contains("no server running") {
            return Err(WfError::Session("No tmux server running".to_string()));
        }
        return Err(WfError::Session(format!(
            "Failed to kill session {}: {}",
            session_name, stderr
        )));
    }

    Ok(())
}

// ============================================================================
// Worktree subcommand handlers (wf worktree add/list/remove)
// ============================================================================

/// Handle `wf worktree add` command
pub fn worktree_add(
    project: String,
    main_repo_path: PathBuf,
    level: Level,
    id: String,
    name: String,
    branch: Option<String>,
    base: Option<String>,
) -> Result<PathBuf> {
    // Validate inputs
    let name_snake = git::to_snake_case(&name);
    if name_snake.is_empty() {
        return Err(WfError::InvalidInput {
            field: "name".to_string(),
            reason: "Name must contain alphanumeric characters".to_string(),
        });
    }

    if id.trim().is_empty() {
        return Err(WfError::InvalidInput {
            field: "id".to_string(),
            reason: "ID cannot be empty".to_string(),
        });
    }

    // Validate main repo path is a git repository
    git::validate_worktree(&main_repo_path)?;

    let level_str = level.as_str();

    // Compute worktree path
    let worktree_path = git::compute_worktree_path(&main_repo_path, level_str, &id, &name)?;

    // Check if worktree already exists
    if worktree_path.exists() {
        return Err(WfError::WorktreeAlreadyExists(worktree_path));
    }

    // Ensure parent directory exists
    if let Some(parent) = worktree_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    // Determine branch name
    let branch_name = branch
        .clone()
        .unwrap_or_else(|| git::generate_branch_name(level_str, &id, &name));

    // Create worktree
    if branch.is_some() {
        git::checkout_remote_branch_worktree(&main_repo_path, &worktree_path, &branch_name)?;
    } else {
        if let Some(ref base_branch) = base {
            let _ = git::fetch_and_update_branch(&main_repo_path, base_branch);
        }
        git::create_worktree(&main_repo_path, &worktree_path, &branch_name, base.as_deref())?;
    }

    println!("Created worktree at: {}", worktree_path.display());
    println!("Branch: {}", branch_name);
    println!("Project: {}", project);

    Ok(worktree_path)
}

/// Handle `wf worktree list` command
pub fn worktree_list(project: Option<String>, format: OutputFormat) -> Result<()> {
    // Get tasks with worktree_path set
    let filter = if let Some(ref proj) = project {
        format!("status:pending worktree_path.any: pm_project:{}", proj)
    } else {
        "status:pending worktree_path.any:".to_string()
    };

    let tasks = taskwarrior::export_tasks(Some(&filter))?;

    if tasks.is_empty() {
        println!("No worktrees found.");
        return Ok(());
    }

    match format {
        OutputFormat::Table => print_worktree_table(&tasks),
        OutputFormat::Simple => print_worktree_simple(&tasks),
        OutputFormat::Json => print_worktree_json(&tasks)?,
    }

    Ok(())
}

fn print_worktree_table(tasks: &[Task]) {
    // Calculate column widths
    let mut max_project = "PROJECT".len();
    let mut max_id = "ID".len();
    let mut max_desc = "DESCRIPTION".len();

    for task in tasks {
        if let Some(ref proj) = task.pm_project {
            max_project = max_project.max(proj.len());
        }
        if let Some(ref id) = task.remote_id {
            max_id = max_id.max(id.len());
        }
        max_desc = max_desc.max(task.description.len().min(40));
    }

    max_project += 2;
    max_id += 2;
    max_desc += 2;

    // Header
    println!(
        "{:<proj_w$}{:<id_w$}{:<desc_w$}{}",
        "PROJECT",
        "ID",
        "DESCRIPTION",
        "WORKTREE PATH",
        proj_w = max_project,
        id_w = max_id,
        desc_w = max_desc,
    );

    // Tasks
    for task in tasks {
        let proj = task.pm_project.as_deref().unwrap_or("-");
        let id = task.remote_id.as_deref().unwrap_or("-");
        let desc: String = task.description.chars().take(40).collect();
        let path = task.worktree_path.as_deref().unwrap_or("-");

        println!(
            "{:<proj_w$}{:<id_w$}{:<desc_w$}{}",
            proj,
            id,
            desc,
            path,
            proj_w = max_project,
            id_w = max_id,
            desc_w = max_desc,
        );
    }
}

fn print_worktree_simple(tasks: &[Task]) {
    for task in tasks {
        let proj = task.pm_project.as_deref().unwrap_or("unknown");
        let id = task.remote_id.as_deref().unwrap_or("unknown");
        println!("{}/{}", proj, id);
    }
}

fn print_worktree_json(tasks: &[Task]) -> Result<()> {
    use serde_json::json;

    let json_tasks: Vec<_> = tasks
        .iter()
        .map(|task| {
            json!({
                "project": task.pm_project,
                "remote_id": task.remote_id,
                "description": task.description,
                "worktree_path": task.worktree_path,
                "remote_url": task.remote_url,
                "remote_branch": task.remote_branch,
            })
        })
        .collect();

    println!("{}", serde_json::to_string_pretty(&json_tasks)?);
    Ok(())
}

/// Handle `wf worktree remove` command
pub fn worktree_remove(task_filter: &str, force: bool, complete_task: bool) -> Result<()> {
    let task = find_task(task_filter)?;

    let worktree_path = task.worktree_path.as_ref().ok_or_else(|| {
        WfError::Worktree("Task has no worktree_path set".to_string())
    })?;

    let path = PathBuf::from(worktree_path);

    if !path.exists() {
        println!("Worktree path does not exist: {}", path.display());
    } else {
        git::remove_worktree(&path, force)?;
        println!("Removed worktree at: {}", path.display());
    }

    // Clear worktree_path in Taskwarrior
    if let Some(ref uuid) = task.uuid {
        taskwarrior::update_task(uuid, &[("worktree_path", "")])?;

        if complete_task {
            taskwarrior::complete_task(uuid)?;
            println!("Task marked as completed.");
        }
    }

    Ok(())
}
