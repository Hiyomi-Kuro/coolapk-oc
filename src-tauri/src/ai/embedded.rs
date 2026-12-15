//! 原生平台适配器：把内置 Agent 的工具调用接到 `agent_bridge::tools` 共享注册表，
//! 复用同一套酷安业务实现、限流桶、写操作闸门、确认通道与审计文件，不经过 HTTP 回环。

use std::collections::BTreeSet;
use std::time::Instant;

use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

use super::security::policy::{AiWriteMode, ToolPolicy};
use super::tools::{BoxFuture, ToolDefinition, ToolExecutor, ToolOutcome};
use crate::agent_bridge::{
    self, AgentBridgeConfig, AgentBridgeRuntime, AgentBridgeScope, AgentBridgeTransport, AgentBridgeWriteMode,
};
use crate::coolapk::commands::AppState;

pub struct EmbeddedToolExecutor {
    app: AppHandle,
    runtime: AgentBridgeRuntime,
    policy: ToolPolicy,
    definitions: Vec<ToolDefinition>,
    scopes: BTreeSet<AgentBridgeScope>,
}

impl EmbeddedToolExecutor {
    pub fn new(app: AppHandle, runtime: AgentBridgeRuntime, policy: ToolPolicy) -> Self {
        let mut scopes = BTreeSet::new();
        scopes.insert(AgentBridgeScope::Read);
        for raw in &policy.scopes {
            if let Some(scope) = AgentBridgeScope::parse(raw) {
                scopes.insert(scope);
            }
        }
        let exclude = policy.allowed_tools_filter();
        let definitions = agent_bridge::shared_definitions(&scopes, &exclude)
            .into_iter()
            .map(|(name, description, parameters, scope)| ToolDefinition {
                name: name.to_string(),
                description: description.to_string(),
                parameters,
                scope: scope.map(|s| s.as_str().to_string()).unwrap_or_default(),
                is_write: ToolPolicy::is_write_tool(name),
            })
            .collect();
        Self { app, runtime, policy, definitions, scopes }
    }

    fn bridge_config(&self, mode: AgentBridgeWriteMode) -> AgentBridgeConfig {
        AgentBridgeConfig {
            version: 1,
            transport: AgentBridgeTransport::Tcp,
            socket_path: None,
            port: None,
            token: String::new(),
            scopes: self.scopes.iter().copied().collect(),
            write_mode: mode,
            allowed_accounts: Vec::new(),
            mcp_enabled: false,
            mcp_port: None,
        }
    }

    fn map_mode(&self, tool: &str) -> AgentBridgeWriteMode {
        if !ToolPolicy::is_write_tool(tool) {
            return AgentBridgeWriteMode::Disabled;
        }
        match self.policy.effective_write_mode(tool) {
            AiWriteMode::Disabled => AgentBridgeWriteMode::Disabled,
            AiWriteMode::DryRun => AgentBridgeWriteMode::DryRun,
            AiWriteMode::Confirm => AgentBridgeWriteMode::Confirm,
            AiWriteMode::Auto => AgentBridgeWriteMode::Auto,
        }
    }
}

impl ToolExecutor for EmbeddedToolExecutor {
    fn definitions(&self) -> Vec<ToolDefinition> {
        self.definitions.clone()
    }

    fn execute<'a>(&'a self, name: &str, args: Value) -> BoxFuture<'a, Result<ToolOutcome, String>> {
        let name = name.to_string();
        Box::pin(async move {
            let started = Instant::now();
            if let Err(error) = self.policy.check_tool_allowed(&name, None) {
                return Err(error);
            }
            if !self.definitions.iter().any(|d| d.name == name) {
                return Err(format!("工具 {name} 当前不可用（未授权或不存在）"));
            }
            let mode = self.map_mode(&name);
            let requires_confirmation = ToolPolicy::is_write_tool(&name) && mode == AgentBridgeWriteMode::Confirm;
            let ctx = agent_bridge::embedded_ctx(self.app.clone(), &self.runtime, self.bridge_config(mode))?;
            // 确保账号状态由 Tauri 管理的 AppState 提供。
            let _ = self.app.state::<AppState>();
            let auth = agent_bridge::AuthHandle::new(self.scopes.clone());
            let result = agent_bridge::execute_shared_tool(&ctx, &auth, &name, &args, "AI").await;
            let elapsed = started.elapsed().as_millis() as u64;
            match result {
                Ok(data) => {
                    let summary = summarize_tool_result(&name, &data, elapsed);
                    Ok(ToolOutcome { data, summary, requires_confirmation })
                }
                Err(error) => Err(error.message().to_string()),
            }
        })
    }
}

fn summarize_tool_result(name: &str, data: &Value, elapsed_ms: u64) -> String {
    if data.get("dryRun").and_then(Value::as_bool) == Some(true) {
        return "预演完成（未真正提交）".to_string();
    }
    if data.get("code").is_some() && data.get("data").is_some() && data.get("message").is_some() {
        // 兼容直接返回 API 信封的工具
    }
    let count = data
        .get("data")
        .and_then(Value::as_array)
        .map(|a| a.len())
        .or_else(|| data.as_array().map(|a| a.len()));
    if let Some(count) = count {
        return format!("{name} 返回 {count} 条结果（{elapsed_ms}ms）");
    }
    if let Some(feed_id) = data.get("feedId").or_else(|| data.get("id")) {
        return format!("{name} 完成，目标 ID {feed_id}（{elapsed_ms}ms）");
    }
    json!({ "tool": name, "elapsedMs": elapsed_ms, "ok": true }).to_string()
}
