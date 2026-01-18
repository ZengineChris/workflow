pub mod azure;
pub mod engine;
pub mod github;

use crate::config::schema::Config;
use crate::error::Result;

/// Sync from GitHub sources
pub async fn sync_github(config: &Config) -> Result<()> {
    let github_config = config.github.as_ref().ok_or_else(|| {
        crate::error::WfError::Config("GitHub not configured".to_string())
    })?;

    println!("Syncing from GitHub...");
    github::sync(github_config).await?;
    println!("GitHub sync complete.");

    Ok(())
}

/// Sync from Azure DevOps sources
pub async fn sync_azure(config: &Config) -> Result<()> {
    let azure_config = config.azure.as_ref().ok_or_else(|| {
        crate::error::WfError::Config("Azure DevOps not configured".to_string())
    })?;

    println!("Syncing from Azure DevOps...");
    azure::sync(azure_config).await?;
    println!("Azure DevOps sync complete.");

    Ok(())
}

/// Sync from all configured sources
pub async fn sync_all(config: &Config) -> Result<()> {
    let mut synced_any = false;

    if config.github.is_some() {
        sync_github(config).await?;
        synced_any = true;
    }

    if config.azure.is_some() {
        sync_azure(config).await?;
        synced_any = true;
    }

    if !synced_any {
        println!("No sources configured. Run 'wf config init' to set up.");
    }

    Ok(())
}

/// Push local changes to remote sources
pub async fn push_changes(config: &Config, task_filter: Option<&str>) -> Result<()> {
    engine::push_changes(config, task_filter).await
}

/// Show sync status
pub async fn show_status() -> Result<()> {
    engine::show_status().await
}
