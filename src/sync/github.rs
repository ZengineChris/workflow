use crate::config::schema::GitHubConfig;
use crate::error::{Result, WfError};
use crate::taskwarrior::{self, Task};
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
}

#[derive(Debug, Serialize)]
struct UpdateIssueRequest {
    state: String,
}

/// Get GitHub token from configured command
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

/// Create HTTP client with GitHub auth headers
fn create_client(token: &str) -> Result<reqwest::Client> {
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
        }

        if repo.sync_prs {
            sync_pull_requests(&client, &repo.owner, &repo.repo, &repo.pm_project, &config.username).await?;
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

/// Sync a GitHub issue to Taskwarrior
fn sync_issue_to_taskwarrior(
    issue: &GitHubIssue,
    pm_project: &str,
    owner: &str,
    repo: &str,
) -> Result<()> {
    let remote_id = issue.number.to_string();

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
