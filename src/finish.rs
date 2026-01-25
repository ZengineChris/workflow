//! Finish command implementation
//!
//! Automates the final step of a trunk-based workflow:
//! 1. Fetch and rebase onto latest main
//! 2. Squash all task commits into one
//! 3. Generate a conventional commit message (optionally AI-assisted)
//! 4. Open editor for final review
//! 5. Create the squashed commit

use crate::cli::CommitType;
use crate::config::schema::{Config, FinishConfig};
use crate::error::{Result, WfError};
use crate::taskwarrior::Task;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// Options for the finish command
pub struct FinishOptions {
    pub commit_type: Option<CommitType>,
    pub scope: Option<String>,
    pub no_ai: bool,
    pub dry_run: bool,
    pub base_branch: String,
}

/// Result of a successful finish operation
pub struct FinishResult {
    pub commit_hash: String,
    pub commit_message: String,
    pub files_changed: usize,
    pub insertions: usize,
    pub deletions: usize,
}

/// Diff statistics
struct DiffStat {
    files_changed: usize,
    insertions: usize,
    deletions: usize,
}

// =============================================================================
// Git Helper Functions
// =============================================================================

/// Get the current branch name
fn get_current_branch(worktree_path: &Path) -> Result<String> {
    let output = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(worktree_path)
        .output()?;

    if !output.status.success() {
        return Err(WfError::Finish("Failed to get current branch".into()));
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Count commits ahead of base branch
fn commits_ahead_of_base(worktree_path: &Path, base_branch: &str) -> Result<usize> {
    let range = format!("origin/{}..HEAD", base_branch);
    let output = Command::new("git")
        .args(["rev-list", "--count", &range])
        .current_dir(worktree_path)
        .output()?;

    if !output.status.success() {
        return Err(WfError::Finish(format!(
            "Failed to count commits ahead of {}",
            base_branch
        )));
    }

    let count_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
    count_str
        .parse()
        .map_err(|_| WfError::Finish("Failed to parse commit count".into()))
}

/// Fetch a branch from origin
fn fetch_branch(worktree_path: &Path, branch: &str) -> Result<()> {
    let output = Command::new("git")
        .args(["fetch", "origin", branch])
        .current_dir(worktree_path)
        .output()?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(WfError::Finish(format!("Failed to fetch {}: {}", branch, stderr)));
    }

    Ok(())
}

/// Rebase current branch onto origin/<base>
fn rebase_onto(worktree_path: &Path, base_branch: &str) -> Result<()> {
    let target = format!("origin/{}", base_branch);
    let output = Command::new("git")
        .args(["rebase", &target])
        .current_dir(worktree_path)
        .output()?;

    if !output.status.success() {
        // Check if it's a conflict
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("CONFLICT") || stderr.contains("conflict") {
            // Abort the rebase
            let _ = Command::new("git")
                .args(["rebase", "--abort"])
                .current_dir(worktree_path)
                .output();
            return Err(WfError::RebaseConflict);
        }
        return Err(WfError::Finish(format!("Rebase failed: {}", stderr)));
    }

    Ok(())
}

/// Soft reset to origin/<base> (squash prep)
fn soft_reset_to(worktree_path: &Path, base_branch: &str) -> Result<()> {
    let target = format!("origin/{}", base_branch);
    let output = Command::new("git")
        .args(["reset", "--soft", &target])
        .current_dir(worktree_path)
        .output()?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(WfError::Finish(format!("Soft reset failed: {}", stderr)));
    }

    Ok(())
}

/// Stage all changes
fn stage_all(worktree_path: &Path) -> Result<()> {
    let output = Command::new("git")
        .args(["add", "-A"])
        .current_dir(worktree_path)
        .output()?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(WfError::Finish(format!("Failed to stage changes: {}", stderr)));
    }

    Ok(())
}

/// Commit with message from file
fn commit_with_file(worktree_path: &Path, message_file: &Path) -> Result<String> {
    let output = Command::new("git")
        .args(["commit", "-F", &message_file.to_string_lossy()])
        .current_dir(worktree_path)
        .output()?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(WfError::Finish(format!("Commit failed: {}", stderr)));
    }

    // Get the new commit hash
    let hash_output = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(worktree_path)
        .output()?;

    Ok(String::from_utf8_lossy(&hash_output.stdout)
        .trim()
        .to_string())
}

/// Get diff stat against base branch
fn get_diff_stat(worktree_path: &Path, base_branch: &str) -> Result<DiffStat> {
    let range = format!("origin/{}..HEAD", base_branch);
    let output = Command::new("git")
        .args(["diff", "--shortstat", &range])
        .current_dir(worktree_path)
        .output()?;

    if !output.status.success() {
        return Ok(DiffStat {
            files_changed: 0,
            insertions: 0,
            deletions: 0,
        });
    }

    let stat_str = String::from_utf8_lossy(&output.stdout);
    parse_shortstat(&stat_str)
}

/// Parse git diff --shortstat output
fn parse_shortstat(stat: &str) -> Result<DiffStat> {
    let mut files = 0;
    let mut insertions = 0;
    let mut deletions = 0;

    // Format: " 5 files changed, 120 insertions(+), 45 deletions(-)"
    for part in stat.split(',') {
        let part = part.trim();
        if part.contains("file") {
            if let Some(num) = part.split_whitespace().next() {
                files = num.parse().unwrap_or(0);
            }
        } else if part.contains("insertion") {
            if let Some(num) = part.split_whitespace().next() {
                insertions = num.parse().unwrap_or(0);
            }
        } else if part.contains("deletion") {
            if let Some(num) = part.split_whitespace().next() {
                deletions = num.parse().unwrap_or(0);
            }
        }
    }

    Ok(DiffStat {
        files_changed: files,
        insertions,
        deletions,
    })
}

/// Get diff content for AI context (truncated)
fn get_diff_for_context(worktree_path: &Path, base_branch: &str, max_lines: usize) -> Result<String> {
    let range = format!("origin/{}..HEAD", base_branch);
    let output = Command::new("git")
        .args(["diff", &range])
        .current_dir(worktree_path)
        .output()?;

    let diff = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = diff.lines().take(max_lines).collect();

    let mut result = lines.join("\n");
    if diff.lines().count() > max_lines {
        result.push_str("\n... (truncated)");
    }

    Ok(result)
}

/// Get diff stat summary string
fn get_diff_stat_summary(worktree_path: &Path, base_branch: &str) -> Result<String> {
    let range = format!("origin/{}..HEAD", base_branch);
    let output = Command::new("git")
        .args(["diff", "--stat", &range])
        .current_dir(worktree_path)
        .output()?;

    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// Check if worktree has uncommitted changes
fn has_uncommitted_changes(worktree_path: &Path) -> Result<bool> {
    let output = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(worktree_path)
        .output()?;

    Ok(!output.stdout.is_empty())
}

// =============================================================================
// Message Generation
// =============================================================================

/// Generate commit message using template
fn generate_template_message(
    task: &Task,
    commit_type: Option<CommitType>,
    scope: Option<&str>,
    diff_stat: &DiffStat,
) -> String {
    let type_str = commit_type
        .map(|t| t.as_str())
        .unwrap_or("feat");

    let scope_part = scope
        .map(|s| format!("({})", s))
        .unwrap_or_default();

    let description = &task.description;
    let remote_id = task.remote_id.as_deref().unwrap_or("unknown");
    let remote_source = task.remote_source.as_deref().unwrap_or("unknown");
    let remote_url = task.remote_url.as_deref().unwrap_or("");

    format!(
        r#"{}{}: {}

Closes #{}

# Task: {}
# Remote: {} #{}
# URL: {}
#
# Files changed: {}
# Insertions: +{}, Deletions: -{}
#
# Lines starting with # will be removed.
"#,
        type_str,
        scope_part,
        description,
        remote_id,
        description,
        remote_source,
        remote_id,
        remote_url,
        diff_stat.files_changed,
        diff_stat.insertions,
        diff_stat.deletions,
    )
}

/// Generate AI prompt for commit message
fn generate_ai_prompt(
    task: &Task,
    diff_stat_summary: &str,
    diff_content: &str,
) -> String {
    let description = &task.description;
    let remote_id = task.remote_id.as_deref().unwrap_or("unknown");
    let remote_source = task.remote_source.as_deref().unwrap_or("unknown");
    let remote_url = task.remote_url.as_deref().unwrap_or("");

    format!(
        r#"Generate a conventional commit message for these changes.

Task: {}
Remote: {} #{}
URL: {}

Diff summary:
{}

Changes:
{}

Format: type(scope): description
Types: feat, fix, chore, docs, refactor, test, perf, style, ci

Output ONLY the commit message, nothing else.
"#,
        description,
        remote_source,
        remote_id,
        remote_url,
        diff_stat_summary,
        diff_content,
    )
}

/// Generate commit message using AI command
fn generate_ai_message(
    config: &FinishConfig,
    task: &Task,
    worktree_path: &Path,
    base_branch: &str,
) -> Result<String> {
    let ai_command = config
        .ai_command
        .as_ref()
        .ok_or_else(|| WfError::AiCommandFailed("No AI command configured".into()))?;

    let diff_stat_summary = get_diff_stat_summary(worktree_path, base_branch)?;
    let diff_content = get_diff_for_context(worktree_path, base_branch, 200)?;
    let prompt = generate_ai_prompt(task, &diff_stat_summary, &diff_content);

    // Parse the command (handle "ollama run codellama" style commands)
    let parts: Vec<&str> = ai_command.split_whitespace().collect();
    if parts.is_empty() {
        return Err(WfError::AiCommandFailed("Empty AI command".into()));
    }

    let mut cmd = Command::new(parts[0]);
    if parts.len() > 1 {
        cmd.args(&parts[1..]);
    }

    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| WfError::AiCommandFailed(format!("Failed to spawn AI command: {}", e)))?;

    // Write prompt to stdin
    if let Some(stdin) = child.stdin.as_mut() {
        stdin
            .write_all(prompt.as_bytes())
            .map_err(|e| WfError::AiCommandFailed(format!("Failed to write to AI stdin: {}", e)))?;
    }

    let output = child
        .wait_with_output()
        .map_err(|e| WfError::AiCommandFailed(format!("AI command failed: {}", e)))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(WfError::AiCommandFailed(format!(
            "AI command exited with error: {}",
            stderr
        )));
    }

    let message = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if message.is_empty() {
        return Err(WfError::AiCommandFailed("AI returned empty message".into()));
    }

    Ok(message)
}

/// Open editor and get final commit message
fn open_editor_for_message(config: &FinishConfig, draft_message: &str) -> Result<String> {
    let editor = config
        .editor
        .clone()
        .or_else(|| std::env::var("EDITOR").ok())
        .unwrap_or_else(|| "nvim".to_string());

    // Create temp file with draft message
    let temp_dir = std::env::temp_dir();
    let temp_file = temp_dir.join("wf-commit-msg.txt");
    std::fs::write(&temp_file, draft_message)?;

    // Open editor
    let status = Command::new(&editor)
        .arg(&temp_file)
        .status()?;

    if !status.success() {
        std::fs::remove_file(&temp_file).ok();
        return Err(WfError::Command(format!("Editor '{}' exited with error", editor)));
    }

    // Read edited message
    let edited = std::fs::read_to_string(&temp_file)?;
    std::fs::remove_file(&temp_file).ok();

    // Remove comment lines and check if message is empty
    let final_message: String = edited
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string();

    if final_message.is_empty() {
        return Err(WfError::EditorAborted);
    }

    Ok(final_message)
}

// =============================================================================
// Main Finish Function
// =============================================================================

/// Execute the finish workflow
pub fn finish_task(
    config: &Config,
    task: &Task,
    worktree_path: &Path,
    options: FinishOptions,
) -> Result<FinishResult> {
    let base_branch = &options.base_branch;

    // Step 1: Validate worktree exists
    if !worktree_path.exists() {
        return Err(WfError::WorktreePathNotFound(worktree_path.to_path_buf()));
    }

    // Step 2: Check we're not on base branch
    let current_branch = get_current_branch(worktree_path)?;
    if current_branch == *base_branch {
        return Err(WfError::CannotFinishOnBaseBranch(base_branch.clone()));
    }

    // Step 3: Check for uncommitted changes
    if has_uncommitted_changes(worktree_path)? {
        return Err(WfError::UncommittedChangesForFinish);
    }

    // Step 4: Fetch base branch
    println!("Fetching origin/{}...", base_branch);
    if !options.dry_run {
        fetch_branch(worktree_path, base_branch)?;
    }

    // Step 5: Check commits ahead of base
    let commits_ahead = if options.dry_run {
        // In dry run, we still want to show the count
        commits_ahead_of_base(worktree_path, base_branch).unwrap_or(0)
    } else {
        commits_ahead_of_base(worktree_path, base_branch)?
    };

    if commits_ahead == 0 {
        return Err(WfError::NoCommitsToSquash(base_branch.clone()));
    }

    println!("Found {} commit(s) to squash", commits_ahead);

    // Step 6: Rebase onto base
    println!("Rebasing onto origin/{}...", base_branch);
    if !options.dry_run {
        rebase_onto(worktree_path, base_branch)?;
    }

    // Step 7: Get diff stats for message generation
    let diff_stat = get_diff_stat(worktree_path, base_branch)?;

    // Step 8: Generate commit message
    println!("Generating commit message...");
    let draft_message = if !options.no_ai && config.finish.ai_command.is_some() {
        match generate_ai_message(&config.finish, task, worktree_path, base_branch) {
            Ok(msg) => {
                println!("AI-generated message ready for review");
                msg
            }
            Err(e) => {
                eprintln!("AI generation failed: {}. Falling back to template.", e);
                generate_template_message(task, options.commit_type, options.scope.as_deref(), &diff_stat)
            }
        }
    } else {
        generate_template_message(task, options.commit_type, options.scope.as_deref(), &diff_stat)
    };

    if options.dry_run {
        println!("\n--- Dry run: would create commit with message ---");
        println!("{}", draft_message);
        println!("--- End dry run ---\n");
        return Ok(FinishResult {
            commit_hash: "dry-run".to_string(),
            commit_message: draft_message,
            files_changed: diff_stat.files_changed,
            insertions: diff_stat.insertions,
            deletions: diff_stat.deletions,
        });
    }

    // Step 9: Open editor for final review
    let final_message = open_editor_for_message(&config.finish, &draft_message)?;

    // Step 10: Soft reset and create squashed commit
    println!("Squashing commits...");
    soft_reset_to(worktree_path, base_branch)?;
    stage_all(worktree_path)?;

    // Write message to temp file for commit
    let temp_dir = std::env::temp_dir();
    let msg_file = temp_dir.join("wf-final-commit-msg.txt");
    std::fs::write(&msg_file, &final_message)?;

    let commit_hash = commit_with_file(worktree_path, &msg_file)?;
    std::fs::remove_file(&msg_file).ok();

    // Get final diff stats
    let final_stat = get_diff_stat(worktree_path, base_branch)?;

    println!("\nCommit {} created successfully!", commit_hash);
    println!(
        "  {} file(s) changed, +{} insertions, -{} deletions",
        final_stat.files_changed, final_stat.insertions, final_stat.deletions
    );

    Ok(FinishResult {
        commit_hash,
        commit_message: final_message,
        files_changed: final_stat.files_changed,
        insertions: final_stat.insertions,
        deletions: final_stat.deletions,
    })
}
