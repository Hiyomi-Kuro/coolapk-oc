//! OpenCode Go / OpenAI 兼容 Provider 实现，含流式 SSE 解析、工具调用合并、重试与取消。

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use serde_json::{json, Value};
use tokio::sync::watch;

use super::{ChatProvider, ChatRequest, StreamChunk};
use crate::ai::security::secret_store::redact_secrets;
use crate::ai::tools::BoxFuture;
use crate::ai::types::{AiResult, ChatMessage, ChatOutcome, ToolCall, ToolFunctionCall, Usage};

#[derive(Debug, Clone)]
pub struct ProviderConfig {
    pub base_url: String,
    pub api_key: Option<String>,
    pub embedding_base_url: String,
    pub embedding_api_key: Option<String>,
    pub timeout_secs: u64,
    pub max_retries: u32,
    pub retry_backoff_ms: u64,
    pub user_agent: String,
}

impl ProviderConfig {
    pub fn opencode_go_default(api_key: Option<String>) -> Self {
        Self {
            base_url: "https://opencode.ai/inference/go".into(),
            api_key,
            embedding_base_url: "https://opencode.ai/inference/go".into(),
            embedding_api_key: None,
            timeout_secs: 120,
            max_retries: 2,
            retry_backoff_ms: 800,
            user_agent: format!("CoolapkAI/{} (Tauri; coolapk-oc)", env!("CARGO_PKG_VERSION")),
        }
    }
}

#[derive(Clone)]
pub struct ProviderClient {
    config: ProviderConfig,
    http: reqwest::Client,
}

impl ProviderClient {
    pub fn new(config: ProviderConfig) -> AiResult<Self> {
        let mut builder = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .user_agent(config.user_agent.clone());
        // 本机 OpenAI 兼容服务（Ollama/vLLM/测试桩）不走系统代理。
        let is_local = |url: &str| {
            reqwest::Url::parse(url)
                .ok()
                .and_then(|u| u.host_str().map(|h| matches!(h, "localhost" | "127.0.0.1" | "::1")))
                .unwrap_or(false)
        };
        if is_local(&config.base_url) || is_local(&config.embedding_base_url) {
            builder = builder.no_proxy();
        }
        let http = builder
            .build()
            .map_err(|error| format!("无法初始化 HTTP 客户端：{}", redact_provider_error(&error.to_string(), &[])))?;
        Ok(Self { config, http })
    }

    fn secrets(&self) -> Vec<Option<String>> {
        vec![self.config.api_key.clone(), self.config.embedding_api_key.clone()]
    }

    fn redact(&self, text: &str) -> String {
        redact_secrets(text, &self.secrets())
    }

    fn embedding_url(&self) -> String {
        let base = if self.config.embedding_base_url.trim().is_empty() {
            self.config.base_url.trim_end_matches('/')
        } else {
            self.config.embedding_base_url.trim().trim_end_matches('/')
        };
        embeddings_url_for_base(base)
    }

    fn models_url(&self) -> String {
        models_url_for_base(self.config.base_url.trim_end_matches('/'))
    }

    fn usage_url(&self) -> String {
        usage_url_for_base(self.config.base_url.trim_end_matches('/'))
    }

    fn chat_url(&self) -> String {
        chat_url_for_base(self.config.base_url.trim_end_matches('/'))
    }

    fn api_key(&self) -> Option<&str> {
        self.config.api_key.as_deref().map(str::trim).filter(|k| !k.is_empty())
    }

    fn embedding_key(&self) -> Option<&str> {
        if let Some(key) = self.config.embedding_api_key.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
            return Some(key);
        }
        let base = if self.config.embedding_base_url.trim().is_empty() {
            self.config.base_url.trim_end_matches('/')
        } else {
            self.config.embedding_base_url.trim().trim_end_matches('/')
        };
        if base == self.config.base_url.trim_end_matches('/') {
            self.api_key()
        } else {
            None
        }
    }

    fn apply_auth(&self, builder: reqwest::RequestBuilder, key: Option<&str>) -> reqwest::RequestBuilder {
        match key {
            Some(key) => builder.header("Authorization", format!("Bearer {key}")),
            None => builder,
        }
    }

    pub async fn list_models(&self) -> AiResult<Vec<Value>> {
        let response = self
            .apply_auth(
                self.http.get(self.models_url()).headers(self.http_headers(None)),
                self.api_key(),
            )
            .timeout(Duration::from_secs(30.min(self.config.timeout_secs)))
            .send()
            .await
            .map_err(|error| self.redact(&format!("获取模型列表失败：{error}")))?;
        let status = response.status();
        let text = response.text().await.map_err(|error| self.redact(&format!("读取模型列表失败：{error}")))?;
        if !status.is_success() {
            return Err(self.format_http_error(status.as_u16(), &text));
        }
        let value: Value = serde_json::from_str(&text).map_err(|_| "模型列表响应不是有效 JSON".to_string())?;
        let list = value
            .get("data")
            .and_then(Value::as_array)
            .or_else(|| value.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(list.into_iter().map(normalize_model).collect())
    }

    /// Token 使用情况仅在官方接口实际提供时返回（/v1/usage）；404/405 返回 None。
    pub async fn usage(&self) -> AiResult<Option<Value>> {
        if !is_opencode_go(self.config.base_url.trim_end_matches('/')) {
            return Ok(None);
        }
        let response = self
            .apply_auth(
                self.http.get(self.usage_url()).headers(self.http_headers(None)),
                self.api_key(),
            )
            .timeout(Duration::from_secs(20.min(self.config.timeout_secs)))
            .send()
            .await
            .map_err(|error| self.redact(&format!("获取用量失败：{error}")))?;
        let status = response.status();
        if matches!(status.as_u16(), 404 | 405) {
            return Ok(None);
        }
        let text = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(self.format_http_error(status.as_u16(), &text));
        }
        Ok(serde_json::from_str(&text).ok())
    }

    pub async fn embeddings(&self, model: &str, input: &[String], dimensions: Option<usize>) -> AiResult<Vec<Vec<f32>>> {
        let model = model.trim();
        if model.is_empty() {
            return Err("未配置独立的 Embedding 模型，语义检索降级为全文检索".into());
        }
        if input.is_empty() {
            return Ok(Vec::new());
        }
        let mut body = json!({ "model": model, "input": input });
        if let Some(dims) = dimensions.filter(|d| *d > 0) {
            body["dimensions"] = json!(dims);
        }
        let mut last_error = String::new();
        for attempt in 0..=self.config.max_retries.min(2) {
            let request = self
                .apply_auth(
                    self.http.post(self.embedding_url()).headers(self.http_headers(None)),
                    self.embedding_key(),
                )
                .json(&body);
            match request.timeout(Duration::from_secs(self.config.timeout_secs)).send().await {
                Ok(response) => {
                    let status = response.status();
                    let text = response.text().await.unwrap_or_default();
                    if status.is_success() {
                        let value: Value = serde_json::from_str(&text).map_err(|_| "Embedding 响应不是有效 JSON".to_string())?;
                        let mut rows: Vec<(usize, Vec<f32>)> = value
                            .get("data")
                            .and_then(Value::as_array)
                            .map(|items| {
                                items
                                    .iter()
                                    .enumerate()
                                    .filter_map(|(i, item)| {
                                        let idx = item.get("index").and_then(Value::as_u64).map(|n| n as usize).unwrap_or(i);
                                        let vec = item
                                            .get("embedding")
                                            .and_then(Value::as_array)
                                            .map(|arr| arr.iter().filter_map(Value::as_f64).map(|n| n as f32).collect::<Vec<f32>>())?;
                                        Some((idx, vec))
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        rows.sort_by_key(|(idx, _)| *idx);
                        let result: Vec<Vec<f32>> = rows.into_iter().map(|(_, vec)| vec).collect();
                        if result.len() != input.len() {
                            return Err("Embedding 服务返回数量与输入不一致".into());
                        }
                        return Ok(result);
                    }
                    last_error = self.format_http_error(status.as_u16(), &text);
                    if status.as_u16() < 500 && status.as_u16() != 429 {
                        break;
                    }
                }
                Err(error) => last_error = self.redact(&format!("Embedding 请求失败：{error}")),
            }
            if attempt < self.config.max_retries.min(2) {
                tokio::time::sleep(Duration::from_millis(self.config.retry_backoff_ms * (attempt as u64 + 1))).await;
            }
        }
        Err(last_error)
    }

    pub async fn test_connection(&self, test_chat_model: Option<&str>) -> AiResult<Value> {
        let started = Instant::now();
        let models = self.list_models().await?;
        let mut result = json!({
            "ok": true,
            "baseUrl": self.config.base_url,
            "modelCount": models.len(),
            "models": models.iter().take(8).collect::<Vec<_>>(),
            "latencyMs": started.elapsed().as_millis() as u64,
            "authConfigured": self.api_key().is_some(),
        });
        if let Some(model) = test_chat_model.map(str::trim).filter(|m| !m.is_empty()) {
            let chat_started = Instant::now();
            let request = ChatRequest {
                model: model.to_string(),
                messages: vec![ChatMessage::user("请只回复 OK")],
                tools: None,
                tool_choice: None,
                max_tokens: Some(16),
                temperature: Some(0.0),
                session_id: "ses_connection_test".into(),
                stream: false,
            };
            match self.chat_once(&request, None).await {
                Ok(outcome) => {
                    result["chatOk"] = json!(true);
                    result["chatLatencyMs"] = json!(chat_started.elapsed().as_millis() as u64);
                    result["chatReply"] = json!(outcome.content.chars().take(80).collect::<String>());
                    result["usage"] = json!(outcome.usage);
                }
                Err(error) => {
                    result["chatOk"] = json!(false);
                    result["chatError"] = json!(self.redact(&error));
                }
            }
        }
        Ok(result)
    }

    fn http_headers(&self, session_id: Option<&str>) -> reqwest::header::HeaderMap {
        use reqwest::header::{HeaderName, HeaderValue};
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(reqwest::header::USER_AGENT, HeaderValue::from_str(&self.config.user_agent).unwrap_or_else(|_| HeaderValue::from_static("CoolapkAI")));
        headers.insert(reqwest::header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
        headers.insert(reqwest::header::ACCEPT, HeaderValue::from_static("application/json, text/event-stream"));
        if let Some(session) = session_id {
            if let (Ok(name), Ok(value)) = (HeaderName::from_bytes(b"x-opencode-session"), HeaderValue::from_str(session)) {
                headers.insert(name, value);
            }
        }
        headers
    }

    fn format_http_error(&self, status: u16, body: &str) -> String {
        let mut detail = String::new();
        if let Ok(value) = serde_json::from_str::<Value>(body) {
            if let Some(message) = value
                .pointer("/error/message")
                .and_then(Value::as_str)
                .or_else(|| value.get("message").and_then(Value::as_str))
                .or_else(|| value.get("error").and_then(Value::as_str))
            {
                detail = message.to_string();
            }
        }
        if detail.is_empty() {
            detail = body.chars().take(300).collect();
        }
        let hint = match status {
            401 => "API 凭据无效或已过期，请检查 OpenCode Go API Key",
            403 => "当前密钥无权访问该模型（可能需要 Go 订阅或工作区隐私设置允许该模型）",
            404 => "接口地址或模型不存在，请检查 Base URL 与模型 ID",
            429 => "请求过于频繁或用量受限，请稍后重试",
            _ => "模型服务请求失败",
        };
        self.redact(&format!("{hint}（HTTP {status}）：{detail}"))
    }

    async fn chat_once(&self, request: &ChatRequest, mut cancel: Option<&mut watch::Receiver<bool>>) -> AiResult<ChatOutcome> {
        let stream = request.stream && cancel.is_none();
        let mut body = self.build_body(request, stream);
        if stream {
            body["stream_options"] = json!({ "include_usage": true });
        }
        let url = self.chat_url();
        let builder = self
            .apply_auth(
                self.http.post(&url).headers(self.http_headers(Some(&request.session_id))),
                self.api_key(),
            )
            .json(&body);
        let timeout = Duration::from_secs(self.config.timeout_secs);
        let response_future = builder.timeout(timeout).send();
        let response = match cancel.as_deref_mut() {
            Some(cancel) => {
                tokio::select! {
                    _ = wait_cancelled(cancel) => return Err("任务已取消".into()),
                    result = response_future => result.map_err(|e| self.redact(&format!("模型请求失败：{e}")))?,
                }
            }
            None => response_future.await.map_err(|e| self.redact(&format!("模型请求失败：{e}")))?,
        };
        let status = response.status();
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(self.format_http_error(status.as_u16(), &text));
        }
        if !stream {
            let text = match cancel.as_deref_mut() {
                Some(cancel) => tokio::select! {
                    _ = wait_cancelled(cancel) => return Err("任务已取消".into()),
                    result = response.text() => result.map_err(|e| self.redact(&format!("读取模型响应失败：{e}")))?,
                },
                None => response.text().await.map_err(|e| self.redact(&format!("读取模型响应失败：{e}")))?,
            };
            return parse_chat_response(&text);
        }
        // 非流式降级路径（不应该到达，stream=true 时调用 stream_chat_inner）
        let text = response.text().await.unwrap_or_default();
        parse_chat_response(&text)
    }

    fn build_body(&self, request: &ChatRequest, stream: bool) -> Value {
        let mut body = json!({
            "model": request.model,
            "messages": request.messages,
            "stream": stream,
        });
        if let Some(max_tokens) = request.max_tokens {
            body["max_tokens"] = json!(max_tokens);
        }
        if let Some(temperature) = request.temperature {
            body["temperature"] = json!(temperature);
        }
        if let Some(tools) = request.tools.as_ref().filter(|t| !t.is_empty()) {
            body["tools"] = json!(tools);
            body["tool_choice"] = json!(request.tool_choice.clone().unwrap_or_else(|| "auto".to_string()));
        }
        // 去除内部字段（tool_calls 的 index 不会被序列化，已是 skip）。
        body
    }

    async fn stream_once(
        &self,
        request: &ChatRequest,
        cancel: &mut watch::Receiver<bool>,
        on_chunk: Arc<dyn Fn(StreamChunk) + Send + Sync>,
    ) -> AiResult<ChatOutcome> {
        let body = self
            .build_body(request, true)
            .tap_stream_options();
        let builder = self
            .apply_auth(
                self.http.post(self.chat_url()).headers(self.http_headers(Some(&request.session_id))),
                self.api_key(),
            )
            .json(&body);
        let timeout = Duration::from_secs(self.config.timeout_secs);
        let response = tokio::select! {
            _ = wait_cancelled(cancel) => return Err("任务已取消".into()),
            result = builder.timeout(timeout).send() => result.map_err(|e| self.redact(&format!("模型请求失败：{e}")))?,
        };
        let status = response.status();
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(self.format_http_error(status.as_u16(), &text));
        }
        let mut outcome = ChatOutcome { model: request.model.clone(), ..Default::default() };
        let mut tool_calls: Vec<ToolCall> = Vec::new();
        let mut buffer = String::new();
        let mut stream = response.bytes_stream();
        loop {
            let next = tokio::select! {
                _ = wait_cancelled(cancel) => return Err("任务已取消".into()),
                next = stream.next() => next,
            };
            let Some(chunk) = next else { break; };
            let bytes = chunk.map_err(|e| self.redact(&format!("读取流式响应失败：{e}")))?;
            buffer.push_str(&String::from_utf8_lossy(&bytes));
            while let Some(pos) = buffer.find('\n') {
                let line = buffer[..pos].trim_end_matches('\r').to_string();
                buffer.drain(..=pos);
                if line.is_empty() || line.starts_with(':') { continue; }
                let Some(data) = line.strip_prefix("data:").map(str::trim) else { continue; };
                if data == "[DONE]" {
                    outcome.tool_calls = tool_calls.into_iter().filter(|t| !t.function.name.is_empty()).collect();
                    return Ok(outcome);
                }
                let value: Value = match serde_json::from_str(data) {
                    Ok(v) => v,
                    Err(_) => continue,
                };
                if let Some(error) = value.get("error") {
                    let msg = error.get("message").and_then(Value::as_str).unwrap_or("流式响应返回错误");
                    return Err(self.redact(msg));
                }
                if let Some(usage) = value.get("usage").filter(|u| !u.is_null()) {
                    merge_usage(&mut outcome.usage, usage);
                }
                if let Some(choice) = value.get("choices").and_then(Value::as_array).and_then(|c| c.first()) {
                    if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
                        outcome.finish_reason = reason.to_string();
                    }
                    if let Some(delta) = choice.get("delta") {
                        if let Some(content) = delta.get("content").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                            outcome.content.push_str(content);
                            on_chunk(StreamChunk::Content(content.to_string()));
                        }
                        if let Some(reasoning) = delta
                            .get("reasoning_content")
                            .and_then(Value::as_str)
                            .or_else(|| delta.get("reasoning").and_then(Value::as_str))
                            .filter(|s| !s.is_empty())
                        {
                            outcome.reasoning.push_str(reasoning);
                            on_chunk(StreamChunk::Reasoning(reasoning.to_string()));
                        }
                        if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
                            for call in calls {
                                let index = call.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                                while tool_calls.len() <= index {
                                    tool_calls.push(ToolCall { index: tool_calls.len(), call_type: "function".into(), ..Default::default() });
                                }
                                let slot = &mut tool_calls[index];
                                if let Some(id) = call.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                                    slot.id = id.to_string();
                                }
                                if let Some(kind) = call.get("type").and_then(Value::as_str) {
                                    slot.call_type = kind.to_string();
                                }
                                if let Some(function) = call.get("function") {
                                    if let Some(name) = function.get("name").and_then(Value::as_str) {
                                        slot.function.name.push_str(name);
                                    }
                                    if let Some(args) = function.get("arguments").and_then(Value::as_str) {
                                        slot.function.arguments.push_str(args);
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(model) = value.get("model").and_then(Value::as_str) {
                    if !model.is_empty() { outcome.model = model.to_string(); }
                }
            }
        }
        outcome.tool_calls = tool_calls.into_iter().filter(|t| !t.function.name.is_empty()).collect();
        if outcome.content.is_empty() && outcome.tool_calls.is_empty() && outcome.finish_reason.is_empty() {
            return Err("模型流式响应在返回内容前结束".into());
        }
        Ok(outcome)
    }

    fn should_retry(error: &str) -> bool {
        let lower = error.to_ascii_lowercase();
        if lower.contains("取消") || lower.contains("取消") { return false; }
        if lower.contains("http 400") || lower.contains("http 401") || lower.contains("http 403") || lower.contains("http 404") {
            return false;
        }
        true
    }
}

impl ChatProvider for ProviderClient {
    fn stream_chat<'a>(
        &'a self,
        request: ChatRequest,
        cancel: watch::Receiver<bool>,
        on_chunk: Arc<dyn Fn(StreamChunk) + Send + Sync>,
    ) -> BoxFuture<'a, AiResult<ChatOutcome>> {
        Box::pin(async move {
            let mut last_error = String::new();
            let attempts = self.config.max_retries.min(4) + 1;
            for attempt in 0..attempts {
                let mut cancel_rx = cancel.clone();
                let result = if request.stream {
                    self.stream_once(&request, &mut cancel_rx, Arc::clone(&on_chunk)).await
                } else {
                    self.chat_once(&request, Some(&mut cancel_rx)).await
                };
                match result {
                    Ok(outcome) => return Ok(outcome),
                    Err(error) => {
                        last_error = error;
                        if *cancel.borrow() || attempt + 1 >= attempts || !Self::should_retry(&last_error) {
                            break;
                        }
                        let wait_ms = self.config.retry_backoff_ms.saturating_mul(1u64 << attempt.min(3));
                        tokio::select! {
                            _ = wait_cancelled(&mut cancel_rx) => return Err("任务已取消".into()),
                            _ = tokio::time::sleep(Duration::from_millis(wait_ms)) => {}
                        }
                    }
                }
            }
            Err(last_error)
        })
    }
}

trait TapStreamOptions {
    fn tap_stream_options(self) -> Self;
}
impl TapStreamOptions for Value {
    fn tap_stream_options(mut self) -> Self {
        self["stream_options"] = json!({ "include_usage": true });
        self
    }
}

async fn wait_cancelled(cancel: &mut watch::Receiver<bool>) {
    if *cancel.borrow() { return; }
    loop {
        if cancel.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
        if *cancel.borrow() { return; }
    }
}

fn merge_usage(usage: &mut Usage, value: &Value) {
    if let Some(prompt) = value.get("prompt_tokens").and_then(Value::as_u64) { usage.prompt_tokens = prompt; }
    if let Some(completion) = value.get("completion_tokens").and_then(Value::as_u64) { usage.completion_tokens = completion; }
    if let Some(total) = value.get("total_tokens").and_then(Value::as_u64) { usage.total_tokens = total; }
    if let Some(cost) = value.get("cost").and_then(Value::as_f64) { usage.cost = Some(cost); }
    usage.extra = value.clone();
}

pub fn parse_chat_response(text: &str) -> AiResult<ChatOutcome> {
    let value: Value = serde_json::from_str(text).map_err(|_| "模型响应不是有效 JSON".to_string())?;
    if let Some(error) = value.get("error") {
        let msg = error.get("message").and_then(Value::as_str).unwrap_or("模型服务返回错误");
        return Err(msg.to_string());
    }
    let mut outcome = ChatOutcome {
        model: value.get("model").and_then(Value::as_str).unwrap_or_default().to_string(),
        ..Default::default()
    };
    if let Some(usage) = value.get("usage") { merge_usage(&mut outcome.usage, usage); }
    let Some(choice) = value.get("choices").and_then(Value::as_array).and_then(|c| c.first()) else {
        return Err("模型响应缺少 choices".into());
    };
    outcome.finish_reason = choice.get("finish_reason").and_then(Value::as_str).unwrap_or_default().to_string();
    if let Some(message) = choice.get("message") {
        outcome.content = message.get("content").and_then(Value::as_str).unwrap_or_default().to_string();
        outcome.reasoning = message
            .get("reasoning_content")
            .and_then(Value::as_str)
            .or_else(|| message.get("reasoning").and_then(Value::as_str))
            .unwrap_or_default()
            .to_string();
        if let Some(calls) = message.get("tool_calls").and_then(Value::as_array) {
            for (idx, call) in calls.iter().enumerate() {
                let id = call.get("id").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| format!("call_{idx}"));
                let function = call.get("function").cloned().unwrap_or(Value::Null);
                let name = function.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
                let arguments = match function.get("arguments") {
                    Some(Value::String(s)) => s.clone(),
                    Some(other) if !other.is_null() => other.to_string(),
                    _ => "{}".to_string(),
                };
                outcome.tool_calls.push(ToolCall {
                    id,
                    call_type: "function".into(),
                    function: ToolFunctionCall { name, arguments },
                    index: idx,
                });
            }
        }
    }
    Ok(outcome)
}

pub fn normalize_model(mut model: Value) -> Value {
    if let Some(obj) = model.as_object_mut() {
        let id = obj.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
        if !id.is_empty() {
            obj.entry("id".to_string()).or_insert_with(|| json!(id));
        }
        // 兼容新版 /v1/models：capabilities.tools.supported、limit.context/output。
        let tools_supported = obj
            .get("capabilities")
            .and_then(|v| v.get("tools"))
            .and_then(|v| v.get("supported"))
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let kind = obj.get("type").and_then(Value::as_str).unwrap_or("chat").to_string();
        obj.insert("supportsTools".into(), json!(tools_supported));
        obj.insert("kind".into(), json!(kind));
    }
    model
}

fn api_base_v1(base: &str) -> String {
    let trimmed = base.trim_end_matches('/');
    if trimmed.ends_with("/v1") { trimmed.to_string() } else { format!("{trimmed}/v1") }
}

fn is_opencode_go(base: &str) -> bool {
    let trimmed = base.trim_end_matches('/');
    trimmed.contains("opencode.ai") && trimmed.ends_with("/inference/go")
}

fn me_usage_url(base: &str) -> String {
    usage_url_for_base(base)
}

pub(crate) fn chat_url_for_base(base: &str) -> String {
    let base = base.trim_end_matches('/');
    if is_opencode_go(base) {
        format!("{base}/openai/v1/chat/completions")
    } else {
        format!("{}/chat/completions", api_base_v1(base))
    }
}

pub(crate) fn models_url_for_base(base: &str) -> String {
    let base = base.trim_end_matches('/');
    if is_opencode_go(base) {
        format!("{base}/v1/models")
    } else {
        format!("{}/models", api_base_v1(base))
    }
}

pub(crate) fn embeddings_url_for_base(base: &str) -> String {
    let base = base.trim_end_matches('/');
    if is_opencode_go(base) {
        format!("{base}/openai/v1/embeddings")
    } else {
        format!("{}/embeddings", api_base_v1(base))
    }
}

pub(crate) fn usage_url_for_base(base: &str) -> String {
    let base = base.trim_end_matches('/');
    if is_opencode_go(base) {
        format!("{base}/v1/usage")
    } else {
        format!("{}/usage", api_base_v1(base))
    }
}

pub fn redact_provider_error(text: &str, secrets: &[Option<String>]) -> String {
    redact_secrets(text, secrets)
}

impl std::fmt::Debug for ProviderClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderClient")
            .field("base_url", &self.config.base_url)
            .field("api_key_set", &self.api_key().is_some())
            .finish()
    }
}
