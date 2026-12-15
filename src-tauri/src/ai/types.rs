//! AI 核心共享类型：设置、消息、Provider 协议、事件与任务请求。
//!
//! 本模块不依赖 Tauri，可同时被桌面/移动端的 Tauri 命令层和无头 Web 构建复用。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub type AiResult<T> = Result<T, String>;

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// 生成带前缀的随机 id，足够区分会话、任务与消息，不依赖额外 uuid crate。
pub fn new_id(prefix: &str) -> String {
    let mut bytes = [0u8; 8];
    let _ = getrandom::fill(&mut bytes);
    format!("{prefix}_{:x}{}", now_ms(), hex::encode(bytes))
}

/// 校验并规范化前端传入的 id，防止路径/数据库键中出现异常字符。
pub fn sanitize_id(raw: &str, fallback_prefix: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(96)
        .collect();
    if cleaned.is_empty() { new_id(fallback_prefix) } else { cleaned }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AiSettings {
    /// OpenCode Go 官方网关地址：https://opencode.ai/inference/go
    /// 也支持指向其他 OpenAI 兼容服务（自动使用 /v1/chat/completions 路径）。
    pub provider_base_url: String,
    /// 默认模型不写死在业务代码里，由用户在设置页从动态模型列表中选择或手工填写。
    pub default_model: String,
    /// 按任务覆盖模型：chat / analysis / search / creation / research / tracking / embedding / digest
    pub task_models: BTreeMap<String, String>,
    pub timeout_secs: u64,
    pub max_context_tokens: usize,
    pub max_output_tokens: u32,
    pub stream: bool,
    pub max_retries: u32,
    pub retry_backoff_ms: u64,
    pub max_agent_steps: usize,
    pub max_tool_calls: usize,
    pub max_task_tokens: usize,
    /// 独立 Embedding 配置：不会自动用聊天模型代替。
    pub embedding_enabled: bool,
    /// 留空表示与 provider_base_url 相同（OpenCode Go 同时提供 embeddings）。
    pub embedding_base_url: String,
    pub embedding_model: String,
    pub embedding_dimensions: usize,
    pub knowledge_chunk_size: usize,
    pub knowledge_chunk_overlap: usize,
    /// 与 Agent Bridge 相同的写操作模式：disabled / dry-run / confirm / auto。
    pub write_mode: String,
    /// 同 Agent Bridge 授权范围：read 始终开放，write.publish / write.interact 需显式勾选。
    pub write_scopes: Vec<String>,
    /// 用户是否同意把上下文/内容发送给远端模型服务（应用会在界面明确提示）。
    pub allow_remote_content: bool,
    /// 私信默认不进入 AI 上下文、也不作为默认工具开放。
    pub allow_private_messages: bool,
    pub include_page_context: bool,
    pub auto_analyze_trackers: bool,
    /// 用户明确选择的 Obsidian Vault 目录；未选择时拒绝写入本地文件系统。
    pub vault_path: String,
    pub notifications_enabled: bool,
    pub quiet_start_minute: u32,
    pub quiet_end_minute: u32,
    /// info / important
    pub min_notification_level: String,
    pub scheduler_interval_secs: u64,
    pub feed_include_following: bool,
    pub feed_include_hot: bool,
    pub feed_include_search: bool,
    pub feed_include_topic: bool,
    pub feed_include_product: bool,
    pub feed_size: usize,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            provider_base_url: "https://opencode.ai/inference/go".to_string(),
            default_model: String::new(),
            task_models: BTreeMap::new(),
            timeout_secs: 120,
            max_context_tokens: 32_000,
            max_output_tokens: 4096,
            stream: true,
            max_retries: 2,
            retry_backoff_ms: 800,
            max_agent_steps: 8,
            max_tool_calls: 12,
            max_task_tokens: 200_000,
            embedding_enabled: false,
            embedding_base_url: String::new(),
            embedding_model: String::new(),
            embedding_dimensions: 0,
            knowledge_chunk_size: 900,
            knowledge_chunk_overlap: 120,
            write_mode: "disabled".to_string(),
            write_scopes: vec!["read".to_string()],
            allow_remote_content: true,
            allow_private_messages: false,
            include_page_context: true,
            auto_analyze_trackers: true,
            vault_path: String::new(),
            notifications_enabled: true,
            quiet_start_minute: 23 * 60,
            quiet_end_minute: 7 * 60,
            min_notification_level: "info".to_string(),
            scheduler_interval_secs: 30,
            feed_include_following: true,
            feed_include_hot: true,
            feed_include_search: true,
            feed_include_topic: true,
            feed_include_product: true,
            feed_size: 30,
        }
    }
}

impl AiSettings {
    pub fn normalized(mut self) -> Self {
        self.provider_base_url = self.provider_base_url.trim().trim_end_matches('/').to_string();
        if self.provider_base_url.is_empty() {
            self.provider_base_url = "https://opencode.ai/inference/go".to_string();
        }
        self.embedding_base_url = self.embedding_base_url.trim().trim_end_matches('/').to_string();
        self.embedding_model = self.embedding_model.trim().to_string();
        if self.timeout_secs < 5 { self.timeout_secs = 5; }
        if self.timeout_secs > 600 { self.timeout_secs = 600; }
        self.max_context_tokens = self.max_context_tokens.clamp(1024, 2_000_000);
        self.max_output_tokens = self.max_output_tokens.clamp(64, 128_000);
        self.max_agent_steps = self.max_agent_steps.clamp(1, 24);
        self.max_tool_calls = self.max_tool_calls.clamp(1, 64);
        self.max_task_tokens = self.max_task_tokens.clamp(2000, 5_000_000);
        self.max_retries = self.max_retries.min(6);
        self.retry_backoff_ms = self.retry_backoff_ms.clamp(100, 10_000);
        self.knowledge_chunk_size = self.knowledge_chunk_size.clamp(200, 4000);
        self.knowledge_chunk_overlap = self.knowledge_chunk_overlap.min(self.knowledge_chunk_size / 2);
        if self.write_mode != "dry-run" && self.write_mode != "confirm" && self.write_mode != "auto" {
            self.write_mode = "disabled".to_string();
        }
        let mut scopes = vec!["read".to_string()];
        for scope in &self.write_scopes {
            if matches!(scope.as_str(), "write.publish" | "write.interact") && !scopes.contains(scope) {
                scopes.push(scope.clone());
            }
        }
        if self.write_mode == "disabled" {
            scopes.retain(|s| s == "read");
        }
        self.write_scopes = scopes;
        if self.quiet_start_minute >= 1440 { self.quiet_start_minute = 23 * 60; }
        if self.quiet_end_minute >= 1440 { self.quiet_end_minute = 7 * 60; }
        if self.embedding_base_url.is_empty() {
            self.embedding_base_url = self.provider_base_url.clone();
        }
        self.feed_size = self.feed_size.clamp(5, 80);
        self.scheduler_interval_secs = self.scheduler_interval_secs.clamp(5, 3600);
        self
    }

    pub fn model_for_task(&self, task: &str) -> String {
        self.task_models
            .get(task)
            .map(|m| m.trim())
            .filter(|m| !m.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| self.default_model.clone())
    }

    pub fn scopes(&self) -> Vec<String> {
        self.write_scopes.clone()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ToolFunctionCall {
    pub name: String,
    #[serde(default)]
    pub arguments: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ToolCall {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type", default = "default_tool_type")]
    pub call_type: String,
    #[serde(default)]
    pub function: ToolFunctionCall,
    /// 仅用于流式增量合并，不发送给模型。
    #[serde(skip)]
    pub index: usize,
}

fn default_tool_type() -> String {
    "function".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self { role: "system".into(), content: Some(content.into()), tool_calls: None, tool_call_id: None, name: None }
    }
    pub fn user(content: impl Into<String>) -> Self {
        Self { role: "user".into(), content: Some(content.into()), tool_calls: None, tool_call_id: None, name: None }
    }
    pub fn assistant(content: impl Into<String>) -> Self {
        Self { role: "assistant".into(), content: Some(content.into()), tool_calls: None, tool_call_id: None, name: None }
    }
    pub fn tool(tool_call_id: impl Into<String>, name: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: "tool".into(),
            content: Some(content.into()),
            tool_calls: None,
            tool_call_id: Some(tool_call_id.into()),
            name: Some(name.into()),
        }
    }
    pub fn text(&self) -> &str {
        self.content.as_deref().unwrap_or_default()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Usage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    pub cost: Option<f64>,
    #[serde(flatten)]
    pub extra: Value,
}

impl Usage {
    pub fn add(&mut self, other: &Usage) {
        self.prompt_tokens += other.prompt_tokens;
        self.completion_tokens += other.completion_tokens;
        self.total_tokens += other.total_tokens;
        if let Some(cost) = other.cost {
            self.cost = Some(self.cost.unwrap_or(0.0) + cost);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ChatOutcome {
    pub content: String,
    #[serde(default)]
    pub reasoning: String,
    #[serde(default)]
    pub tool_calls: Vec<ToolCall>,
    #[serde(default)]
    pub usage: Usage,
    #[serde(default)]
    pub finish_reason: String,
    #[serde(default)]
    pub model: String,
}

/// 发送给前端的事件；`event` 决定如何更新界面。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiEvent {
    pub task_id: String,
    #[serde(default)]
    pub conversation_id: String,
    pub event: String,
    pub data: Value,
}

impl AiEvent {
    pub fn new(task_id: &str, conversation_id: &str, event: &str, data: Value) -> Self {
        Self {
            task_id: task_id.to_string(),
            conversation_id: conversation_id.to_string(),
            event: event.to_string(),
            data,
        }
    }
    pub fn status(task_id: &str, conversation_id: &str, stage: &str, detail: &str) -> Self {
        Self::new(task_id, conversation_id, "status", json!({ "stage": stage, "detail": detail }))
    }
    pub fn delta(task_id: &str, conversation_id: &str, content: &str) -> Self {
        Self::new(task_id, conversation_id, "delta", json!({ "content": content }))
    }
    pub fn reasoning_delta(task_id: &str, conversation_id: &str, content: &str) -> Self {
        Self::new(task_id, conversation_id, "reasoning_delta", json!({ "content": content }))
    }
    pub fn tool_start(task_id: &str, conversation_id: &str, call_id: &str, name: &str, args: &Value) -> Self {
        Self::new(task_id, conversation_id, "tool_start", json!({ "callId": call_id, "name": name, "arguments": args }))
    }
    pub fn tool_result(task_id: &str, conversation_id: &str, call_id: &str, name: &str, result: &Value, duration_ms: u64, success: bool) -> Self {
        Self::new(task_id, conversation_id, "tool_result", json!({
            "callId": call_id,
            "name": name,
            "result": result,
            "durationMs": duration_ms,
            "success": success,
        }))
    }
    pub fn done(task_id: &str, conversation_id: &str, message_id: &str, outcome: &ChatOutcome, extra: Value) -> Self {
        let mut data = json!({
            "messageId": message_id,
            "content": outcome.content,
            "reasoning": outcome.reasoning,
            "toolCallsFinal": outcome.tool_calls,
            "usage": outcome.usage,
            "model": outcome.model,
            "finishReason": outcome.finish_reason,
        });
        if let Some(extra_obj) = extra.as_object() {
            if let Some(obj) = data.as_object_mut() {
                for (k, v) in extra_obj { obj.insert(k.clone(), v.clone()); }
            }
        }
        Self::new(task_id, conversation_id, "done", data)
    }
    pub fn error(task_id: &str, conversation_id: &str, message: &str) -> Self {
        Self::new(task_id, conversation_id, "error", json!({ "message": message }))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct AgentRequest {
    pub task_id: Option<String>,
    pub conversation_id: Option<String>,
    /// chat / feed_analysis / smart_search / creation / product_research / knowledge_qa / report_followup
    #[serde(rename = "kind")]
    pub task_kind: String,
    pub prompt: String,
    pub system_prompt: Option<String>,
    pub model: Option<String>,
    pub tools_enabled: Option<bool>,
    /// 显式允许的工具名称白名单；为空表示遵循权限策略过滤后的全部工具。
    pub allowed_tools: Option<Vec<String>>,
    pub context: Option<Value>,
    pub button_id: Option<String>,
    pub temperature: Option<f32>,
    pub max_steps: Option<usize>,
    pub max_tool_calls: Option<usize>,
    /// 是否把页面上下文/评论等发送给远端模型；缺省读取设置。
    pub send_context: Option<bool>,
    pub extra: Option<Value>,
}

impl AgentRequest {
    pub fn normalized_kind(&self) -> &str {
        let kind = self.task_kind.trim();
        if kind.is_empty() { "chat" } else { kind }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ButtonRecord {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub description: String,
    pub system_prompt: String,
    pub user_prompt_template: String,
    pub output_format: String,
    pub applicable_context: Vec<String>,
    pub model_override: String,
    pub enabled_tools: Vec<String>,
    pub allow_comments: bool,
    pub knowledge_enabled: bool,
    pub web_search_enabled: bool,
    pub enabled: bool,
    pub sort_order: i64,
    pub created_at: i64,
    pub updated_at: i64,
    /// 是否为内置默认按钮（仅作展示提示，仍允许编辑和删除）。
    #[serde(default)]
    pub builtin: bool,
}

impl Default for ButtonRecord {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            icon: "fas fa-wand-magic-sparkles".into(),
            description: String::new(),
            system_prompt: String::new(),
            user_prompt_template: String::new(),
            output_format: "markdown".into(),
            applicable_context: vec!["feed".into()],
            model_override: String::new(),
            enabled_tools: Vec::new(),
            allow_comments: false,
            knowledge_enabled: false,
            web_search_enabled: false,
            enabled: true,
            sort_order: 100,
            created_at: 0,
            updated_at: 0,
            builtin: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeDraft {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub source_type: String,
    #[serde(default)]
    pub source_url: String,
    #[serde(default)]
    pub source_id: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub published_at: Option<i64>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub topics: Vec<String>,
    #[serde(default)]
    pub products: Vec<String>,
    #[serde(default)]
    pub analysis: Option<String>,
    #[serde(default)]
    pub images: Vec<String>,
    #[serde(default)]
    pub note: Option<String>,
    /// 保存时是否尝试调用模型生成摘要和标签（无可用模型时自动本地降级）。
    #[serde(default)]
    pub enrich: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackerRecord {
    pub id: String,
    pub tracker_type: String,
    pub target: String,
    pub label: String,
    pub extra: Value,
    pub filters: Value,
    pub enabled: bool,
    pub notify_enabled: bool,
    pub notify_level: String,
    pub interval_minutes: u32,
    pub created_at: i64,
    pub last_checked_at: Option<i64>,
    pub next_run_at: Option<i64>,
    pub last_status: String,
    pub last_error: String,
    pub last_digest_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackerRunRecord {
    pub id: String,
    pub tracker_id: String,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub status: String,
    pub message: String,
    pub items_found: usize,
    pub new_items: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationRecord {
    pub id: String,
    pub tracker_id: Option<String>,
    pub notification_type: String,
    pub title: String,
    pub body: String,
    pub feed_id: Option<String>,
    pub level: String,
    pub read: bool,
    pub created_at: i64,
    pub dedupe_key: String,
}

impl Default for NotificationRecord {
    fn default() -> Self {
        Self {
            id: new_id("ntf"),
            tracker_id: None,
            notification_type: "info".into(),
            title: String::new(),
            body: String::new(),
            feed_id: None,
            level: "info".into(),
            read: false,
            created_at: now_ms(),
            dedupe_key: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeChunk {
    pub id: i64,
    pub item_id: String,
    pub chunk_index: i64,
    pub content: String,
    pub content_hash: String,
    pub title: String,
    pub tags: Vec<String>,
    pub category: String,
    pub source_type: String,
    pub source_url: String,
    pub source_id: String,
    pub author: String,
    pub published_at: Option<i64>,
    pub saved_at: Option<i64>,
    pub embedding: Option<Vec<f32>>,
    pub embedding_model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetrievalHit {
    pub chunk_id: i64,
    pub item_id: String,
    pub title: String,
    pub content: String,
    pub source_url: String,
    pub source_id: String,
    pub source_type: String,
    pub author: String,
    pub score: f64,
    pub keyword_score: f64,
    pub semantic_score: Option<f64>,
    pub chunk_index: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RetrievalOutcome {
    pub hits: Vec<RetrievalHit>,
    pub mode: String,
    pub warning: Option<String>,
    pub embedding_used: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportRecord {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub topic: String,
    pub question: String,
    pub content_markdown: String,
    pub sources: Value,
    pub tags: Vec<String>,
    pub conversation_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FeedRecommendation {
    pub feed_id: String,
    pub title: String,
    pub summary: String,
    pub reason: String,
    pub category: String,
    pub score: f64,
    pub author: String,
    pub url: String,
    pub feed: Value,
    pub shown_at: Option<i64>,
}
