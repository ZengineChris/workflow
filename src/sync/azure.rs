use crate::config::schema::AzureConfig;
use crate::error::{Result, WfError};
use crate::taskwarrior::{self, Task};
use crate::worktree;
use base64::Engine;
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use serde::{Deserialize, Serialize};
use std::process::Command;

#[derive(Debug, Serialize)]
struct WiqlQuery {
    query: String,
}

#[derive(Debug, Deserialize)]
struct WiqlResponse {
    #[serde(rename = "workItems")]
    work_items: Vec<WorkItemRef>,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct WorkItemRef {
    id: u64,
    url: String,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct WorkItem {
    id: u64,
    fields: WorkItemFields,
    relations: Option<Vec<WorkItemRelation>>,
    #[serde(rename = "_links")]
    links: WorkItemLinks,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct WorkItemFields {
    #[serde(rename = "System.Title")]
    title: String,
    #[serde(rename = "System.State")]
    state: String,
    #[serde(rename = "System.WorkItemType")]
    work_item_type: String,
    #[serde(rename = "System.Description")]
    description: Option<String>,
    #[serde(rename = "System.ChangedDate")]
    changed_date: Option<String>,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct WorkItemRelation {
    rel: String,
    url: String,
}

#[derive(Debug, Deserialize)]
struct WorkItemLinks {
    html: LinkRef,
}

#[derive(Debug, Deserialize)]
struct LinkRef {
    href: String,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct PullRequest {
    #[serde(rename = "pullRequestId")]
    pull_request_id: u64,
    status: String,
    title: String,
}

#[derive(Debug, Serialize)]
struct WorkItemUpdate {
    op: String,
    path: String,
    value: String,
}

/// Azure DevOps comment structure
#[derive(Debug, Deserialize)]
pub struct AzureComment {
    pub id: u64,
    pub text: String,
    #[serde(rename = "createdBy")]
    pub created_by: AzureIdentity,
    #[serde(rename = "createdDate")]
    pub created_date: String,
    #[serde(rename = "modifiedDate")]
    pub modified_date: Option<String>,
    pub url: String,
}

#[derive(Debug, Deserialize)]
pub struct AzureIdentity {
    #[serde(rename = "displayName")]
    pub display_name: String,
    #[serde(rename = "uniqueName")]
    pub unique_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AzureCommentsResponse {
    comments: Vec<AzureComment>,
}

#[derive(Debug, Serialize)]
struct CreateAzureCommentRequest {
    text: String,
}

/// Get Azure PAT from configured command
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

/// Create HTTP client with Azure auth headers
pub fn create_client(pat: &str) -> Result<reqwest::Client> {
    let auth = base64::engine::general_purpose::STANDARD.encode(format!(":{}", pat));

    let mut headers = HeaderMap::new();
    headers.insert(
        AUTHORIZATION,
        HeaderValue::from_str(&format!("Basic {}", auth))
            .map_err(|e| WfError::Azure(e.to_string()))?,
    );

    reqwest::Client::builder()
        .default_headers(headers)
        .build()
        .map_err(|e| WfError::Http(e))
}

/// Sync all configured Azure DevOps queries
pub async fn sync(config: &AzureConfig) -> Result<()> {
    let token = get_token(&config.token_command)?;
    let client = create_client(&token)?;

    for query in &config.queries {
        println!("  Syncing Azure project: {}...", query.project);
        sync_query(&client, config, query).await?;
        // Check for closed work items and clean up
        sync_closed_work_items(&client, config, query).await?;
    }

    Ok(())
}

/// Execute a WIQL query and sync results
async fn sync_query(
    client: &reqwest::Client,
    config: &AzureConfig,
    query: &crate::config::schema::AzureQuery,
) -> Result<()> {
    let wiql_url = format!(
        "https://dev.azure.com/{}/{}/_apis/wit/wiql?api-version=7.0",
        config.organization, query.project
    );

    let wiql = WiqlQuery {
        query: query.query.clone(),
    };

    let response = client
        .post(&wiql_url)
        .header(CONTENT_TYPE, "application/json")
        .json(&wiql)
        .send()
        .await?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(WfError::Azure(format!(
            "WIQL query failed: {} - {}",
            status, body
        )));
    }

    let wiql_response: WiqlResponse = response.json().await?;

    for work_item_ref in &wiql_response.work_items {
        let work_item = fetch_work_item(client, &work_item_ref.url, query.include_linked_prs).await?;
        sync_work_item_to_taskwarrior(&work_item, query, config).await?;
    }

    Ok(())
}

/// Sync closed work items - detect and clean up local tasks for closed items
async fn sync_closed_work_items(
    client: &reqwest::Client,
    config: &AzureConfig,
    query: &crate::config::schema::AzureQuery,
) -> Result<()> {
    // Query for recently closed work items
    // Common closed states: "Closed", "Done", "Resolved", "Removed"
    let closed_query = format!(
        "SELECT [System.Id] FROM WorkItems WHERE [System.TeamProject] = '{}' AND [System.State] IN ('Closed', 'Done', 'Resolved', 'Removed') AND [System.ChangedDate] >= @Today - 30 ORDER BY [System.ChangedDate] DESC",
        query.project
    );

    let wiql_url = format!(
        "https://dev.azure.com/{}/{}/_apis/wit/wiql?api-version=7.0",
        config.organization, query.project
    );

    let wiql = WiqlQuery {
        query: closed_query,
    };

    let response = client
        .post(&wiql_url)
        .header(CONTENT_TYPE, "application/json")
        .json(&wiql)
        .send()
        .await?;

    if !response.status().is_success() {
        // Non-fatal: just skip closed item sync if query fails
        return Ok(());
    }

    let wiql_response: WiqlResponse = response.json().await?;

    for work_item_ref in &wiql_response.work_items {
        let remote_id = work_item_ref.id.to_string();

        // Check if we have a pending local task for this work item
        if let Some(task) = taskwarrior::find_task_by_remote("azure", &remote_id)? {
            println!("    Work item #{} was closed, cleaning up...", work_item_ref.id);

            // Clean up the task (worktree, session, mark complete)
            if let Err(e) = worktree::cleanup_merged_task(&task, &query.pm_project) {
                eprintln!("    Warning: cleanup failed for work item #{}: {}", work_item_ref.id, e);
            } else {
                println!("    Cleaned up closed work item #{}: {}", work_item_ref.id, task.description);
            }
        }
    }

    Ok(())
}

/// Fetch a single work item with optional relations
async fn fetch_work_item(
    client: &reqwest::Client,
    url: &str,
    include_relations: bool,
) -> Result<WorkItem> {
    let expand = if include_relations {
        "$expand=relations"
    } else {
        ""
    };

    let url = if url.contains('?') {
        format!("{}&{}", url, expand)
    } else {
        format!("{}?{}", url, expand)
    };

    let response = client.get(&url).send().await?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(WfError::Azure(format!(
            "Failed to fetch work item: {} - {}",
            status, body
        )));
    }

    let work_item: WorkItem = response.json().await?;
    Ok(work_item)
}

/// Extract PR state from work item relations
#[allow(dead_code)]
async fn get_linked_pr_state(
    _client: &reqwest::Client,
    work_item: &WorkItem,
    _org: &str,
) -> Option<String> {
    let relations = work_item.relations.as_ref()?;

    for relation in relations {
        // Look for artifact links that point to PRs
        if relation.rel == "ArtifactLink" && relation.url.contains("/pullRequests/") {
            // Extract PR info from vstfs URL
            // Format: vstfs:///Git/PullRequestId/{project}%2F{repo}%2F{prId}
            if extract_pr_id_from_url(&relation.url).is_some() {
                // Attempt to fetch PR status (simplified - in real impl would need repo info)
                return Some("linked".to_string());
            }
        }
    }

    None
}

#[allow(dead_code)]
fn extract_pr_id_from_url(url: &str) -> Option<String> {
    // Extract PR ID from vstfs URL or standard Azure DevOps URL
    url.split('/').last().map(|s| s.to_string())
}

/// Sync a work item to Taskwarrior
async fn sync_work_item_to_taskwarrior(
    work_item: &WorkItem,
    query: &crate::config::schema::AzureQuery,
    config: &AzureConfig,
) -> Result<()> {
    let remote_id = work_item.id.to_string();

    // Check if task already exists
    if let Some(existing) = taskwarrior::find_task_by_remote("azure", &remote_id)? {
        println!("    Work item #{} already synced", work_item.id);
        if let Some(uuid) = &existing.uuid {
            if existing.description != work_item.fields.title {
                taskwarrior::update_task(
                    uuid,
                    &[("description", &work_item.fields.title)],
                )?;
            }
        }
        return Ok(());
    }

    // Create new task
    let tags = vec![
        "azure".to_string(),
        work_item.fields.work_item_type.to_lowercase().replace(' ', "-"),
    ];

    // Map Azure state to priority
    let priority = match work_item.fields.state.as_str() {
        "Active" | "In Progress" => Some("H"),
        "New" | "To Do" => Some("M"),
        _ => None,
    };

    let mut task = Task::new(work_item.fields.title.clone())
        .with_remote_source("azure")
        .with_remote_id(&remote_id)
        .with_remote_url(&work_item.links.html.href)
        .with_api_url(&format!(
            "https://dev.azure.com/{}/_apis/wit/workitems/{}",
            config.organization, work_item.id
        ))
        .with_pm_project(&query.pm_project)
        .with_project(&query.project)
        .with_tags(tags)
        .mark_synced();

    if let Some(p) = priority {
        task = task.with_priority(p);
    }

    taskwarrior::import_task(&task)?;
    println!("    Created task for work item #{}: {}", work_item.id, work_item.fields.title);

    Ok(())
}

/// Update a work item's state
pub async fn update_work_item_state(
    api_url: &str,
    state: &str,
    token: &str,
) -> Result<()> {
    let client = create_client(token)?;

    let updates = vec![WorkItemUpdate {
        op: "add".to_string(),
        path: "/fields/System.State".to_string(),
        value: state.to_string(),
    }];

    let response = client
        .patch(api_url)
        .header(CONTENT_TYPE, "application/json-patch+json")
        .query(&[("api-version", "7.0")])
        .json(&updates)
        .send()
        .await?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(WfError::Azure(format!(
            "Failed to update work item: {} - {}",
            status, body
        )));
    }

    Ok(())
}

/// Fetch work item details including description
pub async fn fetch_work_item_details(
    client: &reqwest::Client,
    api_url: &str,
) -> Result<(String, Option<String>)> {
    let url = format!("{}?$expand=All&api-version=7.0", api_url);

    let response = client.get(&url).send().await?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(WfError::Azure(format!(
            "Failed to fetch work item: {} - {}",
            status, body
        )));
    }

    let work_item: WorkItem = response.json().await?;
    Ok((work_item.fields.title, work_item.fields.description))
}

/// Fetch comments for a work item
pub async fn fetch_comments(
    client: &reqwest::Client,
    organization: &str,
    project: &str,
    work_item_id: u64,
) -> Result<Vec<AzureComment>> {
    let url = format!(
        "https://dev.azure.com/{}/{}/_apis/wit/workItems/{}/comments?api-version=7.0-preview.4",
        organization, project, work_item_id
    );

    let response = client.get(&url).send().await?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(WfError::Azure(format!(
            "Failed to fetch comments: {} - {}",
            status, body
        )));
    }

    let comments_response: AzureCommentsResponse = response.json().await?;
    Ok(comments_response.comments)
}

/// Update work item description
pub async fn update_work_item_body(
    client: &reqwest::Client,
    api_url: &str,
    body: &str,
) -> Result<()> {
    let updates = vec![WorkItemUpdate {
        op: "add".to_string(),
        path: "/fields/System.Description".to_string(),
        value: body.to_string(),
    }];

    let response = client
        .patch(api_url)
        .header(CONTENT_TYPE, "application/json-patch+json")
        .query(&[("api-version", "7.0")])
        .json(&updates)
        .send()
        .await?;

    if !response.status().is_success() {
        let status = response.status();
        let resp_body = response.text().await.unwrap_or_default();
        return Err(WfError::Azure(format!(
            "Failed to update work item body: {} - {}",
            status, resp_body
        )));
    }

    Ok(())
}

/// Add a comment to a work item
pub async fn create_comment(
    client: &reqwest::Client,
    organization: &str,
    project: &str,
    work_item_id: u64,
    text: &str,
) -> Result<AzureComment> {
    let url = format!(
        "https://dev.azure.com/{}/{}/_apis/wit/workItems/{}/comments?api-version=7.0-preview.4",
        organization, project, work_item_id
    );

    let request = CreateAzureCommentRequest {
        text: text.to_string(),
    };

    let response = client
        .post(&url)
        .header(CONTENT_TYPE, "application/json")
        .json(&request)
        .send()
        .await?;

    if !response.status().is_success() {
        let status = response.status();
        let resp_body = response.text().await.unwrap_or_default();
        return Err(WfError::Azure(format!(
            "Failed to create comment: {} - {}",
            status, resp_body
        )));
    }

    let comment: AzureComment = response.json().await?;
    Ok(comment)
}

/// Parse work item ID from remote_id (format: "123")
pub fn parse_work_item_id(remote_id: &str) -> Option<u64> {
    remote_id.parse().ok()
}
