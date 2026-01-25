mod cli;
mod config;
mod content;
mod error;
mod finish;
mod git;
mod session;
mod sync;
mod taskwarrior;
mod worktree;

use clap::Parser;
use cli::{Cli, Commands, ConfigAction, SyncSource, WorktreeAction};
use error::{Result, WfError};
use std::path::PathBuf;

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("Error: {}", e);
        std::process::exit(1);
    }
}

async fn run() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Sync { source } => {
            let config = config::load_config()?;
            match source {
                SyncSource::GitHub => sync::sync_github(&config).await?,
                SyncSource::Azure => sync::sync_azure(&config).await?,
                SyncSource::All => sync::sync_all(&config).await?,
            }
        }
        Commands::Link { task_filter } => {
            worktree::link_task(&task_filter).await?;
        }
        Commands::Start { task_filter } => {
            let worktree_path = worktree::link_task(&task_filter).await?;
            session::start_session(&task_filter, &worktree_path)?;
        }
        Commands::Switch { task_filter } => {
            session::switch_to_session(&task_filter)?;
        }
        Commands::Push { task_filter } => {
            let config = config::load_config()?;
            sync::push_changes(&config, task_filter.as_deref()).await?;
        }
        Commands::Status => {
            sync::show_status().await?;
        }
        Commands::Config { action } => match action {
            ConfigAction::Init => {
                let path = config::init_config()?;
                println!("Created configuration at: {}", path.display());
                println!("Edit the file to configure your sources.");
            }
            ConfigAction::Show => {
                let config = config::load_config()?;
                println!("{}", toml::to_string_pretty(&config)?);
            }
            ConfigAction::Edit => {
                let path = config::get_config_file_path()?;
                let editor = std::env::var("EDITOR").unwrap_or_else(|_| "vi".to_string());
                std::process::Command::new(&editor)
                    .arg(&path)
                    .status()?;
            }
        },
        Commands::Show {
            task_filter,
            body_only,
            comments_only,
            refresh,
        } => {
            let config = config::load_config()?;
            let task = resolve_task_filter(task_filter.as_deref())?;

            // Fetch content
            content::fetch_content(&config, &task, refresh).await?;

            // Display
            let uuid = task
                .uuid
                .as_ref()
                .ok_or_else(|| WfError::Content("Task has no UUID".into()))?;
            let paths = content::ContentPaths::for_task(uuid)?;
            content::display::display_content(&task, &paths, body_only, comments_only)?;
        }
        Commands::Edit { task_filter, push } => {
            let config = config::load_config()?;
            let task = resolve_task_filter(task_filter.as_deref())?;

            // Ensure content is fetched
            content::fetch_content(&config, &task, false).await?;

            let uuid = task
                .uuid
                .as_ref()
                .ok_or_else(|| WfError::Content("Task has no UUID".into()))?;
            let paths = content::ContentPaths::for_task(uuid)?;

            // Open editor
            let editor = std::env::var("EDITOR").unwrap_or_else(|_| "vim".to_string());
            let status = std::process::Command::new(&editor)
                .arg(&paths.body_file)
                .status()?;

            if !status.success() {
                return Err(WfError::Command("Editor exited with error".into()));
            }

            // Update modification time in meta
            if let Ok(mut meta) = content::storage::load_meta(&paths) {
                meta.body_modified_local = Some(chrono::Utc::now());
                content::storage::save_meta(&paths, &meta)?;
            }

            println!("Body saved locally.");

            // Push if requested
            if push {
                println!("Pushing to remote...");
                content::push_body(&config, &task).await?;
                println!("Pushed successfully.");
            } else {
                println!(
                    "Run 'wf edit {} --push' to sync to remote.",
                    task.remote_id.as_deref().unwrap_or("")
                );
            }
        }
        Commands::Comment {
            task_filter,
            message,
        } => {
            let config = config::load_config()?;
            let task = resolve_task_filter(task_filter.as_deref())?;

            let body = if let Some(msg) = message {
                msg
            } else {
                // Open editor for comment
                let temp_file = std::env::temp_dir().join("wf-comment.md");
                std::fs::write(&temp_file, "")?;

                let editor = std::env::var("EDITOR").unwrap_or_else(|_| "vim".to_string());
                let status = std::process::Command::new(&editor)
                    .arg(&temp_file)
                    .status()?;

                if !status.success() {
                    return Err(WfError::Command("Editor exited with error".into()));
                }

                let content = std::fs::read_to_string(&temp_file)?;
                std::fs::remove_file(&temp_file).ok();

                if content.trim().is_empty() {
                    println!("Empty comment, aborting.");
                    return Ok(());
                }

                content
            };

            println!("Adding comment...");
            let comment = content::add_comment(&config, &task, &body).await?;
            println!("Comment added by @{}", comment.author);
        }
        Commands::Worktree { action } => match action {
            WorktreeAction::Add {
                project,
                main_repo_path,
                level,
                id,
                name,
                branch,
                base,
            } => {
                worktree::worktree_add(project, main_repo_path, level, id, name, branch, base)?;
            }
            WorktreeAction::List { project, format } => {
                worktree::worktree_list(project, format)?;
            }
            WorktreeAction::Remove {
                task_filter,
                force,
                complete_task,
            } => {
                worktree::worktree_remove(&task_filter, force, complete_task)?;
            }
        },
        Commands::Finish {
            task_filter,
            commit_type,
            scope,
            no_ai,
            dry_run,
            base,
            cleanup,
        } => {
            let config = config::load_config()?;
            let task = resolve_task_filter(task_filter.as_deref())?;

            // Get worktree path from task
            let worktree_path = task
                .worktree_path
                .as_ref()
                .ok_or_else(|| {
                    WfError::Finish("Task has no worktree. Run 'wf link' or 'wf start' first.".into())
                })?;

            let options = finish::FinishOptions {
                commit_type,
                scope,
                no_ai,
                dry_run,
                base_branch: base,
            };

            let result = finish::finish_task(&config, &task, &PathBuf::from(worktree_path), options)?;

            if !dry_run {
                println!("\nFinished task: {}", task.description);
                println!("Commit: {}", result.commit_hash);

                if cleanup {
                    let pm_project = task.pm_project.as_deref().unwrap_or("default");
                    println!("\nCleaning up...");
                    worktree::cleanup_task(&task, pm_project, false)?;
                    println!("Cleanup complete.");
                }
            }
        }
        Commands::Cleanup {
            task_filter,
            force,
            complete_task,
        } => {
            let task = resolve_task_filter(task_filter.as_deref())?;
            let pm_project = task.pm_project.as_deref().unwrap_or("default");

            println!("Cleaning up task: {}", task.description);
            worktree::cleanup_task(&task, pm_project, force)?;

            if complete_task {
                if let Some(ref uuid) = task.uuid {
                    taskwarrior::complete_task(uuid)?;
                    println!("Task marked as completed.");
                }
            }

            println!("Cleanup complete.");
        }
    }

    Ok(())
}

/// Resolve task filter to a task, auto-detecting from session if not provided
fn resolve_task_filter(filter: Option<&str>) -> Result<taskwarrior::Task> {
    if let Some(f) = filter {
        // Try remote_id first
        if let Some(task) = taskwarrior::find_task_by_remote_id(f)? {
            return Ok(task);
        }
        // Try as taskwarrior filter
        let tasks = taskwarrior::export_tasks(Some(f))?;
        tasks
            .into_iter()
            .next()
            .ok_or_else(|| WfError::TaskNotFound(f.to_string()))
    } else {
        // Auto-detect from session
        session::find_task_from_session()?.ok_or_else(|| {
            WfError::Session("Could not detect task from current tmux session".into())
        })
    }
}
