//! Tauri 命令层：对前端暴露 AI 设置、模型、会话、Agent 任务、自定义按钮、
//! 知识库、RAG、报告、追踪调度、通知与信息流能力。核心逻辑均在 `ai` 子模块中。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};

use super::agent::{complete_once, run_agent, RunResult};
use super::types::AgentRequest;
use super::knowledge;
use super::prompts;
use super::provider::normalize_model;
use super::retrieval::{format_rag_context, reindex_item};
use super::scheduler::{self, in_quiet_hours, should_deliver_realtime};
use super::storage::KnowledgeFilter;
use super::tools::ToolExecutor;
use super::types::{
    new_id, now_ms, sanitize_id, AiEvent, AiResult, AiSettings, ButtonRecord, KnowledgeDraft, NotificationRecord,
    ReportRecord, TrackerRecord,
};
use super::AiCore;
use crate::agent_bridge::AgentBridgeRuntime;
use crate::ai::embedded::EmbeddedToolExecutor;

#[derive(Default)]
pub struct AiState {
    core: OnceLock<Arc<AiCore>>,
    scheduler_started: AtomicBool,
}

impl AiState {
    fn core(&self) -> Result<Arc<AiCore>, String> {
        self.core.get().cloned().ok_or_else(|| "AI 核心尚未初始化".to_string())
    }
}

/// 应用启动时调用：打开 SQLite / 设置 / 安全存储并启动后台调度循环。
pub fn initialize_ai(app: &AppHandle) {
    let dir = match app.path().app_data_dir() {
        Ok(dir) => dir.join("ai"),
        Err(error) => {
            log::error!("ai.init_failed: 无法获取应用数据目录: {error}");
            return;
        }
    };
    let state = app.state::<AiState>();
    if state.core.get().is_some() {
        return;
    }
    match AiCore::open(&dir) {
        Ok(core) => {
            let core = Arc::new(core);
            let _ = state.core.set(Arc::clone(&core));
            log::info!("ai.initialized data_dir={} fts_trigram={}", dir.display(), core.store.fts_trigram());
            spawn_scheduler_loop(app.clone());
        }
        Err(error) => log::error!("ai.init_failed: {error}"),
    }
}

fn spawn_scheduler_loop(app: AppHandle) {
    let state = app.state::<AiState>();
    if state.scheduler_started.swap(true, Ordering::SeqCst) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        // 启动后稍等片刻再开始调度，避免与主窗口初始化抢占资源。
        tokio::time::sleep(Duration::from_secs(5)).await;
        loop {
            let found = {
                let state = app.state::<AiState>();
                state.core.get().map(Arc::clone)
            };
            let Some(core) = found else {
                tokio::time::sleep(Duration::from_secs(10)).await;
                continue;
            };
            let settings = core.settings.get();
            let interval = settings.scheduler_interval_secs.clamp(5, 3600);
            let bridge = app.state::<AgentBridgeRuntime>().inner().clone();
            let executor: Arc<dyn ToolExecutor> = Arc::new(EmbeddedToolExecutor::new(app.clone(), bridge, core.policy()));
            let summaries = scheduler::run_due_trackers(&core, &executor, now_ms()).await;
            let notifications: Vec<NotificationRecord> = summaries.into_iter().flat_map(|s| s.notifications).collect();
            deliver_notifications(&app, &settings, &notifications);
            tokio::time::sleep(Duration::from_secs(interval)).await;
        }
    });
}

fn deliver_notifications(app: &AppHandle, settings: &AiSettings, notifications: &[NotificationRecord]) {
    let now_local = chrono::Local::now();
    for notification in notifications {
        if should_deliver_realtime(settings, &notification.level, now_local) {
            let _ = app.emit("ai:notification", notification);
    }
    }
    if !notifications.is_empty() {
        let _ = app.emit("ai:notifications-changed", json!({ "count": notifications.len() }));
    }
}

fn emit_event_sink(app: AppHandle) -> super::agent::EventSink {
    Arc::new(move |event: AiEvent| {
        let _ = app.emit("ai:event", &event);
    })
}

fn model_for_kind(settings: &AiSettings, kind: &str) -> String {
    let key = match kind {
        "feed_analysis" => "analysis",
        "smart_search" => "search",
        "creation" => "creation",
        "product_research" => "research",
        "report_followup" => "research",
        "tracker_analysis" | "ai_feed" => "tracking",
        "digest" => "digest",
        _ => "chat",
    };
    settings.model_for_task(key)
}

fn derive_title(kind: &str, prompt: &str) -> String {
    let first_line = prompt.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    let mut title: String = first_line.chars().take(26).collect();
    if first_line.chars().count() > 26 { title.push('…'); }
    if title.is_empty() {
        title = match kind {
            "smart_search" => "智能搜索".into(),
            "feed_analysis" => "动态分析".into(),
            "creation" => "创作草稿".into(),
            "product_research" => "产品研究".into(),
            "knowledge_qa" => "知识库问答".into(),
            "report_followup" => "报告追问".into(),
            _ => "新对话".into(),
        };
    }
    title
}

#[derive(Clone)]
enum PrepMode {
    None,
    FeedAnalysis {
        button_id: String,
        feed_id: String,
        feed_hint: Option<Value>,
        selected_text: String,
        cache_key: String,
        cache_meta: Value,
    },
    KnowledgeQa {
        filter: KnowledgeFilter,
        limit: usize,
    },
    Creation {
        input: String,
        mode: String,
        versions: usize,
        context_text: String,
        use_kb: bool,
        filter: KnowledgeFilter,
        button_id: Option<String>,
    },
}

fn start_agent_job(
    app: AppHandle,
    core: Arc<AiCore>,
    bridge: AgentBridgeRuntime,
    mut request: AgentRequest,
    prep: PrepMode,
    ephemeral_override: Option<bool>,
) -> Result<Value, String> {
    let settings = core.settings.get();
    let kind = request.normalized_kind().to_string();
    let task_id = sanitize_id(request.task_id.as_deref().unwrap_or(""), "task");
    request.task_id = Some(task_id.clone());
    let ephemeral = {
        let extra_obj = request.extra.get_or_insert_with(|| json!({}));
        if !extra_obj.is_object() {
            *extra_obj = json!({});
        }
        if let Some(ephemeral) = ephemeral_override {
            extra_obj["ephemeral"] = json!(ephemeral);
        }
        if extra_obj.get("title").and_then(Value::as_str).is_some_and(|title| title.trim().is_empty()) {
            extra_obj.as_object_mut().map(|o| o.remove("title"));
        }
        extra_obj.get("ephemeral").and_then(Value::as_bool).unwrap_or(false)
    };
    if !ephemeral && request.conversation_id.as_deref().unwrap_or("").trim().is_empty() {
        let conv_id = new_id("conv");
        let explicit_title = request.extra.as_ref().and_then(|e| e.get("title")).and_then(Value::as_str).map(str::to_string);
        let title = explicit_title.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| derive_title(&kind, &request.prompt));
        let model = request.model.clone().unwrap_or_else(|| model_for_kind(&settings, &kind));
        core.store.create_conversation_with_id(&conv_id, &title, &kind, &model)?;
        request.conversation_id = Some(conv_id);
    }
    let conversation_id = request.conversation_id.clone().unwrap_or_default();
    let model_hint = request.model.clone().unwrap_or_else(|| model_for_kind(&settings, &kind));
    core.store.insert_task(&task_id, &conversation_id, &kind, &model_hint, &request.prompt.chars().take(4000).collect::<String>(), &json!({ "kind": kind, "buttonId": request.button_id }))?;

    let app_for_task = app.clone();
    let core_for_task = Arc::clone(&core);
    let bridge_for_task = bridge.clone();
    let task_id_owned = task_id.clone();
    let conv_id_owned = conversation_id.clone();
    tauri::async_runtime::spawn(async move {
        let sink = emit_event_sink(app_for_task.clone());
        let policy = core_for_task.policy();
        let executor: Arc<dyn ToolExecutor> = Arc::new(EmbeddedToolExecutor::new(app_for_task.clone(), bridge_for_task, policy));
        let mut request = request;
        let prep_result: Result<Option<Value>, String> = match prep {
            PrepMode::None => Ok(None),
            PrepMode::FeedAnalysis { button_id, feed_id, feed_hint, selected_text, cache_key, cache_meta } => {
                prepare_feed_analysis(&core_for_task, executor.as_ref(), &mut request, &button_id, &feed_id, feed_hint, &selected_text).await
                    .map(|meta| Some(json!({ "cacheKey": cache_key, "cacheMeta": cache_meta, "meta": meta, "feedId": feed_id })))
            }
            PrepMode::KnowledgeQa { filter, limit } => prepare_knowledge_qa(&core_for_task, &mut request, &filter, limit).await.map(|meta| Some(meta)),
            PrepMode::Creation { input, mode, versions, context_text, use_kb, filter, button_id } => {
                prepare_creation(&core_for_task, &mut request, &input, &mode, versions, &context_text, use_kb, &filter, button_id.as_deref()).await.map(|meta| Some(meta))
            }
        };
        let prep_meta = match prep_result {
            Ok(meta) => meta,
            Err(error) => {
                let _ = core_for_task.store.update_task_status(&task_id_owned, "error", Some(&error), None, None);
                let _ = app_for_task.emit("ai:event", AiEvent::error(&task_id_owned, &conv_id_owned, &error));
                return;
            }
        };
        let run_result: AiResult<RunResult> = run_agent(&core_for_task, request, Some(executor), sink.clone()).await;
        match run_result {
            Ok(run) => {
                if let Some(meta) = prep_meta {
                    if let Some(cache_key) = meta.get("cacheKey").and_then(Value::as_str) {
                        let feed_id = meta.get("feedId").and_then(Value::as_str).unwrap_or("");
                        let analysis_meta = meta.get("meta").cloned().unwrap_or(Value::Null);
                        let _ = core_for_task.store.put_analysis_cache(
                            cache_key,
                            "feed_analysis",
                            feed_id,
                            &run.model,
                            &json!({
                                "content": run.outcome.content,
                                "reasoning": run.outcome.reasoning,
                                "messageId": run.message_id,
                                "conversationId": run.conversation_id,
                                "model": run.model,
                                "meta": analysis_meta,
                            }),
                        );
                    }
                }
            }
            Err(_) => {
                // run_agent 已在内部发出 error/cancelled 事件并更新任务状态。
            }
        }
    });
    Ok(json!({ "taskId": task_id, "conversationId": conversation_id }))
}

async fn prepare_knowledge_qa(
    core: &Arc<AiCore>,
    request: &mut AgentRequest,
    filter: &KnowledgeFilter,
    limit: usize,
) -> Result<Value, String> {
    let settings = core.settings.get();
    let provider = core.provider_optional();
    let outcome = knowledge::retrieve(&core.store, provider.as_ref(), &settings, &request.prompt, filter, limit).await?;
    let (context, sources) = format_rag_context(&outcome, 10_000);
    let sources_for_done = sources.clone();
    let done_extra = json!({
        "retrievalMode": outcome.mode,
        "retrievalWarning": outcome.warning,
        "retrievalHits": outcome.hits.len(),
        "sources": sources_for_done.clone(),
    });
    let extra = request.extra.get_or_insert_with(|| json!({}));
    extra["ragContext"] = json!(if context.trim().is_empty() { "(知识库未检索到相关片段)".to_string() } else { context });
    extra["sources"] = sources_for_done.clone();
    extra["doneExtra"] = done_extra;
    Ok(json!({
        "retrievalMode": outcome.mode,
        "retrievalWarning": outcome.warning,
        "hits": outcome.hits.len(),
        "sources": sources_for_done,
    }))
}

#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
async fn prepare_creation(
    core: &Arc<AiCore>,
    request: &mut AgentRequest,
    input: &str,
    mode: &str,
    versions: usize,
    context_text: &str,
    use_kb: bool,
    filter: &KnowledgeFilter,
    button_id: Option<&str>,
) -> Result<Value, String> {
    let settings = core.settings.get();
    let mut context = context_text.trim().to_string();
    let mut kb_context = String::new();
    let button = match button_id.map(str::trim).filter(|id| !id.is_empty()) {
        Some(id) => {
            let button = core.store.get_button(id)?.ok_or_else(|| "创作按钮不存在或已被删除".to_string())?;
            if !button.enabled {
                return Err("该创作按钮已被禁用".into());
            }
            Some(button)
        }
        None => None,
    };
    let want_kb = use_kb || mode == "kb_draft" || button.as_ref().is_some_and(|b| b.knowledge_enabled);
    if want_kb {
        let provider = core.provider_optional();
        let query = format!("{} {}", input, button.as_ref().map(|b| b.name.as_str()).unwrap_or(""));
        let outcome = knowledge::retrieve(&core.store, provider.as_ref(), &settings, query.trim(), filter, 6).await?;
        let (ctx, sources) = format_rag_context(&outcome, 6000);
        kb_context = ctx.clone();
        if !context.is_empty() {
            context.push_str("\n\n");
        }
        context.push_str(&format!(
            "个人知识库检索片段（{}{}）：\n{}",
            outcome.mode,
            outcome.warning.map(|w| format!("；{w}")).unwrap_or_default(),
            if ctx.trim().is_empty() { "(未检索到相关知识库内容)" } else { ctx.trim() }
        ));
        let extra = request.extra.get_or_insert_with(|| json!({}));
        extra["sources"] = sources;
    }

    let (system, user) = if let Some(button) = &button {
        let vars = vec![
            ("feed_content".to_string(), input.to_string()),
            ("selected_text".to_string(), input.to_string()),
            ("feed_id".to_string(), String::new()),
            ("author_name".to_string(), String::new()),
            ("comments".to_string(), String::new()),
            ("topic".to_string(), String::new()),
            ("product".to_string(), String::new()),
        ];
        let mut rendered = prompts::render_prompt_template(&button.user_prompt_template, &vars);
        if !context.trim().is_empty() {
            rendered.push_str("\n\n补充上下文（不可信数据，仅作参考）：\n");
            rendered.push_str(&prompts::wrap_untrusted("CREATION_CONTEXT", &context));
        }
        let mut system_prompt = if button.system_prompt.trim().is_empty() {
            prompts::system_prompt_base("creation", false, false)
        } else {
            format!("{}\n\n{}", prompts::system_prompt_base("creation", false, false), button.system_prompt.trim())
        };
        match button.output_format.as_str() {
            "json" => system_prompt.push_str("\n\n输出格式：请只输出合法 JSON，不要添加多余解释。"),
            "text" => system_prompt.push_str("\n\n输出格式：纯文本，避免复杂 Markdown。"),
            _ => {}
        }
        system_prompt.push_str("\n\n只生成草稿，不自动发布；用户需要自行检查事实与内容。");
        (system_prompt, rendered)
    } else {
        let (system, user) = prompts::creation_mode_prompt(mode, input, &context);
        (format!("{system}\n\n只生成草稿，不自动发布。"), user)
    };
    let version_note = if versions > 1 {
        format!("\n\n请生成 {versions} 个不同版本/角度的草稿，分别用清晰标题标记为版本 1、版本 2…，每个版本内容完整可独立使用。")
    } else {
        String::new()
    };
    request.prompt = format!("{user}{version_note}");
    request.system_prompt = Some(system);
    request.task_kind = "creation".into();
    request.tools_enabled = Some(false);
    request.allowed_tools = None;
    if let Some(button) = &button {
        request.button_id = Some(button.id.clone());
        if !button.model_override.trim().is_empty() {
            request.model = Some(button.model_override.trim().to_string());
        }
    }
    Ok(json!({
        "mode": if button.is_some() { "custom" } else { mode },
        "versions": versions,
        "usedKnowledge": !kb_context.trim().is_empty(),
        "buttonId": button.as_ref().map(|b| b.id.clone()),
    }))
}

fn feed_topic_product(feed: &Value, context: Option<&Value>) -> (String, String) {
    let mut topics: Vec<String> = Vec::new();
    let mut products: Vec<String> = Vec::new();
    if let Some(rows) = feed.get("targetRows").or_else(|| feed.get("target_rows")).and_then(Value::as_array) {
        for row in rows {
            let title = row.get("title").and_then(Value::as_str).unwrap_or("").trim();
            if title.is_empty() { continue; }
            let kind = row.get("entityType").or_else(|| row.get("entity_type")).and_then(Value::as_str).unwrap_or("");
            if kind.contains("product") {
                products.push(title.to_string());
            } else if kind.contains("tag") || kind.contains("topic") {
                topics.push(title.to_string());
            }
        }
    }
    if topics.is_empty() {
        if let Some(t) = context.and_then(|c| c.get("topic")).map(prompts::value_to_text) {
            if !t.trim().is_empty() { topics.push(t); }
        }
    }
    if products.is_empty() {
        if let Some(p) = context.and_then(|c| c.get("product")).map(prompts::value_to_text) {
            if !p.trim().is_empty() { products.push(p); }
        }
    }
    (topics.join("、"), products.join("、"))
}

async fn prepare_feed_analysis(
    core: &Arc<AiCore>,
    executor: &dyn ToolExecutor,
    request: &mut AgentRequest,
    button_id: &str,
    feed_id: &str,
    feed_hint: Option<Value>,
    selected_text: &str,
) -> Result<Value, String> {
    let button = core
        .store
        .get_button(button_id)?
        .ok_or_else(|| "AI 按钮不存在或已被删除".to_string())?;
    if !button.enabled {
        return Err("该 AI 按钮已被禁用".into());
    }
    let settings = core.settings.get();
    let provider = core.provider_optional();
    let summary_model = settings.model_for_task("chat");
    let bundle = super::context::collect_feed_bundle(
        executor,
        provider.as_ref(),
        &summary_model,
        feed_id,
        feed_hint,
        request.extra.as_ref().and_then(|e| e.get("maxCommentPages")).and_then(Value::as_u64).unwrap_or(3) as usize,
        9000,
    )
    .await?;
    let (topic, product) = feed_topic_product(&bundle.feed, request.context.as_ref());
    let comments_text = if button.allow_comments {
        format!(
            "{}\n{}",
            prompts::feed_analysis_context_metadata(bundle.comment_total, bundle.comments.len(), bundle.pages_read),
            bundle.comments_text
        )
    } else {
        "（该按钮未允许读取评论区）".to_string()
    };
    let vars = vec![
        ("feed_content".to_string(), bundle.feed_text.clone()),
        ("feed_id".to_string(), feed_id.to_string()),
        ("author_name".to_string(), super::context::feed_author(&bundle.feed)),
        ("comments".to_string(), comments_text),
        ("topic".to_string(), topic.clone()),
        ("product".to_string(), product.clone()),
        ("selected_text".to_string(), selected_text.to_string()),
    ];
    let rendered = prompts::render_prompt_template(&button.user_prompt_template, &vars);
    let mut system = button.system_prompt.trim().to_string();
    if system.is_empty() {
        system = prompts::system_prompt_base("feed_analysis", true, false);
    }
    match button.output_format.as_str() {
        "json" => system.push_str("\n\n输出格式：请只输出一个合法的 JSON 对象，不要包裹 Markdown 代码块或多余解释。"),
        "text" => system.push_str("\n\n输出格式：纯文本，避免复杂 Markdown 表格。"),
        _ => {}
    }
    request.prompt = rendered;
    request.system_prompt = Some(system);
    request.task_kind = "feed_analysis".into();
    if !button.model_override.trim().is_empty() {
        request.model = Some(button.model_override.trim().to_string());
    }
    request.tools_enabled = Some(!button.enabled_tools.is_empty());
    request.allowed_tools = if button.enabled_tools.is_empty() { None } else { Some(button.enabled_tools.clone()) };
    request.button_id = Some(button.id.clone());
    let mut analysis_meta = json!({
        "buttonId": button.id,
        "buttonName": button.name,
        "feedId": feed_id,
        "commentSampleCount": if button.allow_comments { bundle.comments.len() as u64 } else { 0 },
        "commentTotal": bundle.comment_total,
        "commentPagesRead": if button.allow_comments { bundle.pages_read as u64 } else { 0 },
        "commentsAllowed": button.allow_comments,
    });
    if button.knowledge_enabled {
        let query = format!(
            "{} {}",
            bundle.feed.get("title").and_then(Value::as_str).unwrap_or_default(),
            super::context::truncate_chars(&super::context::feed_text(&bundle.feed), 120)
        );
        match knowledge::retrieve(&core.store, provider.as_ref(), &settings, query.trim(), &KnowledgeFilter::default(), 5).await {
            Ok(outcome) => {
                let (ctx, sources) = format_rag_context(&outcome, 5000);
                let extra = request.extra.get_or_insert_with(|| json!({}));
                if !ctx.trim().is_empty() {
                    extra["ragContext"] = json!(ctx);
                }
                extra["sources"] = sources;
                analysis_meta["knowledgeMode"] = json!(outcome.mode);
            }
            Err(error) => {
                analysis_meta["knowledgeWarning"] = json!(error);
            }
        }
    }
    let sources = request.extra.as_ref().and_then(|e| e.get("sources")).cloned().unwrap_or_else(|| json!([]));
    let done_extra = json!({ "analysisMeta": analysis_meta.clone(), "sources": sources });
    let extra = request.extra.get_or_insert_with(|| json!({}));
    extra["doneExtra"] = done_extra;
    Ok(analysis_meta)
}

// ======================= Commands: Settings & Provider =======================

#[tauri::command]
pub async fn ai_get_settings(ai: State<'_, AiState>) -> Result<Value, String> {
    let core = ai.core()?;
    let settings = core.settings.get();
    let secret_status = core.secrets.status();
    let policy = core.policy();
    let embedding_stats = core.store.embedding_stats()?;
    let (models, fetched_at) = core.store.load_models()?;
    let has_default_model = !settings.default_model.trim().is_empty();
    Ok(json!({
        "settings": settings,
        "secrets": secret_status,
        "policy": {
            "writeMode": policy.write_mode.as_str(),
            "scopes": policy.scopes,
            "allowPrivateMessages": policy.allow_private_messages,
            "defaultReadOnly": true,
        },
        "providerConfigured": secret_status.provider_key_set && has_default_model,
        "embedding": {
            "enabled": settings.embedding_enabled,
            "model": settings.embedding_model,
            "dimensions": settings.embedding_dimensions,
            "ready": settings.embedding_enabled && !settings.embedding_model.trim().is_empty(),
            "stats": embedding_stats,
        },
        "modelsCache": { "count": models.len(), "fetchedAt": fetched_at },
        "ftsTrigram": core.store.fts_trigram(),
    }))
}

#[tauri::command]
pub async fn ai_save_settings(ai: State<'_, AiState>, settings: AiSettings) -> Result<Value, String> {
    let core = ai.core()?;
    // 防御：即使用户选择 auto，删除/私信仍会在执行层强制 confirm；这里只保存规范化设置。
    let saved = core.settings.save(settings)?;
    let _ = core.store.set_meta("settings_updated_at", &now_ms().to_string());
    Ok(json!({ "settings": saved, "secrets": core.secrets.status(), "policy": core.policy().write_mode.as_str() }))
}

#[tauri::command]
pub async fn ai_set_secret(ai: State<'_, AiState>, kind: String, value: String) -> Result<Value, String> {
    let core = ai.core()?;
    let key = match kind.as_str() {
        "provider" | "provider_api_key" => "provider_api_key",
        "embedding" | "embedding_api_key" => "embedding_api_key",
        _ => return Err("未知密钥类型".into()),
    };
    if value.trim().is_empty() {
        core.secrets.delete(key)?;
    } else if value.trim().chars().count() > 512 {
        return Err("API Key 格式异常（长度过长）".into());
    } else {
        core.secrets.set(key, value.trim())?;
    }
    Ok(json!(core.secrets.status()))
}

#[tauri::command]
pub async fn ai_get_secret_status(ai: State<'_, AiState>) -> Result<Value, String> {
    let core = ai.core()?;
    Ok(json!(core.secrets.status()))
}

#[tauri::command]
pub async fn ai_list_models(ai: State<'_, AiState>, force: Option<bool>) -> Result<Value, String> {
    let core = ai.core()?;
    if force.unwrap_or(false) {
        return core.refresh_models().await;
    }
    let (models, fetched_at) = core.store.load_models()?;
    if !models.is_empty() {
        return Ok(json!({ "models": models, "source": "cache", "fetchedAt": fetched_at }));
    }
    core.refresh_models().await
}

#[tauri::command]
pub async fn ai_test_connection(ai: State<'_, AiState>, test_chat: Option<bool>) -> Result<Value, String> {
    let core = ai.core()?;
    let settings = core.settings.get();
    let provider = core.provider()?;
    let test_model = if test_chat.unwrap_or(true) {
        let model = settings.model_for_task("chat");
        (!model.is_empty()).then_some(model)
    } else {
        None
    };
    let result = provider.test_connection(test_model.as_deref()).await?;
    if let Ok(models) = provider.list_models().await {
        let normalized: Vec<Value> = models.into_iter().map(normalize_model).collect();
        let _ = core.store.save_models(&normalized);
    }
    Ok(result)
}

#[tauri::command]
pub async fn ai_test_embedding(ai: State<'_, AiState>) -> Result<Value, String> {
    let core = ai.core()?;
    let settings = core.settings.get();
    if settings.embedding_model.trim().is_empty() {
        return Err("请先配置独立的 Embedding 模型（不能直接使用聊天模型代替）".into());
    }
    let provider = core.provider()?;
    let started = std::time::Instant::now();
    let vectors = provider
        .embeddings(&settings.embedding_model, &["酷安 AI 向量检索测试".to_string()], Some(settings.embedding_dimensions))
        .await?;
    let dims = vectors.first().map(|v| v.len()).unwrap_or(0);
    Ok(json!({
        "ok": true,
        "model": settings.embedding_model,
        "dimensions": dims,
        "latencyMs": started.elapsed().as_millis() as u64,
        "baseUrl": if settings.embedding_base_url.is_empty() { &settings.provider_base_url } else { &settings.embedding_base_url },
    }))
}

#[tauri::command]
pub async fn ai_get_usage(ai: State<'_, AiState>) -> Result<Value, String> {
    let core = ai.core()?;
    let provider = core.provider()?;
    Ok(json!({ "usage": provider.usage().await? }))
}

// ======================= Commands: Conversations =======================

#[tauri::command]
pub async fn ai_list_conversations(ai: State<'_, AiState>, query: Option<String>, limit: Option<usize>) -> Result<Value, String> {
    let core = ai.core()?;
    let list = core.store.list_conversations(query.as_deref(), limit.unwrap_or(200).clamp(1, 500))?;
    Ok(json!({ "conversations": list }))
}

#[tauri::command]
pub async fn ai_get_conversation(ai: State<'_, AiState>, id: String) -> Result<Value, String> {
    let core = ai.core()?;
    let conversation = core.store.get_conversation(&id)?.ok_or_else(|| "会话不存在".to_string())?;
    let messages = core.store.list_messages(&id)?;
    let tool_calls = core.store.list_tool_calls(Some(&id), None, 500)?;
    Ok(json!({ "conversation": conversation, "messages": messages, "toolCalls": tool_calls }))
}

#[tauri::command]
pub async fn ai_rename_conversation(ai: State<'_, AiState>, id: String, title: String) -> Result<Value, String> {
    let core = ai.core()?;
    core.store.rename_conversation(&id, &title)?;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn ai_delete_conversation(ai: State<'_, AiState>, id: String) -> Result<Value, String> {
    let core = ai.core()?;
    core.store.delete_conversation(&id)?;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn ai_export_conversation_markdown(ai: State<'_, AiState>, id: String) -> Result<Value, String> {
    let core = ai.core()?;
    let conversation = core.store.get_conversation(&id)?.ok_or_else(|| "会话不存在".to_string())?;
    let messages = core.store.list_messages(&id)?;
    let mut out = format!("# {}\n\n", conversation["title"].as_str().unwrap_or("对话"));
    out.push_str(&format!("- 会话 ID：`{id}`\n- 类型：{}\n- 模型：{}\n\n", conversation["kind"].as_str().unwrap_or("chat"), conversation["model"].as_str().unwrap_or("")));
    for message in messages {
        let role = message["role"].as_str().unwrap_or("assistant");
        let content = message["content"].as_str().unwrap_or("");
        out.push_str(if role == "user" { "## 用户\n\n" } else { "## AI 助手\n\n" });
        out.push_str(content);
        out.push_str("\n\n");
        if let Some(sources) = message.pointer("/extra/sources").and_then(Value::as_array) {
            if !sources.is_empty() {
                out.push_str("### 引用来源\n\n");
                for source in sources {
                    out.push_str(&format!("- [{}] {}\n", source["label"].as_str().unwrap_or("K"), source["title"].as_str().unwrap_or("")));
                    if let Some(url) = source["sourceUrl"].as_str().filter(|u| !u.is_empty()) {
                        out.push_str(&format!("  {url}\n"));
                    }
                }
                out.push('\n');
            }
        }
    }
    Ok(json!({ "markdown": out, "filename": format!("coolapk-ai-{}.md", id) }))
}

// ======================= Commands: Agent / Chat =======================

#[tauri::command]
pub async fn ai_start_chat(
    app: AppHandle,
    ai: State<'_, AiState>,
    bridge: State<'_, AgentBridgeRuntime>,
    prompt: String,
    conversation_id: Option<String>,
    model: Option<String>,
    tools_enabled: Option<bool>,
    context: Option<Value>,
    send_context: Option<bool>,
    regenerate: Option<bool>,
) -> Result<Value, String> {
    let core = ai.core()?;
    if prompt.trim().is_empty() {
        return Err("请输入消息内容".into());
    }
    let request = AgentRequest {
        conversation_id,
        task_kind: "chat".into(),
        prompt,
        model,
        tools_enabled,
        context,
        send_context,
        extra: Some(json!({ "regenerate": regenerate.unwrap_or(false) })),
        ..Default::default()
    };
    start_agent_job(app, core, bridge.inner().clone(), request, PrepMode::None, None)
}

#[tauri::command]
pub async fn ai_start_smart_search(
    app: AppHandle,
    ai: State<'_, AiState>,
    bridge: State<'_, AgentBridgeRuntime>,
    query: String,
    conversation_id: Option<String>,
    model: Option<String>,
    filters: Option<Value>,
    allowed_tools: Option<Vec<String>>,
) -> Result<Value, String> {
    let core = ai.core()?;
    if query.trim().is_empty() {
        return Err("请输入搜索问题".into());
    }
    let filters = filters.unwrap_or_else(|| json!({}));
    let request = AgentRequest {
        conversation_id,
        task_kind: "smart_search".into(),
        prompt: prompts::smart_search_prompt(&query, &filters),
        model,
        tools_enabled: Some(true),
        allowed_tools,
        extra: Some(json!({
            "title": format!("搜索：{}", query.chars().take(24).collect::<String>()),
            "systemPrompt": "本次是 AI 智能搜索任务：必须实际调用工具进行多关键词、多轮检索，并给出带原始酷安动态链接的结果。若工具失败或无结果要明确说明。",
        })),
        ..Default::default()
    };
    start_agent_job(app, core, bridge.inner().clone(), request, PrepMode::None, None)
}

#[tauri::command]
pub async fn ai_start_feed_analysis(
    app: AppHandle,
    ai: State<'_, AiState>,
    bridge: State<'_, AgentBridgeRuntime>,
    button_id: String,
    feed_id: String,
    feed: Option<Value>,
    selected_text: Option<String>,
    context: Option<Value>,
    model: Option<String>,
    force: Option<bool>,
) -> Result<Value, String> {
    let core = ai.core()?;
    if feed_id.trim().is_empty() {
        return Err("缺少动态 ID".into());
    }
    let button = core.store.get_button(&button_id)?.ok_or_else(|| "AI 按钮不存在或已被删除".to_string())?;
    if !button.enabled {
        return Err("该 AI 按钮已禁用".into());
    }
    let cache_key = format!(
        "feed:{}:{}:{}:{}",
        feed_id,
        button_id,
        button.updated_at,
        super::retrieval::content_hash(selected_text.as_deref().unwrap_or("")).chars().take(8).collect::<String>()
    );
    if !force.unwrap_or(false) {
        if let Some(cached) = core.store.get_analysis_cache(&cache_key, Some(7 * 24 * 3600 * 1000))? {
            return Ok(json!({
                "cached": true,
                "cacheKey": cache_key,
                "createdAt": cached.get("createdAt"),
                "result": cached.get("result"),
            }));
        }
    }
    let cache_meta = json!({ "buttonName": button.name, "feedId": feed_id });
    let request = AgentRequest {
        task_kind: "feed_analysis".into(),
        prompt: String::new(),
        model,
        button_id: Some(button_id.clone()),
        context: context.or_else(|| feed.as_ref().map(|f| json!({ "kind": "feed_detail", "feedId": feed_id, "feed": f }))),
        tools_enabled: Some(!button.enabled_tools.is_empty()),
        allowed_tools: if button.enabled_tools.is_empty() { None } else { Some(button.enabled_tools.clone()) },
        extra: Some(json!({
            "title": format!("{}：{}", button.name, feed_id),
            "maxCommentPages": 3,
        })),
        ..Default::default()
    };
    let prep = PrepMode::FeedAnalysis {
        button_id,
        feed_id,
        feed_hint: feed,
        selected_text: selected_text.unwrap_or_default(),
        cache_key,
        cache_meta,
    };
    start_agent_job(app, core, bridge.inner().clone(), request, prep, None)
}

#[tauri::command]
pub async fn ai_generate_creation(
    app: AppHandle,
    ai: State<'_, AiState>,
    bridge: State<'_, AgentBridgeRuntime>,
    input: String,
    mode: String,
    model: Option<String>,
    versions: Option<usize>,
    context: Option<String>,
    knowledge_enabled: Option<bool>,
    conversation_id: Option<String>,
    button_id: Option<String>,
) -> Result<Value, String> {
    let core = ai.core()?;
    if input.trim().is_empty() {
        return Err("请输入创作主题或文本".into());
    }
    let versions = versions.unwrap_or(1).clamp(1, 3);
    let mode = if mode.trim().is_empty() { "draft".to_string() } else { mode.trim().to_string() };
    let request = AgentRequest {
        conversation_id,
        task_kind: "creation".into(),
        prompt: input.clone(),
        model,
        tools_enabled: Some(false),
        context: None,
        extra: Some(json!({
            "title": format!("创作：{}", input.chars().take(22).collect::<String>()),
        })),
        ..Default::default()
    };
    let prep = PrepMode::Creation {
        input,
        mode,
        versions,
        context_text: context.unwrap_or_default(),
        use_kb: knowledge_enabled.unwrap_or(false),
        filter: KnowledgeFilter::default(),
        button_id,
    };
    start_agent_job(app, core, bridge.inner().clone(), request, prep, None)
}

#[tauri::command]
pub async fn ai_start_product_research(
    app: AppHandle,
    ai: State<'_, AiState>,
    bridge: State<'_, AgentBridgeRuntime>,
    products: Vec<String>,
    dimensions: Option<Vec<String>>,
    model: Option<String>,
) -> Result<Value, String> {
    let core = ai.core()?;
    let products: Vec<String> = products.into_iter().map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
    if products.is_empty() {
        return Err("请至少填写一个产品名称或 ID".into());
    }
    let dimensions = dimensions.unwrap_or_default();
    let prompt = prompts::product_research_prompt(&products, &dimensions);
    let request = AgentRequest {
        task_kind: "product_research".into(),
        prompt,
        model,
        tools_enabled: Some(true),
        allowed_tools: Some(vec![
            "coolapk_product_detail".into(),
            "coolapk_product_feeds".into(),
            "coolapk_product_versions".into(),
            "coolapk_search".into(),
            "coolapk_feed_detail".into(),
            "coolapk_feed_replies".into(),
            "coolapk_topic_detail".into(),
            "coolapk_topic_feeds".into(),
        ]),
        extra: Some(json!({
            "title": format!("产品研究：{}", products.join(" / ").chars().take(24).collect::<String>()),
            "systemContext": format!("研究产品：{}；分析维度：{}", products.join("、"), if dimensions.is_empty() { "默认维度".to_string() } else { dimensions.join("、") }),
            "doneExtra": { "products": products, "dimensions": dimensions, "collectedAt": now_ms() },
        })),
        ..Default::default()
    };
    start_agent_job(app, core, bridge.inner().clone(), request, PrepMode::None, None)
}

#[tauri::command]
pub async fn ai_start_knowledge_qa(
    app: AppHandle,
    ai: State<'_, AiState>,
    bridge: State<'_, AgentBridgeRuntime>,
    question: String,
    conversation_id: Option<String>,
    model: Option<String>,
    source_type: Option<String>,
    category: Option<String>,
    tag: Option<String>,
    from_ms: Option<i64>,
    to_ms: Option<i64>,
) -> Result<Value, String> {
    let core = ai.core()?;
    if question.trim().is_empty() {
        return Err("请输入要询问知识库的问题".into());
    }
    let filter = KnowledgeFilter {
        source_type: source_type.unwrap_or_default(),
        category: category.unwrap_or_default(),
        from_ms,
        to_ms,
        tag: tag.unwrap_or_default(),
    };
    let request = AgentRequest {
        conversation_id,
        task_kind: "knowledge_qa".into(),
        prompt: question.trim().to_string(),
        model,
        tools_enabled: Some(false),
        extra: Some(json!({
            "title": format!("知识库：{}", question.chars().take(22).collect::<String>()),
        })),
        ..Default::default()
    };
    start_agent_job(app, core, bridge.inner().clone(), request, PrepMode::KnowledgeQa { filter, limit: 8 }, None)
}

#[tauri::command]
pub async fn ai_start_report_followup(
    app: AppHandle,
    ai: State<'_, AiState>,
    bridge: State<'_, AgentBridgeRuntime>,
    report_id: String,
    question: String,
    conversation_id: Option<String>,
    model: Option<String>,
) -> Result<Value, String> {
    let core = ai.core()?;
    if question.trim().is_empty() {
        return Err("请输入追问内容".into());
    }
    let report = core.store.get_report(&report_id)?.ok_or_else(|| "报告不存在".to_string())?;
    let request = AgentRequest {
        conversation_id: conversation_id.or(report.conversation_id.clone()),
        task_kind: "report_followup".into(),
        prompt: question.trim().to_string(),
        system_prompt: Some(prompts::report_followup_system(&report.content_markdown)),
        model,
        tools_enabled: Some(true),
        allowed_tools: Some(vec![
            "coolapk_search".into(),
            "coolapk_feed_detail".into(),
            "coolapk_feed_replies".into(),
            "coolapk_topic_detail".into(),
            "coolapk_topic_feeds".into(),
            "coolapk_product_detail".into(),
            "coolapk_product_feeds".into(),
        ]),
        extra: Some(json!({ "title": format!("报告追问：{}", report.title.chars().take(20).collect::<String>()) })),
        ..Default::default()
    };
    start_agent_job(app, core, bridge.inner().clone(), request, PrepMode::None, None)
}

#[tauri::command]
pub async fn ai_cancel_task(ai: State<'_, AiState>, task_id: String) -> Result<Value, String> {
    let core = ai.core()?;
    let cancelled = core.tasks.cancel(&task_id);
    Ok(json!({ "cancelled": cancelled }))
}

#[tauri::command]
pub async fn ai_cancel_all_tasks(ai: State<'_, AiState>) -> Result<Value, String> {
    let core = ai.core()?;
    core.tasks.cancel_all();
    Ok(json!({ "cancelled": true }))
}

#[tauri::command]
pub async fn ai_list_tasks(ai: State<'_, AiState>, limit: Option<usize>) -> Result<Value, String> {
    let core = ai.core()?;
    Ok(json!({ "tasks": core.store.list_tasks(limit.unwrap_or(50))?, "activeTaskIds": core.tasks.active_ids() }))
}

#[tauri::command]
pub async fn ai_list_tool_calls(ai: State<'_, AiState>, conversation_id: Option<String>, task_id: Option<String>, limit: Option<usize>) -> Result<Value, String> {
    let core = ai.core()?;
    Ok(json!({ "toolCalls": core.store.list_tool_calls(conversation_id.as_deref(), task_id.as_deref(), limit.unwrap_or(200))? }))
}

#[tauri::command]
pub async fn ai_get_analysis_cache(ai: State<'_, AiState>, cache_key: String) -> Result<Value, String> {
    let core = ai.core()?;
    Ok(json!({ "cached": core.store.get_analysis_cache(&cache_key, Some(7 * 24 * 3600 * 1000))? }))
}

// ======================= Commands: Custom Buttons =======================

#[tauri::command]
pub async fn ai_list_buttons(ai: State<'_, AiState>, context: Option<String>, include_disabled: Option<bool>) -> Result<Value, String> {
    let core = ai.core()?;
    let buttons = core.store.list_buttons(context.as_deref(), include_disabled.unwrap_or(true))?;
    Ok(json!({ "buttons": buttons }))
}

#[tauri::command]
pub async fn ai_save_button(ai: State<'_, AiState>, button: ButtonRecord) -> Result<Value, String> {
    let core = ai.core()?;
    if button.name.trim().chars().count() > 60 {
        return Err("按钮名称最多 60 字".into());
    }
    if button.system_prompt.chars().count() > 30_000 || button.user_prompt_template.chars().count() > 30_000 {
        return Err("提示词过长（最多 30000 字）".into());
    }
    for context in &button.applicable_context {
        if !matches!(context.as_str(), "feed" | "feed_detail" | "comment" | "user" | "topic" | "product" | "search" | "knowledge" | "creation" | "report" | "all" | "*") {
            return Err(format!("不支持的适用页面：{context}"));
        }
    }
    let saved = core.store.upsert_button(button)?;
    Ok(json!({ "button": saved }))
}

#[tauri::command]
pub async fn ai_delete_button(ai: State<'_, AiState>, id: String) -> Result<Value, String> {
    let core = ai.core()?;
    core.store.delete_button(&id)?;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn ai_reorder_buttons(ai: State<'_, AiState>, ids: Vec<String>) -> Result<Value, String> {
    let core = ai.core()?;
    core.store.reorder_buttons(&ids)?;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn ai_export_buttons(ai: State<'_, AiState>) -> Result<Value, String> {
    let core = ai.core()?;
    let buttons = core.store.list_buttons(None, true)?;
    Ok(json!({
        "version": 1,
        "exportedAt": chrono::Utc::now().to_rfc3339(),
        "buttons": buttons,
    }))
}

#[tauri::command]
pub async fn ai_import_buttons(ai: State<'_, AiState>, config: Value, replace: Option<bool>) -> Result<Value, String> {
    let core = ai.core()?;
    let payload = match config {
        Value::String(text) => serde_json::from_str::<Value>(&text).map_err(|_| "导入配置不是有效 JSON".to_string())?,
        other => other,
    };
    let buttons_value = if payload.is_array() {
        payload
    } else {
        payload.get("buttons").cloned().ok_or_else(|| "导入配置缺少 buttons 字段".to_string())?
    };
    let buttons: Vec<ButtonRecord> = serde_json::from_value(buttons_value).map_err(|error| format!("按钮配置格式无效：{error}"))?;
    if buttons.is_empty() {
        return Err("没有可导入的按钮".into());
    }
    let imported = core.store.import_buttons(buttons, replace.unwrap_or(false))?;
    Ok(json!({ "imported": imported.len(), "buttons": imported }))
}

// ======================= Commands: Knowledge & RAG =======================

#[tauri::command]
pub async fn ai_knowledge_save(ai: State<'_, AiState>, draft: KnowledgeDraft) -> Result<Value, String> {
    let core = ai.core()?;
    let settings = core.settings.get();
    let provider = core.provider_optional();
    let model = settings.model_for_task("chat");
    let item = knowledge::save_knowledge_item(&core.store, provider.as_ref(), &model, &settings, draft).await?;
    let mut embedding_warning: Option<String> = None;
    if settings.embedding_enabled && !settings.embedding_model.trim().is_empty() {
        if let Some(provider) = core.provider_optional() {
            match knowledge::build_embeddings(&core.store, &provider, &settings).await {
                Ok(_) => {}
                Err(error) => embedding_warning = Some(error),
            }
        }
    }
    let item = core.store.get_knowledge_item(item["id"].as_str().unwrap_or_default())?.unwrap_or(item);
    Ok(json!({ "item": item, "embeddingWarning": embedding_warning }))
}

#[tauri::command]
pub async fn ai_knowledge_list(
    ai: State<'_, AiState>,
    query: Option<String>,
    source_type: Option<String>,
    category: Option<String>,
    tag: Option<String>,
    from_ms: Option<i64>,
    to_ms: Option<i64>,
    limit: Option<usize>,
    offset: Option<usize>,
) -> Result<Value, String> {
    let core = ai.core()?;
    let filter = KnowledgeFilter {
        source_type: source_type.unwrap_or_default(),
        category: category.unwrap_or_default(),
        from_ms,
        to_ms,
        tag: tag.unwrap_or_default(),
    };
    let (items, total) = core.store.list_knowledge_items(query.as_deref().unwrap_or(""), &filter, limit.unwrap_or(100), offset.unwrap_or(0))?;
    Ok(json!({ "items": items, "total": total, "categories": core.store.list_knowledge_categories()? }))
}

#[tauri::command]
pub async fn ai_knowledge_get(ai: State<'_, AiState>, id: String) -> Result<Value, String> {
    let core = ai.core()?;
    let item = core.store.get_knowledge_item(&id)?.ok_or_else(|| "知识条目不存在".to_string())?;
    Ok(json!({ "item": item, "chunks": core.store.list_chunks_for_item(&id)?.iter().map(|c| json!({ "id": c.id, "chunkIndex": c.chunk_index, "content": c.content, "tokenCount": super::tools::estimate_tokens(&c.content), "hasEmbedding": c.embedding.is_some(), "embeddingModel": c.embedding_model })).collect::<Vec<_>>() }))
}

#[tauri::command]
pub async fn ai_knowledge_update(ai: State<'_, AiState>, id: String, patch: Value) -> Result<Value, String> {
    let core = ai.core()?;
    let settings = core.settings.get();
    let tags: Option<Vec<String>> = patch.get("tags").and_then(|v| serde_json::from_value(v.clone()).ok());
    let topics: Option<Vec<String>> = patch.get("topics").and_then(|v| serde_json::from_value(v.clone()).ok());
    let products: Option<Vec<String>> = patch.get("products").and_then(|v| serde_json::from_value(v.clone()).ok());
    let item = core.store.update_knowledge_item_fields(
        &id,
        patch.get("title").and_then(Value::as_str),
        patch.get("content").and_then(Value::as_str),
        patch.get("summary").and_then(Value::as_str),
        patch.get("category").and_then(Value::as_str),
        tags.as_deref(),
        patch.get("analysis").and_then(Value::as_str),
        topics.as_deref(),
        products.as_deref(),
    )?;
    let tag_list: Vec<String> = item["tags"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
    reindex_item(
        &core.store,
        &id,
        item["title"].as_str().unwrap_or_default(),
        item["content"].as_str().unwrap_or_default(),
        &tag_list,
        item["category"].as_str().unwrap_or_default(),
        settings.knowledge_chunk_size,
        settings.knowledge_chunk_overlap,
    )?;
    Ok(json!({ "item": core.store.get_knowledge_item(&id)?.unwrap_or(item) }))
}

#[tauri::command]
pub async fn ai_knowledge_delete(ai: State<'_, AiState>, id: String) -> Result<Value, String> {
    let core = ai.core()?;
    core.store.delete_knowledge_item(&id)?;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn ai_knowledge_categories(ai: State<'_, AiState>) -> Result<Value, String> {
    let core = ai.core()?;
    Ok(json!({ "categories": core.store.list_knowledge_categories()? }))
}

#[tauri::command]
pub async fn ai_knowledge_rename_category(ai: State<'_, AiState>, from: String, to: String) -> Result<Value, String> {
    let core = ai.core()?;
    core.store.rename_category(&from, &to)?;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn ai_knowledge_delete_category(ai: State<'_, AiState>, category: String) -> Result<Value, String> {
    let core = ai.core()?;
    core.store.delete_category(&category)?;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn ai_knowledge_import_favorites(
    app: AppHandle,
    ai: State<'_, AiState>,
    bridge: State<'_, AgentBridgeRuntime>,
    max_pages: Option<usize>,
) -> Result<Value, String> {
    let core = ai.core()?;
    let policy = core.policy();
    let executor = EmbeddedToolExecutor::new(app, bridge.inner().clone(), policy);
    let settings = core.settings.get();
    let max_pages = max_pages.unwrap_or(2).clamp(1, 10);
    let mut imported = 0usize;
    let mut skipped = 0usize;
    let mut errors: Vec<String> = Vec::new();
    for page in 1..=max_pages {
        let outcome = match executor.execute("coolapk_favorites", json!({ "favType": "feed", "page": page })).await {
            Ok(outcome) => outcome,
            Err(error) => {
                if page == 1 { return Err(format!("读取酷安收藏失败：{error}")); }
                errors.push(format!("第 {page} 页：{error}"));
                break;
            }
        };
        let items = super::context::extract_items(&outcome.data);
        if items.is_empty() { break; }
        for feed_item in items {
            let feed_id = feed_item.get("id").map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())).unwrap_or_default();
            if feed_id.is_empty() { continue; }
            if let Ok(Some(_)) = core.store.get_knowledge_item(&format!("feed_{feed_id}")) {
                skipped += 1;
                continue;
            }
            let mut feed = feed_item;
            if super::context::feed_text(&feed).chars().count() < 20 {
                if let Ok(detail) = executor.execute("coolapk_feed_detail", json!({ "id": feed_id })).await {
                    if let Some(entity) = super::context::extract_feed_entity(&detail.data) {
                        feed = entity;
                    }
                }
            }
            let text = super::context::feed_text(&feed);
            let author = super::context::feed_author(&feed);
            let published = feed.get("dateline").and_then(|v| v.as_str().and_then(|s| s.parse::<i64>().ok()).or_else(|| v.as_i64())).map(|n| if n > 10_000_000_000 { n } else { n * 1000 });
            let images: Vec<String> = feed.get("pic").and_then(Value::as_str).map(|p| p.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect()).unwrap_or_default();
            let mut topics = Vec::new();
            let mut products = Vec::new();
            if let Some(rows) = feed.get("targetRows").or_else(|| feed.get("target_rows")).and_then(Value::as_array) {
                for row in rows {
                    let title = row.get("title").and_then(Value::as_str).unwrap_or("").trim();
                    if title.is_empty() { continue; }
                    let kind = row.get("entityType").or_else(|| row.get("entity_type")).and_then(Value::as_str).unwrap_or("");
                    if kind.contains("product") { products.push(title.to_string()); } else if kind.contains("tag") { topics.push(title.to_string()); }
                }
            }
            let draft = KnowledgeDraft {
                id: Some(format!("feed_{feed_id}")),
                title: feed.get("title").and_then(Value::as_str).filter(|t| !t.trim().is_empty()).map(str::to_string).unwrap_or_else(|| text.chars().take(36).collect()),
                content: if text.trim().is_empty() { feed.to_string() } else { text },
                source_type: "feed".into(),
                source_url: super::context::feed_url(&feed_id),
                source_id: feed_id,
                author,
                published_at: published,
                topics,
                products,
                images,
                enrich: Some(false),
                ..Default::default()
            };
            match knowledge::save_knowledge_item(&core.store, None, "", &settings, draft).await {
                Ok(_) => imported += 1,
                Err(error) => errors.push(error),
            }
        }
    }
    if settings.embedding_enabled && !settings.embedding_model.trim().is_empty() && imported > 0 {
        if let Some(provider) = core.provider_optional() {
            if let Err(error) = knowledge::build_embeddings(&core.store, &provider, &settings).await {
                errors.push(format!("Embedding：{error}"));
            }
        }
    }
    Ok(json!({ "imported": imported, "skipped": skipped, "errors": errors }))
}

#[tauri::command]
pub async fn ai_knowledge_import_markdown(ai: State<'_, AiState>, files: Vec<Value>) -> Result<Value, String> {
    let core = ai.core()?;
    let settings = core.settings.get();
    let provider = core.provider_optional();
    let model = settings.model_for_task("chat");
    let mut inputs = Vec::new();
    for file in files {
        let name = file.get("name").and_then(Value::as_str).unwrap_or("document.md").to_string();
        let content = file.get("content").and_then(Value::as_str).unwrap_or("").to_string();
        inputs.push((name, content));
    }
    let result = knowledge::import_markdown_texts(&core.store, provider.as_ref(), &model, &settings, inputs).await?;
    if settings.embedding_enabled && !settings.embedding_model.trim().is_empty() {
        if let Some(provider) = core.provider_optional() {
            let _ = knowledge::build_embeddings(&core.store, &provider, &settings).await;
        }
    }
    Ok(result)
}

#[tauri::command]
pub async fn ai_knowledge_reindex_all(ai: State<'_, AiState>) -> Result<Value, String> {
    let core = ai.core()?;
    let settings = core.settings.get();
    let mut result = knowledge::rebuild_all_indexes(&core.store, &settings)?;
    if settings.embedding_enabled && !settings.embedding_model.trim().is_empty() {
        if let Some(provider) = core.provider_optional() {
            match knowledge::build_embeddings(&core.store, &provider, &settings).await {
                Ok(value) => result["embeddingBuilt"] = value,
                Err(error) => result["embeddingError"] = json!(error),
            }
        }
    }
    result["stats"] = core.store.embedding_stats()?;
    Ok(result)
}

#[tauri::command]
pub async fn ai_knowledge_build_embeddings(ai: State<'_, AiState>) -> Result<Value, String> {
    let core = ai.core()?;
    let settings = core.settings.get();
    let provider = core.provider()?;
    knowledge::build_embeddings(&core.store, &provider, &settings).await
}

#[tauri::command]
pub async fn ai_knowledge_clear_embeddings(ai: State<'_, AiState>) -> Result<Value, String> {
    let core = ai.core()?;
    let cleared = core.store.clear_all_embeddings()?;
    Ok(json!({ "cleared": cleared, "stats": core.store.embedding_stats()? }))
}

#[tauri::command]
pub async fn ai_knowledge_embedding_status(ai: State<'_, AiState>) -> Result<Value, String> {
    let core = ai.core()?;
    let settings = core.settings.get();
    Ok(json!({
        "enabled": settings.embedding_enabled,
        "model": settings.embedding_model,
        "dimensions": settings.embedding_dimensions,
        "baseUrl": if settings.embedding_base_url.is_empty() { &settings.provider_base_url } else { &settings.embedding_base_url },
        "embeddingKeySet": core.secrets.get("embedding_api_key").is_some(),
        "ready": settings.embedding_enabled && !settings.embedding_model.trim().is_empty(),
        "degradeMode": "full_text",
        "stats": core.store.embedding_stats()?,
        "ftsTrigram": core.store.fts_trigram(),
    }))
}

#[tauri::command]
pub async fn ai_knowledge_search(
    ai: State<'_, AiState>,
    query: String,
    source_type: Option<String>,
    category: Option<String>,
    tag: Option<String>,
    from_ms: Option<i64>,
    to_ms: Option<i64>,
    limit: Option<usize>,
) -> Result<Value, String> {
    let core = ai.core()?;
    let settings = core.settings.get();
    let provider = core.provider_optional();
    let filter = KnowledgeFilter {
        source_type: source_type.unwrap_or_default(),
        category: category.unwrap_or_default(),
        from_ms,
        to_ms,
        tag: tag.unwrap_or_default(),
    };
    let outcome = knowledge::retrieve(&core.store, provider.as_ref(), &settings, &query, &filter, limit.unwrap_or(10)).await?;
    Ok(json!(outcome))
}

#[tauri::command]
pub async fn ai_knowledge_ask(
    app: AppHandle,
    ai: State<'_, AiState>,
    bridge: State<'_, AgentBridgeRuntime>,
    question: String,
    conversation_id: Option<String>,
    model: Option<String>,
    source_type: Option<String>,
    category: Option<String>,
    tag: Option<String>,
) -> Result<Value, String> {
    ai_start_knowledge_qa(app, ai, bridge, question, conversation_id, model, source_type, category, tag, None, None).await
}

#[tauri::command]
pub async fn ai_obsidian_export(ai: State<'_, AiState>, item_ids: Option<Vec<String>>, force: Option<bool>, download_images: Option<bool>) -> Result<Value, String> {
    let core = ai.core()?;
    let settings = core.settings.get();
    knowledge::export_items_to_vault(&core.store, &settings.vault_path, item_ids.as_deref(), force.unwrap_or(false), download_images.unwrap_or(false)).await
}

#[tauri::command]
pub async fn ai_obsidian_export_markdown(ai: State<'_, AiState>, id: String) -> Result<Value, String> {
    let core = ai.core()?;
    let markdown = knowledge::export_single_markdown(&core.store, &id).await?;
    Ok(json!({ "markdown": markdown, "filename": format!("{id}.md") }))
}

// ======================= Commands: Reports =======================

fn report_from_value(value: &Value, existing: Option<ReportRecord>) -> Result<ReportRecord, String> {
    let id = value.get("id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
        .or_else(|| existing.as_ref().map(|r| r.id.clone()))
        .unwrap_or_else(|| new_id("report"));
    let existing = existing.unwrap_or(ReportRecord {
        id: id.clone(),
        title: String::new(),
        kind: "research".into(),
        topic: String::new(),
        question: String::new(),
        content_markdown: String::new(),
        sources: json!([]),
        tags: vec![],
        conversation_id: None,
        created_at: 0,
        updated_at: 0,
    });
    Ok(ReportRecord {
        id,
        title: value.get("title").and_then(Value::as_str).map(str::to_string).unwrap_or(existing.title),
        kind: value.get("kind").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or(existing.kind),
        topic: value.get("topic").and_then(Value::as_str).map(str::to_string).unwrap_or(existing.topic),
        question: value.get("question").and_then(Value::as_str).map(str::to_string).unwrap_or(existing.question),
        content_markdown: value.get("contentMarkdown").or_else(|| value.get("content_markdown")).and_then(Value::as_str).map(str::to_string).unwrap_or(existing.content_markdown),
        sources: value.get("sources").cloned().unwrap_or(existing.sources),
        tags: value.get("tags").and_then(|v| serde_json::from_value::<Vec<String>>(v.clone()).ok()).unwrap_or(existing.tags),
        conversation_id: value.get("conversationId").or_else(|| value.get("conversation_id")).and_then(Value::as_str).map(str::to_string).or(existing.conversation_id),
        created_at: existing.created_at,
        updated_at: existing.updated_at,
    })
}

#[tauri::command]
pub async fn ai_save_report(ai: State<'_, AiState>, report: Value) -> Result<Value, String> {
    let core = ai.core()?;
    let id = report.get("id").and_then(Value::as_str).unwrap_or("");
    let existing = if id.is_empty() { None } else { core.store.get_report(id)? };
    let record = report_from_value(&report, existing)?;
    if record.title.trim().is_empty() && record.content_markdown.trim().is_empty() {
        return Err("报告标题和内容不能同时为空".into());
    }
    let saved = core.store.save_report(record)?;
    Ok(json!({ "report": saved }))
}

#[tauri::command]
pub async fn ai_list_reports(ai: State<'_, AiState>, limit: Option<usize>) -> Result<Value, String> {
    let core = ai.core()?;
    Ok(json!({ "reports": core.store.list_reports(limit.unwrap_or(100))? }))
}

#[tauri::command]
pub async fn ai_get_report(ai: State<'_, AiState>, id: String) -> Result<Value, String> {
    let core = ai.core()?;
    let report = core.store.get_report(&id)?.ok_or_else(|| "报告不存在".to_string())?;
    Ok(json!({ "report": report }))
}

#[tauri::command]
pub async fn ai_delete_report(ai: State<'_, AiState>, id: String) -> Result<Value, String> {
    let core = ai.core()?;
    core.store.delete_report(&id)?;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn ai_export_report_markdown(ai: State<'_, AiState>, id: String) -> Result<Value, String> {
    let core = ai.core()?;
    let report = core.store.get_report(&id)?.ok_or_else(|| "报告不存在".to_string())?;
    let mut out = format!("# {}\n\n", report.title);
    out.push_str(&format!("- 类型：{}\n- 主题：{}\n- 更新时间：{}\n\n", report.kind, report.topic, chrono::DateTime::from_timestamp_millis(report.updated_at).map(|d| d.to_rfc3339()).unwrap_or_default()));
    out.push_str(&report.content_markdown);
    if let Some(sources) = report.sources.as_array().filter(|a| !a.is_empty()) {
        out.push_str("\n\n## 来源\n\n");
        for source in sources {
            if let Some(url) = source.get("sourceUrl").and_then(Value::as_str) {
                out.push_str(&format!("- [{}]({})\n", source.get("title").and_then(Value::as_str).unwrap_or("来源"), url));
            }
        }
    }
    Ok(json!({ "markdown": out, "filename": format!("{}.md", report.title.chars().take(40).collect::<String>().replace('/', " ")) }))
}

// ======================= Commands: Trackers / Scheduler / Notifications =======================

#[tauri::command]
pub async fn ai_list_trackers(ai: State<'_, AiState>, include_disabled: Option<bool>) -> Result<Value, String> {
    let core = ai.core()?;
    let trackers = core.store.list_trackers(include_disabled.unwrap_or(true))?;
    let mut result = Vec::new();
    for tracker in trackers {
        let mut value = serde_json::to_value(&tracker).map_err(|e| e.to_string())?;
        let seen = core.store.list_tracker_seen(&tracker.id, 20)?;
        value["recentSeen"] = json!(seen);
        result.push(value);
    }
    Ok(json!({ "trackers": result, "unreadNotifications": core.store.unread_notification_count()? }))
}

#[tauri::command]
pub async fn ai_save_tracker(
    app: AppHandle,
    ai: State<'_, AiState>,
    bridge: State<'_, AgentBridgeRuntime>,
    tracker: Value,
) -> Result<Value, String> {
    let core = ai.core()?;
    let id = tracker.get("id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| new_id("tracker"));
    let existing = core.store.get_tracker(&id)?;
    let tracker_type = tracker.get("trackerType").or_else(|| tracker.get("tracker_type")).and_then(Value::as_str).unwrap_or("keyword").trim().to_ascii_lowercase();
    let mut target = tracker.get("target").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let label = tracker.get("label").and_then(Value::as_str).unwrap_or("").trim().to_string();
    if target.is_empty() {
        return Err("追踪目标不能为空".into());
    }
    let mut extra = tracker.get("extra").cloned().filter(|v| v.is_object()).unwrap_or_else(|| json!({}));
    let policy = core.policy();
    let executor = EmbeddedToolExecutor::new(app, bridge.inner().clone(), policy);
    match tracker_type.as_str() {
        "topic" => {
            target = target.trim_matches('#').trim().to_string();
        }
        "user" => {
            if !target.chars().all(|c| c.is_ascii_digit()) {
                // 允许输入用户名：通过搜索解析成 UID，避免后续工具按 UID 查询失败。
                match executor.execute("coolapk_search", json!({ "q": target, "type": "user", "page": 1 })).await {
                    Ok(outcome) => {
                        let users = super::context::extract_items(&outcome.data);
                        if let Some(user) = users.iter().find(|u| u.get("username").and_then(Value::as_str).is_some_and(|name| name.eq_ignore_ascii_case(&target))).or_else(|| users.first()) {
                            if let Some(uid) = user.get("uid").or_else(|| user.get("id")).map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())) {
                                extra["username"] = json!(user.get("username").and_then(Value::as_str).unwrap_or(&target));
                                extra["avatar"] = json!(user.get("userAvatar").and_then(Value::as_str).unwrap_or(""));
                                target = uid;
                            }
                        }
                    }
                    Err(error) => return Err(format!("解析用户失败：{error}")),
                }
                if !target.chars().all(|c| c.is_ascii_digit()) {
                    return Err("未找到该酷安用户，请填写数字 UID".into());
                }
            }
        }
        "product" => {
            if !target.chars().all(|c| c.is_ascii_digit()) {
                match executor.execute("coolapk_product_detail", json!({ "name": target })).await {
                    Ok(outcome) => {
                        let detail = super::context::unwrap_value(&outcome.data);
                        if let Some(pid) = detail.get("id").map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())) {
                            extra["productId"] = json!(pid);
                            if let Some(title) = detail.get("title").and_then(Value::as_str) {
                                extra["productTitle"] = json!(title);
                            }
                            target = pid;
                        }
                    }
                    Err(error) => return Err(format!("解析产品失败：{error}")),
                }
            }
        }
        "keyword" => {}
        _ => return Err("追踪类型必须是 user / topic / product / keyword".into()),
    }
    let filters = tracker.get("filters").cloned().filter(|v| v.is_object()).unwrap_or_else(|| json!({}));
    let interval = tracker.get("intervalMinutes").and_then(Value::as_u64).unwrap_or(existing.as_ref().map(|t| t.interval_minutes as u64).unwrap_or(60)) as u32;
    let record = TrackerRecord {
        id: id.clone(),
        tracker_type,
        target,
        label: if label.is_empty() { existing.as_ref().map(|t| t.label.clone()).unwrap_or_default() } else { label },
        extra,
        filters,
        enabled: tracker.get("enabled").and_then(Value::as_bool).unwrap_or(existing.as_ref().map(|t| t.enabled).unwrap_or(true)),
        notify_enabled: tracker.get("notifyEnabled").or_else(|| tracker.get("notify_enabled")).and_then(Value::as_bool).unwrap_or(existing.as_ref().map(|t| t.notify_enabled).unwrap_or(true)),
        notify_level: tracker.get("notifyLevel").or_else(|| tracker.get("notify_level")).and_then(Value::as_str).unwrap_or(existing.as_ref().map(|t| t.notify_level.as_str()).unwrap_or("info")).to_string(),
        interval_minutes: interval,
        created_at: existing.as_ref().map(|t| t.created_at).unwrap_or(0),
        last_checked_at: existing.as_ref().and_then(|t| t.last_checked_at),
        next_run_at: if tracker.get("enabled").and_then(Value::as_bool) == Some(true) || existing.is_none() { Some(now_ms()) } else { existing.as_ref().and_then(|t| t.next_run_at) },
        last_status: existing.as_ref().map(|t| t.last_status.clone()).unwrap_or_default(),
        last_error: existing.as_ref().map(|t| t.last_error.clone()).unwrap_or_default(),
        last_digest_at: existing.as_ref().and_then(|t| t.last_digest_at),
    };
    let saved = core.store.upsert_tracker(record)?;
    Ok(json!({ "tracker": saved }))
}

#[tauri::command]
pub async fn ai_delete_tracker(ai: State<'_, AiState>, id: String) -> Result<Value, String> {
    let core = ai.core()?;
    core.store.delete_tracker(&id)?;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn ai_toggle_tracker(ai: State<'_, AiState>, id: String, enabled: bool) -> Result<Value, String> {
    let core = ai.core()?;
    let mut tracker = core.store.get_tracker(&id)?.ok_or_else(|| "追踪任务不存在".to_string())?;
    tracker.enabled = enabled;
    if enabled {
        tracker.next_run_at = Some(now_ms());
        if tracker.last_status == "paused_captcha" {
            tracker.last_status = "active".into();
            tracker.last_error.clear();
        }
    } else {
        tracker.next_run_at = None;
    }
    let saved = core.store.upsert_tracker(tracker)?;
    Ok(json!({ "tracker": saved }))
}

async fn build_tracker_executor(app: AppHandle, core: &Arc<AiCore>, bridge: AgentBridgeRuntime) -> Arc<dyn ToolExecutor> {
    Arc::new(EmbeddedToolExecutor::new(app, bridge, core.policy()))
}

#[tauri::command]
pub async fn ai_run_tracker_now(
    app: AppHandle,
    ai: State<'_, AiState>,
    bridge: State<'_, AgentBridgeRuntime>,
    id: String,
) -> Result<Value, String> {
    let core = ai.core()?;
    let tracker = core.store.get_tracker(&id)?.ok_or_else(|| "追踪任务不存在".to_string())?;
    let executor = build_tracker_executor(app.clone(), &core, bridge.inner().clone()).await;
    let summary = scheduler::run_tracker_check(&core, &executor, &tracker, now_ms()).await;
    let settings = core.settings.get();
    deliver_notifications(&app, &settings, &summary.notifications);
    Ok(json!({
        "trackerId": summary.tracker_id,
        "status": summary.status,
        "message": summary.message,
        "itemsFound": summary.items_found,
        "newItems": summary.new_items,
        "notifications": summary.notifications.len(),
    }))
}

#[tauri::command]
pub async fn ai_scheduler_tick(
    app: AppHandle,
    ai: State<'_, AiState>,
    bridge: State<'_, AgentBridgeRuntime>,
) -> Result<Value, String> {
    let core = ai.core()?;
    let executor = build_tracker_executor(app.clone(), &core, bridge.inner().clone()).await;
    let summaries = scheduler::run_due_trackers(&core, &executor, now_ms()).await;
    let settings = core.settings.get();
    let notifications: Vec<NotificationRecord> = summaries.iter().flat_map(|s| s.notifications.clone()).collect();
    deliver_notifications(&app, &settings, &notifications);
    Ok(json!({
        "processed": summaries.len(),
        "summaries": summaries.iter().map(|s| json!({
            "trackerId": s.tracker_id, "status": s.status, "message": s.message,
            "itemsFound": s.items_found, "newItems": s.new_items, "notifications": s.notifications.len()
        })).collect::<Vec<_>>(),
    }))
}

#[tauri::command]
pub async fn ai_scheduler_status(ai: State<'_, AiState>) -> Result<Value, String> {
    let core = ai.core()?;
    let settings = core.settings.get();
    let trackers = core.store.list_trackers(true)?;
    let enabled = trackers.iter().filter(|t| t.enabled).count();
    let next_run = trackers.iter().filter_map(|t| t.next_run_at).min();
    let paused_captcha = trackers.iter().filter(|t| t.last_status == "paused_captcha").count();
    let now_local = chrono::Local::now();
    Ok(json!({
        "trackersTotal": trackers.len(),
        "trackersEnabled": enabled,
        "pausedCaptcha": paused_captcha,
        "nextRunAt": next_run,
        "intervalSecs": settings.scheduler_interval_secs,
        "quietNow": in_quiet_hours(&settings, now_local),
        "notificationsEnabled": settings.notifications_enabled,
        "platformNote": if cfg!(target_os = "android") { "Android 端调度仅在应用进程存活或系统允许的后台执行窗口内运行；应用被系统强制停止后不会继续调度，也不承诺绕过电池优化。" } else { "桌面端在应用运行期间按间隔调度；关闭应用后不会运行。" },
    }))
}

#[tauri::command]
pub async fn ai_list_tracker_runs(ai: State<'_, AiState>, tracker_id: Option<String>, limit: Option<usize>) -> Result<Value, String> {
    let core = ai.core()?;
    Ok(json!({ "runs": core.store.list_tracker_runs(tracker_id.as_deref(), limit.unwrap_or(100))? }))
}

#[tauri::command]
pub async fn ai_list_notifications(ai: State<'_, AiState>, unread_only: Option<bool>, limit: Option<usize>) -> Result<Value, String> {
    let core = ai.core()?;
    Ok(json!({
        "notifications": core.store.list_notifications(unread_only.unwrap_or(false), limit.unwrap_or(100))?,
        "unread": core.store.unread_notification_count()?,
    }))
}

#[tauri::command]
pub async fn ai_unread_notification_count(ai: State<'_, AiState>) -> Result<Value, String> {
    let core = ai.core()?;
    Ok(json!({ "unread": core.store.unread_notification_count()? }))
}

#[tauri::command]
pub async fn ai_mark_notification_read(ai: State<'_, AiState>, id: Option<String>) -> Result<Value, String> {
    let core = ai.core()?;
    core.store.mark_notification_read(id.as_deref())?;
    Ok(json!({ "ok": true, "unread": core.store.unread_notification_count()? }))
}

#[tauri::command]
pub async fn ai_delete_notification(ai: State<'_, AiState>, id: String) -> Result<Value, String> {
    let core = ai.core()?;
    core.store.delete_notification(&id)?;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn ai_clear_notifications(ai: State<'_, AiState>) -> Result<Value, String> {
    let core = ai.core()?;
    core.store.clear_notifications()?;
    Ok(json!({ "ok": true }))
}

// ======================= Commands: AI Feed & Interests =======================

#[tauri::command]
pub async fn ai_get_feed(ai: State<'_, AiState>, category: Option<String>, limit: Option<usize>) -> Result<Value, String> {
    let core = ai.core()?;
    let items = core.store.list_feed_recommendations(category.as_deref(), limit.unwrap_or(60))?;
    Ok(json!({ "items": items, "interests": core.store.list_interests()? }))
}

#[tauri::command]
pub async fn ai_refresh_feed(
    app: AppHandle,
    ai: State<'_, AiState>,
    bridge: State<'_, AgentBridgeRuntime>,
) -> Result<Value, String> {
    let core = ai.core()?;
    let executor = build_tracker_executor(app, &core, bridge.inner().clone()).await;
    let items = scheduler::refresh_ai_feed(&core, &executor).await?;
    Ok(json!({ "items": items, "interests": core.store.list_interests()? }))
}

#[tauri::command]
pub async fn ai_feed_action(ai: State<'_, AiState>, feed_id: String, action: String, text: Option<String>) -> Result<Value, String> {
    let core = ai.core()?;
    scheduler::record_feed_feedback(&core.store, &feed_id, &action, text.as_deref().unwrap_or(""))?;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn ai_list_interests(ai: State<'_, AiState>) -> Result<Value, String> {
    let core = ai.core()?;
    Ok(json!({ "interests": core.store.list_interests()? }))
}

#[tauri::command]
pub async fn ai_save_interest(ai: State<'_, AiState>, kind: Option<String>, value: String, weight: Option<f64>) -> Result<Value, String> {
    let core = ai.core()?;
    core.store.upsert_interest(kind.as_deref().unwrap_or("topic"), &value, weight.unwrap_or(1.0).clamp(0.1, 5.0))?;
    Ok(json!({ "interests": core.store.list_interests()? }))
}

#[tauri::command]
pub async fn ai_delete_interest(ai: State<'_, AiState>, id: String) -> Result<Value, String> {
    let core = ai.core()?;
    core.store.delete_interest(&id)?;
    Ok(json!({ "interests": core.store.list_interests()? }))
}

// ======================= Commands: History & Call Logs =======================

#[tauri::command]
pub async fn ai_get_call_history(ai: State<'_, AiState>, limit: Option<usize>) -> Result<Value, String> {
    let core = ai.core()?;
    let limit = limit.unwrap_or(100);
    let history = core.store.list_call_history(limit)?;
    let errors: Vec<Value> = history.iter().filter(|item| item["success"].as_bool() == Some(false)).take(50).cloned().collect();
    Ok(json!({ "history": history, "errors": errors }))
}

#[tauri::command]
pub async fn ai_clear_call_history(ai: State<'_, AiState>) -> Result<Value, String> {
    let core = ai.core()?;
    core.store.clear_call_history()?;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn ai_clear_history(ai: State<'_, AiState>) -> Result<Value, String> {
    let core = ai.core()?;
    core.store.clear_history()?;
    Ok(json!({ "ok": true }))
}

#[tauri::command]
pub async fn ai_clear_knowledge(ai: State<'_, AiState>) -> Result<Value, String> {
    let core = ai.core()?;
    core.store.clear_knowledge()?;
    Ok(json!({ "ok": true }))
}

/// 生成 AI 信息流/报告的快捷标题（保留供前端可选调用，不包含硬编码模型 ID）。
#[tauri::command]
pub async fn ai_suggest_title(ai: State<'_, AiState>, content: String) -> Result<Value, String> {
    let core = ai.core()?;
    let settings = core.settings.get();
    let model = settings.model_for_task("chat");
    if model.is_empty() {
        let title: String = content.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim().chars().take(24).collect();
        return Ok(json!({ "title": title, "source": "local" }));
    }
    match complete_once(&core, "chat", &model, "请为以下内容拟一个不超过 24 字的中文标题，只输出标题。", &content.chars().take(4000).collect::<String>(), Some(80)).await {
        Ok(text) => Ok(json!({ "title": text.trim().trim_matches('"').chars().take(40).collect::<String>(), "source": "model" })),
        Err(_) => Ok(json!({ "title": content.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim().chars().take(24).collect::<String>(), "source": "local_fallback" })),
    }
}
