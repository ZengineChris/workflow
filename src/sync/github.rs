use crate::config::schema::GitHubConfig;
use crate::error::{Result, WfError};
use crate::taskwarrior::{self, Task};
use crate::worktree;
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, USER_AGENT};
use serde::{Deserialize, Serialize};
use std::process::Command;

const GITHUB_API_BASE: &str = "https://api.github.com";

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct GitHubIssue {
    number: u64,
    title: String,
    body: Option<String>,
    html_url: String,
    url: String,
    state: String,
    labels: Vec<GitHubLabel>,
    pull_request: Option<GitHubPullRequestRef>,
    updated_at: String,
}

#[derive(Debug, Deserialize)]
struct GitHubLabel {
    name: String,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct GitHubPullRequestRef {
    url: String,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct GitHubPullRequest {
    number: u64,
    title: String,
    body: Option<String>,
    html_url: String,
    url: String,
    state: String,
    draft: bool,
    updated_at: String,
    head: GitHubPullRequestHead,
    /// Set when PR is merged (null if not merged)
    merged_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GitHubPullRequestHead {
    #[serde(rename = "ref")]
    branch: String,
}

#[derive(Debug, Serialize)]
struct UpdateIssueRequest {
    state: String,
}

/// GitHub comment structure
#[derive(Debug, Deserialize)]
pub struct GitHubComment {
    pub id: u64,
    pub body: String,
    pub user: GitHubUser,
    pub created_at: String,
    pub updated_at: String,
    pub url: String,
}

#[derive(Debug, Deserialize)]
pub struct GitHubUser {
    pub login: String,
}

#[derive(Debug, Serialize)]
struct UpdateIssueBodyRequest {
    body: String,
}

#[derive(Debug, Serialize)]
struct CreateCommentRequest {
    body: String,
}

/// Get GitHub token from configured command
pub fn get_token(token_command: &str) -> Result<String> {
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

/// Create HTTP client with GitHub auth headers
pub fn create_client(token: &str) -> Result<reqwest::Client> {
    let mut headers = HeaderMap::new();
    headers.insert(
        AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {}", token))
            .map_err(|e| WfError::GitHub(e.to_string()))?,
    );
    headers.insert(
        USER_AGENT,
        HeaderValue::from_static("wf-cli/0.1.0"),
    );
    headers.insert(
        "Accept",
        HeaderValue::from_static("application/vnd.github+json"),
    );
    headers.insert(
        "X-GitHub-Api-Version",
        HeaderValue::from_static("2022-11-28"),
    );

    reqwest::Client::builder()
        .default_headers(headers)
        .build()
        .map_err(|e| WfError::Http(e))
}

/// Sync all configured GitHub repositories
pub async fn sync(config: &GitHubConfig) -> Result<()> {
    let token = get_token(&config.token_command)?;
    let client = create_client(&token)?;

    for repo in &config.repos {
        println!("  Syncing {}/{}...", repo.owner, repo.repo);

        if repo.sync_issues {
            sync_issues(&client, &repo.owner, &repo.repo, &repo.pm_project, &config.username).await?;
            // Check for closed issues and clean up local tasks
            sync_closed_issues(&client, &repo.owner, &repo.repo, &repo.pm_project, &config.username).await?;
        }

        if repo.sync_prs {
            sync_pull_requests(&client, &repo.owner, &repo.repo, &repo.pm_project, &config.username).await?;
            // Check for merged PRs and clean up
            sync_merged_prs(&client, &repo.owner, &repo.repo, &repo.pm_project).await?;
        }
    }

    Ok(())
}

/// Sync issues from a repository
async fn sync_issues(
    client: &reqwest::Client,
    owner: &str,
    repo: &str,
    pm_project: &str,
    username: &str,
) -> Result<()> {
    let url = format!(
        "{}/repos/{}/{}/issues?state=open&assignee={}",
        GITHUB_API_BASE, owner, repo, username
    );

    let response = client.get(&url).send().await?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(WfError::GitHub(format!(
            "Failed to fetch issues: {} - {}",
            status, body
        )));
    }

    let issues: Vec<GitHubIssue> = response.json().await?;

    for issue in issues {
        // Skip pull requests (they appear in issues endpoint too)
        if issue.pull_request.is_some() {
            continue;
        }

        sync_issue_to_taskwarrior(&issue, pm_project, owner, repo)?;
    }

    Ok(())
}

/// Sync pull requests from a repository
async fn sync_pull_requests(
    client: &reqwest::Client,
    owner: &str,
    repo: &str,
    pm_project: &str,
    _username: &str,
) -> Result<()> {
    let url = format!(
        "{}/repos/{}/{}/pulls?state=open",
        GITHUB_API_BASE, owner, repo
    );

    let response = client.get(&url).send().await?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(WfError::GitHub(format!(
            "Failed to fetch PRs: {} - {}",
            status, body
        )));
    }

    let prs: Vec<GitHubPullRequest> = response.json().await?;

    // Filter to PRs where the user is the author or assignee
    for pr in prs {
        // For now sync all open PRs; could add author filtering if needed
        sync_pr_to_taskwarrior(&pr, pm_project, owner, repo)?;
    }

    Ok(())
}

/// Sync merged PRs - detect and clean up local tasks for merged PRs
async fn sync_merged_prs(
    client: &reqwest::Client,
    owner: &str,
    repo: &str,
    pm_project: &str,
) -> Result<()> {
    // Fetch recently closed PRs (sorted by updated, most recent first)
    let url = format!(
        "{}/repos/{}/{}/pulls?state=closed&sort=updated&direction=desc&per_page=50",
        GITHUB_API_BASE, owner, repo
    );

    let response = client.get(&url).send().await?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(WfError::GitHub(format!(
            "Failed to fetch closed PRs: {} - {}",
            status, body
        )));
    }

    let prs: Vec<GitHubPullRequest> = response.json().await?;

    for pr in prs {
        // Only process merged PRs (merged_at is set)
        if pr.merged_at.is_none() {
            continue;
        }

        let remote_id = format!("pr-{}", pr.number);

        // Check if we have a pending local task for this PR
        if let Some(task) = taskwarrior::find_task_by_remote("github", &remote_id)? {
            println!("    PR #{} was merged, cleaning up...", pr.number);

            // Clean up the task (worktree, session, mark complete)
            if let Err(e) = worktree::cleanup_merged_task(&task, pm_project) {
                eprintln!("    Warning: cleanup failed for PR #{}: {}", pr.number, e);
            } else {
                println!("    Cleaned up merged PR #{}: {}", pr.number, task.description);
            }
        }
    }

    Ok(())
}

/// Sync closed issues - detect and complete local tasks for closed issues
async fn sync_closed_issues(
    client: &reqwest::Client,
    owner: &str,
    repo: &str,
    pm_project: &str,
    username: &str,
) -> Result<()> {
    // Fetch recently closed issues assigned to the user
    let url = format!(
        "{}/repos/{}/{}/issues?state=closed&assignee={}&sort=updated&direction=desc&per_page=50",
        GITHUB_API_BASE, owner, repo, username
    );

    let response = client.get(&url).send().await?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(WfError::GitHub(format!(
            "Failed to fetch closed issues: {} - {}",
            status, body
        )));
    }

    let issues: Vec<GitHubIssue> = response.json().await?;

    for issue in issues {
        // Skip PRs (they appear in issues endpoint too)
        if issue.pull_request.is_some() {
            continue;
        }

        let remote_id = format!("issue-{}", issue.number);

        // Check if we have a pending local task for this issue
        if let Some(task) = taskwarrior::find_task_by_remote("github", &remote_id)? {
            println!("    Issue #{} was closed, cleaning up...", issue.number);

            // Clean up the task (worktree, session, mark complete)
            if let Err(e) = worktree::cleanup_merged_task(&task, pm_project) {
                eprintln!("    Warning: cleanup failed for issue #{}: {}", issue.number, e);
            } else {
                println!("    Cleaned up closed issue #{}: {}", issue.number, task.description);
            }
        }
    }

    Ok(())
}

/// Sync a GitHub issue to Taskwarrior
fn sync_issue_to_taskwarrior(
    issue: &GitHubIssue,
    pm_project: &str,
    owner: &str,
    repo: &str,
) -> Result<()> {
    let remote_id = format!("issue-{}", issue.number);

    // Check if task already exists
    if let Some(existing) = taskwarrior::find_task_by_remote("github", &remote_id)? {
        // Update if needed
        println!("    Issue #{} already synced", issue.number);
        if let Some(uuid) = &existing.uuid {
            // Update description if changed
            if existing.description != issue.title {
                taskwarrior::update_task(
                    uuid,
                    &[("description", &issue.title)],
                )?;
            }
        }
        return Ok(());
    }

    // Create new task
    let mut tags: Vec<String> = issue.labels.iter().map(|l| l.name.clone()).collect();
    tags.push("github".to_string());
    tags.push("issue".to_string());

    let task = Task::new(issue.title.clone())
        .with_remote_source("github")
        .with_remote_id(&remote_id)
        .with_remote_url(&issue.html_url)
        .with_api_url(&issue.url)
        .with_pm_project(pm_project)
        .with_project(&format!("{}/{}", owner, repo))
        .with_tags(tags)
        .mark_synced();

    taskwarrior::import_task(&task)?;
    println!("    Created task for issue #{}: {}", issue.number, issue.title);

    Ok(())
}

/// Sync a GitHub PR to Taskwarrior
fn sync_pr_to_taskwarrior(
    pr: &GitHubPullRequest,
    pm_project: &str,
    owner: &str,
    repo: &str,
) -> Result<()> {
    let remote_id = format!("pr-{}", pr.number);

    // Check if task already exists
    if let Some(existing) = taskwarrior::find_task_by_remote("github", &remote_id)? {
        println!("    PR #{} already synced", pr.number);
        if let Some(uuid) = &existing.uuid {
            if existing.description != pr.title {
                taskwarrior::update_task(
                    uuid,
                    &[("description", &pr.title)],
                )?;
            }
        }
        return Ok(());
    }

    // Create new task
    let mut tags = vec!["github".to_string(), "pr".to_string()];
    if pr.draft {
        tags.push("draft".to_string());
    }

    let task = Task::new(pr.title.clone())
        .with_remote_source("github")
        .with_remote_id(&remote_id)
        .with_remote_url(&pr.html_url)
        .with_api_url(&pr.url)
        .with_pm_project(pm_project)
        .with_project(&format!("{}/{}", owner, repo))
        .with_tags(tags)
        .with_pr_state(&pr.state)
        .with_remote_branch(&pr.head.branch)
        .mark_synced();

    taskwarrior::import_task(&task)?;
    println!("    Created task for PR #{}: {}", pr.number, pr.title);

    Ok(())
}

/// Close a GitHub issue
pub async fn close_issue(api_url: &str, token: &str) -> Result<()> {
    let client = create_client(token)?;

    let request = UpdateIssueRequest {
        state: "closed".to_string(),
    };

    let response = client
        .patch(api_url)
        .json(&request)
        .send()
        .await?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(WfError::GitHub(format!(
            "Failed to close issue: {} - {}",
            status, body
        )));
    }

    Ok(())
}

/// Fetch issue/PR details including body
pub async fn fetch_issue_details(
    client: &reqwest::Client,
    owner: &str,
    repo: &str,
    issue_number: u64,
) -> Result<(String, Option<String>)> {
    let url = format!(
        "{}/repos/{}/{}/issues/{}",
        GITHUB_API_BASE, owner, repo, issue_number
    );

    let response = client.get(&url).send().await?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(WfError::GitHub(format!(
            "Failed to fetch issue: {} - {}",
            status, body
        )));
    }

    let issue: GitHubIssue = response.json().await?;
    Ok((issue.title, issue.body))
}

/// Fetch comments for an issue/PR
pub async fn fetch_comments(
    client: &reqwest::Client,
    owner: &str,
    repo: &str,
    issue_number: u64,
) -> Result<Vec<GitHubComment>> {
    let url = format!(
        "{}/repos/{}/{}/issues/{}/comments",
        GITHUB_API_BASE, owner, repo, issue_number
    );

    let response = client.get(&url).send().await?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(WfError::GitHub(format!(
            "Failed to fetch comments: {} - {}",
            status, body
        )));
    }

    let comments: Vec<GitHubComment> = response.json().await?;
    Ok(comments)
}

/// Update issue/PR body
pub async fn update_issue_body(
    client: &reqwest::Client,
    api_url: &str,
    body: &str,
) -> Result<()> {
    let request = UpdateIssueBodyRequest {
        body: body.to_string(),
    };

    let response = client
        .patch(api_url)
        .json(&request)
        .send()
        .await?;

    if !response.status().is_success() {
        let status = response.status();
        let resp_body = response.text().await.unwrap_or_default();
        return Err(WfError::GitHub(format!(
            "Failed to update issue body: {} - {}",
            status, resp_body
        )));
    }

    Ok(())
}

/// Add a comment to an issue/PR
pub async fn create_comment(
    client: &reqwest::Client,
    owner: &str,
    repo: &str,
    issue_number: u64,
    body: &str,
) -> Result<GitHubComment> {
    let url = format!(
        "{}/repos/{}/{}/issues/{}/comments",
        GITHUB_API_BASE, owner, repo, issue_number
    );

    let request = CreateCommentRequest {
        body: body.to_string(),
    };

    let response = client
        .post(&url)
        .json(&request)
        .send()
        .await?;

    if !response.status().is_success() {
        let status = response.status();
        let resp_body = response.text().await.unwrap_or_default();
        return Err(WfError::GitHub(format!(
            "Failed to create comment: {} - {}",
            status, resp_body
        )));
    }

    let comment: GitHubComment = response.json().await?;
    Ok(comment)
}

/// Parse owner/repo from project field (format: "owner/repo")
pub fn parse_owner_repo(project: &str) -> Option<(&str, &str)> {
    let parts: Vec<&str> = project.splitn(2, '/').collect();
    if parts.len() == 2 {
        Some((parts[0], parts[1]))
    } else {
        None
    }
}

/// Parse issue number from remote_id (format: "issue-123" or "pr-456")
pub fn parse_issue_number(remote_id: &str) -> Option<u64> {
    remote_id
        .split('-')
        .nth(1)
        .and_then(|n| n.parse().ok())
}
