//! Git worktree operations
//!
//! This module provides direct git2-based worktree operations,
//! eliminating the need to shell out to tm.

use crate::error::{Result, WfError};
use git2::Repository;
use std::path::{Path, PathBuf};

/// Validate that a path is a valid git worktree
pub fn validate_worktree(path: &Path) -> Result<()> {
    if !path.exists() {
        return Err(WfError::WorktreePathNotFound(path.to_path_buf()));
    }

    match Repository::open(path) {
        Ok(_) => Ok(()),
        Err(_) => Err(WfError::InvalidWorktreePath(path.to_path_buf())),
    }
}

/// Check if worktree has uncommitted changes
pub fn has_uncommitted_changes(path: &Path) -> Result<bool> {
    let repo = Repository::open(path)?;
    let statuses = repo.statuses(None)?;
    Ok(!statuses.is_empty())
}

/// Fetch and update a local branch to match remote
pub fn fetch_and_update_branch(main_repo_path: &Path, branch: &str) -> Result<()> {
    let repo = Repository::open(main_repo_path).map_err(|_| {
        WfError::GitRepoNotFound(main_repo_path.to_path_buf())
    })?;

    let mut remote = repo.find_remote("origin").map_err(|e| {
        WfError::WorktreeCreationFailed {
            path: main_repo_path.to_path_buf(),
            reason: format!("Failed to find remote 'origin': {}", e),
        }
    })?;

    remote.fetch(&[branch], None, None).map_err(|e| {
        WfError::WorktreeCreationFailed {
            path: main_repo_path.to_path_buf(),
            reason: format!("Failed to fetch branch '{}': {}", branch, e),
        }
    })?;

    let remote_ref_name = format!("refs/remotes/origin/{}", branch);
    let remote_ref = repo.find_reference(&remote_ref_name).map_err(|e| {
        WfError::WorktreeCreationFailed {
            path: main_repo_path.to_path_buf(),
            reason: format!("Remote branch '{}' not found: {}", branch, e),
        }
    })?;

    let remote_commit = remote_ref.peel_to_commit().map_err(|e| {
        WfError::WorktreeCreationFailed {
            path: main_repo_path.to_path_buf(),
            reason: format!("Failed to get commit for remote branch: {}", e),
        }
    })?;

    let local_ref_name = format!("refs/heads/{}", branch);
    if let Ok(mut local_ref) = repo.find_reference(&local_ref_name) {
        local_ref
            .set_target(remote_commit.id(), "wf: fast-forward to origin")
            .map_err(|e| WfError::WorktreeCreationFailed {
                path: main_repo_path.to_path_buf(),
                reason: format!("Failed to update local branch '{}': {}", branch, e),
            })?;
    }

    Ok(())
}

/// Create a new git worktree with a new branch
pub fn create_worktree(
    main_repo_path: &Path,
    worktree_path: &Path,
    branch_name: &str,
    base_branch: Option<&str>,
) -> Result<()> {
    let repo = Repository::open(main_repo_path).map_err(|_| {
        WfError::GitRepoNotFound(main_repo_path.to_path_buf())
    })?;

    let base_commit = if let Some(base) = base_branch {
        let base_ref = repo.find_reference(&format!("refs/heads/{}", base))?;
        base_ref.peel_to_commit()?
    } else {
        repo.head()?.peel_to_commit()?
    };

    let branch = repo
        .branch(branch_name, &base_commit, false)
        .map_err(|e| WfError::WorktreeCreationFailed {
            path: worktree_path.to_path_buf(),
            reason: format!("Failed to create branch: {}", e),
        })?;

    // Set upstream tracking configuration
    if let Ok(mut config) = repo.config() {
        let remote_key = format!("branch.{}.remote", branch_name);
        let merge_key = format!("branch.{}.merge", branch_name);
        let merge_ref = format!("refs/heads/{}", branch_name);

        if let Err(e) = config.set_str(&remote_key, "origin") {
            eprintln!("Warning: Could not set branch remote: {}", e);
        }
        if let Err(e) = config.set_str(&merge_key, &merge_ref) {
            eprintln!("Warning: Could not set branch merge ref: {}", e);
        }
    }

    let worktree_name = worktree_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| WfError::WorktreeCreationFailed {
            path: worktree_path.to_path_buf(),
            reason: "Invalid worktree path".to_string(),
        })?;

    repo.worktree(
        worktree_name,
        worktree_path,
        Some(git2::WorktreeAddOptions::new().reference(Some(branch.get()))),
    )
    .map_err(|e| WfError::WorktreeCreationFailed {
        path: worktree_path.to_path_buf(),
        reason: e.to_string(),
    })?;

    Ok(())
}

/// Checkout an existing remote branch as a worktree
pub fn checkout_remote_branch_worktree(
    main_repo_path: &Path,
    worktree_path: &Path,
    branch_name: &str,
) -> Result<()> {
    let repo = Repository::open(main_repo_path).map_err(|_| {
        WfError::GitRepoNotFound(main_repo_path.to_path_buf())
    })?;

    let mut remote = repo.find_remote("origin").map_err(|e| {
        WfError::WorktreeCreationFailed {
            path: worktree_path.to_path_buf(),
            reason: format!("Failed to find remote 'origin': {}", e),
        }
    })?;

    remote.fetch(&[branch_name], None, None).map_err(|e| {
        WfError::WorktreeCreationFailed {
            path: worktree_path.to_path_buf(),
            reason: format!("Failed to fetch branch '{}': {}", branch_name, e),
        }
    })?;

    let remote_ref_name = format!("refs/remotes/origin/{}", branch_name);
    let remote_ref = repo.find_reference(&remote_ref_name).map_err(|e| {
        WfError::WorktreeCreationFailed {
            path: worktree_path.to_path_buf(),
            reason: format!("Remote branch '{}' not found: {}", branch_name, e),
        }
    })?;

    let remote_commit = remote_ref.peel_to_commit().map_err(|e| {
        WfError::WorktreeCreationFailed {
            path: worktree_path.to_path_buf(),
            reason: format!("Failed to get commit for branch: {}", e),
        }
    })?;

    let branch = repo
        .branch(branch_name, &remote_commit, false)
        .map_err(|e| WfError::WorktreeCreationFailed {
            path: worktree_path.to_path_buf(),
            reason: format!("Failed to create local branch: {}", e),
        })?;

    // Set upstream tracking
    if let Ok(mut config) = repo.config() {
        let remote_key = format!("branch.{}.remote", branch_name);
        let merge_key = format!("branch.{}.merge", branch_name);
        let merge_ref = format!("refs/heads/{}", branch_name);

        if let Err(e) = config.set_str(&remote_key, "origin") {
            eprintln!("Warning: Could not set branch remote: {}", e);
        }
        if let Err(e) = config.set_str(&merge_key, &merge_ref) {
            eprintln!("Warning: Could not set branch merge ref: {}", e);
        }
    }

    let worktree_name = worktree_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| WfError::WorktreeCreationFailed {
            path: worktree_path.to_path_buf(),
            reason: "Invalid worktree path".to_string(),
        })?;

    repo.worktree(
        worktree_name,
        worktree_path,
        Some(git2::WorktreeAddOptions::new().reference(Some(branch.get()))),
    )
    .map_err(|e| WfError::WorktreeCreationFailed {
        path: worktree_path.to_path_buf(),
        reason: e.to_string(),
    })?;

    Ok(())
}

/// Remove a git worktree
/// This function is robust against corrupt/missing git metadata
pub fn remove_worktree(path: &Path, force: bool) -> Result<()> {
    // Try to check for uncommitted changes, but don't fail if we can't open the repo
    if !force {
        match has_uncommitted_changes(path) {
            Ok(true) => return Err(WfError::WorktreeHasChanges(path.to_path_buf())),
            Ok(false) => {}
            Err(_) => {
                // Can't open repo - metadata might be corrupt, proceed with cleanup
            }
        }
    }

    // Try to determine main repo path from the worktree
    let main_repo_path = find_main_repo_from_worktree(path);

    // Remove the worktree directory if it exists
    if path.exists() {
        std::fs::remove_dir_all(path).map_err(|e| WfError::WorktreeRemovalFailed {
            path: path.to_path_buf(),
            reason: format!("Failed to remove directory: {}", e),
        })?;
    }

    // Prune stale worktree entries from the main repo
    if let Some(main_path) = main_repo_path {
        prune_stale_worktrees(&main_path);
    }

    Ok(())
}

/// Try to find the main repository path from a worktree path
/// Returns None if we can't determine it (which is fine, we'll skip pruning)
fn find_main_repo_from_worktree(path: &Path) -> Option<PathBuf> {
    // Method 1: Try opening the repo and getting the path from git
    if let Ok(repo) = Repository::open(path) {
        if let Some(main_path) = repo
            .path()
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.parent())
        {
            return Some(main_path.to_path_buf());
        }
    }

    // Method 2: Read the .git file which points to the main repo's worktrees dir
    let git_file = path.join(".git");
    if git_file.is_file() {
        if let Ok(content) = std::fs::read_to_string(&git_file) {
            // Format: "gitdir: /path/to/main/.git/worktrees/worktree-name"
            if let Some(gitdir) = content.strip_prefix("gitdir:") {
                let gitdir = gitdir.trim();
                // Go up from .git/worktrees/name to the main repo
                let gitdir_path = PathBuf::from(gitdir);
                if let Some(main_path) = gitdir_path
                    .parent() // .git/worktrees
                    .and_then(|p| p.parent()) // .git
                    .and_then(|p| p.parent()) // main repo
                {
                    return Some(main_path.to_path_buf());
                }
            }
        }
    }

    // Method 3: Guess based on typical worktree layout
    // Worktrees are usually siblings of the main branch directory
    // e.g., /repo/main is main, /repo/feature/xyz is worktree
    if let Some(parent) = path.parent() {
        // Check siblings for a git repo
        if let Ok(entries) = std::fs::read_dir(parent) {
            for entry in entries.flatten() {
                let entry_path = entry.path();
                if entry_path.is_dir()
                    && entry_path.join(".git").exists()
                    && Repository::open(&entry_path).is_ok()
                {
                    return Some(entry_path);
                }
            }
        }
        // Try parent's parent (for nested level dirs like /repo/feature/xyz)
        if let Some(grandparent) = parent.parent() {
            if let Ok(entries) = std::fs::read_dir(grandparent) {
                for entry in entries.flatten() {
                    let entry_path = entry.path();
                    if entry_path.is_dir()
                        && entry_path.join(".git").exists()
                        && Repository::open(&entry_path).is_ok()
                    {
                        return Some(entry_path);
                    }
                }
            }
        }
    }

    None
}

/// Prune stale worktree entries from a repository
fn prune_stale_worktrees(main_repo_path: &Path) {
    let Ok(main_repo) = Repository::open(main_repo_path) else {
        return;
    };

    let Ok(worktrees) = main_repo.worktrees() else {
        return;
    };

    for wt_name in worktrees.iter().flatten() {
        if let Ok(wt) = main_repo.find_worktree(wt_name) {
            let mut prune_options = git2::WorktreePruneOptions::new();
            prune_options.valid(true);
            let _ = wt.prune(Some(&mut prune_options));
        }
    }
}

/// Get information about a worktree
#[derive(Debug)]
pub struct WorktreeInfo {
    pub path: PathBuf,
    pub branch: Option<String>,
    pub has_uncommitted_changes: bool,
}

pub fn get_worktree_info(path: &Path) -> Result<WorktreeInfo> {
    let repo = Repository::open(path)?;
    let head = repo.head()?;
    let branch_name = head.shorthand().map(String::from);
    let has_changes = has_uncommitted_changes(path)?;

    Ok(WorktreeInfo {
        path: path.to_path_buf(),
        branch: branch_name,
        has_uncommitted_changes: has_changes,
    })
}

/// Convert a name to snake_case (for filesystem paths)
pub fn to_snake_case(s: &str) -> String {
    s.to_lowercase()
        .replace([' ', '-'], "_")
        .split('_')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("_")
}

/// Convert a name to kebab-case (for git branch names)
pub fn to_kebab_case(s: &str) -> String {
    s.to_lowercase()
        .replace([' ', '_'], "-")
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// Extract repository root from main branch path
pub fn get_repo_root(main_repo_path: &Path) -> Result<PathBuf> {
    let parent = main_repo_path
        .parent()
        .ok_or_else(|| WfError::InvalidMainRepoPath(main_repo_path.to_path_buf()))?;

    if !parent.exists() {
        return Err(WfError::InvalidMainRepoPath(main_repo_path.to_path_buf()));
    }

    Ok(parent.to_path_buf())
}

/// Compute worktree path from components
/// Format: <repo_root>/<level>/<id>-<name_snake_case>
pub fn compute_worktree_path(
    main_repo_path: &Path,
    level: &str,
    id: &str,
    name: &str,
) -> Result<PathBuf> {
    let repo_root = get_repo_root(main_repo_path)?;
    let name_snake = to_snake_case(name);
    Ok(repo_root.join(level).join(format!("{}-{}", id, name_snake)))
}

/// Generate branch name from components
/// Format: <level>/<id>-<name_kebab_case>
pub fn generate_branch_name(level: &str, id: &str, name: &str) -> String {
    let name_kebab = to_kebab_case(name);
    format!("{}/{}-{}", level, id, name_kebab)
}

/// List worktrees for a repository
pub fn list_worktrees(main_repo_path: &Path) -> Result<Vec<WorktreeInfo>> {
    let repo = Repository::open(main_repo_path).map_err(|_| {
        WfError::GitRepoNotFound(main_repo_path.to_path_buf())
    })?;

    let worktrees = repo.worktrees()?;
    let mut result = Vec::new();

    for wt_name in worktrees.iter().flatten() {
        if let Ok(wt) = repo.find_worktree(wt_name) {
            if let Some(path) = wt.path().parent() {
                if let Ok(info) = get_worktree_info(path) {
                    result.push(info);
                }
            }
        }
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_to_snake_case() {
        assert_eq!(to_snake_case("Auth System"), "auth_system");
        assert_eq!(to_snake_case("API-Gateway"), "api_gateway");
        assert_eq!(to_snake_case("simple"), "simple");
        assert_eq!(to_snake_case("Multi  Space"), "multi_space");
        assert_eq!(to_snake_case("Mixed-Case_Input"), "mixed_case_input");
        assert_eq!(to_snake_case("UPPERCASE"), "uppercase");
    }

    #[test]
    fn test_to_kebab_case() {
        assert_eq!(to_kebab_case("Auth System"), "auth-system");
        assert_eq!(to_kebab_case("API_Gateway"), "api-gateway");
        assert_eq!(to_kebab_case("simple"), "simple");
        assert_eq!(to_kebab_case("Multi  Space"), "multi-space");
        assert_eq!(to_kebab_case("Mixed-Case_Input"), "mixed-case-input");
        assert_eq!(to_kebab_case("UPPERCASE"), "uppercase");
        assert_eq!(to_kebab_case("nem plonn"), "nem-plonn");
    }

    #[test]
    fn test_generate_branch_name() {
        assert_eq!(
            generate_branch_name("feature", "JIRA-123", "auth"),
            "feature/JIRA-123-auth"
        );
        assert_eq!(
            generate_branch_name("fix", "BUG-456", "database"),
            "fix/BUG-456-database"
        );
        assert_eq!(
            generate_branch_name("chore", "TASK-1", "cleanup"),
            "chore/TASK-1-cleanup"
        );
        assert_eq!(
            generate_branch_name("feature", "83772", "nem plonn"),
            "feature/83772-nem-plonn"
        );
    }
}
