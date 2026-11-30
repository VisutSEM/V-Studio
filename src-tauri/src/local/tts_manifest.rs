//! `resources/local_tts_models.json`: pinned audio.cpp and VoxCPM2 model files.

use serde::{Deserialize, Serialize};
use super::manifest::{is_safe_id, validate_files, ModelFile, Package};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TtsManifest {
    pub engine_version: String,
    pub models: Vec<TtsModel>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TtsModel {
    pub id: String,
    pub label: String,
    pub min_vram_mb: u64,
    pub files: Vec<ModelFile>,
}

impl Package for TtsModel {
    fn id(&self) -> &str {
        &self.id
    }
    fn label(&self) -> &str {
        &self.label
    }
    fn min_vram_mb(&self) -> u64 {
        self.min_vram_mb
    }
    fn files(&self) -> &[ModelFile] {
        &self.files
    }
}

impl TtsModel {
    pub fn model_file(&self) -> Option<&ModelFile> {
        self.files.first()
    }
}

impl TtsManifest {
    pub fn parse(json: &str) -> Result<Self, String> {
        let m: TtsManifest = serde_json::from_str(json).map_err(|e| format!("local_tts_models.json: {e}"))?;
        let mut ids = std::collections::HashSet::new();
        for model in &m.models {
            if !is_safe_id(&model.id) || !ids.insert(&model.id) || model.files.is_empty() {
                return Err(format!("voice model '{}' is invalid or duplicated", model.id));
            }
            validate_files(&model.id, &model.files)?;
        }
        Ok(m)
    }

    pub fn default_model(&self) -> Option<&TtsModel> {
        self.models.first()
    }
}

pub fn shipped() -> TtsManifest {
    TtsManifest::parse(include_str!("../../resources/local_tts_models.json"))
        .unwrap_or(TtsManifest { engine_version: String::new(), models: Vec::new() })
}
