//! Model manifest definitions and verification.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FileRole {
    Model,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelFile {
    pub role: FileRole,
    pub name: String,
    pub url: String,
    pub sha256: String,
    pub size_mb: u64,
    pub license: String,
    pub license_url: String,
}

pub trait Package {
    fn id(&self) -> &str;
    fn label(&self) -> &str;
    fn min_vram_mb(&self) -> u64;
    fn max_vram_mb(&self) -> Option<u64> { None }
    fn files(&self) -> &[ModelFile];
}

pub fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub fn validate_files(id: &str, files: &[ModelFile]) -> Result<(), String> {
    for f in files {
        if f.name.is_empty() || f.name.contains(['/', '\\', ':']) {
            return Err(format!("model {id}: invalid file name '{}'", f.name));
        }
        if f.sha256.len() != 64 || !f.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(format!("model {id}: invalid sha256 for '{}'", f.name));
        }
        if f.size_mb == 0 {
            return Err(format!("model {id}: size must be > 0 for '{}'", f.name));
        }
    }
    Ok(())
}
