use crate::config::schema::{Config, ConflictStrategy};
use crate::error::{Result, WfError};
use crate::taskwarrior;
use crate::sync::{azure, github};
use std::process::Command;

/// Get token for a source
fn get_token(token_command: &str) -> Result<String> {
    let parts: Vec<&str> = token_command.split_whitespace().collect();
    if parts.is_empty() {
        return Err(WfError::Config("Empty token command".to_string()));
    }

    let output = Command::new(parts[0])
        .args(&parts[1..])
        .output()?;

    if !output.status.success() {
        return Err(WfError::Config(format!(
            "Token command failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Push local changes to remote sources
pub async fn push_changes(config: &Config, task_filter: Option<&str>) -> Result<()> {
    // Get completed tasks that have remote sources
    let tasks = if let Some(filter) = task_filter {
        // Find specific task
        let filter_str = format!("{} status:completed remote_source.any:", filter);
        taskwarrior::export_tasks(Some(&filter_str))?
    } else {
        taskwarrior::get_modified_tasks()?
    };

    if tasks.is_empty() {
        println!("No completed tasks to push.");
        return Ok(());
    }

    println!("Found {} completed task(s) to push:", tasks.len());

    for task in &tasks {
        let source = task.remote_source.as_deref().unwrap_or("unknown");
        let remote_id = task.remote_id.as_deref().unwrap_or("unknown");
        let api_url = task.api_url.as_deref();

        println!("  Pushing {} #{}: {}", source, remote_id, task.description);

        match source {
            "github" => {
                if let (Some(api_url), Some(gh_config)) = (api_url, &config.github) {
                    let token = get_token(&gh_config.token_command)?;
                    github::close_issue(api_url, &token).await?;
                    println!("    Closed GitHub issue");
                }
            }
            "azure" => {
                if let (Some(api_url), Some(az_config)) = (api_url, &config.azure) {
                    let token = get_token(&az_config.token_command)?;
                    // Map completed to "Closed" or "Done" state
                    azure::update_work_item_state(api_url, "Closed", &token).await?;
                    println!("    Closed Azure work item");
                }
            }
            _ => {
                println!("    Unknown source, skipping");
            }
        }
    }

    println!("Push complete.");
    Ok(())
}

/// Show sync status
pub async fn show_status() -> Result<()> {
    println!("Workflow Sync Status");
    println!("====================\n");

    // Get pending synced tasks
    let pending = taskwarrior::get_pending_synced_tasks()?;
    let completed = taskwarrior::get_modified_tasks()?;

    // Group by source
    let github_pending: Vec<_> = pending.iter()
        .filter(|t| t.remote_source.as_deref() == Some("github"))
        .collect();
    let azure_pending: Vec<_> = pending.iter()
        .filter(|t| t.remote_source.as_deref() == Some("azure"))
        .collect();

    println!("GitHub:");
    println!("  Pending tasks: {}", github_pending.len());
    for task in github_pending.iter().take(5) {
        println!("    - [{}] #{}: {}",
            task.id.map(|i| i.to_string()).unwrap_or_else(|| "?".to_string()),
            task.remote_id.as_deref().unwrap_or("?"),
            task.description
        );
    }
    if github_pending.len() > 5 {
        println!("    ... and {} more", github_pending.len() - 5);
    }

    println!("\nAzure DevOps:");
    println!("  Pending tasks: {}", azure_pending.len());
    for task in azure_pending.iter().take(5) {
        println!("    - [{}] #{}: {}",
            task.id.map(|i| i.to_string()).unwrap_or_else(|| "?".to_string()),
            task.remote_id.as_deref().unwrap_or("?"),
            task.description
        );
    }
    if azure_pending.len() > 5 {
        println!("    ... and {} more", azure_pending.len() - 5);
    }

    if !completed.is_empty() {
        println!("\nCompleted (ready to push):");
        for task in &completed {
            println!("  - [{}] [{}] #{}: {}",
                task.id.map(|i| i.to_string()).unwrap_or_else(|| "?".to_string()),
                task.remote_source.as_deref().unwrap_or("?"),
                task.remote_id.as_deref().unwrap_or("?"),
                task.description
            );
        }
    }

    Ok(())
}

/// Apply conflict resolution strategy
#[allow(dead_code)]
pub fn resolve_conflict(
    strategy: ConflictStrategy,
    local_modified: chrono::DateTime<chrono::Utc>,
    remote_modified: chrono::DateTime<chrono::Utc>,
) -> ConflictResolution {
    match strategy {
        ConflictStrategy::NewestWins => {
            if local_modified > remote_modified {
                ConflictResolution::UseLocal
            } else {
                ConflictResolution::UseRemote
            }
        }
        ConflictStrategy::RemoteWins => ConflictResolution::UseRemote,
        ConflictStrategy::LocalWins => ConflictResolution::UseLocal,
    }
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub enum ConflictResolution {
    UseLocal,
    UseRemote,
}
