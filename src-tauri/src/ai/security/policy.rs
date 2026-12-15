//! 内置 Agent 工具权限策略与 JSON 参数校验。
//!
//! 默认只读；写操作沿用 Agent Bridge 的 disabled / dry-run / confirm / auto 与
//! write.publish / write.interact 授权范围，并额外强制：
//! - 删除类工具即使处于 auto 模式也必须走 confirm；
//! - 私信工具即使处于 auto 模式也必须走 confirm，并展示收件人与内容；
//! - 未开启 allow_private_messages 时，私信读取与发送工具都不会暴露给模型。

use std::collections::BTreeSet;

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiWriteMode {
    Disabled,
    DryRun,
    Confirm,
    Auto,
}

impl AiWriteMode {
    pub fn parse(raw: &str) -> Self {
        match raw.trim() {
            "dry-run" => Self::DryRun,
            "confirm" => Self::Confirm,
            "auto" => Self::Auto,
            _ => Self::Disabled,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::DryRun => "dry-run",
            Self::Confirm => "confirm",
            Self::Auto => "auto",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ToolPolicy {
    /// 授权范围字符串集合：read / write.publish / write.interact。
    pub scopes: BTreeSet<String>,
    pub write_mode: AiWriteMode,
    pub allow_private_messages: bool,
}

impl ToolPolicy {
    pub fn from_settings(settings: &super::super::types::AiSettings) -> Self {
        let mut scopes = BTreeSet::new();
        scopes.insert("read".to_string());
        let mode = AiWriteMode::parse(&settings.write_mode);
        if mode != AiWriteMode::Disabled {
            for raw in &settings.write_scopes {
                if matches!(raw.as_str(), "write.publish" | "write.interact") {
                    scopes.insert(raw.clone());
                }
            }
        }
        Self { scopes, write_mode: mode, allow_private_messages: settings.allow_private_messages }
    }

    pub fn allowed_tools_filter(&self) -> Vec<&'static str> {
        let mut exclude: Vec<&'static str> = Vec::new();
        if !self.allow_private_messages {
            exclude.push("coolapk_private_messages");
            exclude.push("coolapk_send_message");
        }
        if self.write_mode == AiWriteMode::Disabled {
            exclude.extend_from_slice(&[
                "coolapk_publish_feed",
                "coolapk_reply_feed",
                "coolapk_forward_feed",
                "coolapk_favorite_feed",
                "coolapk_unfavorite_feed",
                "coolapk_favorite_apk",
                "coolapk_unfavorite_apk",
                "coolapk_delete_feed",
                "coolapk_update_feed",
                "coolapk_delete_reply",
                "coolapk_like_reply",
                "coolapk_unlike_reply",
                "coolapk_follow_topic",
                "coolapk_unfollow_topic",
                "coolapk_send_message",
                "coolapk_set_feed_top",
                "coolapk_unset_feed_top",
                "coolapk_collection_create",
                "coolapk_collection_update",
                "coolapk_collection_delete",
                "coolapk_collection_add_feed",
                "coolapk_collection_remove_item",
                "coolapk_like_feed",
                "coolapk_unlike_feed",
                "coolapk_follow_user",
                "coolapk_unfollow_user",
            ]);
        }
        exclude
    }

    pub fn is_write_tool(name: &str) -> bool {
        !Self::is_read_tool(name)
    }

    pub fn is_read_tool(name: &str) -> bool {
        matches!(
            name,
            "coolapk_health"
                | "coolapk_me"
                | "coolapk_search"
                | "coolapk_feed_detail"
                | "coolapk_feed_replies"
                | "coolapk_user_profile"
                | "coolapk_user_feeds"
                | "coolapk_notifications"
                | "coolapk_favorites"
                | "coolapk_following_feeds"
                | "coolapk_reply_thread"
                | "coolapk_private_messages"
                | "coolapk_collections"
                | "coolapk_collection_items"
                | "coolapk_collection_detail"
                | "coolapk_feed_collections"
                | "coolapk_product_detail"
                | "coolapk_product_feeds"
                | "coolapk_product_versions"
                | "coolapk_topic_detail"
                | "coolapk_topic_feeds"
                | "coolapk_hot_feeds"
                | "coolapk_latest_feeds"
        )
    }

    pub fn is_destructive(name: &str) -> bool {
        matches!(
            name,
            "coolapk_delete_feed"
                | "coolapk_delete_reply"
                | "coolapk_collection_delete"
                | "coolapk_collection_remove_item"
                | "coolapk_unfavorite_feed"
                | "coolapk_unfollow_user"
                | "coolapk_unfollow_topic"
        )
    }

    pub fn is_private_tool(name: &str) -> bool {
        matches!(name, "coolapk_send_message" | "coolapk_private_messages")
    }

    /// 针对单次工具调用决定实际执行模式：删除/私信在 auto 下也强制降级为 confirm。
    pub fn effective_write_mode(&self, tool: &str) -> AiWriteMode {
        if self.write_mode == AiWriteMode::Auto && (Self::is_destructive(tool) || tool == "coolapk_send_message") {
            AiWriteMode::Confirm
        } else {
            self.write_mode
        }
    }

    pub fn check_tool_allowed(&self, name: &str, allowed: Option<&[String]>) -> Result<(), String> {
        if ToolPolicy::is_private_tool(name) && !self.allow_private_messages {
            return Err("私信工具默认不对 AI 开放，请先在 AI 设置中显式开启".to_string());
        }
        if Self::is_write_tool(name) {
            if self.write_mode == AiWriteMode::Disabled {
                return Err("当前 AI 写操作模式为禁用（disabled），默认只读".to_string());
            }
            let needed = if matches!(
                name,
                "coolapk_publish_feed" | "coolapk_update_feed" | "coolapk_delete_feed" | "coolapk_collection_update" | "coolapk_collection_delete"
            ) {
                "write.publish"
            } else {
                "write.interact"
            };
            if !self.scopes.contains(needed) {
                return Err(format!("缺少授权范围：{needed}"));
            }
        }
        if let Some(allowed) = allowed {
            if !allowed.is_empty() && !allowed.iter().any(|item| item == name) {
                return Err(format!("当前任务不允许调用工具 {name}"));
            }
        }
        Ok(())
    }
}

/// 轻量 JSON Schema 校验：覆盖工具定义中实际使用的 required / type / enum /
/// additionalProperties / items / maxItems / minimum / maximum，在后端拦住模型乱传参数。
pub fn validate_tool_arguments(schema: &Value, args: &Value) -> Result<(), String> {
    validate_value(schema, args, "arguments")
}

fn validate_value(schema: &Value, value: &Value, path: &str) -> Result<(), String> {
    let Some(obj) = schema.as_object() else { return Ok(()) };
    if let Some(expected_type) = obj.get("type").and_then(Value::as_str) {
        let ok = match expected_type {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "integer" => value.is_i64() || value.is_u64(),
            "number" => value.is_number(),
            "boolean" => value.is_boolean(),
            "null" => value.is_null(),
            _ => true,
        };
        if !ok {
            return Err(format!("参数 {path} 类型应为 {expected_type}"));
        }
    }
    if let Some(options) = obj.get("enum").and_then(Value::as_array) {
        if !options.iter().any(|option| option == value) {
            return Err(format!("参数 {path} 不在允许的枚举值内"));
        }
    }
    if let (Some(min), Some(number)) = (obj.get("minimum").and_then(Value::as_f64), value.as_f64()) {
        if number < min {
            return Err(format!("参数 {path} 不能小于 {min}"));
        }
    }
    if let (Some(max), Some(number)) = (obj.get("maximum").and_then(Value::as_f64), value.as_f64()) {
        if number > max {
            return Err(format!("参数 {path} 不能大于 {max}"));
        }
    }
    if let Some(object) = value.as_object() {
        if let Some(required) = obj.get("required").and_then(Value::as_array) {
            for key in required.iter().filter_map(Value::as_str) {
                if !object.contains_key(key) {
                    return Err(format!("缺少必填参数 {path}.{key}"));
                }
            }
        }
        let properties = obj.get("properties").and_then(Value::as_object);
        if obj.get("additionalProperties").and_then(Value::as_bool) == Some(false) {
            if let Some(properties) = properties {
                for key in object.keys() {
                    if !properties.contains_key(key) {
                        return Err(format!("参数 {path}.{key} 不被允许"));
                    }
                }
            }
        }
        if let Some(properties) = properties {
            for (key, sub_schema) in properties {
                if let Some(sub_value) = object.get(key) {
                    validate_value(sub_schema, sub_value, &format!("{path}.{key}"))?;
                }
            }
        }
    }
    if let Some(items) = value.as_array() {
        if let Some(max_items) = obj.get("maxItems").and_then(Value::as_u64) {
            if items.len() as u64 > max_items {
                return Err(format!("参数 {path} 最多允许 {max_items} 项"));
            }
        }
        if let Some(item_schema) = obj.get("items") {
            for (idx, item) in items.iter().enumerate() {
                validate_value(item_schema, item, &format!("{path}[{idx}]"))?;
            }
        }
    }
    Ok(())
}
