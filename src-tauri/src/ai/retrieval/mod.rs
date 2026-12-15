//! 混合检索：SQLite FTS5（trigram）+ LIKE 回退 + 可选向量余弦相似度 + 去重排序。

use std::collections::HashMap;

use serde_json::json;

use super::storage::{KnowledgeFilter, Store};
use super::types::{AiResult, KnowledgeChunk, RetrievalHit, RetrievalOutcome};

/// 文本切片：尽量按段落/换行切分，支持不同 chunk size 与 overlap。
pub fn chunk_text(content: &str, chunk_size: usize, overlap: usize) -> Vec<String> {
    let chunk_size = chunk_size.max(200);
    let overlap = overlap.min(chunk_size / 2);
    let text = content.replace("\r\n", "\n").replace('\r', "\n");
    let text = text.trim();
    if text.is_empty() {
        return Vec::new();
    }
    let total_chars = text.chars().count();
    if total_chars <= chunk_size {
        return vec![text.to_string()];
    }
    let chars: Vec<char> = text.chars().collect();
    let mut chunks = Vec::new();
    let mut start = 0usize;
    while start < total_chars {
        let hard_end = (start + chunk_size).min(total_chars);
        let mut end = hard_end;
        if hard_end < total_chars {
            // 在窗口后 30% 内寻找自然边界，避免把句子/段落截断。
            let min_break = start + (chunk_size * 7 / 10);
            let window: String = chars[min_break..hard_end].iter().collect();
            if let Some(rel) = window.rfind(['\n', '。', '！', '？', '.', ';', '；']) {
                end = min_break + window[..rel].chars().count() + 1;
            } else if let Some(rel) = window.rfind(char::is_whitespace) {
                end = min_break + window[..rel].chars().count() + 1;
            }
        }
        if end <= start {
            end = hard_end;
        }
        let piece: String = chars[start..end].iter().collect::<String>().trim().to_string();
        if !piece.is_empty() {
            chunks.push(piece);
        }
        if end >= total_chars {
            break;
        }
        let next_start = end.saturating_sub(overlap);
        start = if next_start <= start { end } else { next_start };
    }
    chunks
}

pub fn content_hash(text: &str) -> String {
    use md5::{Digest, Md5};
    let mut hasher = Md5::new();
    hasher.update(text.as_bytes());
    hex::encode(hasher.finalize())
}

/// 为知识条目建立切片与 FTS 索引；内容未变的 chunk 会复用已有 embedding（增量索引）。
pub fn reindex_item(
    store: &Store,
    item_id: &str,
    title: &str,
    content: &str,
    tags: &[String],
    category: &str,
    chunk_size: usize,
    overlap: usize,
) -> AiResult<usize> {
    let existing = store.list_chunks_for_item(item_id)?;
    let existing_embeddings: HashMap<String, (Vec<f32>, String)> = existing
        .into_iter()
        .filter_map(|c| c.embedding.map(|e| (c.content_hash, (e, c.embedding_model))))
        .collect();
    store.delete_item_chunks(item_id)?;
    let chunks = chunk_text(content, chunk_size, overlap);
    let mut inserted = 0usize;
    for (idx, piece) in chunks.iter().enumerate() {
        let hash = content_hash(piece);
        let token_count = super::tools::estimate_tokens(piece);
        let chunk_id = store.insert_chunk(item_id, idx as i64, piece, &hash, token_count, title, tags, category)?;
        if let Some((embedding, model)) = existing_embeddings.get(&hash) {
            store.update_chunk_embedding(chunk_id, embedding, model)?;
        }
        inserted += 1;
    }
    Ok(inserted)
}

pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let len = a.len().min(b.len());
    let mut dot = 0.0f32;
    let mut norm_a = 0.0f32;
    let mut norm_b = 0.0f32;
    for i in 0..len {
        dot += a[i] * b[i];
        norm_a += a[i] * a[i];
        norm_b += b[i] * b[i];
    }
    if norm_a <= 1e-12 || norm_b <= 1e-12 {
        return 0.0;
    }
    dot / (norm_a.sqrt() * norm_b.sqrt())
}

fn query_terms(query: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for raw in query.split(|c: char| c.is_whitespace() || matches!(c, ',' | '，' | ';' | '；' | '。' | '?' | '？' | '!' | '！' | '、')) {
        let term = raw.trim().trim_matches(|c: char| c == '"' || c == '\'' || c == '“' || c == '”').to_lowercase();
        if !term.is_empty() && term.chars().count() >= 2 && !terms.contains(&term) {
            terms.push(term);
        }
    }
    // 中文连续长句缺少空格时，额外提取 2-gram 作为 LIKE / 打分回退词。
    if terms.len() == 1 && terms[0].chars().count() > 4 {
        let chars: Vec<char> = terms[0].chars().collect();
        for window in chars.windows(2).take(24) {
            let gram: String = window.iter().collect();
            if !terms.contains(&gram) {
                terms.push(gram);
            }
        }
    }
    terms.truncate(24);
    terms
}

fn keyword_score(chunk: &KnowledgeChunk, terms: &[String]) -> f64 {
    if terms.is_empty() {
        return 0.0;
    }
    let content = chunk.content.to_lowercase();
    let title = chunk.title.to_lowercase();
    let tags = chunk.tags.join(" ").to_lowercase();
    let mut score = 0.0;
    for term in terms {
        if title.contains(term) { score += 1.4; }
        if tags.contains(term) { score += 1.0; }
        let occurrences = content.matches(term).count().min(3) as f64;
        score += occurrences * 0.8;
    }
    let max_score = terms.len() as f64 * 3.2;
    (score / max_score.max(1.0)).min(1.0)
}

/// 混合检索：关键词 + FTS5 + 可选 query embedding。
/// 未配置 Embedding 或 Embedding 调用失败时，明确返回 full_text 模式与 warning。
pub fn search_knowledge(
    store: &Store,
    query: &str,
    filter: &KnowledgeFilter,
    limit: usize,
    query_embedding: Option<&[f32]>,
    embedding_model: Option<&str>,
    embedding_failure: Option<&str>,
) -> AiResult<RetrievalOutcome> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(RetrievalOutcome { hits: Vec::new(), mode: "full_text".into(), warning: Some("检索词为空".into()), embedding_used: false });
    }
    let limit = limit.clamp(1, 50);
    let terms = query_terms(query);
    let fts_chunks = store.search_chunks_fts(query, filter, limit * 5).unwrap_or_default();
    let like_chunks = store.search_chunks_like(query, filter, limit * 5)?;
    let fts_ids: std::collections::HashSet<i64> = fts_chunks.iter().map(|c| c.id).collect();

    // item/chunk 合并候选，FTS + LIKE 去重。
    let mut candidates: HashMap<i64, KnowledgeChunk> = HashMap::new();
    for chunk in fts_chunks.into_iter().chain(like_chunks.into_iter()) {
        candidates.entry(chunk.id).or_insert(chunk);
    }

    // 额外扫描含 embedding 的 chunk 做语义相似度（本地 SQLite 向量存储）。
    let mut semantic_scores: HashMap<i64, f64> = HashMap::new();
    let mut embedding_used = false;
    let mut warning = None;
    if let Some(query_vec) = query_embedding {
        let model = embedding_model.unwrap_or_default();
        let chunks = store.all_chunks_with_embeddings(filter)?;
        let mut matched = 0usize;
        for chunk in chunks {
            if !model.is_empty() && !chunk.embedding_model.is_empty() && chunk.embedding_model != model {
                continue;
            }
            let Some(vec) = chunk.embedding.as_ref() else { continue; };
            let sim = cosine_similarity(query_vec, vec) as f64;
            let normalized = ((sim + 1.0) / 2.0).clamp(0.0, 1.0);
            if normalized > 0.35 {
                semantic_scores.insert(chunk.id, normalized);
                matched += 1;
            }
            candidates.entry(chunk.id).or_insert(chunk);
            if matched >= limit * 8 {
                break;
            }
        }
        embedding_used = matched > 0;
        if !embedding_used {
            warning = Some("知识库尚无匹配的 Embedding 索引，已使用全文检索结果".into());
        }
    } else if let Some(reason) = embedding_failure {
        warning = Some(format!("语义检索不可用：{reason}；已降级为全文检索"));
    } else {
        warning = Some("未配置独立的 Embedding 模型，当前使用 SQLite FTS5 + 关键词全文检索".into());
    }

    let mut scored: Vec<RetrievalHit> = Vec::new();
    for (id, chunk) in candidates {
        let mut keyword = keyword_score(&chunk, &terms);
        if fts_ids.contains(&id) {
            keyword = (keyword + 0.35).min(1.0);
        }
        let semantic = semantic_scores.get(&id).copied();
        let score = match semantic {
            Some(sem) => 0.55 * sem + 0.45 * keyword,
            None => keyword,
        };
        if score <= 0.02 {
            continue;
        }
        scored.push(RetrievalHit {
            chunk_id: chunk.id,
            item_id: chunk.item_id,
            title: chunk.title,
            content: chunk.content,
            source_url: chunk.source_url,
            source_id: chunk.source_id,
            source_type: chunk.source_type,
            author: chunk.author,
            score,
            keyword_score: keyword,
            semantic_score: semantic,
            chunk_index: chunk.chunk_index,
        });
    }
    scored.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));

    // 去重：相同内容哈希只保留分数最高的一条；同一知识条目最多保留 2 个切片，避免单文档刷屏。
    let mut seen_texts: Vec<String> = Vec::new();
    let mut per_item: HashMap<String, usize> = HashMap::new();
    let mut hits: Vec<RetrievalHit> = Vec::new();
    for hit in scored {
        let hash = content_hash(&hit.content);
        if seen_texts.contains(&hash) {
            continue;
        }
        let count = per_item.entry(hit.item_id.clone()).or_insert(0);
        if *count >= 2 {
            continue;
        }
        *count += 1;
        seen_texts.push(hash);
        hits.push(hit);
        if hits.len() >= limit {
            break;
        }
    }
    Ok(RetrievalOutcome {
        hits,
        mode: if embedding_used { "hybrid".into() } else { "full_text".into() },
        warning,
        embedding_used,
    })
}

/// 将检索结果整理为带 [K编号] 的来源文本和结构化 sources 列表。
pub fn format_rag_context(outcome: &RetrievalOutcome, max_chars: usize) -> (String, serde_json::Value) {
    let mut context = String::new();
    let mut sources = Vec::new();
    for (idx, hit) in outcome.hits.iter().enumerate() {
        let number = idx + 1;
        let block = format!(
            "[K{number}] 标题：{}\n来源类型：{} · 作者：{}\n来源链接：{}\n相关度：{:.2}\n内容片段：\n{}\n\n",
            hit.title,
            hit.source_type,
            if hit.author.is_empty() { "未知" } else { &hit.author },
            if hit.source_url.is_empty() { "(本地笔记/无外部链接)" } else { &hit.source_url },
            hit.score,
            hit.content.trim()
        );
        if context.chars().count() + block.chars().count() > max_chars && idx > 0 {
            break;
        }
        context.push_str(&block);
        sources.push(json!({
            "index": number,
            "label": format!("K{number}"),
            "itemId": hit.item_id,
            "chunkId": hit.chunk_id,
            "title": hit.title,
            "sourceUrl": hit.source_url,
            "sourceId": hit.source_id,
            "sourceType": hit.source_type,
            "author": hit.author,
            "score": hit.score,
            "snippet": hit.content.chars().take(240).collect::<String>(),
            "semanticScore": hit.semantic_score,
            "keywordScore": hit.keyword_score,
        }));
    }
    (context, serde_json::Value::Array(sources))
}
