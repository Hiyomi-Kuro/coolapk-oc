//! 内置 Agent 的工具抽象。
//!
//! 核心 Agent 只依赖 `ToolExecutor` trait；原生适配器把调用转发给 `agent_bridge::tools`
//! 共享注册表（与 MCP 使用同一份实现），测试可注入 Mock。

use std::future::Future;
use std::pin::Pin;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::types::ChatMessage;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: Value,
    /// 从工具描述继承的可选属性，用于工具调用卡片的权限标识。
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub is_write: bool,
}

impl ToolDefinition {
    /// 转换为 OpenAI Chat Completions 的 tools 字段。
    pub fn to_openai(&self) -> Value {
        serde_json::json!({
            "type": "function",
            "function": {
                "name": self.name,
                "description": self.description,
                "parameters": self.parameters,
            }
        })
    }
}

#[derive(Debug, Clone)]
pub struct ToolOutcome {
    /// 返回给模型和前端展示的结构化结果。
    pub data: Value,
    /// 供日志/界面显示的简短摘要（不包含敏感内容）。
    pub summary: String,
    pub requires_confirmation: bool,
}

pub trait ToolExecutor: Send + Sync {
    fn definitions(&self) -> Vec<ToolDefinition>;
    fn execute<'a>(&'a self, name: &str, args: Value) -> BoxFuture<'a, Result<ToolOutcome, String>>;
}

/// 把工具结果裁剪到适合放入模型上下文的长度，同时移除内嵌 base64 等巨大字段。
pub fn format_tool_result_for_model(data: &Value, max_chars: usize) -> String {
    let cleaned = prune_value(data, 0);
    let text = serde_json::to_string(&cleaned).unwrap_or_else(|_| cleaned.to_string());
    if text.chars().count() <= max_chars {
        text
    } else {
        let mut truncated: String = text.chars().take(max_chars).collect();
        truncated.push_str("\n...[工具结果过长，已按上限截断，如需完整内容请缩小查询范围或分页读取]");
        truncated
    }
}

fn prune_value(value: &Value, depth: usize) -> Value {
    if depth > 8 {
        return Value::String("[嵌套过深已省略]".into());
    }
    match value {
        Value::String(s) => {
            if s.starts_with("data:") && s.len() > 256 {
                Value::String("[data-url-omitted]".into())
            } else if s.len() > 12_000 {
                let mut cut: String = s.chars().take(12_000).collect();
                cut.push_str("…");
                Value::String(cut)
            } else {
                Value::String(s.clone())
            }
        }
        Value::Array(items) => {
            // 长列表最多保留 40 项，避免一次工具调用吃光上下文。
            let mut result: Vec<Value> = items.iter().take(40).map(|v| prune_value(v, depth + 1)).collect();
            if items.len() > 40 {
                result.push(Value::String(format!("[其余 {} 项已省略]", items.len() - 40)));
            }
            Value::Array(result)
        }
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (key, item) in map {
                let lower = key.to_ascii_lowercase();
                if lower.contains("base64") || lower == "cookie" || lower == "token" || lower.contains("password") {
                    continue;
                }
                // 图片数组只保留数量，节省上下文同时保留线索。
                if matches!(key.as_str(), "pic" | "picArr" | "imageUrls") {
                    if let Some(arr) = item.as_array() {
                        out.insert(key.clone(), Value::String(format!("[{} 张图片]", arr.len())));
                        continue;
                    }
                }
                out.insert(key.clone(), prune_value(item, depth + 1));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// 将工具结果作为 tool 消息追加到对话。
pub fn tool_result_message(call_id: &str, name: &str, data: &Value, max_chars: usize) -> ChatMessage {
    ChatMessage::tool(call_id, name, format_tool_result_for_model(data, max_chars))
}

/// 粗略估算文本 token（中文约 1.6 字/token，英文约 4 字符/token）。
pub fn estimate_tokens(text: &str) -> usize {
    let mut cjk = 0usize;
    let mut other = 0usize;
    for ch in text.chars() {
        if ('\u{4e00}'..='\u{9fff}').contains(&ch) || ('\u{3000}'..='\u{303f}').contains(&ch) {
            cjk += 1;
        } else {
            other += 1;
        }
    }
    (cjk * 10 / 16) + (other / 4) + 1
}

pub fn messages_tokens(messages: &[ChatMessage]) -> usize {
    messages
        .iter()
        .map(|m| {
            estimate_tokens(m.text())
                + m.tool_calls
                    .as_ref()
                    .map(|calls| calls.iter().map(|c| estimate_tokens(&c.function.name) + estimate_tokens(&c.function.arguments) + 12).sum::<usize>())
                    .unwrap_or(0)
                + 6
        })
        .sum()
}
