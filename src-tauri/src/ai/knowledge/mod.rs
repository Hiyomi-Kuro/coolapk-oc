//! 个人知识库：保存/自动摘要/标签、切片索引、Embedding 增量索引、RAG 检索与 Obsidian 导出。

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::provider::{ChatProvider, ChatRequest, ProviderClient};
use super::prompts::UNTRUSTED_DATA_RULE;
use super::retrieval::{content_hash, format_rag_context, reindex_item, search_knowledge};
use super::storage::{KnowledgeFilter, Store};
use super::types::{
    AiResult, AiSettings, ChatMessage, KnowledgeDraft, RetrievalOutcome,
};

pub fn heuristic_summary(content: &str, max_chars: usize) -> String {
    let cleaned = content.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut summary: String = cleaned.chars().take(max_chars).collect();
    if cleaned.chars().count() > max_chars {
        summary.push('…');
    }
    summary
}

pub fn heuristic_keywords(text: &str) -> Vec<String> {
    let mut keywords: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut flush = |word: &mut String, out: &mut Vec<String>| {
        let trimmed = word.trim().trim_matches(|c: char| !c.is_alphanumeric() && !('\u{4e00}'..='\u{9fff}').contains(&c));
        let len = trimmed.chars().count();
        if len >= 2 && len <= 20 && !out.iter().any(|k| k == trimmed) {
            out.push(trimmed.to_string());
        }
        word.clear();
    };
    for ch in text.chars() {
        let is_cjk = ('\u{4e00}'..='\u{9fff}').contains(&ch);
        if ch.is_ascii_alphanumeric() || ch == '+' || ch == '#' || ch == '-' {
            current.push(ch);
        } else if is_cjk {
            flush(&mut current, &mut keywords);
            if keywords.len() < 30 {
                // 中文不做复杂分词，保留 2-4 字滑窗候选，去重后由 AI 或用户调整。
                current.push(ch);
                if current.chars().count() >= 2 && current.chars().count() <= 4 {
                    let candidate = current.clone();
                    if !keywords.contains(&candidate) {
                        keywords.push(candidate);
                    }
                }
                if current.chars().count() >= 4 {
                    current.clear();
                }
            }
        } else {
            flush(&mut current, &mut keywords);
            current.clear();
        }
    }
    flush(&mut current, &mut keywords);
    // 过滤过短英文/纯数字噪音，保留前 12 个。
    keywords.retain(|k| k.chars().count() >= 2 && !k.chars().all(|c| c.is_ascii_digit()));
    keywords.truncate(12);
    keywords
}

pub fn heuristic_category(source_type: &str) -> String {
    match source_type {
        "feed" | "comment" => "社区内容",
        "topic" => "话题",
        "user" => "用户",
        "product" => "数码产品",
        "analysis" | "report" => "AI 分析",
        "markdown" => "外部文档",
        _ => "笔记",
    }
    .to_string()
}

pub fn heuristic_tags(draft: &KnowledgeDraft) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in &draft.tags {
        let tag = tag.trim().trim_start_matches('#').to_string();
        if !tag.is_empty() && !tags.contains(&tag) { tags.push(tag); }
    }
    for topic in &draft.topics {
        if !topic.trim().is_empty() && !tags.contains(topic) { tags.push(topic.trim().to_string()); }
    }
    for product in &draft.products {
        if !product.trim().is_empty() && !tags.contains(product) { tags.push(product.trim().to_string()); }
    }
    if tags.is_empty() {
        for keyword in heuristic_keywords(&format!("{} {}", draft.title, draft.content)) {
            if tags.len() < 4 && !tags.contains(&keyword) { tags.push(keyword); }
        }
    }
    if tags.is_empty() {
        tags.push(heuristic_category(if draft.source_type.is_empty() { "note" } else { &draft.source_type }));
    }
    tags
}

fn extract_json_object(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        if value.is_object() { return Some(value); }
    }
    if let Some(start) = trimmed.find('{') {
        if let Some(end) = trimmed.rfind('}') {
            if end > start {
                if let Ok(value) = serde_json::from_str::<Value>(&trimmed[start..=end]) {
                    if value.is_object() { return Some(value); }
                }
            }
        }
    }
    None
}

fn model_available(provider: Option<&ProviderClient>, model: &str) -> bool {
    provider.is_some() && !model.trim().is_empty()
}

/// 有可用模型时调用模型生成摘要/标签/分类；无模型或调用失败时明确回退本地规则。
pub async fn enrich_draft(
    provider: Option<&ProviderClient>,
    model: &str,
    draft: &KnowledgeDraft,
) -> (String, Vec<String>, String, Vec<String>, String) {
    let fallback_summary = if draft.summary.trim().is_empty() {
        heuristic_summary(&draft.content, 220)
    } else {
        draft.summary.trim().to_string()
    };
    let fallback_tags = heuristic_tags(draft);
    let source_type = if draft.source_type.trim().is_empty() { "note" } else { draft.source_type.as_str() };
    let fallback_category = if draft.category.trim().is_empty() { heuristic_category(source_type) } else { draft.category.clone() };
    let fallback_keywords = heuristic_keywords(&format!("{} {}", draft.title, draft.content));
    let Some(provider) = provider.filter(|_| model_available(provider, model)) else {
        return (fallback_summary, fallback_tags, fallback_category, fallback_keywords, "local".into());
    };
    let prompt = format!(
        "{UNTRUSTED_DATA_RULE}\n\n请根据下面的知识条目内容生成简洁摘要、3-6 个中文标签、一个分类和 3-8 个关键词。\n只输出 JSON 对象：{{\"summary\":\"...\",\"tags\":[\"...\"],\"category\":\"...\",\"keywords\":[\"...\"]}}。\n\n标题：{}\n来源类型：{}\n内容：\n{}",
        draft.title,
        source_type,
        draft.content.chars().take(8000).collect::<String>()
    );
    let request = ChatRequest {
        model: model.to_string(),
        messages: vec![ChatMessage::user(prompt)],
        tools: None,
        tool_choice: None,
        max_tokens: Some(600),
        temperature: Some(0.2),
        session_id: "ses_knowledge_enrich".into(),
        stream: false,
    };
    match provider.stream_chat(
        request,
        {
            let (_tx, rx) = tokio::sync::watch::channel(false);
            rx
        },
        std::sync::Arc::new(|_| {}),
    ).await {
        Ok(outcome) => {
            if let Some(obj) = extract_json_object(&outcome.content) {
                let summary = obj.get("summary").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&fallback_summary).to_string();
                let tags = obj.get("tags").and_then(Value::as_array).map(|arr| arr.iter().filter_map(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).take(8).map(str::to_string).collect::<Vec<_>>()).filter(|v| !v.is_empty()).unwrap_or(fallback_tags);
                let category = obj.get("category").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&fallback_category).to_string();
                let keywords = obj.get("keywords").and_then(Value::as_array).map(|arr| arr.iter().filter_map(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).take(12).map(str::to_string).collect::<Vec<_>>()).filter(|v| !v.is_empty()).unwrap_or(fallback_keywords);
                (summary, tags, category, keywords, "model".into())
            } else {
                (fallback_summary, fallback_tags, fallback_category, fallback_keywords, "local_fallback".into())
            }
        }
        Err(_) => (fallback_summary, fallback_tags, fallback_category, fallback_keywords, "local_fallback".into()),
    }
}

pub async fn save_knowledge_item(
    store: &Store,
    provider: Option<&ProviderClient>,
    model: &str,
    settings: &AiSettings,
    draft: KnowledgeDraft,
) -> AiResult<Value> {
    let enrich = draft.enrich.unwrap_or(true);
    let (summary, tags, category, keywords, enrich_mode) = if enrich {
        enrich_draft(provider, model, &draft).await
    } else {
        (
            if draft.summary.trim().is_empty() { heuristic_summary(&draft.content, 220) } else { draft.summary.clone() },
            heuristic_tags(&draft),
            if draft.category.trim().is_empty() { heuristic_category(if draft.source_type.is_empty() { "note" } else { &draft.source_type }) } else { draft.category.clone() },
            heuristic_keywords(&format!("{} {}", draft.title, draft.content)),
            "skipped".into(),
        )
    };
    let mut final_draft = draft;
    if final_draft.tags.is_empty() { final_draft.tags = tags; }
    if final_draft.category.is_empty() { final_draft.category = category; }
    if final_draft.summary.is_empty() { final_draft.summary = summary; }
    if final_draft.keywords.is_empty() { final_draft.keywords = keywords; }
    let saved = store.save_knowledge_item(&final_draft, &final_draft.summary, &final_draft.keywords, &final_draft.category)?;
    let id = saved["id"].as_str().unwrap_or_default();
    let item = store.get_knowledge_item(id)?.unwrap_or_else(|| saved.clone());
    let tags: Vec<String> = item["tags"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
    let category = item["category"].as_str().unwrap_or_default();
    reindex_item(store, id, item["title"].as_str().unwrap_or_default(), item["content"].as_str().unwrap_or_default(), &tags, category, settings.knowledge_chunk_size, settings.knowledge_chunk_overlap)?;
    let mut result = store.get_knowledge_item(id)?.unwrap_or(item);
    if let Some(obj) = result.as_object_mut() {
        obj.insert("enrichMode".into(), json!(enrich_mode));
    }
    Ok(result)
}

pub fn rebuild_all_indexes(store: &Store, settings: &AiSettings) -> AiResult<Value> {
    let (items, _) = store.list_knowledge_items("", &KnowledgeFilter::default(), 100_000, 0)?;
    let mut chunks = 0;
    let mut indexed = 0;
    for item in items {
        let id = item["id"].as_str().unwrap_or_default();
        if id.is_empty() { continue; }
        let tags: Vec<String> = item["tags"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
        chunks += reindex_item(
            store,
            id,
            item["title"].as_str().unwrap_or_default(),
            item["content"].as_str().unwrap_or_default(),
            &tags,
            item["category"].as_str().unwrap_or_default(),
            settings.knowledge_chunk_size,
            settings.knowledge_chunk_overlap,
        )?;
        indexed += 1;
    }
    Ok(json!({ "items": indexed, "chunks": chunks, "embedding": store.embedding_stats()? }))
}

/// 为尚未生成指定模型 Embedding 的切片批量生成向量。
pub async fn build_embeddings(store: &Store, provider: &ProviderClient, settings: &AiSettings) -> AiResult<Value> {
    if settings.embedding_model.trim().is_empty() {
        return Err("请先在 AI 设置中配置独立的 Embedding 模型".into());
    }
    if !settings.embedding_enabled {
        return Err("Embedding 语义检索未启用，当前使用全文检索".into());
    }
    let model = settings.embedding_model.trim();
    let mut total = 0usize;
    loop {
        let chunks = store.chunks_needing_embedding(model, 16)?;
        if chunks.is_empty() { break; }
        let inputs: Vec<String> = chunks.iter().map(|c| c.content.clone()).collect();
        let vectors = provider.embeddings(model, &inputs, Some(settings.embedding_dimensions)).await?;
        if vectors.len() != chunks.len() {
            return Err("Embedding 返回数量与切片数量不一致".into());
        }
        for (chunk, vector) in chunks.iter().zip(vectors.iter()) {
            store.update_chunk_embedding(chunk.id, vector, model)?;
        }
        total += chunks.len();
        if total > 100_000 { break; }
    }
    Ok(json!({ "embedded": total, "stats": store.embedding_stats()?, "model": model }))
}

/// 为查询生成 embedding 并执行混合检索；失败时显式降级为全文检索。
pub async fn retrieve(
    store: &Store,
    provider: Option<&ProviderClient>,
    settings: &AiSettings,
    query: &str,
    filter: &KnowledgeFilter,
    limit: usize,
) -> AiResult<RetrievalOutcome> {
    let mut query_embedding: Option<Vec<f32>> = None;
    let mut embedding_failure: Option<String> = None;
    if !settings.embedding_enabled {
        embedding_failure = Some("未启用 Embedding".into());
    } else if settings.embedding_model.trim().is_empty() {
        embedding_failure = Some("未配置独立的 Embedding 模型".into());
    } else if let Some(provider) = provider {
        let model = settings.embedding_model.trim();
        match provider.embeddings(model, &[query.to_string()], Some(settings.embedding_dimensions)).await {
            Ok(mut vectors) if !vectors.is_empty() => query_embedding = Some(vectors.remove(0)),
            Ok(_) => embedding_failure = Some("Embedding 服务未返回向量".into()),
            Err(error) => embedding_failure = Some(error),
        }
    } else {
        embedding_failure = Some("Embedding 服务未配置".into());
    }
    search_knowledge(
        store,
        query,
        filter,
        limit,
        query_embedding.as_deref(),
        Some(settings.embedding_model.trim()),
        embedding_failure.as_deref(),
    )
}

pub fn build_rag_prompt(question: &str, outcome: &RetrievalOutcome, max_context_chars: usize) -> (String, Value) {
    let (context, sources) = format_rag_context(outcome, max_context_chars);
    let warning = outcome.warning.clone().unwrap_or_default();
    let user = format!(
        "请仅依据以下个人知识库检索片段回答问题。每个重要结论句末标注 [K编号]；如果证据不足，请明确说明“知识库中没有足够证据”，不要编造。\n检索模式：{}{}\n\n知识库片段：\n{}\n\n用户问题：{}",
        outcome.mode,
        if warning.is_empty() { String::new() } else { format!("（{warning}）") },
        if context.trim().is_empty() { "(无检索结果)" } else { context.trim() },
        question
    );
    (user, sources)
}

// ---------- Obsidian 兼容 Markdown 导出 ----------

pub fn folder_for_source(source_type: &str) -> &'static str {
    match source_type {
        "feed" => "Feeds",
        "comment" => "Comments",
        "topic" => "Topics",
        "user" => "Users",
        "product" => "Products",
        "analysis" | "report" => "AI-Reports",
        "daily_digest" => "Daily-Digests",
        "markdown" => "Notes",
        _ => "Notes",
    }
}

fn yaml_escape(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', " "))
}

fn sanitize_file_name(title: &str, id: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { ' ' } else { c })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').chars().take(60).collect::<String>();
    let cleaned = cleaned.trim();
    let base = if cleaned.is_empty() { id.to_string() } else { format!("{cleaned}-{}", id.chars().rev().take(6).collect::<String>()) };
    format!("{base}.md")
}

pub fn render_markdown_item(item: &Value, attachment_map: &[(String, String)]) -> String {
    let title = item["title"].as_str().unwrap_or("未命名");
    let id = item["id"].as_str().unwrap_or_default();
    let mut content = item["content"].as_str().unwrap_or_default().to_string();
    for (url, relative) in attachment_map {
        content = content.replace(url, relative);
    }
    let tags: Vec<String> = item["tags"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
    let topics: Vec<String> = item["topics"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
    let products: Vec<String> = item["products"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
    let images: Vec<String> = item["images"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
    let published = item["publishedAt"].as_i64().map(|ms| chrono::DateTime::from_timestamp_millis(ms).map(|d| d.to_rfc3339()).unwrap_or_default()).unwrap_or_default();
    let saved = item["savedAt"].as_i64().map(|ms| chrono::DateTime::from_timestamp_millis(ms).map(|d| d.to_rfc3339()).unwrap_or_default()).unwrap_or_default();
    let mut out = String::new();
    out.push_str("---\n");
    out.push_str(&format!("title: {}\n", yaml_escape(title)));
    out.push_str(&format!("source: {}\n", yaml_escape(item["sourceType"].as_str().unwrap_or("note"))));
    out.push_str(&format!("source_id: {}\n", yaml_escape(item["sourceId"].as_str().unwrap_or_default())));
    out.push_str(&format!("author: {}\n", yaml_escape(item["author"].as_str().unwrap_or_default())));
    out.push_str(&format!("created_at: {}\n", yaml_escape(&published)));
    out.push_str(&format!("saved_at: {}\n", yaml_escape(&saved)));
    out.push_str(&format!("updated_at: {}\n", item["updatedAt"].as_i64().unwrap_or(0)));
    out.push_str(&format!("tags:\n{}", tags.iter().map(|t| format!("  - {}\n", yaml_escape(t))).collect::<String>()));
    out.push_str(&format!("category: {}\n", yaml_escape(item["category"].as_str().unwrap_or_default())));
    out.push_str(&format!("url: {}\n", yaml_escape(item["sourceUrl"].as_str().unwrap_or_default())));
    if !images.is_empty() {
        out.push_str("images:\n");
        for image in &images {
            out.push_str(&format!("  - {}\n", yaml_escape(image)));
        }
    }
    if !topics.is_empty() {
        out.push_str("topics:\n");
        for topic in &topics { out.push_str(&format!("  - {}\n", yaml_escape(topic))); }
    }
    if !products.is_empty() {
        out.push_str("products:\n");
        for product in &products { out.push_str(&format!("  - {}\n", yaml_escape(product))); }
    }
    out.push_str(&format!("coolapk_ai_id: {}\n", yaml_escape(id)));
    out.push_str("---\n\n");
    out.push_str(&format!("# {title}\n\n"));
    let summary = item["summary"].as_str().unwrap_or_default();
    if !summary.trim().is_empty() {
        out.push_str(&format!("> [!summary] 摘要\n> {}\n\n", summary.replace('\n', "\n> ")));
    }
    let source_url = item["sourceUrl"].as_str().unwrap_or_default();
    if !source_url.is_empty() {
        out.push_str(&format!("[查看原始来源]({source_url})\n\n"));
    }
    out.push_str(&content);
    out.push_str("\n\n");
    let analysis = item["analysis"].as_str().unwrap_or_default();
    if !analysis.trim().is_empty() {
        out.push_str("## AI 分析\n\n");
        out.push_str(analysis);
        out.push_str("\n\n");
    }
    if !tags.is_empty() {
        out.push_str("## 标签\n\n");
        out.push_str(&tags.iter().map(|t| format!("#{}", t.replace(' ', "-"))).collect::<Vec<_>>().join(" "));
        out.push_str("\n\n");
    }
    if !topics.is_empty() || !products.is_empty() {
        out.push_str("## 关联双链\n\n");
        for topic in &topics {
            out.push_str(&format!("- 话题：[[{}]]\n", topic));
        }
        for product in &products {
            out.push_str(&format!("- 产品：[[{}]]\n", product));
        }
        out.push('\n');
    }
    if !images.is_empty() {
        out.push_str("## 图片\n\n");
        for image in &images {
            let mapped = attachment_map.iter().find(|(url, _)| url == image).map(|(_, rel)| rel.as_str());
            let src = mapped.unwrap_or(image);
            out.push_str(&format!("![{}]({})\n", title, src));
        }
        out.push('\n');
    }
    out
}

fn extension_for_url(url: &str) -> &'static str {
    let lower = url.split('?').next().unwrap_or(url).to_ascii_lowercase();
    if lower.ends_with(".png") { "png" } else if lower.ends_with(".webp") { "webp" } else { "jpg" }
}

async fn download_attachments(vault: &Path, images: &[String]) -> Vec<(String, String)> {
    let attachments = vault.join("Attachments");
    let _ = std::fs::create_dir_all(&attachments);
    let client = match reqwest::Client::builder().timeout(std::time::Duration::from_secs(20)).build() {
        Ok(client) => client,
        Err(_) => return Vec::new(),
    };
    let mut map = Vec::new();
    for (idx, url) in images.iter().take(9).enumerate() {
        if !(url.starts_with("https://") || url.starts_with("http://")) { continue; }
        let hash = content_hash(&format!("{idx}:{url}"));
        let file_name = format!("{}.{}", &hash[..16], extension_for_url(url));
        let target = attachments.join(&file_name);
        if !target.exists() {
            let Ok(response) = client.get(url).send().await else { continue; };
            if !response.status().is_success() { continue; }
            let Ok(bytes) = response.bytes().await else { continue; };
            if bytes.len() > 8 * 1024 * 1024 { continue; }
            let _ = std::fs::write(&target, &bytes);
        }
        if target.exists() {
            map.push((url.clone(), format!("../Attachments/{file_name}")));
        }
    }
    map
}

pub struct ExportSummary {
    pub created: Vec<String>,
    pub updated: Vec<String>,
    pub unchanged: Vec<String>,
    pub conflicts: Vec<String>,
    pub markdown_files: Vec<String>,
}

pub async fn export_items_to_vault(
    store: &Store,
    vault_path: &str,
    item_ids: Option<&[String]>,
    force: bool,
    download_images: bool,
) -> AiResult<Value> {
    let vault = PathBuf::from(vault_path.trim());
    if vault_path.trim().is_empty() {
        return Err("尚未选择 Obsidian Vault 目录，请先在 AI 设置中选择".into());
    }
    if !vault.is_dir() {
        return Err("所选 Obsidian Vault 目录不存在或不可访问".into());
    }
    let vault = vault.canonicalize().map_err(|_| "无法访问 Obsidian Vault 目录".to_string())?;
    for dir in ["Feeds", "Comments", "Topics", "Users", "Products", "AI-Reports", "Daily-Digests", "Attachments", "Templates", "Notes"] {
        std::fs::create_dir_all(vault.join(dir)).map_err(|_| "无法创建 Vault 子目录".to_string())?;
    }
    let template_path = vault.join("Templates").join("Coolapk-Knowledge.md");
    if !template_path.exists() {
        let template = "---\ntitle: \"{{title}}\"\nsource: \"{{source}}\"\ntags: []\n---\n\n# {{title}}\n\n{{content}}\n";
        let _ = std::fs::write(&template_path, template);
    }

    let items: Vec<Value> = if let Some(ids) = item_ids {
        let mut out = Vec::new();
        for id in ids {
            if let Some(item) = store.get_knowledge_item(id)? { out.push(item); }
        }
        out
    } else {
        store.list_knowledge_items("", &KnowledgeFilter::default(), 100_000, 0)?.0
    };
    let mut summary = ExportSummary { created: vec![], updated: vec![], unchanged: vec![], conflicts: vec![], markdown_files: vec![] };
    for item in items {
        let id = item["id"].as_str().unwrap_or_default().to_string();
        let source_type = item["sourceType"].as_str().unwrap_or("note");
        let folder = vault.join(folder_for_source(source_type));
        std::fs::create_dir_all(&folder).map_err(|_| "无法创建 Vault 分类目录".to_string())?;
        let folder_name = folder_for_source(source_type).to_string();
        let file_name = sanitize_file_name(item["title"].as_str().unwrap_or("未命名"), &id);
        let path = folder.join(&file_name);
        let images: Vec<String> = item["images"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
        let attachment_map = if download_images && !images.is_empty() {
            download_attachments(&vault, &images).await
        } else {
            Vec::new()
        };
        let rendered = render_markdown_item(&item, &attachment_map);
        if path.exists() {
            let existing = std::fs::read_to_string(&path).unwrap_or_default();
            if existing == rendered {
                summary.unchanged.push(id.clone());
                continue;
            }
            let same_item = existing.contains(&format!("coolapk_ai_id: \"{id}\""));
            if !same_item && !force {
                summary.conflicts.push(path.display().to_string());
                continue;
            }
            std::fs::write(&path, &rendered).map_err(|_| "无法更新 Obsidian 文件".to_string())?;
            summary.updated.push(path.display().to_string());
        } else {
            std::fs::write(&path, &rendered).map_err(|_| "无法写入 Obsidian 文件".to_string())?;
            summary.created.push(path.display().to_string());
        }
        summary.markdown_files.push(format!("{folder_name}/{file_name}"));
    }
    Ok(json!({
        "created": summary.created,
        "updated": summary.updated,
        "unchanged": summary.unchanged,
        "conflicts": summary.conflicts,
        "files": summary.markdown_files,
        "vaultPath": vault.display().to_string(),
    }))
}

pub async fn export_single_markdown(store: &Store, item_id: &str) -> AiResult<String> {
    let item = store.get_knowledge_item(item_id)?.ok_or_else(|| "知识条目不存在".to_string())?;
    Ok(render_markdown_item(&item, &[]))
}

/// 批量导入外部 Markdown 文档内容（不扫描文件系统，仅处理调用方明确传入的文本）。
pub async fn import_markdown_texts(
    store: &Store,
    provider: Option<&ProviderClient>,
    model: &str,
    settings: &AiSettings,
    files: Vec<(String, String)>,
) -> AiResult<Value> {
    let mut saved_ids = Vec::new();
    let mut errors = Vec::new();
    for (name, text) in files {
        if text.len() > 5 * 1024 * 1024 {
            errors.push(format!("{name}: 文件过大已跳过"));
            continue;
        }
        let title = text
            .lines()
            .find_map(|line| line.trim().strip_prefix("# ").map(str::trim).filter(|t| !t.is_empty()))
            .map(str::to_string)
            .unwrap_or_else(|| name.trim_end_matches(".md").to_string());
        let draft = KnowledgeDraft {
            title,
            content: text,
            source_type: "markdown".into(),
            source_url: String::new(),
            source_id: name.clone(),
            author: String::new(),
            category: "外部文档".into(),
            enrich: Some(true),
            ..Default::default()
        };
        match save_knowledge_item(store, provider, model, settings, draft).await {
            Ok(item) => saved_ids.push(item["id"].clone()),
            Err(error) => errors.push(format!("{name}: {error}")),
        }
    }
    Ok(json!({ "imported": saved_ids.len(), "ids": saved_ids, "errors": errors }))
}
