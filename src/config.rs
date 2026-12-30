use serde::{Deserialize, Serialize};
use std::path::PathBuf;

fn default_workspace_dir() -> PathBuf {
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|path| path.join("AuditLens").join("workspace"))
            .unwrap_or_else(|| PathBuf::from("auditlens_workspace"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .map(|path| path.join("auditlens"))
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .map(|path| path.join(".local").join("share").join("auditlens"))
            })
            .unwrap_or_else(|| PathBuf::from("auditlens_workspace"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionManifest {
    pub app_version: String,
    pub prompt_version: String,
    pub model_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub ollama_url: String,
    pub default_model: String,
    pub workspace_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub versions: VersionManifest,
}

impl Default for AppConfig {
    fn default() -> Self {
        let default_model =
            std::env::var("AUDITLENS_MODEL").unwrap_or_else(|_| "qwen2.5:3b".to_string());
        let ollama_url = std::env::var("AUDITLENS_OLLAMA_URL")
            .unwrap_or_else(|_| "http://127.0.0.1:11434".to_string());
        let base_dir = std::env::var_os("AUDITLENS_WORKSPACE")
            .map(PathBuf::from)
            .unwrap_or_else(default_workspace_dir);
        let cache_dir = base_dir.join("cache").join("ingestion");
        Self {
            ollama_url,
            default_model: default_model.clone(),
            workspace_dir: base_dir,
            cache_dir,
            versions: VersionManifest {
                app_version: "0.1.0-poc".to_string(),
                prompt_version: "contracts-v4.2".to_string(),
                model_version: default_model,
            },
        }
    }
}
