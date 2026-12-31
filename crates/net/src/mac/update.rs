//! Self-update. The Mac app has no published build to look for yet.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub sha256: String,
    pub notes: Vec<String>,
}

pub fn check() -> Result<Option<Release>, String> {
    Ok(None)
}

pub fn download(_r: &Release) -> Result<PathBuf, String> {
    Err("no updates on the Mac yet".into())
}

pub fn apply(_setup: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}
