pub mod display;
pub mod storage;

use crate::config::schema::Config;
use crate::error::{Result, WfError};
use crate::sync::{azure, github};
use crate::taskwarrior::Task;
use chrono::Utc;

pub use storage::{Comment, ContentMeta, ContentPaths};

/// Fetch and cache content for a task
pub async fn fetch_content(config: &Config, task: &Task, force_refresh: bool) -> Result<()> {
    let uuid = task
        .uuid
        .as_ref()
        .ok_or_else(|| WfError::Content("Task has no UUID".into()))?;

    let paths = ContentPaths::for_task(uuid)?;

    // Check if we need to fetch
    if !force_refresh && paths.body_file.exists() {
        if let Ok(meta) = storage::load_meta(&paths) {
            // Cache for 5 minutes by default
            let cache_duration = chrono::Duration::minutes(5);
            if Utc::now().signed_duration_since(meta.last_fetched) < cache_duration {
                return Ok(());
            }
        }
    }

    let remote_source = task
        .remote_source
        .as_deref()
        .ok_or_else(|| WfError::Content("Task has no remote_source".into()))?;

    match remote_source {
        "github" => fetch_github_content(config, task, &paths).await,
        "azure" => fetch_azure_content(config, task, &paths).await,
        _ => Err(WfError::Content(format!(
            "Unknown remote source: {}",
            remote_source
        ))),
    }
}

async fn fetch_github_content(config: &Config, task: &Task, paths: &ContentPaths) -> Result<()> {
    let gh_config = config
        .github
        .as_ref()
        .ok_or_else(|| WfError::Content("GitHub not configured".into()))?;

    let token = github::get_token(&gh_config.token_command)?;
    let client = github::create_client(&token)?;

    let project = task
        .project
        .as_ref()
        .ok_or_else(|| WfError::Content("Task has no project".into()))?;
    let (owner, repo) = github::parse_owner_repo(project)
        .ok_or_else(|| WfError::Content("Invalid project format".into()))?;
    let remote_id = task
        .remote_id
        .as_ref()
        .ok_or_else(|| WfError::Content("Task has no remote_id".into()))?;
    let issue_number = github::parse_issue_number(remote_id)
        .ok_or_else(|| WfError::Content("Invalid remote_id format".into()))?;

    // Fetch from GitHub
    let (_title, body) = github::fetch_issue_details(&client, owner, repo, issue_number).await?;
    let gh_comments = github::fetch_comments(&client, owner, repo, issue_number).await?;

    // Convert comments
    let comments: Vec<Comment> = gh_comments
        .into_iter()
        .map(|c| Comment {
            id: c.id,
            author: c.user.login,
            body: c.body,
            created_at: chrono::DateTime::parse_from_rfc3339(&c.created_at)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now()),
            updated_at: chrono::DateTime::parse_from_rfc3339(&c.updated_at)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now()),
            api_url: c.url,
        })
        .collect();

    // Save to storage
    storage::save_body(paths, body.as_deref().unwrap_or(""))?;
    storage::save_comments(paths, &comments)?;
    storage::save_meta(
        paths,
        &ContentMeta {
            last_fetched: Utc::now(),
            body_etag: None,
            comments_etag: None,
            body_modified_local: None,
            body_modified_remote: None,
        },
    )?;

    Ok(())
}

async fn fetch_azure_content(config: &Config, task: &Task, paths: &ContentPaths) -> Result<()> {
    let azure_config = config
        .azure
        .as_ref()
        .ok_or_else(|| WfError::Content("Azure not configured".into()))?;

    let token = azure::get_token(&azure_config.token_command)?;
    let client = azure::create_client(&token)?;

    let api_url = task
        .api_url
        .as_ref()
        .ok_or_else(|| WfError::Content("Task has no api_url".into()))?;
    let project = task
        .project
        .as_ref()
        .ok_or_else(|| WfError::Content("Task has no project".into()))?;
    let remote_id = task
        .remote_id
        .as_ref()
        .ok_or_else(|| WfError::Content("Task has no remote_id".into()))?;
    let work_item_id = azure::parse_work_item_id(remote_id)
        .ok_or_else(|| WfError::Content("Invalid remote_id format".into()))?;

    // Fetch from Azure
    let (_title, body) = azure::fetch_work_item_details(&client, api_url).await?;
    let azure_comments =
        azure::fetch_comments(&client, &azure_config.organization, project, work_item_id).await?;

    // Convert comments
    let comments: Vec<Comment> = azure_comments
        .into_iter()
        .map(|c| Comment {
            id: c.id,
            author: c.created_by.display_name,
            body: c.text,
            created_at: chrono::DateTime::parse_from_rfc3339(&c.created_date)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now()),
            updated_at: c
                .modified_date
                .as_ref()
                .and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok())
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or_else(Utc::now),
            api_url: c.url,
        })
        .collect();

    // Save to storage
    storage::save_body(paths, body.as_deref().unwrap_or(""))?;
    storage::save_comments(paths, &comments)?;
    storage::save_meta(
        paths,
        &ContentMeta {
            last_fetched: Utc::now(),
            body_etag: None,
            comments_etag: None,
            body_modified_local: None,
            body_modified_remote: None,
        },
    )?;

    Ok(())
}

/// Push body changes to remote
pub async fn push_body(config: &Config, task: &Task) -> Result<()> {
    let uuid = task
        .uuid
        .as_ref()
        .ok_or_else(|| WfError::Content("Task has no UUID".into()))?;

    let paths = ContentPaths::for_task(uuid)?;
    let body = storage::load_body(&paths)?;

    let remote_source = task
        .remote_source
        .as_deref()
        .ok_or_else(|| WfError::Content("Task has no remote_source".into()))?;

    match remote_source {
        "github" => push_github_body(config, task, &body).await,
        "azure" => push_azure_body(config, task, &body).await,
        _ => Err(WfError::Content(format!(
            "Unknown remote source: {}",
            remote_source
        ))),
    }?;

    // Update meta to reflect push
    if let Ok(mut meta) = storage::load_meta(&paths) {
        meta.body_modified_local = None;
        storage::save_meta(&paths, &meta)?;
    }

    Ok(())
}

async fn push_github_body(config: &Config, task: &Task, body: &str) -> Result<()> {
    let gh_config = config
        .github
        .as_ref()
        .ok_or_else(|| WfError::Content("GitHub not configured".into()))?;

    let token = github::get_token(&gh_config.token_command)?;
    let client = github::create_client(&token)?;

    let api_url = task
        .api_url
        .as_ref()
        .ok_or_else(|| WfError::Content("Task has no api_url".into()))?;

    github::update_issue_body(&client, api_url, body).await
}

async fn push_azure_body(config: &Config, task: &Task, body: &str) -> Result<()> {
    let azure_config = config
        .azure
        .as_ref()
        .ok_or_else(|| WfError::Content("Azure not configured".into()))?;

    let token = azure::get_token(&azure_config.token_command)?;
    let client = azure::create_client(&token)?;

    let api_url = task
        .api_url
        .as_ref()
        .ok_or_else(|| WfError::Content("Task has no api_url".into()))?;

    azure::update_work_item_body(&client, api_url, body).await
}

/// Add a new comment
pub async fn add_comment(config: &Config, task: &Task, body: &str) -> Result<Comment> {
    let remote_source = task
        .remote_source
        .as_deref()
        .ok_or_else(|| WfError::Content("Task has no remote_source".into()))?;

    let comment = match remote_source {
        "github" => add_github_comment(config, task, body).await,
        "azure" => add_azure_comment(config, task, body).await,
        _ => Err(WfError::Content(format!(
            "Unknown remote source: {}",
            remote_source
        ))),
    }?;

    // Update local cache
    let uuid = task
        .uuid
        .as_ref()
        .ok_or_else(|| WfError::Content("Task has no UUID".into()))?;
    let paths = ContentPaths::for_task(uuid)?;

    if let Ok(mut comments) = storage::load_comments(&paths) {
        comments.push(comment.clone());
        storage::save_comments(&paths, &comments)?;
    }

    Ok(comment)
}

async fn add_github_comment(config: &Config, task: &Task, body: &str) -> Result<Comment> {
    let gh_config = config
        .github
        .as_ref()
        .ok_or_else(|| WfError::Content("GitHub not configured".into()))?;

    let token = github::get_token(&gh_config.token_command)?;
    let client = github::create_client(&token)?;

    let project = task
        .project
        .as_ref()
        .ok_or_else(|| WfError::Content("Task has no project".into()))?;
    let (owner, repo) = github::parse_owner_repo(project)
        .ok_or_else(|| WfError::Content("Invalid project format".into()))?;
    let remote_id = task
        .remote_id
        .as_ref()
        .ok_or_else(|| WfError::Content("Task has no remote_id".into()))?;
    let issue_number = github::parse_issue_number(remote_id)
        .ok_or_else(|| WfError::Content("Invalid remote_id format".into()))?;

    let gh_comment = github::create_comment(&client, owner, repo, issue_number, body).await?;

    Ok(Comment {
        id: gh_comment.id,
        author: gh_comment.user.login,
        body: gh_comment.body,
        created_at: chrono::DateTime::parse_from_rfc3339(&gh_comment.created_at)
            .map(|dt| dt.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
        updated_at: chrono::DateTime::parse_from_rfc3339(&gh_comment.updated_at)
            .map(|dt| dt.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
        api_url: gh_comment.url,
    })
}

async fn add_azure_comment(config: &Config, task: &Task, body: &str) -> Result<Comment> {
    let azure_config = config
        .azure
        .as_ref()
        .ok_or_else(|| WfError::Content("Azure not configured".into()))?;

    let token = azure::get_token(&azure_config.token_command)?;
    let client = azure::create_client(&token)?;

    let project = task
        .project
        .as_ref()
        .ok_or_else(|| WfError::Content("Task has no project".into()))?;
    let remote_id = task
        .remote_id
        .as_ref()
        .ok_or_else(|| WfError::Content("Task has no remote_id".into()))?;
    let work_item_id = azure::parse_work_item_id(remote_id)
        .ok_or_else(|| WfError::Content("Invalid remote_id format".into()))?;

    let azure_comment =
        azure::create_comment(&client, &azure_config.organization, project, work_item_id, body)
            .await?;

    Ok(Comment {
        id: azure_comment.id,
        author: azure_comment.created_by.display_name,
        body: azure_comment.text,
        created_at: chrono::DateTime::parse_from_rfc3339(&azure_comment.created_date)
            .map(|dt| dt.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
        updated_at: azure_comment
            .modified_date
            .as_ref()
            .and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok())
            .map(|dt| dt.with_timezone(&Utc))
            .unwrap_or_else(Utc::now),
        api_url: azure_comment.url,
    })
}
