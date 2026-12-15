//! Coolapk AI 核心模块（与 Tauri 解耦）。
//!
//! 分层：Provider 适配（OpenCode Go / OpenAI 兼容）、Agent 引擎、统一工具抽象、
//! 上下文与 Prompt、SQLite 持久化、个人知识库与 RAG、安全存储与权限、后台追踪调度。
//! 原生 Tauri 命令层与共享工具适配器在 `commands` / `embedded` 中以 `feature = "native"` 编译。

pub mod agent;
pub mod context;
#[cfg(feature = "native")]
pub mod commands;
#[cfg(feature = "native")]
pub mod embedded;
pub mod knowledge;
pub mod prompts;
pub mod provider;
pub mod retrieval;
pub mod scheduler;
pub mod security;
pub mod storage;
pub mod tools;
pub mod types;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use provider::{normalize_model, ProviderClient, ProviderConfig};
use security::{secret_store::SecretStore, ToolPolicy};
use storage::{SettingsStore, Store};
use types::{AiResult, AiSettings};

pub struct AiCore {
    pub data_dir: PathBuf,
    pub store: Arc<Store>,
    pub settings: Arc<SettingsStore>,
    pub secrets: Arc<SecretStore>,
    pub tasks: agent::TaskRegistry,
}

impl AiCore {
    pub fn open(data_dir: &Path) -> AiResult<Self> {
        std::fs::create_dir_all(data_dir).map_err(|_| "无法创建 AI 数据目录".to_string())?;
        let store = Arc::new(Store::open(&data_dir.join("ai.db"))?);
        let settings = Arc::new(SettingsStore::load(&data_dir.join("ai-settings.json")));
        let secrets = Arc::new(SecretStore::new(data_dir));
        Ok(Self { data_dir: data_dir.to_path_buf(), store, settings, secrets, tasks: Default::default() })
    }

    pub fn settings_snapshot(&self) -> AiSettings {
        self.settings.get()
    }

    pub fn policy(&self) -> ToolPolicy {
        ToolPolicy::from_settings(&self.settings.get())
    }

    pub fn provider_config(&self) -> ProviderConfig {
        let settings = self.settings.get();
        ProviderConfig {
            base_url: settings.provider_base_url.clone(),
            api_key: self.secrets.get("provider_api_key"),
            embedding_base_url: if settings.embedding_base_url.trim().is_empty() {
                settings.provider_base_url.clone()
            } else {
                settings.embedding_base_url.clone()
            },
            embedding_api_key: self.secrets.get("embedding_api_key"),
            timeout_secs: settings.timeout_secs,
            max_retries: settings.max_retries,
            retry_backoff_ms: settings.retry_backoff_ms,
            user_agent: format!("CoolapkAI/{} (Tauri; coolapk-oc)", env!("CARGO_PKG_VERSION")),
        }
    }

    pub fn provider(&self) -> AiResult<ProviderClient> {
        ProviderClient::new(self.provider_config())
    }

    pub fn provider_optional(&self) -> Option<ProviderClient> {
        self.provider().ok()
    }

    /// 模型列表：优先拉取官方接口并写入缓存；网络失败时回退缓存并保留错误信息。
    pub async fn refresh_models(&self) -> AiResult<serde_json::Value> {
        let provider = self.provider()?;
        match provider.list_models().await {
            Ok(models) => {
                let normalized: Vec<serde_json::Value> = models.into_iter().map(normalize_model).collect();
                self.store.save_models(&normalized)?;
                Ok(serde_json::json!({
                    "models": normalized,
                    "source": "remote",
                    "fetchedAt": types::now_ms(),
                }))
            }
            Err(error) => {
                let (cached, fetched_at) = self.store.load_models()?;
                if cached.is_empty() {
                    Err(error)
                } else {
                    Ok(serde_json::json!({
                        "models": cached,
                        "source": "cache",
                        "fetchedAt": fetched_at,
                        "warning": error,
                    }))
                }
            }
        }
    }
}
