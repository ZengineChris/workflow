pub mod azure;
pub mod engine;
pub mod github;

use crate::config::schema::Config;
use crate::error::Result;
use crate::taskwarrior;

/// Ensure Taskwarrior UDAs are configured before syncing
fn ensure_udas_configured() -> Result<()> {
    if !taskwarrior::are_udas_configured()? {
        println!("Configuring Taskwarrior UDAs...");
        taskwarrior::configure_udas()?;
        println!("UDAs configured successfully.");
    }
    Ok(())
}

/// Sync from GitHub sources
pub async fn sync_github(config: &Config) -> Result<()> {
    let github_config = config.github.as_ref().ok_or_else(|| {
        crate::error::WfError::Config("GitHub not configured".to_string())
    })?;

    ensure_udas_configured()?;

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

    ensure_udas_configured()?;

    println!("Syncing from Azure DevOps...");
    azure::sync(azure_config).await?;
    println!("Azure DevOps sync complete.");

    Ok(())
}

/// Sync from all configured sources
pub async fn sync_all(config: &Config) -> Result<()> {
    let mut synced_any = false;

    // Check UDAs once at the start
    ensure_udas_configured()?;

    if let Some(github_config) = &config.github {
        println!("Syncing from GitHub...");
        github::sync(github_config).await?;
        println!("GitHub sync complete.");
        synced_any = true;
    }

    if let Some(azure_config) = &config.azure {
        println!("Syncing from Azure DevOps...");
        azure::sync(azure_config).await?;
        println!("Azure DevOps sync complete.");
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
