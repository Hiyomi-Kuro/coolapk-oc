//! AI 数据持久化：SQLite（会话、任务、工具调用、自定义按钮、知识库、
//! Embedding 索引、报告、追踪器、通知、信息流缓存）与设置 JSON 文件。

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use super::types::{
    new_id, now_ms, AiResult, AiSettings, ButtonRecord, ChatMessage, FeedRecommendation, KnowledgeChunk, KnowledgeDraft,
    NotificationRecord, ReportRecord, TrackerRecord, TrackerRunRecord, Usage,
};

fn db_err(error: impl std::fmt::Display) -> String {
    format!("AI 数据库操作失败：{error}")
}

fn encode_f32_vec(values: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(values.len() * 4);
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
}

fn decode_f32_vec(bytes: &[u8]) -> Vec<f32> {
    bytes
        .chunks_exact(4)
        .map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect()
}

fn json_text<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_string())
}

fn parse_json(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or(Value::Null)
}

fn parse_json_vec(text: &str) -> Vec<String> {
    serde_json::from_str(text).unwrap_or_default()
}

pub struct SettingsStore {
    path: PathBuf,
    inner: Mutex<AiSettings>,
}

impl SettingsStore {
    pub fn load(path: &Path) -> Self {
        let settings = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<AiSettings>(&text).ok())
            .unwrap_or_default()
            .normalized();
        Self { path: path.to_path_buf(), inner: Mutex::new(settings) }
    }

    pub fn get(&self) -> AiSettings {
        self.inner.lock().map(|s| s.clone()).unwrap_or_default().normalized()
    }

    pub fn save(&self, settings: AiSettings) -> AiResult<AiSettings> {
        let normalized = settings.normalized();
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|_| "无法创建 AI 设置目录".to_string())?;
        }
        let text = serde_json::to_string_pretty(&normalized).map_err(|_| "无法序列化 AI 设置".to_string())?;
        let temp = self.path.with_extension("json.tmp");
        std::fs::write(&temp, &text).map_err(|_| "无法保存 AI 设置".to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&temp, &self.path).map_err(|_| "无法写入 AI 设置文件".to_string())?;
        *self.inner.lock().map_err(|_| "AI 设置锁异常".to_string())? = normalized.clone();
        Ok(normalized)
    }

    pub fn update<F>(&self, f: F) -> AiResult<AiSettings>
    where
        F: FnOnce(&mut AiSettings),
    {
        let mut current = self.get();
        f(&mut current);
        self.save(current)
    }
}

pub struct Store {
    conn: Mutex<Connection>,
    fts_trigram: bool,
}

#[derive(Debug, Clone, Default)]
pub struct KnowledgeFilter {
    pub source_type: String,
    pub category: String,
    pub from_ms: Option<i64>,
    pub to_ms: Option<i64>,
    pub tag: String,
}

impl Store {
    pub fn open(path: &Path) -> AiResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|_| "无法创建 AI 数据目录".to_string())?;
        }
        let conn = Connection::open(path).map_err(db_err)?;
        conn.busy_timeout(std::time::Duration::from_secs(5)).map_err(db_err)?;
        let _: String = conn.query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0)).map_err(db_err)?;
        conn.execute_batch("PRAGMA foreign_keys=ON;").map_err(db_err)?;
        let trigram = conn
            .execute_batch("CREATE VIRTUAL TABLE IF NOT EXISTS knowledge_fts USING fts5(content, title, tags, tokenize='trigram');")
            .is_ok();
        if !trigram {
            conn.execute_batch("CREATE VIRTUAL TABLE IF NOT EXISTS knowledge_fts USING fts5(content, title, tags);")
                .map_err(db_err)?;
        }
        conn.execute_batch(SCHEMA).map_err(db_err)?;
        let store = Self { conn: Mutex::new(conn), fts_trigram: trigram };
        store.ensure_seed_buttons()?;
        Ok(store)
    }

    fn conn(&self) -> AiResult<MutexGuard<'_, Connection>> {
        self.conn.lock().map_err(|_| "AI 数据库锁异常".to_string())
    }

    pub fn fts_trigram(&self) -> bool {
        self.fts_trigram
    }

    // ---------- Meta ----------
    pub fn get_meta(&self, key: &str) -> AiResult<Option<String>> {
        let conn = self.conn()?;
        conn.query_row("SELECT value FROM ai_meta WHERE key = ?1", [key], |row| row.get(0))
            .optional()
            .map_err(db_err)
    }

    pub fn set_meta(&self, key: &str, value: &str) -> AiResult<()> {
        let conn = self.conn()?;
        conn.execute("INSERT INTO ai_meta(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", params![key, value])
            .map_err(db_err)?;
        Ok(())
    }

    // ---------- Models cache ----------
    pub fn save_models(&self, models: &[Value]) -> AiResult<()> {
        let mut conn = self.conn()?;
        let tx = conn.transaction().map_err(db_err)?;
        tx.execute("DELETE FROM ai_models", []).map_err(db_err)?;
        let fetched = now_ms();
        for model in models {
            let id = model.get("id").and_then(Value::as_str).unwrap_or_default();
            if id.is_empty() { continue; }
            tx.execute(
                "INSERT OR REPLACE INTO ai_models(model_id, payload, fetched_at) VALUES (?1, ?2, ?3)",
                params![id, json_text(model), fetched],
            )
            .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    pub fn load_models(&self) -> AiResult<(Vec<Value>, Option<i64>)> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare("SELECT payload, fetched_at FROM ai_models ORDER BY rowid").map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| {
                let payload: String = row.get(0)?;
                let fetched: i64 = row.get(1)?;
                Ok((parse_json(&payload), fetched))
            })
            .map_err(db_err)?;
        let mut models = Vec::new();
        let mut fetched_at = None;
        for row in rows {
            let (value, fetched) = row.map_err(db_err)?;
            fetched_at = Some(fetched);
            models.push(value);
        }
        Ok((models, fetched_at))
    }

    // ---------- Conversations & messages ----------
    pub fn create_conversation(&self, title: &str, kind: &str, model: &str) -> AiResult<Value> {
        let id = new_id("conv");
        let now = now_ms();
        let title = if title.trim().is_empty() { "新对话" } else { title.trim() };
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO ai_conversations(id, title, kind, model, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?5)",
            params![id, title, kind, model, now],
        )
        .map_err(db_err)?;
        Ok(json!({ "id": id, "title": title, "kind": kind, "model": model, "createdAt": now, "updatedAt": now }))
    }

    pub fn create_conversation_with_id(&self, id: &str, title: &str, kind: &str, model: &str) -> AiResult<Value> {
        let now = now_ms();
        let title = if title.trim().is_empty() { "新对话" } else { title.trim() };
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO ai_conversations(id, title, kind, model, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?5)",
            params![id, title, kind, model, now],
        )
        .map_err(db_err)?;
        Ok(json!({ "id": id, "title": title, "kind": kind, "model": model, "createdAt": now, "updatedAt": now }))
    }

    pub fn list_conversations(&self, search: Option<&str>, limit: usize) -> AiResult<Vec<Value>> {
        let conn = self.conn()?;
        let pattern = format!("%{}%", search.unwrap_or_default().trim());
        let mut stmt = conn
            .prepare(
                "SELECT c.id, c.title, c.kind, c.model, c.created_at, c.updated_at,
                        (SELECT COUNT(*) FROM ai_messages m WHERE m.conversation_id = c.id) AS msg_count,
                        COALESCE((SELECT substr(m.content, 1, 120) FROM ai_messages m WHERE m.conversation_id = c.id ORDER BY m.created_at DESC, m.rowid DESC LIMIT 1), '') AS preview
                 FROM ai_conversations c
                 WHERE (?1 = '%%' OR c.title LIKE ?1 OR EXISTS (
                     SELECT 1 FROM ai_messages m WHERE m.conversation_id = c.id AND m.content LIKE ?1
                 ))
                 ORDER BY c.updated_at DESC LIMIT ?2",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![pattern, limit.clamp(1, 500) as i64], |row| {
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "title": row.get::<_, String>(1)?,
                    "kind": row.get::<_, String>(2)?,
                    "model": row.get::<_, String>(3)?,
                    "createdAt": row.get::<_, i64>(4)?,
                    "updatedAt": row.get::<_, i64>(5)?,
                    "messageCount": row.get::<_, i64>(6)?,
                    "preview": row.get::<_, String>(7)?,
                }))
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn get_conversation(&self, id: &str) -> AiResult<Option<Value>> {
        let conn = self.conn()?;
        conn.query_row(
            "SELECT id, title, kind, model, created_at, updated_at FROM ai_conversations WHERE id = ?1",
            [id],
            |row| {
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "title": row.get::<_, String>(1)?,
                    "kind": row.get::<_, String>(2)?,
                    "model": row.get::<_, String>(3)?,
                    "createdAt": row.get::<_, i64>(4)?,
                    "updatedAt": row.get::<_, i64>(5)?,
                }))
            },
        )
        .optional()
        .map_err(db_err)
    }

    pub fn rename_conversation(&self, id: &str, title: &str) -> AiResult<()> {
        let title = title.trim();
        if title.is_empty() {
            return Err("会话标题不能为空".into());
        }
        let conn = self.conn()?;
        let changed = conn
            .execute("UPDATE ai_conversations SET title = ?2, updated_at = ?3 WHERE id = ?1", params![id, title.chars().take(120).collect::<String>(), now_ms()])
            .map_err(db_err)?;
        if changed == 0 {
            return Err("会话不存在".into());
        }
        Ok(())
    }

    pub fn delete_conversation(&self, id: &str) -> AiResult<()> {
        let mut conn = self.conn()?;
        let tx = conn.transaction().map_err(db_err)?;
        tx.execute("DELETE FROM ai_messages WHERE conversation_id = ?1", [id]).map_err(db_err)?;
        tx.execute("DELETE FROM ai_tool_calls WHERE conversation_id = ?1", [id]).map_err(db_err)?;
        tx.execute("DELETE FROM ai_tasks WHERE conversation_id = ?1", [id]).map_err(db_err)?;
        tx.execute("DELETE FROM ai_conversations WHERE id = ?1", [id]).map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    pub fn add_message(
        &self,
        conversation_id: &str,
        role: &str,
        content: &str,
        reasoning: &str,
        model: &str,
        usage: Option<&Usage>,
        extra: Option<&Value>,
    ) -> AiResult<String> {
        let id = new_id("msg");
        let now = now_ms();
        let mut conn = self.conn()?;
        let tx = conn.transaction().map_err(db_err)?;
        tx.execute(
            "INSERT INTO ai_messages(id, conversation_id, role, content, reasoning, model, usage, extra, created_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![
                id,
                conversation_id,
                role,
                content,
                reasoning,
                model,
                usage.map(json_text).unwrap_or_default(),
                extra.map(json_text).unwrap_or_default(),
                now
            ],
        )
        .map_err(db_err)?;
        tx.execute("UPDATE ai_conversations SET updated_at = ?2 WHERE id = ?1", params![conversation_id, now]).map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(id)
    }

    pub fn list_messages(&self, conversation_id: &str) -> AiResult<Vec<Value>> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT id, role, content, reasoning, model, usage, extra, created_at FROM ai_messages WHERE conversation_id = ?1 ORDER BY rowid ASC")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([conversation_id], |row| {
                let usage: String = row.get(5)?;
                let extra: String = row.get(6)?;
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "role": row.get::<_, String>(1)?,
                    "content": row.get::<_, String>(2)?,
                    "reasoning": row.get::<_, String>(3)?,
                    "model": row.get::<_, String>(4)?,
                    "usage": parse_json(&usage),
                    "extra": parse_json(&extra),
                    "createdAt": row.get::<_, i64>(7)?,
                }))
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn history_messages(&self, conversation_id: &str) -> AiResult<Vec<ChatMessage>> {
        let messages = self.list_messages(conversation_id)?;
        let mut result = Vec::new();
        for msg in messages {
            let role = msg["role"].as_str().unwrap_or_default();
            if role == "user" || role == "assistant" {
                let content = msg["content"].as_str().unwrap_or_default().to_string();
                if content.trim().is_empty() { continue; }
                result.push(if role == "user" { ChatMessage::user(content) } else { ChatMessage::assistant(content) });
            }
        }
        Ok(result)
    }

    pub fn delete_trailing_assistant(&self, conversation_id: &str) -> AiResult<()> {
        let conn = self.conn()?;
        let last_role: Option<String> = conn
            .query_row(
                "SELECT role FROM ai_messages WHERE conversation_id = ?1 ORDER BY rowid DESC LIMIT 1",
                [conversation_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_err)?;
        if last_role.as_deref() == Some("assistant") {
            conn.execute(
                "DELETE FROM ai_messages WHERE id = (SELECT id FROM ai_messages WHERE conversation_id = ?1 ORDER BY rowid DESC LIMIT 1)",
                [conversation_id],
            )
            .map_err(db_err)?;
        }
        Ok(())
    }

    /// 重新生成：删除末尾 assistant 回复以及对应的最后一条 user 提示，避免重复写入。
    pub fn delete_trailing_turn(&self, conversation_id: &str) -> AiResult<()> {
        let conn = self.conn()?;
        for expected in ["assistant", "user"] {
            let last_role: Option<String> = conn
                .query_row("SELECT role FROM ai_messages WHERE conversation_id = ?1 ORDER BY rowid DESC LIMIT 1", [conversation_id], |row| row.get(0))
                .optional()
                .map_err(db_err)?;
            if last_role.as_deref() == Some(expected) {
                conn.execute(
                    "DELETE FROM ai_messages WHERE id = (SELECT id FROM ai_messages WHERE conversation_id = ?1 ORDER BY rowid DESC LIMIT 1)",
                    [conversation_id],
                )
                .map_err(db_err)?;
            } else {
                break;
            }
        }
        Ok(())
    }

    pub fn clear_history(&self) -> AiResult<()> {
        let conn = self.conn()?;
        conn.execute_batch("DELETE FROM ai_messages; DELETE FROM ai_tool_calls; DELETE FROM ai_tasks; DELETE FROM ai_conversations; DELETE FROM ai_call_history; DELETE FROM ai_analysis_cache;")
            .map_err(db_err)?;
        Ok(())
    }

    // ---------- Tasks ----------
    pub fn insert_task(&self, id: &str, conversation_id: &str, kind: &str, model: &str, prompt: &str, meta: &Value) -> AiResult<()> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO ai_tasks(id, conversation_id, kind, status, model, prompt, error, created_at, started_at, usage, meta) VALUES (?1,?2,?3,'queued',?4,?5,'',?6,?6,'',?7)",
            params![id, conversation_id, kind, model, prompt, now_ms(), json_text(meta)],
        )
        .map_err(db_err)?;
        Ok(())
    }

    pub fn update_task_status(&self, id: &str, status: &str, error: Option<&str>, usage: Option<&Usage>, meta: Option<&Value>) -> AiResult<()> {
        let conn = self.conn()?;
        let finished = if matches!(status, "done" | "error" | "cancelled" | "timeout") { Some(now_ms()) } else { None };
        conn.execute(
            "UPDATE ai_tasks SET status = ?2, error = COALESCE(?3, error), usage = COALESCE(?4, usage), meta = COALESCE(?5, meta), finished_at = COALESCE(?6, finished_at) WHERE id = ?1",
            params![
                id,
                status,
                error,
                usage.map(json_text),
                meta.map(json_text),
                finished
            ],
        )
        .map_err(db_err)?;
        Ok(())
    }

    pub fn update_task_model(&self, id: &str, model: &str) -> AiResult<()> {
        let conn = self.conn()?;
        conn.execute("UPDATE ai_tasks SET model = ?2 WHERE id = ?1", params![id, model]).map_err(db_err)?;
        Ok(())
    }

    pub fn list_tasks(&self, limit: usize) -> AiResult<Vec<Value>> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT id, conversation_id, kind, status, model, prompt, error, created_at, started_at, finished_at, usage, meta FROM ai_tasks ORDER BY created_at DESC LIMIT ?1")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([limit.clamp(1, 200) as i64], |row| {
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "conversationId": row.get::<_, String>(1)?,
                    "kind": row.get::<_, String>(2)?,
                    "status": row.get::<_, String>(3)?,
                    "model": row.get::<_, String>(4)?,
                    "prompt": row.get::<_, String>(5)?,
                    "error": row.get::<_, String>(6)?,
                    "createdAt": row.get::<_, i64>(7)?,
                    "startedAt": row.get::<_, Option<i64>>(8)?,
                    "finishedAt": row.get::<_, Option<i64>>(9)?,
                    "usage": parse_json(&row.get::<_, String>(10)?),
                    "meta": parse_json(&row.get::<_, String>(11)?),
                }))
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    // ---------- Tool calls & call history ----------
    #[allow(clippy::too_many_arguments)]
    pub fn record_tool_call(
        &self,
        task_id: &str,
        conversation_id: &str,
        tool_name: &str,
        arguments: &Value,
        result_summary: &str,
        success: bool,
        error: &str,
        duration_ms: u64,
        requires_confirmation: bool,
        scope: &str,
    ) -> AiResult<String> {
        let id = new_id("tool");
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO ai_tool_calls(id, task_id, conversation_id, tool_name, arguments, result_summary, success, error, duration_ms, requires_confirmation, scope, created_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            params![
                id,
                task_id,
                conversation_id,
                tool_name,
                json_text(arguments),
                result_summary.chars().take(800).collect::<String>(),
                success as i64,
                error.chars().take(500).collect::<String>(),
                duration_ms as i64,
                requires_confirmation as i64,
                scope,
                now_ms()
            ],
        )
        .map_err(db_err)?;
        Ok(id)
    }

    pub fn list_tool_calls(&self, conversation_id: Option<&str>, task_id: Option<&str>, limit: usize) -> AiResult<Vec<Value>> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, task_id, conversation_id, tool_name, arguments, result_summary, success, error, duration_ms, requires_confirmation, scope, created_at
                 FROM ai_tool_calls
                 WHERE (?1 IS NULL OR conversation_id = ?1) AND (?2 IS NULL OR task_id = ?2)
                 ORDER BY created_at DESC LIMIT ?3",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![conversation_id, task_id, limit.clamp(1, 1000) as i64], |row| {
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "taskId": row.get::<_, String>(1)?,
                    "conversationId": row.get::<_, String>(2)?,
                    "name": row.get::<_, String>(3)?,
                    "arguments": parse_json(&row.get::<_, String>(4)?),
                    "resultSummary": row.get::<_, String>(5)?,
                    "success": row.get::<_, i64>(6)? != 0,
                    "error": row.get::<_, String>(7)?,
                    "durationMs": row.get::<_, i64>(8)?,
                    "requiresConfirmation": row.get::<_, i64>(9)? != 0,
                    "scope": row.get::<_, String>(10)?,
                    "createdAt": row.get::<_, i64>(11)?,
                }))
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_call(
        &self,
        task_id: &str,
        conversation_id: &str,
        model: &str,
        endpoint: &str,
        usage: &Usage,
        duration_ms: u64,
        success: bool,
        error: &str,
    ) -> AiResult<()> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO ai_call_history(id, task_id, conversation_id, model, endpoint, prompt_tokens, completion_tokens, total_tokens, cost, duration_ms, success, error, created_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
            params![
                new_id("call"),
                task_id,
                conversation_id,
                model,
                endpoint,
                usage.prompt_tokens as i64,
                usage.completion_tokens as i64,
                usage.total_tokens as i64,
                usage.cost,
                duration_ms as i64,
                success as i64,
                error.chars().take(500).collect::<String>(),
                now_ms()
            ],
        )
        .map_err(db_err)?;
        Ok(())
    }

    pub fn list_call_history(&self, limit: usize) -> AiResult<Vec<Value>> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT id, task_id, conversation_id, model, endpoint, prompt_tokens, completion_tokens, total_tokens, cost, duration_ms, success, error, created_at FROM ai_call_history ORDER BY created_at DESC LIMIT ?1")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([limit.clamp(1, 500) as i64], |row| {
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "taskId": row.get::<_, String>(1)?,
                    "conversationId": row.get::<_, String>(2)?,
                    "model": row.get::<_, String>(3)?,
                    "endpoint": row.get::<_, String>(4)?,
                    "promptTokens": row.get::<_, i64>(5)?,
                    "completionTokens": row.get::<_, i64>(6)?,
                    "totalTokens": row.get::<_, i64>(7)?,
                    "cost": row.get::<_, Option<f64>>(8)?,
                    "durationMs": row.get::<_, i64>(9)?,
                    "success": row.get::<_, i64>(10)? != 0,
                    "error": row.get::<_, String>(11)?,
                    "createdAt": row.get::<_, i64>(12)?,
                }))
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn clear_call_history(&self) -> AiResult<()> {
        let conn = self.conn()?;
        conn.execute("DELETE FROM ai_call_history", []).map_err(db_err)?;
        Ok(())
    }

    // ---------- Analysis cache ----------
    pub fn put_analysis_cache(&self, cache_key: &str, kind: &str, feed_id: &str, model: &str, result: &Value) -> AiResult<()> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT OR REPLACE INTO ai_analysis_cache(cache_key, kind, feed_id, model, result, created_at) VALUES (?1,?2,?3,?4,?5,?6)",
            params![cache_key, kind, feed_id, model, json_text(result), now_ms()],
        )
        .map_err(db_err)?;
        Ok(())
    }

    pub fn get_analysis_cache(&self, cache_key: &str, max_age_ms: Option<i64>) -> AiResult<Option<Value>> {
        let conn = self.conn()?;
        let row: Option<(String, i64)> = conn
            .query_row("SELECT result, created_at FROM ai_analysis_cache WHERE cache_key = ?1", [cache_key], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()
            .map_err(db_err)?;
        match row {
            Some((text, created)) if max_age_ms.is_none_or(|max| now_ms() - created <= max) => Ok(Some(json!({ "result": parse_json(&text), "createdAt": created }))),
            _ => Ok(None),
        }
    }

    // ---------- Custom buttons ----------
    fn ensure_seed_buttons(&self) -> AiResult<()> {
        if self.get_meta("buttons_seeded")?.as_deref() == Some("1") {
            return Ok(());
        }
        let conn = self.conn()?;
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM ai_buttons", [], |row| row.get(0)).map_err(db_err)?;
        drop(conn);
        if count == 0 {
            for button in super::prompts::default_buttons() {
                self.upsert_button(button)?;
            }
        }
        self.set_meta("buttons_seeded", "1")?;
        Ok(())
    }

    pub fn list_buttons(&self, context: Option<&str>, include_disabled: bool) -> AiResult<Vec<ButtonRecord>> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT id, name, icon, description, system_prompt, user_prompt_template, output_format, applicable_context, model_override, enabled_tools, allow_comments, knowledge_enabled, web_search_enabled, enabled, sort_order, created_at, updated_at, builtin FROM ai_buttons ORDER BY sort_order ASC, created_at ASC")
            .map_err(db_err)?;
        let rows = stmt.query_map([], row_to_button).map_err(db_err)?;
        let mut result = Vec::new();
        for row in rows {
            let button = row.map_err(db_err)?;
            if !include_disabled && !button.enabled {
                continue;
            }
            if let Some(context) = context {
                let ctx = context.trim();
                if !ctx.is_empty() && !button.applicable_context.iter().any(|c| c == ctx || c == "all" || c == "*") {
                    // feed_detail 与 feed 视为同一类页面上下文。
                    let alias = (ctx == "feed_detail" && button.applicable_context.iter().any(|c| c == "feed"))
                        || (ctx == "feed" && button.applicable_context.iter().any(|c| c == "feed_detail"));
                    if !alias { continue; }
                }
            }
            result.push(button);
        }
        Ok(result)
    }

    pub fn get_button(&self, id: &str) -> AiResult<Option<ButtonRecord>> {
        let conn = self.conn()?;
        conn.query_row(
            "SELECT id, name, icon, description, system_prompt, user_prompt_template, output_format, applicable_context, model_override, enabled_tools, allow_comments, knowledge_enabled, web_search_enabled, enabled, sort_order, created_at, updated_at, builtin FROM ai_buttons WHERE id = ?1",
            [id],
            row_to_button,
        )
        .optional()
        .map_err(db_err)
    }

    pub fn upsert_button(&self, mut button: ButtonRecord) -> AiResult<ButtonRecord> {
        button.id = super::types::sanitize_id(&button.id, "btn");
        button.name = button.name.trim().chars().take(60).collect();
        if button.name.is_empty() {
            return Err("按钮名称不能为空".into());
        }
        if button.output_format.is_empty() {
            button.output_format = "markdown".into();
        }
        if !matches!(button.output_format.as_str(), "markdown" | "text" | "json") {
            return Err("输出格式必须是 markdown / text / json".into());
        }
        if button.applicable_context.is_empty() {
            button.applicable_context = vec!["feed".into()];
        }
        let now = now_ms();
        if button.created_at <= 0 { button.created_at = now; }
        button.updated_at = now;
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO ai_buttons(id, name, icon, description, system_prompt, user_prompt_template, output_format, applicable_context, model_override, enabled_tools, allow_comments, knowledge_enabled, web_search_enabled, enabled, sort_order, created_at, updated_at, builtin)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, icon=excluded.icon, description=excluded.description, system_prompt=excluded.system_prompt, user_prompt_template=excluded.user_prompt_template, output_format=excluded.output_format, applicable_context=excluded.applicable_context, model_override=excluded.model_override, enabled_tools=excluded.enabled_tools, allow_comments=excluded.allow_comments, knowledge_enabled=excluded.knowledge_enabled, web_search_enabled=excluded.web_search_enabled, enabled=excluded.enabled, sort_order=excluded.sort_order, updated_at=excluded.updated_at",
            params![
                button.id,
                button.name,
                button.icon,
                button.description,
                button.system_prompt,
                button.user_prompt_template,
                button.output_format,
                json_text(&button.applicable_context),
                button.model_override,
                json_text(&button.enabled_tools),
                button.allow_comments as i64,
                button.knowledge_enabled as i64,
                button.web_search_enabled as i64,
                button.enabled as i64,
                button.sort_order,
                button.created_at,
                button.updated_at,
                button.builtin as i64,
            ],
        )
        .map_err(db_err)?;
        Ok(button)
    }

    pub fn delete_button(&self, id: &str) -> AiResult<()> {
        let conn = self.conn()?;
        conn.execute("DELETE FROM ai_buttons WHERE id = ?1", [id]).map_err(db_err)?;
        Ok(())
    }

    pub fn reorder_buttons(&self, ids: &[String]) -> AiResult<()> {
        let mut conn = self.conn()?;
        let tx = conn.transaction().map_err(db_err)?;
        for (idx, id) in ids.iter().enumerate() {
            tx.execute("UPDATE ai_buttons SET sort_order = ?2, updated_at = ?3 WHERE id = ?1", params![id, (idx as i64 + 1) * 10, now_ms()])
                .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    pub fn import_buttons(&self, buttons: Vec<ButtonRecord>, replace: bool) -> AiResult<Vec<ButtonRecord>> {
        if replace {
            let conn = self.conn()?;
            conn.execute("DELETE FROM ai_buttons", []).map_err(db_err)?;
        }
        let mut imported = Vec::new();
        for mut button in buttons {
            if button.id.trim().is_empty() || self.get_button(&button.id)?.is_some() {
                button.id = new_id("btn");
            }
            button.builtin = false;
            button.updated_at = now_ms();
            if button.created_at <= 0 { button.created_at = now_ms(); }
            imported.push(self.upsert_button(button)?);
        }
        Ok(imported)
    }

    // ---------- Knowledge ----------
    pub fn save_knowledge_item(&self, draft: &KnowledgeDraft, summary: &str, keywords: &[String], category: &str) -> AiResult<Value> {
        let id = draft.id.clone().unwrap_or_else(|| new_id("kb"));
        let now = now_ms();
        let title = if draft.title.trim().is_empty() {
            draft.content.trim().chars().take(40).collect::<String>()
        } else {
            draft.title.trim().chars().take(200).collect()
        };
        if title.is_empty() {
            return Err("知识标题和内容不能同时为空".into());
        }
        let source_type = if draft.source_type.trim().is_empty() { "note".into() } else { draft.source_type.trim().to_string() };
        let tags = dedupe_strings(&draft.tags);
        let keywords_vec = if keywords.is_empty() { dedupe_strings(&draft.keywords) } else { dedupe_strings(keywords) };
        let category_val = if category.trim().is_empty() { draft.category.trim().to_string() } else { category.trim().to_string() };
        let conn = self.conn()?;
        let saved_at: i64 = conn
            .query_row("SELECT saved_at FROM knowledge_items WHERE id = ?1", [&id], |row| row.get(0))
            .optional()
            .map_err(db_err)?
            .unwrap_or(now);
        conn.execute(
            "INSERT INTO knowledge_items(id, title, content, summary, source_type, source_url, source_id, author, published_at, saved_at, tags, category, keywords, topics, products, analysis, images, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)
             ON CONFLICT(id) DO UPDATE SET title=excluded.title, content=excluded.content, summary=excluded.summary, source_type=excluded.source_type, source_url=excluded.source_url, source_id=excluded.source_id, author=excluded.author, published_at=excluded.published_at, tags=excluded.tags, category=excluded.category, keywords=excluded.keywords, topics=excluded.topics, products=excluded.products, analysis=excluded.analysis, images=excluded.images, updated_at=excluded.updated_at",
            params![
                id,
                title,
                draft.content,
                if summary.trim().is_empty() { draft.summary.trim() } else { summary.trim() },
                source_type,
                draft.source_url.trim(),
                draft.source_id.trim(),
                draft.author.trim(),
                draft.published_at,
                saved_at,
                json_text(&tags),
                category_val,
                json_text(&keywords_vec),
                json_text(&dedupe_strings(&draft.topics)),
                json_text(&dedupe_strings(&draft.products)),
                draft.analysis.clone().unwrap_or_default(),
                json_text(&dedupe_strings(&draft.images)),
                now,
            ],
        )
        .map_err(db_err)?;
        drop(conn);
        self.get_knowledge_item(&id)?.ok_or_else(|| "保存知识条目失败".to_string())
    }

    pub fn get_knowledge_item(&self, id: &str) -> AiResult<Option<Value>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(&format!("{KNOWLEDGE_SELECT} WHERE id = ?1")).map_err(db_err)?;
        stmt.query_row([id], row_to_knowledge_item).optional().map_err(db_err)
    }

    pub fn list_knowledge_items(&self, query: &str, filter: &KnowledgeFilter, limit: usize, offset: usize) -> AiResult<(Vec<Value>, i64)> {
        let conn = self.conn()?;
        let mut sql = format!("{KNOWLEDGE_SELECT} WHERE 1=1");
        let mut params_vec: Vec<rusqlite::types::Value> = Vec::new();
        let query = query.trim();
        if !query.is_empty() {
            let pattern = format!("%{}%", query.replace('%', "\\%"));
            sql.push_str(" AND (title LIKE ? ESCAPE '\\' OR content LIKE ? ESCAPE '\\' OR summary LIKE ? ESCAPE '\\' OR tags LIKE ? ESCAPE '\\' OR keywords LIKE ? ESCAPE '\\')");
            for _ in 0..5 { params_vec.push(rusqlite::types::Value::Text(pattern.clone())); }
        }
        if !filter.source_type.trim().is_empty() {
            sql.push_str(" AND source_type = ?");
            params_vec.push(rusqlite::types::Value::Text(filter.source_type.trim().to_string()));
        }
        if !filter.category.trim().is_empty() {
            sql.push_str(" AND category = ?");
            params_vec.push(rusqlite::types::Value::Text(filter.category.trim().to_string()));
        }
        if let Some(from_ms) = filter.from_ms {
            sql.push_str(" AND saved_at >= ?");
            params_vec.push(rusqlite::types::Value::Integer(from_ms));
        }
        if let Some(to_ms) = filter.to_ms {
            sql.push_str(" AND saved_at <= ?");
            params_vec.push(rusqlite::types::Value::Integer(to_ms));
        }
        if !filter.tag.trim().is_empty() {
            sql.push_str(" AND tags LIKE ?");
            params_vec.push(rusqlite::types::Value::Text(format!("%\"{}\"%", filter.tag.trim())));
        }
        let count_sql = format!("SELECT COUNT(*) FROM ({sql})");
        let total: i64 = conn
            .query_row(&count_sql, rusqlite::params_from_iter(params_vec.iter()), |row| row.get(0))
            .map_err(db_err)?;
        sql.push_str(" ORDER BY saved_at DESC LIMIT ? OFFSET ?");
        params_vec.push(rusqlite::types::Value::Integer(limit.clamp(1, 300) as i64));
        params_vec.push(rusqlite::types::Value::Integer(offset as i64));
        let mut stmt = conn.prepare(&sql).map_err(db_err)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(params_vec.iter()), row_to_knowledge_item).map_err(db_err)?;
        let items = rows.collect::<Result<Vec<_>, _>>().map_err(db_err)?;
        Ok((items, total))
    }

    pub fn update_knowledge_item_fields(
        &self,
        id: &str,
        title: Option<&str>,
        content: Option<&str>,
        summary: Option<&str>,
        category: Option<&str>,
        tags: Option<&[String]>,
        analysis: Option<&str>,
        topics: Option<&[String]>,
        products: Option<&[String]>,
    ) -> AiResult<Value> {
        let mut conn = self.conn()?;
        let tx = conn.transaction().map_err(db_err)?;
        let exists: Option<i64> = tx.query_row("SELECT 1 FROM knowledge_items WHERE id = ?1", [id], |row| row.get(0)).optional().map_err(db_err)?;
        if exists.is_none() {
            return Err("知识条目不存在".into());
        }
        if let Some(title) = title { tx.execute("UPDATE knowledge_items SET title = ?2 WHERE id = ?1", params![id, title.trim()]).map_err(db_err)?; }
        if let Some(content) = content { tx.execute("UPDATE knowledge_items SET content = ?2 WHERE id = ?1", params![id, content]).map_err(db_err)?; }
        if let Some(summary) = summary { tx.execute("UPDATE knowledge_items SET summary = ?2 WHERE id = ?1", params![id, summary.trim()]).map_err(db_err)?; }
        if let Some(category) = category { tx.execute("UPDATE knowledge_items SET category = ?2 WHERE id = ?1", params![id, category.trim()]).map_err(db_err)?; }
        if let Some(tags) = tags { tx.execute("UPDATE knowledge_items SET tags = ?2 WHERE id = ?1", params![id, json_text(&dedupe_strings(tags))]).map_err(db_err)?; }
        if let Some(analysis) = analysis { tx.execute("UPDATE knowledge_items SET analysis = ?2 WHERE id = ?1", params![id, analysis]).map_err(db_err)?; }
        if let Some(topics) = topics { tx.execute("UPDATE knowledge_items SET topics = ?2 WHERE id = ?1", params![id, json_text(&dedupe_strings(topics))]).map_err(db_err)?; }
        if let Some(products) = products { tx.execute("UPDATE knowledge_items SET products = ?2 WHERE id = ?1", params![id, json_text(&dedupe_strings(products))]).map_err(db_err)?; }
        tx.execute("UPDATE knowledge_items SET updated_at = ?2 WHERE id = ?1", params![id, now_ms()]).map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        drop(conn);
        self.get_knowledge_item(id)?.ok_or_else(|| "知识条目不存在".into())
    }

    pub fn delete_knowledge_item(&self, id: &str) -> AiResult<()> {
        let mut conn = self.conn()?;
        let tx = conn.transaction().map_err(db_err)?;
        let chunk_ids: Vec<i64> = {
            let mut stmt = tx.prepare("SELECT id FROM knowledge_chunks WHERE item_id = ?1").map_err(db_err)?;
            let rows = stmt.query_map([id], |row| row.get(0)).map_err(db_err)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(db_err)?
        };
        for chunk_id in chunk_ids {
            tx.execute("DELETE FROM knowledge_fts WHERE rowid = ?1", [chunk_id]).map_err(db_err)?;
        }
        tx.execute("DELETE FROM knowledge_chunks WHERE item_id = ?1", [id]).map_err(db_err)?;
        tx.execute("DELETE FROM knowledge_items WHERE id = ?1", [id]).map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    pub fn rename_category(&self, from: &str, to: &str) -> AiResult<()> {
        let to = to.trim();
        if to.is_empty() { return Err("分类名不能为空".into()); }
        let conn = self.conn()?;
        conn.execute("UPDATE knowledge_items SET category = ?2, updated_at = ?3 WHERE category = ?1", params![from.trim(), to, now_ms()]).map_err(db_err)?;
        Ok(())
    }

    pub fn delete_category(&self, category: &str) -> AiResult<()> {
        let conn = self.conn()?;
        conn.execute("UPDATE knowledge_items SET category = '', updated_at = ?2 WHERE category = ?1", params![category.trim(), now_ms()]).map_err(db_err)?;
        Ok(())
    }

    pub fn list_knowledge_categories(&self) -> AiResult<Vec<Value>> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT category, COUNT(*) FROM knowledge_items GROUP BY category ORDER BY COUNT(*) DESC")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| {
                Ok(json!({ "category": row.get::<_, String>(0)?, "count": row.get::<_, i64>(1)? }))
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn delete_item_chunks(&self, item_id: &str) -> AiResult<()> {
        let mut conn = self.conn()?;
        let tx = conn.transaction().map_err(db_err)?;
        let chunk_ids: Vec<i64> = {
            let mut stmt = tx.prepare("SELECT id FROM knowledge_chunks WHERE item_id = ?1").map_err(db_err)?;
            let rows = stmt.query_map([item_id], |row| row.get(0)).map_err(db_err)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(db_err)?
        };
        for chunk_id in chunk_ids {
            tx.execute("DELETE FROM knowledge_fts WHERE rowid = ?1", [chunk_id]).map_err(db_err)?;
        }
        tx.execute("DELETE FROM knowledge_chunks WHERE item_id = ?1", [item_id]).map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    pub fn insert_chunk(
        &self,
        item_id: &str,
        chunk_index: i64,
        content: &str,
        content_hash: &str,
        token_count: usize,
        title: &str,
        tags: &[String],
        category: &str,
    ) -> AiResult<i64> {
        let mut conn = self.conn()?;
        let tx = conn.transaction().map_err(db_err)?;
        tx.execute(
            "INSERT INTO knowledge_chunks(item_id, chunk_index, content, content_hash, token_count, created_at) VALUES (?1,?2,?3,?4,?5,?6)",
            params![item_id, chunk_index, content, content_hash, token_count as i64, now_ms()],
        )
        .map_err(db_err)?;
        let rowid = tx.last_insert_rowid();
        let fts_tags = if category.trim().is_empty() { tags.join(" ") } else { format!("{} {}", tags.join(" "), category.trim()) };
        tx.execute(
            "INSERT INTO knowledge_fts(rowid, content, title, tags) VALUES (?1, ?2, ?3, ?4)",
            params![rowid, content, title, fts_tags],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(rowid)
    }

    pub fn chunk_exists(&self, item_id: &str, content_hash: &str) -> AiResult<bool> {
        let conn = self.conn()?;
        let found: Option<i64> = conn
            .query_row(
                "SELECT id FROM knowledge_chunks WHERE item_id = ?1 AND content_hash = ?2 LIMIT 1",
                params![item_id, content_hash],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_err)?;
        Ok(found.is_some())
    }

    pub fn update_chunk_embedding(&self, chunk_id: i64, embedding: &[f32], model: &str) -> AiResult<()> {
        let conn = self.conn()?;
        conn.execute(
            "UPDATE knowledge_chunks SET embedding = ?2, embedding_model = ?3 WHERE id = ?1",
            params![chunk_id, encode_f32_vec(embedding), model],
        )
        .map_err(db_err)?;
        Ok(())
    }

    pub fn list_chunks_for_item(&self, item_id: &str) -> AiResult<Vec<KnowledgeChunk>> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT c.id, c.item_id, c.chunk_index, c.content, c.content_hash, c.embedding, c.embedding_model,
                        i.title, i.tags, i.category, i.source_type, i.source_url, i.source_id, i.author, i.published_at, i.saved_at
                 FROM knowledge_chunks c JOIN knowledge_items i ON i.id = c.item_id
                 WHERE c.item_id = ?1 ORDER BY c.chunk_index ASC",
            )
            .map_err(db_err)?;
        let rows = stmt.query_map([item_id], row_to_chunk).map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn chunks_needing_embedding(&self, model: &str, limit: usize) -> AiResult<Vec<KnowledgeChunk>> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT c.id, c.item_id, c.chunk_index, c.content, c.content_hash, c.embedding, c.embedding_model,
                        i.title, i.tags, i.category, i.source_type, i.source_url, i.source_id, i.author, i.published_at, i.saved_at
                 FROM knowledge_chunks c JOIN knowledge_items i ON i.id = c.item_id
                 WHERE c.embedding IS NULL OR c.embedding_model != ?1
                 ORDER BY c.id ASC LIMIT ?2",
            )
            .map_err(db_err)?;
        let rows = stmt.query_map(params![model, limit.max(1) as i64], row_to_chunk).map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn all_chunks_with_embeddings(&self, filter: &KnowledgeFilter) -> AiResult<Vec<KnowledgeChunk>> {
        let conn = self.conn()?;
        let mut sql = String::from(
            "SELECT c.id, c.item_id, c.chunk_index, c.content, c.content_hash, c.embedding, c.embedding_model,
                    i.title, i.tags, i.category, i.source_type, i.source_url, i.source_id, i.author, i.published_at, i.saved_at
             FROM knowledge_chunks c JOIN knowledge_items i ON i.id = c.item_id
             WHERE c.embedding IS NOT NULL",
        );
        let mut args: Vec<rusqlite::types::Value> = Vec::new();
        if !filter.source_type.trim().is_empty() {
            sql.push_str(" AND i.source_type = ?");
            args.push(rusqlite::types::Value::Text(filter.source_type.trim().to_string()));
        }
        if !filter.category.trim().is_empty() {
            sql.push_str(" AND i.category = ?");
            args.push(rusqlite::types::Value::Text(filter.category.trim().to_string()));
        }
        if let Some(from) = filter.from_ms {
            sql.push_str(" AND i.saved_at >= ?");
            args.push(rusqlite::types::Value::Integer(from));
        }
        if let Some(to) = filter.to_ms {
            sql.push_str(" AND i.saved_at <= ?");
            args.push(rusqlite::types::Value::Integer(to));
        }
        if !filter.tag.trim().is_empty() {
            sql.push_str(" AND i.tags LIKE ?");
            args.push(rusqlite::types::Value::Text(format!("%\"{}\"%", filter.tag.trim())));
        }
        let mut stmt = conn.prepare(&sql).map_err(db_err)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args.iter()), row_to_chunk).map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn search_chunks_fts(&self, query: &str, filter: &KnowledgeFilter, limit: usize) -> AiResult<Vec<KnowledgeChunk>> {
        let tokens: Vec<String> = query
            .split(|c: char| c.is_whitespace() || matches!(c, ',' | '，' | ';' | '；' | '。' | '？' | '?' | '!' | '！'))
            .map(str::trim)
            .filter(|t| t.chars().count() >= 2)
            .map(|t| format!("\"{}\"", t.replace('"', " ")))
            .collect();
        if tokens.is_empty() {
            return Ok(Vec::new());
        }
        let match_query = tokens.join(" OR ");
        let conn = self.conn()?;
        let mut sql = String::from(
            "SELECT c.id, c.item_id, c.chunk_index, c.content, c.content_hash, c.embedding, c.embedding_model,
                    i.title, i.tags, i.category, i.source_type, i.source_url, i.source_id, i.author, i.published_at, i.saved_at
             FROM knowledge_fts f
             JOIN knowledge_chunks c ON c.id = f.rowid
             JOIN knowledge_items i ON i.id = c.item_id
             WHERE knowledge_fts MATCH ?",
        );
        let mut args: Vec<rusqlite::types::Value> = vec![rusqlite::types::Value::Text(match_query)];
        if !filter.source_type.trim().is_empty() {
            sql.push_str(" AND i.source_type = ?");
            args.push(rusqlite::types::Value::Text(filter.source_type.trim().to_string()));
        }
        if !filter.category.trim().is_empty() {
            sql.push_str(" AND i.category = ?");
            args.push(rusqlite::types::Value::Text(filter.category.trim().to_string()));
        }
        if let Some(from) = filter.from_ms {
            sql.push_str(" AND i.saved_at >= ?");
            args.push(rusqlite::types::Value::Integer(from));
        }
        if let Some(to) = filter.to_ms {
            sql.push_str(" AND i.saved_at <= ?");
            args.push(rusqlite::types::Value::Integer(to));
        }
        if !filter.tag.trim().is_empty() {
            sql.push_str(" AND i.tags LIKE ?");
            args.push(rusqlite::types::Value::Text(format!("%\"{}\"%", filter.tag.trim())));
        }
        sql.push_str(" ORDER BY bm25(knowledge_fts) ASC LIMIT ?");
        args.push(rusqlite::types::Value::Integer(limit.clamp(1, 200) as i64));
        let mut stmt = conn.prepare(&sql).map_err(db_err)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args.iter()), row_to_chunk).map_err(db_err)?;
        let mut result = Vec::new();
        for row in rows {
            if let Ok(chunk) = row { result.push(chunk); }
        }
        Ok(result)
    }

    pub fn search_chunks_like(&self, query: &str, filter: &KnowledgeFilter, limit: usize) -> AiResult<Vec<KnowledgeChunk>> {
        let terms: Vec<String> = query
            .split_whitespace()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .take(8)
            .map(str::to_string)
            .collect();
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.conn()?;
        let mut sql = String::from(
            "SELECT c.id, c.item_id, c.chunk_index, c.content, c.content_hash, c.embedding, c.embedding_model,
                    i.title, i.tags, i.category, i.source_type, i.source_url, i.source_id, i.author, i.published_at, i.saved_at
             FROM knowledge_chunks c JOIN knowledge_items i ON i.id = c.item_id WHERE (",
        );
        let mut args: Vec<rusqlite::types::Value> = Vec::new();
        let mut clauses = Vec::new();
        for term in &terms {
            clauses.push("(c.content LIKE ? OR i.title LIKE ? OR i.tags LIKE ?)");
            let pattern = format!("%{}%", term.replace('%', "\\%"));
            args.push(rusqlite::types::Value::Text(pattern.clone()));
            args.push(rusqlite::types::Value::Text(pattern.clone()));
            args.push(rusqlite::types::Value::Text(pattern));
        }
        sql.push_str(&clauses.join(" OR "));
        sql.push(')');
        if !filter.source_type.trim().is_empty() {
            sql.push_str(" AND i.source_type = ?");
            args.push(rusqlite::types::Value::Text(filter.source_type.trim().to_string()));
        }
        if !filter.category.trim().is_empty() {
            sql.push_str(" AND i.category = ?");
            args.push(rusqlite::types::Value::Text(filter.category.trim().to_string()));
        }
        if let Some(from) = filter.from_ms {
            sql.push_str(" AND i.saved_at >= ?");
            args.push(rusqlite::types::Value::Integer(from));
        }
        if let Some(to) = filter.to_ms {
            sql.push_str(" AND i.saved_at <= ?");
            args.push(rusqlite::types::Value::Integer(to));
        }
        if !filter.tag.trim().is_empty() {
            sql.push_str(" AND i.tags LIKE ?");
            args.push(rusqlite::types::Value::Text(format!("%\"{}\"%", filter.tag.trim())));
        }
        sql.push_str(" ORDER BY i.saved_at DESC LIMIT ?");
        args.push(rusqlite::types::Value::Integer(limit.clamp(1, 200) as i64));
        let mut stmt = conn.prepare(&sql).map_err(db_err)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args.iter()), row_to_chunk).map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn clear_all_embeddings(&self) -> AiResult<usize> {
        let conn = self.conn()?;
        let changed = conn.execute("UPDATE knowledge_chunks SET embedding = NULL, embedding_model = ''", []).map_err(db_err)?;
        Ok(changed)
    }

    pub fn embedding_stats(&self) -> AiResult<Value> {
        let conn = self.conn()?;
        let total: i64 = conn.query_row("SELECT COUNT(*) FROM knowledge_chunks", [], |r| r.get(0)).map_err(db_err)?;
        let embedded: i64 = conn.query_row("SELECT COUNT(*) FROM knowledge_chunks WHERE embedding IS NOT NULL", [], |r| r.get(0)).map_err(db_err)?;
        let items: i64 = conn.query_row("SELECT COUNT(*) FROM knowledge_items", [], |r| r.get(0)).map_err(db_err)?;
        Ok(json!({ "chunks": total, "embeddedChunks": embedded, "items": items }))
    }

    pub fn clear_knowledge(&self) -> AiResult<()> {
        let conn = self.conn()?;
        conn.execute_batch("DELETE FROM knowledge_fts; DELETE FROM knowledge_chunks; DELETE FROM knowledge_items;").map_err(db_err)?;
        Ok(())
    }

    // ---------- Reports ----------
    pub fn save_report(&self, mut report: ReportRecord) -> AiResult<ReportRecord> {
        if report.id.trim().is_empty() {
            report.id = new_id("report");
        }
        report.id = super::types::sanitize_id(&report.id, "report");
        report.title = if report.title.trim().is_empty() { "未命名报告".into() } else { report.title.trim().chars().take(200).collect() };
        let now = now_ms();
        if report.created_at <= 0 { report.created_at = now; }
        report.updated_at = now;
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO ai_reports(id, title, kind, topic, question, content_markdown, sources, tags, conversation_id, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)
             ON CONFLICT(id) DO UPDATE SET title=excluded.title, kind=excluded.kind, topic=excluded.topic, question=excluded.question, content_markdown=excluded.content_markdown, sources=excluded.sources, tags=excluded.tags, conversation_id=excluded.conversation_id, updated_at=excluded.updated_at",
            params![
                report.id,
                report.title,
                report.kind,
                report.topic,
                report.question,
                report.content_markdown,
                json_text(&report.sources),
                json_text(&report.tags),
                report.conversation_id,
                report.created_at,
                report.updated_at
            ],
        )
        .map_err(db_err)?;
        Ok(report)
    }

    pub fn get_report(&self, id: &str) -> AiResult<Option<ReportRecord>> {
        let conn = self.conn()?;
        conn.query_row(
            "SELECT id, title, kind, topic, question, content_markdown, sources, tags, conversation_id, created_at, updated_at FROM ai_reports WHERE id = ?1",
            [id],
            row_to_report,
        )
        .optional()
        .map_err(db_err)
    }

    pub fn list_reports(&self, limit: usize) -> AiResult<Vec<ReportRecord>> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT id, title, kind, topic, question, content_markdown, sources, tags, conversation_id, created_at, updated_at FROM ai_reports ORDER BY updated_at DESC LIMIT ?1")
            .map_err(db_err)?;
        let rows = stmt.query_map([limit.clamp(1, 500) as i64], row_to_report).map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn delete_report(&self, id: &str) -> AiResult<()> {
        let conn = self.conn()?;
        conn.execute("DELETE FROM ai_reports WHERE id = ?1", [id]).map_err(db_err)?;
        Ok(())
    }

    // ---------- Trackers ----------
    pub fn list_trackers(&self, include_disabled: bool) -> AiResult<Vec<TrackerRecord>> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT id, tracker_type, target, label, extra, filters, enabled, notify_enabled, notify_level, interval_minutes, created_at, last_checked_at, next_run_at, last_status, last_error, last_digest_at FROM ai_trackers WHERE (?1 = 1 OR enabled = 1) ORDER BY created_at DESC")
            .map_err(db_err)?;
        let rows = stmt.query_map([include_disabled as i64], row_to_tracker).map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn get_tracker(&self, id: &str) -> AiResult<Option<TrackerRecord>> {
        let conn = self.conn()?;
        conn.query_row(
            "SELECT id, tracker_type, target, label, extra, filters, enabled, notify_enabled, notify_level, interval_minutes, created_at, last_checked_at, next_run_at, last_status, last_error, last_digest_at FROM ai_trackers WHERE id = ?1",
            [id],
            row_to_tracker,
        )
        .optional()
        .map_err(db_err)
    }

    pub fn upsert_tracker(&self, mut tracker: TrackerRecord) -> AiResult<TrackerRecord> {
        tracker.id = super::types::sanitize_id(&tracker.id, "tracker");
        tracker.tracker_type = tracker.tracker_type.trim().to_ascii_lowercase();
        if !matches!(tracker.tracker_type.as_str(), "user" | "topic" | "product" | "keyword") {
            return Err("追踪类型必须是 user / topic / product / keyword".into());
        }
        tracker.target = tracker.target.trim().chars().take(300).collect();
        if tracker.target.is_empty() {
            return Err("追踪目标不能为空".into());
        }
        if tracker.label.trim().is_empty() {
            tracker.label = tracker.target.clone();
        }
        if tracker.interval_minutes < 5 { tracker.interval_minutes = 15; }
        if tracker.interval_minutes > 10080 { tracker.interval_minutes = 10080; }
        if tracker.notify_level.is_empty() { tracker.notify_level = "info".into(); }
        if tracker.notify_level != "important" { tracker.notify_level = "info".into(); }
        let now = now_ms();
        let created = self.get_tracker(&tracker.id)?.map(|t| t.created_at).unwrap_or(now);
        tracker.created_at = created;
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO ai_trackers(id, tracker_type, target, label, extra, filters, enabled, notify_enabled, notify_level, interval_minutes, created_at, last_checked_at, next_run_at, last_status, last_error, last_digest_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)
             ON CONFLICT(id) DO UPDATE SET tracker_type=excluded.tracker_type, target=excluded.target, label=excluded.label, extra=excluded.extra, filters=excluded.filters, enabled=excluded.enabled, notify_enabled=excluded.notify_enabled, notify_level=excluded.notify_level, interval_minutes=excluded.interval_minutes, next_run_at=excluded.next_run_at, last_status=excluded.last_status, last_error=excluded.last_error",
            params![
                tracker.id,
                tracker.tracker_type,
                tracker.target,
                tracker.label,
                json_text(&tracker.extra),
                json_text(&tracker.filters),
                tracker.enabled as i64,
                tracker.notify_enabled as i64,
                tracker.notify_level,
                tracker.interval_minutes,
                tracker.created_at,
                tracker.last_checked_at,
                tracker.next_run_at,
                tracker.last_status,
                tracker.last_error,
                tracker.last_digest_at,
            ],
        )
        .map_err(db_err)?;
        Ok(tracker)
    }

    pub fn delete_tracker(&self, id: &str) -> AiResult<()> {
        let mut conn = self.conn()?;
        let tx = conn.transaction().map_err(db_err)?;
        tx.execute("DELETE FROM ai_tracker_seen WHERE tracker_id = ?1", [id]).map_err(db_err)?;
        tx.execute("DELETE FROM ai_tracker_runs WHERE tracker_id = ?1", [id]).map_err(db_err)?;
        tx.execute("DELETE FROM ai_trackers WHERE id = ?1", [id]).map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    pub fn update_tracker_extra(&self, id: &str, extra: &Value) -> AiResult<()> {
        let conn = self.conn()?;
        conn.execute("UPDATE ai_trackers SET extra = ?2 WHERE id = ?1", params![id, json_text(extra)]).map_err(db_err)?;
        Ok(())
    }

    pub fn set_tracker_schedule(&self, id: &str, last_checked: Option<i64>, next_run: Option<i64>, status: &str, error: &str) -> AiResult<()> {
        let conn = self.conn()?;
        conn.execute(
            "UPDATE ai_trackers SET last_checked_at = COALESCE(?2, last_checked_at), next_run_at = ?3, last_status = ?4, last_error = ?5 WHERE id = ?1",
            params![id, last_checked, next_run, status, error.chars().take(500).collect::<String>()],
        )
        .map_err(db_err)?;
        Ok(())
    }

    pub fn set_tracker_last_digest_at(&self, id: &str, at: i64) -> AiResult<()> {
        let conn = self.conn()?;
        conn.execute("UPDATE ai_trackers SET last_digest_at = ?2 WHERE id = ?1", params![id, at]).map_err(db_err)?;
        Ok(())
    }

    pub fn due_trackers(&self, now: i64) -> AiResult<Vec<TrackerRecord>> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT id, tracker_type, target, label, extra, filters, enabled, notify_enabled, notify_level, interval_minutes, created_at, last_checked_at, next_run_at, last_status, last_error, last_digest_at FROM ai_trackers WHERE enabled = 1 AND (next_run_at IS NULL OR next_run_at <= ?1) AND last_status != 'paused_captcha' ORDER BY COALESCE(next_run_at, 0) ASC")
            .map_err(db_err)?;
        let rows = stmt.query_map([now], row_to_tracker).map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn tracker_has_seen(&self, tracker_id: &str, feed_id: &str) -> AiResult<bool> {
        let conn = self.conn()?;
        let found: Option<i64> = conn
            .query_row("SELECT 1 FROM ai_tracker_seen WHERE tracker_id = ?1 AND feed_id = ?2", params![tracker_id, feed_id], |row| row.get(0))
            .optional()
            .map_err(db_err)?;
        Ok(found.is_some())
    }

    /// 返回 true 表示新插入，false 表示已经处理过（去重）。
    pub fn insert_tracker_seen(
        &self,
        tracker_id: &str,
        feed_id: &str,
        score: f64,
        summary: &str,
        categories: &str,
        worth_reading: bool,
        relation: &str,
    ) -> AiResult<bool> {
        let conn = self.conn()?;
        let changed = conn
            .execute(
                "INSERT OR IGNORE INTO ai_tracker_seen(tracker_id, feed_id, first_seen_at, score, summary, categories, worth_reading, relation) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                params![tracker_id, feed_id, now_ms(), score, summary, categories, worth_reading as i64, relation],
            )
            .map_err(db_err)?;
        Ok(changed > 0)
    }

    pub fn list_tracker_seen(&self, tracker_id: &str, limit: usize) -> AiResult<Vec<Value>> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT feed_id, first_seen_at, score, summary, categories, worth_reading, relation FROM ai_tracker_seen WHERE tracker_id = ?1 ORDER BY first_seen_at DESC LIMIT ?2")
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![tracker_id, limit.max(1) as i64], |row| {
                Ok(json!({
                    "feedId": row.get::<_, String>(0)?,
                    "firstSeenAt": row.get::<_, i64>(1)?,
                    "score": row.get::<_, f64>(2)?,
                    "summary": row.get::<_, String>(3)?,
                    "categories": row.get::<_, String>(4)?,
                    "worthReading": row.get::<_, i64>(5)? != 0,
                    "relation": row.get::<_, String>(6)?,
                }))
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn start_tracker_run(&self, tracker_id: &str) -> AiResult<String> {
        let id = new_id("run");
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO ai_tracker_runs(id, tracker_id, started_at, status, message, items_found, new_items) VALUES (?1,?2,?3,'running','',0,0)",
            params![id, tracker_id, now_ms()],
        )
        .map_err(db_err)?;
        Ok(id)
    }

    pub fn finish_tracker_run(&self, id: &str, status: &str, message: &str, items_found: usize, new_items: usize) -> AiResult<()> {
        let conn = self.conn()?;
        conn.execute(
            "UPDATE ai_tracker_runs SET finished_at = ?2, status = ?3, message = ?4, items_found = ?5, new_items = ?6 WHERE id = ?1",
            params![id, now_ms(), status, message.chars().take(800).collect::<String>(), items_found as i64, new_items as i64],
        )
        .map_err(db_err)?;
        Ok(())
    }

    pub fn list_tracker_runs(&self, tracker_id: Option<&str>, limit: usize) -> AiResult<Vec<TrackerRunRecord>> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT id, tracker_id, started_at, finished_at, status, message, items_found, new_items FROM ai_tracker_runs WHERE (?1 IS NULL OR tracker_id = ?1) ORDER BY started_at DESC LIMIT ?2")
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![tracker_id, limit.clamp(1, 300) as i64], |row| {
                Ok(TrackerRunRecord {
                    id: row.get(0)?,
                    tracker_id: row.get(1)?,
                    started_at: row.get(2)?,
                    finished_at: row.get(3)?,
                    status: row.get(4)?,
                    message: row.get(5)?,
                    items_found: row.get::<_, i64>(6)? as usize,
                    new_items: row.get::<_, i64>(7)? as usize,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    // ---------- Notifications ----------
    /// 返回 Some(id) 表示新通知；None 表示 dedupe_key 已存在被去重。
    pub fn insert_notification(&self, notification: &NotificationRecord) -> AiResult<Option<String>> {
        let conn = self.conn()?;
        let changed = conn
            .execute(
                "INSERT OR IGNORE INTO ai_notifications(id, tracker_id, notification_type, title, body, feed_id, level, read, created_at, dedupe_key) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                params![
                    notification.id,
                    notification.tracker_id,
                    notification.notification_type,
                    notification.title.chars().take(200).collect::<String>(),
                    notification.body.chars().take(2000).collect::<String>(),
                    notification.feed_id,
                    notification.level,
                    notification.read as i64,
                    notification.created_at,
                    notification.dedupe_key,
                ],
            )
            .map_err(db_err)?;
        Ok((changed > 0).then(|| notification.id.clone()))
    }

    pub fn list_notifications(&self, unread_only: bool, limit: usize) -> AiResult<Vec<NotificationRecord>> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT id, tracker_id, notification_type, title, body, feed_id, level, read, created_at, dedupe_key FROM ai_notifications WHERE (?1 = 0 OR read = 0) ORDER BY created_at DESC LIMIT ?2")
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![unread_only as i64, limit.clamp(1, 500) as i64], |row| {
                Ok(NotificationRecord {
                    id: row.get(0)?,
                    tracker_id: row.get(1)?,
                    notification_type: row.get(2)?,
                    title: row.get(3)?,
                    body: row.get(4)?,
                    feed_id: row.get(5)?,
                    level: row.get(6)?,
                    read: row.get::<_, i64>(7)? != 0,
                    created_at: row.get(8)?,
                    dedupe_key: row.get(9)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn unread_notification_count(&self) -> AiResult<i64> {
        let conn = self.conn()?;
        conn.query_row("SELECT COUNT(*) FROM ai_notifications WHERE read = 0", [], |row| row.get(0)).map_err(db_err)
    }

    pub fn mark_notification_read(&self, id: Option<&str>) -> AiResult<()> {
        let conn = self.conn()?;
        match id {
            Some(id) => { conn.execute("UPDATE ai_notifications SET read = 1 WHERE id = ?1", [id]).map_err(db_err)?; }
            None => { conn.execute("UPDATE ai_notifications SET read = 1", []).map_err(db_err)?; }
        }
        Ok(())
    }

    pub fn delete_notification(&self, id: &str) -> AiResult<()> {
        let conn = self.conn()?;
        conn.execute("DELETE FROM ai_notifications WHERE id = ?1", [id]).map_err(db_err)?;
        Ok(())
    }

    pub fn clear_notifications(&self) -> AiResult<()> {
        let conn = self.conn()?;
        conn.execute("DELETE FROM ai_notifications", []).map_err(db_err)?;
        Ok(())
    }

    // ---------- Interests & AI feed ----------
    pub fn list_interests(&self) -> AiResult<Vec<Value>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare("SELECT id, kind, value, weight, updated_at FROM ai_interests ORDER BY weight DESC, updated_at DESC").map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| {
                Ok(json!({
                    "id": row.get::<_, String>(0)?,
                    "kind": row.get::<_, String>(1)?,
                    "value": row.get::<_, String>(2)?,
                    "weight": row.get::<_, f64>(3)?,
                    "updatedAt": row.get::<_, i64>(4)?,
                }))
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn upsert_interest(&self, kind: &str, value: &str, weight: f64) -> AiResult<()> {
        let kind = kind.trim();
        let value = value.trim();
        if value.is_empty() { return Err("兴趣关键词不能为空".into()); }
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO ai_interests(id, kind, value, weight, updated_at) VALUES (?1,?2,?3,?4,?5)
             ON CONFLICT(kind, value) DO UPDATE SET weight = excluded.weight, updated_at = excluded.updated_at",
            params![new_id("int"), if kind.is_empty() { "topic" } else { kind }, value, weight, now_ms()],
        )
        .map_err(db_err)?;
        Ok(())
    }

    pub fn delete_interest(&self, id: &str) -> AiResult<()> {
        let conn = self.conn()?;
        conn.execute("DELETE FROM ai_interests WHERE id = ?1", [id]).map_err(db_err)?;
        Ok(())
    }

    pub fn record_feed_history(&self, feed_id: &str, action: &str) -> AiResult<()> {
        let conn = self.conn()?;
        conn.execute("INSERT INTO ai_feed_history(feed_id, action, created_at) VALUES (?1,?2,?3)", params![feed_id, action, now_ms()]).map_err(db_err)?;
        Ok(())
    }

    pub fn list_feed_history(&self, limit: usize) -> AiResult<Vec<String>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare("SELECT feed_id FROM ai_feed_history ORDER BY created_at DESC LIMIT ?1").map_err(db_err)?;
        let rows = stmt.query_map([limit.clamp(1, 500) as i64], |row| row.get(0)).map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn replace_feed_recommendations(&self, items: &[FeedRecommendation]) -> AiResult<()> {
        let mut conn = self.conn()?;
        let tx = conn.transaction().map_err(db_err)?;
        tx.execute("DELETE FROM ai_feed_cache", []).map_err(db_err)?;
        let now = now_ms();
        for item in items {
            tx.execute(
                "INSERT INTO ai_feed_cache(id, feed_id, title, summary, reason, category, score, author, url, feed_json, created_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                params![
                    new_id("rec"),
                    item.feed_id,
                    item.title,
                    item.summary,
                    item.reason,
                    item.category,
                    item.score,
                    item.author,
                    item.url,
                    json_text(&item.feed),
                    now
                ],
            )
            .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    pub fn list_feed_recommendations(&self, category: Option<&str>, limit: usize) -> AiResult<Vec<FeedRecommendation>> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT feed_id, title, summary, reason, category, score, author, url, feed_json, created_at FROM ai_feed_cache WHERE (?1 IS NULL OR ?1 = '' OR category = ?1) ORDER BY score DESC, created_at DESC LIMIT ?2")
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![category, limit.clamp(1, 200) as i64], |row| {
                Ok(FeedRecommendation {
                    feed_id: row.get(0)?,
                    title: row.get(1)?,
                    summary: row.get(2)?,
                    reason: row.get(3)?,
                    category: row.get(4)?,
                    score: row.get(5)?,
                    author: row.get(6)?,
                    url: row.get(7)?,
                    feed: parse_json(&row.get::<_, String>(8)?),
                    shown_at: Some(row.get(9)?),
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }
}

fn dedupe_strings(values: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for value in values {
        let value = value.trim();
        if value.is_empty() { continue; }
        let value = value.chars().take(80).collect::<String>();
        if !out.iter().any(|v| v == &value) {
            out.push(value);
        }
    }
    out
}

const KNOWLEDGE_SELECT: &str = "SELECT id, title, content, summary, source_type, source_url, source_id, author, published_at, saved_at, tags, category, keywords, topics, products, analysis, images, updated_at, (SELECT COUNT(*) FROM knowledge_chunks c WHERE c.item_id = knowledge_items.id) AS chunk_count, (SELECT COUNT(*) FROM knowledge_chunks c WHERE c.item_id = knowledge_items.id AND c.embedding IS NOT NULL) AS embedded_count FROM knowledge_items";

fn row_to_knowledge_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let tags: String = row.get(10)?;
    let keywords: String = row.get(12)?;
    let topics: String = row.get(13)?;
    let products: String = row.get(14)?;
    let images: String = row.get(16)?;
    Ok(json!({
        "id": row.get::<_, String>(0)?,
        "title": row.get::<_, String>(1)?,
        "content": row.get::<_, String>(2)?,
        "summary": row.get::<_, String>(3)?,
        "sourceType": row.get::<_, String>(4)?,
        "sourceUrl": row.get::<_, String>(5)?,
        "sourceId": row.get::<_, String>(6)?,
        "author": row.get::<_, String>(7)?,
        "publishedAt": row.get::<_, Option<i64>>(8)?,
        "savedAt": row.get::<_, Option<i64>>(9)?.unwrap_or(0),
        "tags": parse_json_vec(&tags),
        "category": row.get::<_, String>(11)?,
        "keywords": parse_json_vec(&keywords),
        "topics": parse_json_vec(&topics),
        "products": parse_json_vec(&products),
        "analysis": row.get::<_, String>(15)?,
        "images": parse_json_vec(&images),
        "updatedAt": row.get::<_, i64>(17)?,
        "chunkCount": row.get::<_, i64>(18)?,
        "embeddedCount": row.get::<_, i64>(19)?,
    }))
}

fn row_to_chunk(row: &rusqlite::Row<'_>) -> rusqlite::Result<KnowledgeChunk> {
    let embedding: Option<Vec<u8>> = row.get(5)?;
    let tags: String = row.get(8)?;
    Ok(KnowledgeChunk {
        id: row.get(0)?,
        item_id: row.get(1)?,
        chunk_index: row.get(2)?,
        content: row.get(3)?,
        content_hash: row.get(4)?,
        embedding: embedding.map(|bytes| decode_f32_vec(&bytes)),
        embedding_model: row.get(6)?,
        title: row.get(7)?,
        tags: parse_json_vec(&tags),
        category: row.get(9)?,
        source_type: row.get(10)?,
        source_url: row.get(11)?,
        source_id: row.get(12)?,
        author: row.get(13)?,
        published_at: row.get(14)?,
        saved_at: row.get(15)?,
    })
}

fn row_to_button(row: &rusqlite::Row<'_>) -> rusqlite::Result<ButtonRecord> {
    let contexts: String = row.get(7)?;
    let tools: String = row.get(9)?;
    Ok(ButtonRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        icon: row.get(2)?,
        description: row.get(3)?,
        system_prompt: row.get(4)?,
        user_prompt_template: row.get(5)?,
        output_format: row.get(6)?,
        applicable_context: parse_json_vec(&contexts),
        model_override: row.get(8)?,
        enabled_tools: parse_json_vec(&tools),
        allow_comments: row.get::<_, i64>(10)? != 0,
        knowledge_enabled: row.get::<_, i64>(11)? != 0,
        web_search_enabled: row.get::<_, i64>(12)? != 0,
        enabled: row.get::<_, i64>(13)? != 0,
        sort_order: row.get(14)?,
        created_at: row.get(15)?,
        updated_at: row.get(16)?,
        builtin: row.get::<_, i64>(17).unwrap_or(0) != 0,
    })
}

fn row_to_report(row: &rusqlite::Row<'_>) -> rusqlite::Result<ReportRecord> {
    let sources: String = row.get(6)?;
    let tags: String = row.get(7)?;
    Ok(ReportRecord {
        id: row.get(0)?,
        title: row.get(1)?,
        kind: row.get(2)?,
        topic: row.get(3)?,
        question: row.get(4)?,
        content_markdown: row.get(5)?,
        sources: parse_json(&sources),
        tags: parse_json_vec(&tags),
        conversation_id: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

fn row_to_tracker(row: &rusqlite::Row<'_>) -> rusqlite::Result<TrackerRecord> {
    let extra: String = row.get(4)?;
    let filters: String = row.get(5)?;
    Ok(TrackerRecord {
        id: row.get(0)?,
        tracker_type: row.get(1)?,
        target: row.get(2)?,
        label: row.get(3)?,
        extra: parse_json(&extra),
        filters: parse_json(&filters),
        enabled: row.get::<_, i64>(6)? != 0,
        notify_enabled: row.get::<_, i64>(7)? != 0,
        notify_level: row.get(8)?,
        interval_minutes: row.get::<_, i64>(9)?.max(5) as u32,
        created_at: row.get(10)?,
        last_checked_at: row.get(11)?,
        next_run_at: row.get(12)?,
        last_status: row.get(13)?,
        last_error: row.get(14)?,
        last_digest_at: row.get(15)?,
    })
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS ai_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS ai_models (model_id TEXT PRIMARY KEY, payload TEXT NOT NULL, fetched_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS ai_conversations (id TEXT PRIMARY KEY, title TEXT NOT NULL, kind TEXT NOT NULL, model TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS ai_messages (id TEXT PRIMARY KEY, conversation_id TEXT NOT NULL, role TEXT NOT NULL, content TEXT NOT NULL, reasoning TEXT NOT NULL, model TEXT NOT NULL, usage TEXT NOT NULL, extra TEXT NOT NULL, created_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS idx_ai_messages_conv ON ai_messages(conversation_id, created_at);
CREATE TABLE IF NOT EXISTS ai_tasks (id TEXT PRIMARY KEY, conversation_id TEXT NOT NULL, kind TEXT NOT NULL, status TEXT NOT NULL, model TEXT NOT NULL, prompt TEXT NOT NULL, error TEXT NOT NULL, created_at INTEGER NOT NULL, started_at INTEGER, finished_at INTEGER, usage TEXT NOT NULL DEFAULT '', meta TEXT NOT NULL DEFAULT '');
CREATE INDEX IF NOT EXISTS idx_ai_tasks_conv ON ai_tasks(conversation_id, created_at);
CREATE TABLE IF NOT EXISTS ai_tool_calls (id TEXT PRIMARY KEY, task_id TEXT NOT NULL, conversation_id TEXT NOT NULL, tool_name TEXT NOT NULL, arguments TEXT NOT NULL, result_summary TEXT NOT NULL, success INTEGER NOT NULL, error TEXT NOT NULL, duration_ms INTEGER NOT NULL, requires_confirmation INTEGER NOT NULL DEFAULT 0, scope TEXT NOT NULL DEFAULT '', created_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS idx_ai_tool_calls_conv ON ai_tool_calls(conversation_id, created_at);
CREATE TABLE IF NOT EXISTS ai_call_history (id TEXT PRIMARY KEY, task_id TEXT NOT NULL, conversation_id TEXT NOT NULL, model TEXT NOT NULL, endpoint TEXT NOT NULL, prompt_tokens INTEGER NOT NULL, completion_tokens INTEGER NOT NULL, total_tokens INTEGER NOT NULL, cost REAL, duration_ms INTEGER NOT NULL, success INTEGER NOT NULL, error TEXT NOT NULL, created_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS ai_analysis_cache (cache_key TEXT PRIMARY KEY, kind TEXT NOT NULL, feed_id TEXT NOT NULL, model TEXT NOT NULL, result TEXT NOT NULL, created_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS ai_buttons (id TEXT PRIMARY KEY, name TEXT NOT NULL, icon TEXT NOT NULL, description TEXT NOT NULL, system_prompt TEXT NOT NULL, user_prompt_template TEXT NOT NULL, output_format TEXT NOT NULL, applicable_context TEXT NOT NULL, model_override TEXT NOT NULL, enabled_tools TEXT NOT NULL, allow_comments INTEGER NOT NULL DEFAULT 0, knowledge_enabled INTEGER NOT NULL DEFAULT 0, web_search_enabled INTEGER NOT NULL DEFAULT 0, enabled INTEGER NOT NULL DEFAULT 1, sort_order INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, builtin INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS knowledge_items (id TEXT PRIMARY KEY, title TEXT NOT NULL, content TEXT NOT NULL, summary TEXT NOT NULL, source_type TEXT NOT NULL, source_url TEXT NOT NULL, source_id TEXT NOT NULL, author TEXT NOT NULL, published_at INTEGER, saved_at INTEGER NOT NULL, tags TEXT NOT NULL, category TEXT NOT NULL, keywords TEXT NOT NULL, topics TEXT NOT NULL, products TEXT NOT NULL, analysis TEXT NOT NULL, images TEXT NOT NULL, updated_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS idx_knowledge_saved ON knowledge_items(saved_at DESC);
CREATE TABLE IF NOT EXISTS knowledge_chunks (id INTEGER PRIMARY KEY AUTOINCREMENT, item_id TEXT NOT NULL, chunk_index INTEGER NOT NULL, content TEXT NOT NULL, content_hash TEXT NOT NULL, token_count INTEGER NOT NULL, embedding BLOB, embedding_model TEXT NOT NULL DEFAULT '', created_at INTEGER NOT NULL, UNIQUE(item_id, chunk_index));
CREATE INDEX IF NOT EXISTS idx_knowledge_chunks_item ON knowledge_chunks(item_id);
CREATE TABLE IF NOT EXISTS ai_reports (id TEXT PRIMARY KEY, title TEXT NOT NULL, kind TEXT NOT NULL, topic TEXT NOT NULL, question TEXT NOT NULL, content_markdown TEXT NOT NULL, sources TEXT NOT NULL, tags TEXT NOT NULL, conversation_id TEXT, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS ai_trackers (id TEXT PRIMARY KEY, tracker_type TEXT NOT NULL, target TEXT NOT NULL, label TEXT NOT NULL, extra TEXT NOT NULL, filters TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1, notify_enabled INTEGER NOT NULL DEFAULT 1, notify_level TEXT NOT NULL DEFAULT 'info', interval_minutes INTEGER NOT NULL DEFAULT 60, created_at INTEGER NOT NULL, last_checked_at INTEGER, next_run_at INTEGER, last_status TEXT NOT NULL DEFAULT '', last_error TEXT NOT NULL DEFAULT '', last_digest_at INTEGER);
CREATE TABLE IF NOT EXISTS ai_tracker_seen (tracker_id TEXT NOT NULL, feed_id TEXT NOT NULL, first_seen_at INTEGER NOT NULL, score REAL NOT NULL DEFAULT 0, summary TEXT NOT NULL DEFAULT '', categories TEXT NOT NULL DEFAULT '', worth_reading INTEGER NOT NULL DEFAULT 0, relation TEXT NOT NULL DEFAULT '', PRIMARY KEY(tracker_id, feed_id));
CREATE TABLE IF NOT EXISTS ai_tracker_runs (id TEXT PRIMARY KEY, tracker_id TEXT NOT NULL, started_at INTEGER NOT NULL, finished_at INTEGER, status TEXT NOT NULL, message TEXT NOT NULL, items_found INTEGER NOT NULL DEFAULT 0, new_items INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS idx_tracker_runs_tracker ON ai_tracker_runs(tracker_id, started_at DESC);
CREATE TABLE IF NOT EXISTS ai_notifications (id TEXT PRIMARY KEY, tracker_id TEXT, notification_type TEXT NOT NULL, title TEXT NOT NULL, body TEXT NOT NULL, feed_id TEXT, level TEXT NOT NULL DEFAULT 'info', read INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, dedupe_key TEXT NOT NULL UNIQUE);
CREATE INDEX IF NOT EXISTS idx_notifications_created ON ai_notifications(created_at DESC);
CREATE TABLE IF NOT EXISTS ai_interests (id TEXT PRIMARY KEY, kind TEXT NOT NULL, value TEXT NOT NULL, weight REAL NOT NULL DEFAULT 1, updated_at INTEGER NOT NULL, UNIQUE(kind, value));
CREATE TABLE IF NOT EXISTS ai_feed_history (id INTEGER PRIMARY KEY AUTOINCREMENT, feed_id TEXT NOT NULL, action TEXT NOT NULL, created_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS ai_feed_cache (id TEXT PRIMARY KEY, feed_id TEXT NOT NULL, title TEXT NOT NULL, summary TEXT NOT NULL, reason TEXT NOT NULL, category TEXT NOT NULL, score REAL NOT NULL, author TEXT NOT NULL, url TEXT NOT NULL, feed_json TEXT NOT NULL, created_at INTEGER NOT NULL);
"#;
