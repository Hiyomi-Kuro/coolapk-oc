//! 模型 Provider 适配层。
//!
//! 当前默认实现 OpenCode Go 官方推理网关（https://opencode.ai/inference/go），按官方文档：
//! - Chat Completions: `/openai/v1/chat/completions`
//! - Models: `/v1/models`
//! - Embeddings: `/openai/v1/embeddings`
//! - Usage: `/v1/usage`
//! - 认证：`Authorization: Bearer <Console API key>`
//! - 请求需使用自有 User-Agent，并携带稳定的 `x-opencode-session` 会话标识。
//!
//! 同时支持其他 OpenAI 兼容服务（`/v1/chat/completions`、`/v1/embeddings`、`/v1/models`），
//! 通过统一 trait 接入，未来扩展其它模型无需修改 Agent 系统。

pub mod opencode_go;

use std::sync::Arc;

use serde_json::Value;
use tokio::sync::watch;

use super::types::{AiResult, ChatMessage};

#[derive(Debug, Clone)]
pub enum StreamChunk {
    Content(String),
    Reasoning(String),
}

#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub tools: Option<Vec<Value>>,
    pub tool_choice: Option<String>,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    pub session_id: String,
    pub stream: bool,
}

/// Agent 只依赖此 trait，单元测试和未来 Provider 均可替换实现。
pub trait ChatProvider: Send + Sync {
    fn stream_chat<'a>(
        &'a self,
        request: ChatRequest,
        cancel: watch::Receiver<bool>,
        on_chunk: Arc<dyn Fn(StreamChunk) + Send + Sync>,
    ) -> super::tools::BoxFuture<'a, AiResult<super::types::ChatOutcome>>;
}

pub use opencode_go::{normalize_model, ProviderClient, ProviderConfig};
