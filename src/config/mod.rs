pub mod schema;

use crate::error::{Result, WfError};
use schema::Config;
use std::path::PathBuf;

const CONFIG_DIR: &str = "wf";
const CONFIG_FILE: &str = "config.toml";

/// Get the path to the config directory (~/.config/wf/)
pub fn get_config_dir() -> Result<PathBuf> {
    let config_dir = dirs::config_dir()
        .ok_or_else(|| WfError::Config("Could not determine config directory".to_string()))?;
    Ok(config_dir.join(CONFIG_DIR))
}

/// Get the path to the config file (~/.config/wf/config.toml)
pub fn get_config_file_path() -> Result<PathBuf> {
    Ok(get_config_dir()?.join(CONFIG_FILE))
}

/// Load configuration from file
pub fn load_config() -> Result<Config> {
    let config_path = get_config_file_path()?;

    if !config_path.exists() {
        return Err(WfError::ConfigNotFound(
            config_path.to_string_lossy().to_string(),
        ));
    }

    let content = std::fs::read_to_string(&config_path)?;
    let config: Config = toml::from_str(&content)?;
    Ok(config)
}

/// Initialize configuration file with example content
pub fn init_config() -> Result<PathBuf> {
    let config_dir = get_config_dir()?;
    let config_path = get_config_file_path()?;

    // Create directory if it doesn't exist
    std::fs::create_dir_all(&config_dir)?;

    // Don't overwrite existing config
    if config_path.exists() {
        return Err(WfError::Config(format!(
            "Configuration already exists at {}",
            config_path.display()
        )));
    }

    // Write example config
    std::fs::write(&config_path, Config::example_toml())?;

    Ok(config_path)
}

/// Get path to pm projects config
pub fn get_pm_config_path() -> Result<PathBuf> {
    let config_dir = dirs::config_dir()
        .ok_or_else(|| WfError::Config("Could not determine config directory".to_string()))?;
    Ok(config_dir.join("pm").join("projects.toml"))
}
