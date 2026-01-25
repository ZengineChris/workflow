use crate::error::{Result, WfError};
use crate::taskwarrior;
use std::path::PathBuf;
use std::process::Command;

/// Start a tmux session for a task's worktree
pub fn start_session(task_filter: &str, worktree_path: &PathBuf) -> Result<()> {
    // Generate session name from task info
    let task = find_task(task_filter)?;
    let session_name = generate_session_name(&task);

    // Check if session already exists
    let existing = check_session_exists(&session_name)?;

    if existing {
        println!("Session '{}' already exists. Switching...", session_name);
        switch_to_session_by_name(&session_name)?;
    } else {
        println!("Creating session '{}' at {}", session_name, worktree_path.display());
        create_session(&session_name, worktree_path)?;
    }

    Ok(())
}

/// Switch to an existing task's tmux session
pub fn switch_to_session(task_filter: &str) -> Result<()> {
    let task = find_task(task_filter)?;

    // Check if task has worktree
    let worktree_path = task.worktree_path.as_ref().ok_or_else(|| {
        WfError::Session("Task has no worktree. Run 'wf link' first.".to_string())
    })?;

    let session_name = generate_session_name(&task);

    // Check if session exists
    if check_session_exists(&session_name)? {
        switch_to_session_by_name(&session_name)?;
    } else {
        // Session doesn't exist, create it
        println!("Session '{}' not found. Creating...", session_name);
        create_session(&session_name, &PathBuf::from(worktree_path))?;
    }

    Ok(())
}

/// Find a task by filter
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

/// Generate session name from task
fn generate_session_name(task: &taskwarrior::Task) -> String {
    let pm_project = task.pm_project.as_deref().unwrap_or("default");
    let remote_id = task.remote_id.as_deref().unwrap_or("task");

    format!("{}/{}", pm_project, remote_id)
}

/// Check if a tmux session exists
fn check_session_exists(name: &str) -> Result<bool> {
    let output = Command::new("tmux")
        .args(["has-session", "-t", name])
        .output()?;

    Ok(output.status.success())
}

/// Create a new tmux session
fn create_session(name: &str, path: &PathBuf) -> Result<()> {
    // Try using sesh first (if available)
    if let Ok(status) = Command::new("sesh")
        .args(["connect", &path.to_string_lossy()])
        .status()
    {
        if status.success() {
            return Ok(());
        }
    }

    // Fallback to direct tmux
    // Check if we're inside tmux
    let in_tmux = std::env::var("TMUX").is_ok();

    if in_tmux {
        // Create new session and switch
        let status = Command::new("tmux")
            .args([
                "new-session",
                "-d",
                "-s",
                name,
                "-c",
                &path.to_string_lossy(),
            ])
            .status()?;

        if !status.success() {
            return Err(WfError::Session("Failed to create tmux session".to_string()));
        }

        let status = Command::new("tmux")
            .args(["switch-client", "-t", name])
            .status()?;

        if !status.success() {
            return Err(WfError::Session("Failed to switch to session".to_string()));
        }
    } else {
        // Not in tmux, create and attach
        let status = Command::new("tmux")
            .args([
                "new-session",
                "-s",
                name,
                "-c",
                &path.to_string_lossy(),
            ])
            .status()?;

        if !status.success() {
            return Err(WfError::Session("Failed to create tmux session".to_string()));
        }
    }

    Ok(())
}

/// Get the current tmux session name
pub fn get_current_session_name() -> Result<Option<String>> {
    // Check if we're in tmux
    if std::env::var("TMUX").is_err() {
        return Ok(None);
    }

    let output = Command::new("tmux")
        .args(["display-message", "-p", "#{session_name}"])
        .output()?;

    if !output.status.success() {
        return Ok(None);
    }

    let name = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if name.is_empty() {
        return Ok(None);
    }

    Ok(Some(name))
}

/// Parse session name to extract pm_project and remote_id
/// Session format: {pm_project}/{remote_id}
pub fn parse_session_name(session_name: &str) -> Option<(String, String)> {
    let parts: Vec<&str> = session_name.splitn(2, '/').collect();
    if parts.len() == 2 {
        Some((parts[0].to_string(), parts[1].to_string()))
    } else {
        None
    }
}

/// Find task from current tmux session
pub fn find_task_from_session() -> Result<Option<taskwarrior::Task>> {
    let session_name = match get_current_session_name()? {
        Some(name) => name,
        None => return Ok(None),
    };

    let (pm_project, remote_id) = match parse_session_name(&session_name) {
        Some(parts) => parts,
        None => return Ok(None),
    };

    // "task" is the fallback value when remote_id is not set - can't search without it
    if remote_id == "task" {
        return Ok(None);
    }

    // Find by remote_id first (most reliable identifier)
    if let Some(task) = taskwarrior::find_task_by_remote_id(&remote_id)? {
        // If pm_project is "default" (fallback), accept any task with matching remote_id
        if pm_project == "default" {
            return Ok(Some(task));
        }
        // Otherwise verify pm_project matches (or task has no pm_project set)
        match &task.pm_project {
            Some(task_pm) if task_pm == &pm_project => return Ok(Some(task)),
            None => return Ok(Some(task)),
            _ => {} // pm_project doesn't match, continue to fallback
        }
    }

    // Fallback: try exact match with both filters (only if pm_project isn't "default")
    if pm_project != "default" {
        let filter = format!(
            "status:pending pm_project:{} remote_id:{}",
            pm_project, remote_id
        );
        let tasks = taskwarrior::export_tasks(Some(&filter))?;
        return Ok(tasks.into_iter().next());
    }

    Ok(None)
}

/// Switch to an existing session by name
fn switch_to_session_by_name(name: &str) -> Result<()> {
    // Try using sesh first
    if let Ok(status) = Command::new("sesh")
        .args(["connect", name])
        .status()
    {
        if status.success() {
            return Ok(());
        }
    }

    // Fallback to direct tmux
    let in_tmux = std::env::var("TMUX").is_ok();

    if in_tmux {
        let status = Command::new("tmux")
            .args(["switch-client", "-t", name])
            .status()?;

        if !status.success() {
            return Err(WfError::Session("Failed to switch session".to_string()));
        }
    } else {
        let status = Command::new("tmux")
            .args(["attach-session", "-t", name])
            .status()?;

        if !status.success() {
            return Err(WfError::Session("Failed to attach to session".to_string()));
        }
    }

    Ok(())
}
