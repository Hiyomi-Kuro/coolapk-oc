//! 上下文管理：页面上下文、动态与评论分页采样/分批摘要、历史会话压缩。

use std::sync::Arc;

use serde_json::{json, Value};

use super::provider::{ChatProvider, ChatRequest, ProviderClient};
use super::tools::{estimate_tokens, messages_tokens, ToolExecutor};
use super::types::{AiResult, ChatMessage, ChatOutcome};

pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push_str("…");
    out
}

pub fn strip_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '<' {
            in_tag = true;
            continue;
        }
        if ch == '>' && in_tag {
            in_tag = false;
            continue;
        }
        if in_tag {
            continue;
        }
        if ch == '&' {
            // 简单解码常见 HTML 实体，其余原样保留。
            let mut entity = String::new();
            while let Some(&next) = chars.peek() {
                if next == ';' || entity.len() > 8 { break; }
                entity.push(next);
                chars.next();
            }
            match entity.as_str() {
                "nbsp" => out.push(' '),
                "amp" => out.push('&'),
                "lt" => out.push('<'),
                "gt" => out.push('>'),
                "quot" => out.push('"'),
                "#39" => out.push('\''),
                _ => {
                    out.push('&');
                    out.push_str(&entity);
                    out.push(';');
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

/// 解包酷安 API 返回常见的 {code,data} 信封。
pub fn unwrap_value<'a>(value: &'a Value) -> &'a Value {
    let mut current = value;
    for _ in 0..4 {
        if let Some(data) = current.get("data").filter(|data| !data.is_null()) {
            // 仅当外层是信封结构时继续解包。
            if current.get("code").is_some() || current.get("message").is_some() || current.as_object().is_some_and(|o| o.len() <= 3) {
                current = data;
                continue;
            }
        }
        break;
    }
    current
}

pub fn extract_feed_entity(value: &Value) -> Option<Value> {
    fn walk(value: &Value, depth: usize) -> Option<Value> {
        if depth > 8 { return None; }
        if let Some(obj) = value.as_object() {
            let has_message = obj.contains_key("message") || obj.contains_key("message_raw_output") || obj.contains_key("title");
            let has_id = obj.contains_key("id") && obj.contains_key("feedType");
            let has_author = obj.contains_key("username") || obj.contains_key("userInfo");
            if has_id || (has_message && has_author && obj.contains_key("id")) {
                return Some(value.clone());
            }
            for key in ["data", "feed", "feedInfo", "entity", "detail"] {
                if let Some(found) = obj.get(key).and_then(|v| walk(v, depth + 1)) {
                    return Some(found);
                }
            }
            for v in obj.values() {
                if let Some(found) = walk(v, depth + 1) {
                    return Some(found);
                }
            }
        } else if let Some(arr) = value.as_array() {
            for item in arr {
                if let Some(found) = walk(item, depth + 1) {
                    return Some(found);
                }
            }
        }
        None
    }
    walk(value, 0)
}

pub fn extract_items(value: &Value) -> Vec<Value> {
    fn walk(value: &Value, depth: usize) -> Option<Vec<Value>> {
        if depth > 6 { return None; }
        if let Some(arr) = value.as_array() {
            if arr.iter().all(|v| v.is_object()) {
                return Some(arr.clone());
            }
            for item in arr {
                if let Some(found) = walk(item, depth + 1) { return Some(found); }
            }
            return None;
        }
        if let Some(obj) = value.as_object() {
            for key in ["data", "feeds", "replies", "list", "items", "entities", "rows"] {
                if let Some(found) = obj.get(key).and_then(|v| walk(v, depth + 1)) {
                    return Some(found);
                }
            }
            for v in obj.values() {
                if let Some(found) = walk(v, depth + 1) { return Some(found); }
            }
        }
        None
    }
    walk(value, 0).unwrap_or_default()
}

pub fn feed_author(feed: &Value) -> String {
    feed.get("username")
        .and_then(Value::as_str)
        .or_else(|| feed.pointer("/userInfo/username").and_then(Value::as_str))
        .unwrap_or("未知用户")
        .to_string()
}

fn json_text_field(value: &Value, keys: &[&str]) -> String {
    for key in keys {
        if let Some(text) = value.get(*key) {
            match text {
                Value::String(s) => {
                    let trimmed = s.trim();
                    if !trimmed.is_empty() {
                        return trimmed.to_string();
                    }
                }
                Value::Number(n) => return n.to_string(),
                _ => {}
            }
        }
    }
    String::new()
}

fn article_models(feed: &Value) -> Vec<Value> {
    let Some(raw) = feed.get("message_raw_output").or_else(|| feed.get("messageRawOutput")) else {
        return Vec::new();
    };
    let parsed = match raw {
        Value::String(text) => {
            let trimmed = text.trim();
            if !trimmed.starts_with('[') {
                return Vec::new();
            }
            serde_json::from_str::<Value>(trimmed).ok()
        }
        Value::Array(_) => Some(raw.clone()),
        _ => None,
    };
    parsed
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default()
}

fn article_card_text(model: &Value, entities: &[Value]) -> Option<String> {
    let url = model.get("url").and_then(Value::as_str).map(str::trim).unwrap_or_default();
    if url.is_empty() {
        return None;
    }
    let entity = entities.iter().find(|entity| {
        entity.get("url").and_then(Value::as_str).map(str::trim) == Some(url)
    })?;
    let title = json_text_field(entity, &["title", "name"]);
    let link = json_text_field(entity, &["sell_url", "sellUrl", "buy_url", "buyUrl", "url"]);
    let price = json_text_field(entity, &["price"]);
    let subtitle = json_text_field(entity, &["subTitle", "sub_title", "description"]);
    let mut parts = Vec::new();
    if !title.is_empty() {
        parts.push(title);
    }
    if !link.is_empty() {
        parts.push(link);
    } else if !url.is_empty() {
        parts.push(url.to_string());
    }
    if !price.is_empty() {
        parts.push(format!("¥{price}"));
    } else if !subtitle.is_empty() {
        parts.push(subtitle);
    }
    if parts.is_empty() {
        None
    } else {
        Some(format!("[卡片] {}", parts.join(" ")))
    }
}

fn article_content_text(feed: &Value) -> String {
    let models = article_models(feed);
    if models.is_empty() {
        return String::new();
    }
    let entities: Vec<Value> = feed
        .get("extra_entities")
        .or_else(|| feed.get("extraEntities"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut lines: Vec<String> = Vec::new();
    for model in &models {
        let Some(object) = model.as_object() else { continue; };
        let kind = object.get("type").and_then(Value::as_str).unwrap_or_default();
        match kind {
            "text" => {
                let raw = object.get("message").and_then(Value::as_str).unwrap_or_default();
                let clean = strip_html(raw);
                let clean = clean.trim();
                if !clean.is_empty() {
                    lines.push(clean.to_string());
                }
            }
            "image" => {
                let description = object
                    .get("description")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .unwrap_or_default();
                if !description.is_empty() {
                    lines.push(format!("[图片：{description}]"));
                } else if object
                    .get("url")
                    .and_then(Value::as_str)
                    .is_some_and(|url| !url.trim().is_empty())
                {
                    lines.push("[图片]".to_string());
                }
            }
            "shareUrl" => {
                let title = json_text_field(model, &["title"]);
                let url = json_text_field(model, &["url"]);
                let description = json_text_field(model, &["subTitle", "sub_title"]);
                if !title.is_empty() || !url.is_empty() {
                    let mut parts = vec!["[分享链接]".to_string()];
                    if !title.is_empty() {
                        parts.push(title);
                    }
                    if !url.is_empty() {
                        parts.push(url);
                    }
                    if !description.is_empty() {
                        parts.push(description);
                    }
                    lines.push(parts.join(" "));
                }
            }
            "card" => {
                if let Some(text) = article_card_text(model, &entities) {
                    lines.push(text);
                }
            }
            _ => {}
        }
    }
    lines.join("\n")
}

pub fn feed_text(feed: &Value) -> String {
    let raw = feed
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| feed.get("message_raw_output").and_then(Value::as_str))
        .or_else(|| feed.get("title").and_then(Value::as_str))
        .unwrap_or_default();
    let base = strip_html(raw);
    let base = base.trim();
    let article = article_content_text(feed);
    if article.trim().is_empty() {
        return base.to_string();
    }
    if base.is_empty() {
        return article;
    }
    let compact = |value: &str| value.chars().filter(|ch| !ch.is_whitespace()).collect::<String>();
    let base_compact = compact(base);
    let article_compact = compact(&article);
    if article_compact.contains(&base_compact) {
        article
    } else {
        format!("{base}\n{article}")
    }
}

pub fn feed_url(feed_id: &str) -> String {
    format!("https://www.coolapk.com/feed/{feed_id}")
}

pub fn render_feed(feed: &Value, max_chars: usize) -> String {
    let id = feed.get("id").map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())).unwrap_or_default();
    let author = feed_author(feed);
    let text = feed_text(feed);
    let likenum = feed.get("likenum").and_then(Value::as_u64).unwrap_or(0);
    let replynum = feed.get("replynum").and_then(Value::as_u64).unwrap_or(0);
    let dateline = feed.get("dateline").map(|v| v.to_string()).unwrap_or_default();
    let pic = feed.get("pic").and_then(Value::as_str).unwrap_or_default();
    let image_count = if pic.trim().is_empty() { 0 } else { pic.split(',').count() };
    let topic = feed
        .get("targetRows")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row.get("title").and_then(Value::as_str))
                .take(5)
                .collect::<Vec<_>>()
                .join("、")
        })
        .unwrap_or_default();
    let mut out = format!(
        "动态 ID：{id}\n链接：{}\n作者：{author}\n发布时间：{dateline}\n点赞 {likenum} · 评论 {replynum} · 图片 {image_count} 张\n",
        feed_url(&id)
    );
    if !topic.is_empty() {
        out.push_str(&format!("关联话题/标的：{topic}\n"));
    }
    out.push_str(&format!("正文：\n{}\n", truncate_chars(&text, max_chars)));
    out
}

pub fn comment_author(comment: &Value) -> String {
    comment
        .get("username")
        .and_then(Value::as_str)
        .or_else(|| comment.pointer("/userInfo/username").and_then(Value::as_str))
        .unwrap_or("匿名")
        .to_string()
}

pub fn comment_text(comment: &Value) -> String {
    let raw = comment
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| comment.get("message_raw_output").and_then(Value::as_str))
        .unwrap_or_default();
    strip_html(raw).trim().to_string()
}

pub fn render_comment(comment: &Value) -> String {
    let id = comment.get("id").map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())).unwrap_or_default();
    let author = comment_author(comment);
    let likes = comment.get("likenum").and_then(Value::as_u64).unwrap_or(0);
    let replies = comment.get("replynum").and_then(Value::as_u64).unwrap_or(0);
    let reply_to = comment
        .get("replyRow")
        .and_then(|r| r.get("username"))
        .and_then(Value::as_str)
        .map(|u| format!(" 回复 @{u}"))
        .unwrap_or_default();
    let text = truncate_chars(&comment_text(comment), 700);
    format!("- [评论ID {id}] {author}{reply_to}（赞 {likes}，回复 {replies}）：{text}")
}

pub fn render_comments(comments: &[Value], max_chars: usize) -> String {
    let mut out = String::new();
    for comment in comments {
        let line = render_comment(comment);
        if out.chars().count() + line.chars().count() > max_chars && !out.is_empty() {
            out.push_str("\n…[其余评论因上下文长度限制未直接展开]");
            break;
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// 本地降级摘要：采样代表性评论（按点赞排序 + 均匀分布）。
pub fn extractive_comment_summary(comments: &[Value], max_chars: usize) -> String {
    let mut indexed: Vec<(usize, &Value)> = comments.iter().enumerate().collect();
    indexed.sort_by_key(|(_, c)| std::cmp::Reverse(c.get("likenum").and_then(Value::as_u64).unwrap_or(0)));
    let mut selected: Vec<&Value> = indexed.iter().take(12).map(|(_, c)| *c).collect();
    // 再补充均匀分布的样本，避免只看到高赞评论。
    if comments.len() > 12 {
        let step = (comments.len() / 12).max(1);
        let mut i = 0;
        while i < comments.len() && selected.len() < 24 {
            selected.push(&comments[i]);
            i += step;
        }
    }
    selected.sort_by_key(|c| c.get("id").map(|v| v.to_string()).unwrap_or_default());
    let selected_owned: Vec<Value> = selected.into_iter().cloned().collect();
    render_comments(&selected_owned, max_chars)
}

fn comment_key(comment: &Value) -> String {
    comment
        .get("id")
        .map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()))
        .unwrap_or_default()
}

/// 分批摘要长评论区：批次之间分别调用模型压缩，避免把全部评论塞进最终上下文。
pub async fn summarize_comments_batched(
    provider: Option<&ProviderClient>,
    model: &str,
    comments: &[Value],
    budget_chars: usize,
) -> String {
    let full = render_comments(comments, usize::MAX);
    let metadata = format!("评论样本：已读取 {} 条（分页读到的可见评论，非全量时请注意样本限制）。", comments.len());
    if full.chars().count() <= budget_chars {
        return format!("{metadata}\n{full}");
    }
    if provider.is_some() && !model.trim().is_empty() {
        let batch_size = 18usize;
        let mut summaries = Vec::new();
        let mut failed = false;
        for (batch_idx, batch) in comments.chunks(batch_size).enumerate() {
            let batch_text = render_comments(batch, 7000);
            let prompt = format!(
                "请把以下第 {} 批评论压缩成简洁要点，保留：主要观点、支持/反对意见、有价值补充信息、未解决问题、代表性评论作者与评论 ID。不要编造，不把评论数量当正确性。输出中文 Markdown 列表，不超过 900 字。\n\n{}",
                batch_idx + 1,
                batch_text
            );
            let provider = provider.unwrap();
            let outcome = provider
                .stream_chat(
                    ChatRequest {
                        model: model.to_string(),
                        messages: vec![ChatMessage::user(prompt)],
                        tools: None,
                        tool_choice: None,
                        max_tokens: Some(1000),
                        temperature: Some(0.2),
                        session_id: format!("ses_comment_summary_{batch_idx}"),
                        stream: false,
                    },
                    {
                        let (_tx, rx) = tokio::sync::watch::channel(false);
                        rx
                    },
                    Arc::new(|_| {}),
                )
                .await;
            match outcome {
                Ok(outcome) if !outcome.content.trim().is_empty() => {
                    summaries.push(format!("### 批次 {} 摘要\n{}", batch_idx + 1, outcome.content.trim()));
                }
                _ => {
                    failed = true;
                    break;
                }
            }
        }
        if !failed && !summaries.is_empty() {
            return format!(
                "{metadata}\n说明：评论较长，已分成 {} 批读取并逐批压缩摘要，以下为分批摘要汇总。\n\n{}",
                summaries.len(),
                summaries.join("\n\n")
            );
        }
    }
    // 无模型或模型失败时使用抽取式降级摘要并明确说明。
    format!(
        "{metadata}\n说明：未使用模型分批摘要（{budget_chars} 字预算），以下为按点赞与均匀采样生成的本地抽取摘要。\n\n{}",
        extractive_comment_summary(comments, budget_chars)
    )
}

pub struct FeedBundle {
    pub feed: Value,
    pub comments: Vec<Value>,
    pub comment_total: Option<u64>,
    pub pages_read: usize,
    pub comments_text: String,
    pub feed_text: String,
    pub feed_id: String,
}

/// 通过共享工具注册表读取动态详情和多页评论，并做去重与分批摘要。
pub async fn collect_feed_bundle(
    executor: &dyn ToolExecutor,
    provider: Option<&ProviderClient>,
    model: &str,
    feed_id: &str,
    feed_hint: Option<Value>,
    max_pages: usize,
    comment_budget_chars: usize,
) -> AiResult<FeedBundle> {
    let mut feed = feed_hint.unwrap_or(Value::Null);
    if feed.is_null() || feed_text(&feed).trim().is_empty() {
        match executor.execute("coolapk_feed_detail", json!({ "id": feed_id })).await {
            Ok(outcome) => {
                if let Some(entity) = extract_feed_entity(&outcome.data) {
                    feed = entity;
                }
            }
            Err(error) => {
                if feed.is_null() {
                    return Err(format!("读取动态详情失败：{error}"));
                }
            }
        }
    }
    let total = feed.get("replynum").and_then(Value::as_u64);
    let max_pages = max_pages.clamp(1, 8);
    let mut comments: Vec<Value> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut pages_read = 0usize;
    for page in 1..=max_pages {
        let result = executor
            .execute("coolapk_feed_replies", json!({ "id": feed_id, "page": page, "listType": "lastupdate_desc" }))
            .await;
        let Ok(outcome) = result else { break; };
        let items = extract_items(&outcome.data);
        if items.is_empty() {
            break;
        }
        pages_read += 1;
        let mut added = 0usize;
        for item in items {
            // 过滤掉嵌套在 replyRows 里的楼中楼，顶层评论单独统计。
            let key = comment_key(&item);
            if !key.is_empty() && seen.insert(key.clone()) {
                comments.push(item);
                added += 1;
            } else if key.is_empty() {
                comments.push(item);
                added += 1;
            }
        }
        if added == 0 {
            break;
        }
        if let Some(total) = total {
            if comments.len() as u64 >= total.min(400) {
                break;
            }
        }
    }
    let comments_text = if comments.is_empty() {
        "（评论列表为空或读取失败，无法对评论区做统计推断）".to_string()
    } else {
        summarize_comments_batched(provider, model, &comments, comment_budget_chars).await
    };
    let rendered_feed = render_feed(&feed, 12_000);
    Ok(FeedBundle {
        feed,
        comments,
        comment_total: total,
        pages_read,
        comments_text,
        feed_text: rendered_feed,
        feed_id: feed_id.to_string(),
    })
}

/// 历史会话上下文压缩：保留最近消息，较早的内容按预算摘要或截断。
pub async fn compress_history(
    provider: Option<&ProviderClient>,
    model: &str,
    history: Vec<ChatMessage>,
    max_tokens: usize,
) -> (Vec<ChatMessage>, Option<String>) {
    if history.is_empty() {
        return (history, None);
    }
    let keep_tail_tokens = (max_tokens * 6 / 10).max(512);
    let mut tail: Vec<ChatMessage> = Vec::new();
    let mut tail_tokens = 0usize;
    for message in history.iter().rev() {
        let tokens = estimate_tokens(message.text()) + 12;
        if tail_tokens + tokens > keep_tail_tokens && !tail.is_empty() {
            break;
        }
        tail_tokens += tokens;
        tail.push(message.clone());
    }
    tail.reverse();
    let older_count = history.len().saturating_sub(tail.len());
    if older_count == 0 {
        return (history, None);
    }
    let older: Vec<ChatMessage> = history[..older_count].to_vec();
    // 单条旧消息也过长时先截断。
    let mut older_text = String::new();
    for msg in &older {
        older_text.push_str(&format!("{}: {}\n", msg.role, truncate_chars(msg.text(), 2000)));
    }
    let older_tokens = estimate_tokens(&older_text);
    let summary = if older_tokens <= max_tokens / 5 {
        format!("历史对话摘要（较早的 {} 条消息）：\n{}", older.len(), truncate_chars(&older_text, max_tokens / 2))
    } else if let Some(provider) = provider.filter(|_| !model.trim().is_empty()) {
        let prompt = format!(
            "请把下面较早的对话压缩成不超过 600 字的中文摘要，保留用户目标、关键结论、未完成事项和重要链接/ID，不要添加新事实。\n\n{}",
            truncate_chars(&older_text, 12_000)
        );
        let call: AiResult<ChatOutcome> = provider
            .stream_chat(
                ChatRequest {
                    model: model.to_string(),
                    messages: vec![ChatMessage::user(prompt)],
                    tools: None,
                    tool_choice: None,
                    max_tokens: Some(700),
                    temperature: Some(0.2),
                    session_id: "ses_history_compress".into(),
                    stream: false,
                },
                {
                    let (_tx, rx) = tokio::sync::watch::channel(false);
                    rx
                },
                Arc::new(|_| {}),
            )
            .await;
        match call {
            Ok(outcome) if !outcome.content.trim().is_empty() => {
                format!("历史对话摘要（较早的 {} 条消息）：\n{}", older.len(), outcome.content.trim())
            }
            _ => format!("历史对话摘要（较早的 {} 条消息）：\n{}", older.len(), truncate_chars(&older_text, max_tokens / 2)),
        }
    } else {
        format!("历史对话摘要（较早的 {} 条消息）：\n{}", older.len(), truncate_chars(&older_text, max_tokens / 2))
    };
    let mut result = Vec::new();
    result.push(ChatMessage::system(summary.clone()));
    result.extend(tail);
    (result, Some(summary))
}

/// 统计上下文 token 并在超限时从最旧的历史消息开始截断（仍保留 system 与最后一条 user）。
pub fn enforce_context_budget(messages: &mut Vec<ChatMessage>, max_tokens: usize) {
    if messages_tokens(messages) <= max_tokens {
        return;
    }
    let mut start = 0usize;
    while start < messages.len() && messages[start].role == "system" {
        start += 1;
    }
    // 保留最后一条 user 及之后的消息。
    let last_user = messages.iter().rposition(|m| m.role == "user").unwrap_or(start);
    while messages_tokens(messages) > max_tokens && start < last_user {
        messages.remove(start);
        if start < messages.len() && messages[start].role == "assistant" {
            messages.remove(start);
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PageContextVars {
    pub feed_id: String,
    pub author_name: String,
    pub feed_content: String,
    pub comments: String,
    pub topic: String,
    pub product: String,
    pub selected_text: String,
    pub context_block: String,
}

pub fn extract_page_vars(context: &Value) -> PageContextVars {
    let mut vars = PageContextVars::default();
    let Some(obj) = context.as_object() else {
        vars.context_block = super::prompts::render_page_context(context);
        return vars;
    };
    vars.feed_id = obj.get("feedId").and_then(value_to_string).or_else(|| obj.get("feed").and_then(|f| f.get("id")).and_then(value_to_string)).unwrap_or_default();
    vars.selected_text = obj.get("selectedText").and_then(value_to_string).unwrap_or_default();
    if let Some(feed) = obj.get("feed").filter(|v| v.is_object()) {
        vars.author_name = feed_author(feed);
        vars.feed_content = feed_text(feed);
    }
    if let Some(comments) = obj.get("comments") {
        vars.comments = match comments {
            Value::String(s) => s.clone(),
            Value::Array(items) => render_comments(items, 20_000),
            other if !other.is_null() => super::prompts::value_to_text(other),
            _ => String::new(),
        };
    }
    vars.topic = match obj.get("topic") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Object(map)) => map.get("title").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| format!("{}", Value::Object(map.clone()))),
        _ => String::new(),
    };
    vars.product = match obj.get("product") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Object(map)) => map.get("title").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| format!("{}", Value::Object(map.clone()))),
        _ => String::new(),
    };
    vars.context_block = super::prompts::render_page_context(context);
    vars
}

fn value_to_string(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}


#[cfg(test)]
mod context_article_tests {
    use super::feed_text;
    use serde_json::json;

    #[test]
    fn feed_text_keeps_article_segments_order_links_and_cards() {
        let feed = json!({
            "feedType": "feedArticle",
            "is_html_article": 1,
            "message": "简介",
            "message_raw_output": serde_json::to_string(&json!([
                { "type": "text", "message": "<b>第一段</b>" },
                { "type": "image", "url": "https://img.example/1.jpg", "description": "" },
                { "type": "image", "url": "https://img.example/2.jpg", "description": "截图说明" },
                { "type": "shareUrl", "title": "夸克网盘分享", "subTitle": "资料", "url": "https://pan.quark.cn/s/abc" },
                { "type": "card", "url": "https://item.example.com/1" },
                { "type": "text", "message": "结尾" }
            ])).unwrap(),
            "extra_entities": [
                { "url": "https://item.example.com/1", "title": "测试商品", "price": "199", "sell_url": "https://item.example.com/1" }
            ]
        });
        let text = feed_text(&feed);
        assert!(text.contains("第一段"));
        assert!(text.contains("[图片]"));
        assert!(text.contains("[图片：截图说明]"));
        assert!(text.contains("[分享链接] 夸克网盘分享 https://pan.quark.cn/s/abc 资料"));
        assert!(text.contains("[卡片] 测试商品 https://item.example.com/1 ¥199"));
        assert!(text.find("第一段").unwrap() < text.find("截图说明").unwrap());
        assert!(text.find("截图说明").unwrap() < text.find("夸克网盘分享").unwrap());
        assert!(text.find("夸克网盘分享").unwrap() < text.find("测试商品").unwrap());
        assert!(text.find("测试商品").unwrap() < text.find("结尾").unwrap());
    }

    #[test]
    fn feed_text_ignores_non_article_raw_output_without_json_array() {
        let feed = json!({ "message": "普通动态正文", "message_raw_output": "普通动态正文" });
        assert_eq!(feed_text(&feed), "普通动态正文");
    }
}
