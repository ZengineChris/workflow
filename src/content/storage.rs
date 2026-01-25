use crate::error::{Result, WfError};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Comment stored locally (source-agnostic)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Comment {
    pub id: u64,
    pub author: String,
    pub body: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub api_url: String,
}

/// Content sync metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentMeta {
    pub last_fetched: DateTime<Utc>,
    pub body_etag: Option<String>,
    pub comments_etag: Option<String>,
    pub body_modified_local: Option<DateTime<Utc>>,
    pub body_modified_remote: Option<DateTime<Utc>>,
}

/// Content storage paths for a task
pub struct ContentPaths {
    pub base_dir: PathBuf,
    pub body_file: PathBuf,
    pub comments_file: PathBuf,
    pub meta_file: PathBuf,
}

impl ContentPaths {
    pub fn for_task(uuid: &str) -> Result<Self> {
        let data_dir = dirs::data_local_dir()
            .ok_or_else(|| WfError::Content("Could not determine data directory".into()))?;
        let base_dir = data_dir.join("wf").join("content").join(uuid);

        Ok(Self {
            body_file: base_dir.join("body.md"),
            comments_file: base_dir.join("comments.json"),
            meta_file: base_dir.join(".meta.json"),
            base_dir,
        })
    }

    pub fn ensure_dir(&self) -> Result<()> {
        std::fs::create_dir_all(&self.base_dir)?;
        Ok(())
    }
}

pub fn save_body(paths: &ContentPaths, body: &str) -> Result<()> {
    paths.ensure_dir()?;
    std::fs::write(&paths.body_file, body)?;
    Ok(())
}

pub fn load_body(paths: &ContentPaths) -> Result<String> {
    if !paths.body_file.exists() {
        return Ok(String::new());
    }
    Ok(std::fs::read_to_string(&paths.body_file)?)
}

pub fn save_comments(paths: &ContentPaths, comments: &[Comment]) -> Result<()> {
    paths.ensure_dir()?;
    let json = serde_json::to_string_pretty(comments)?;
    std::fs::write(&paths.comments_file, json)?;
    Ok(())
}

pub fn load_comments(paths: &ContentPaths) -> Result<Vec<Comment>> {
    if !paths.comments_file.exists() {
        return Ok(Vec::new());
    }
    let content = std::fs::read_to_string(&paths.comments_file)?;
    Ok(serde_json::from_str(&content)?)
}

pub fn save_meta(paths: &ContentPaths, meta: &ContentMeta) -> Result<()> {
    paths.ensure_dir()?;
    let json = serde_json::to_string_pretty(meta)?;
    std::fs::write(&paths.meta_file, json)?;
    Ok(())
}

pub fn load_meta(paths: &ContentPaths) -> Result<ContentMeta> {
    let content = std::fs::read_to_string(&paths.meta_file)?;
    Ok(serde_json::from_str(&content)?)
}
