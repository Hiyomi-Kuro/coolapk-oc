<template>
  <div class="ai-result-view">
    <div v-if="title || (showActions && content)" class="ai-result-toolbar">
      <strong v-if="title" class="ai-result-title">{{ title }}</strong>
      <div v-if="showActions && content" class="ai-result-actions">
        <button type="button" class="ai-mini-btn" title="复制 Markdown 内容" @click="copyContent"><i class="far fa-copy"></i> 复制</button>
        <button v-if="canSave" type="button" class="ai-mini-btn" title="保存到个人知识库" @click="emit('save')"><i class="far fa-bookmark"></i> 存知识库</button>
        <button v-if="canExport" type="button" class="ai-mini-btn" title="导出 Markdown" @click="emit('export')"><i class="fas fa-download"></i> 导出</button>
        <button v-if="canRegenerate" type="button" class="ai-mini-btn" :disabled="regenerating" title="重新分析" @click="emit('regenerate')"><i class="fas fa-rotate-right" :class="{ 'fa-spin': regenerating }"></i> 重新分析</button>
      </div>
    </div>
    <div v-if="loading" class="ai-loading-state"><i class="fas fa-spinner fa-spin"></i> 正在生成…</div>
    <template v-else>
      <details v-if="reasoning" class="ai-reasoning-box">
        <summary>查看模型思考过程</summary>
        <div class="ai-reasoning-text">{{ reasoning }}</div>
      </details>
      <div class="ai-markdown-body" v-html="renderedHtml" @click="handleContentClick"></div>
      <div v-if="!content" class="ai-empty-result">{{ emptyText }}</div>
    </template>
    <div v-if="sources && sources.length" class="ai-sources">
      <div class="ai-sources-title"><i class="fas fa-book-open"></i> 引用来源</div>
      <ol class="ai-sources-list">
        <li v-for="(source, idx) in sources" :key="source.itemId || source.sourceId || idx">
          <span class="ai-source-label">{{ source.label || `K${idx + 1}` }}</span>
          <a v-if="source.sourceUrl" :href="source.sourceUrl" class="ai-source-link" @click="handleSourceClick($event, source.sourceUrl)">
            {{ source.title || source.sourceUrl }}
          </a>
          <span v-else class="ai-source-title">{{ source.title || '本地笔记' }}</span>
          <span v-if="source.sourceType" class="ai-source-meta">{{ sourceTypeLabel(source.sourceType) }}<template v-if="source.author"> · {{ source.author }}</template></span>
          <p v-if="source.snippet" class="ai-source-snippet">{{ source.snippet }}</p>
        </li>
      </ol>
    </div>
    <div v-if="footerNote" class="ai-result-footnote">{{ footerNote }}</div>
  </div>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import { useRouter } from 'vue-router';
import { renderAiMarkdown } from '../../utils/aiMarkdown';
import { showToast } from '../../utils/toast';
import type { AiSourceRef } from '../../types/ai';

const props = withDefaults(defineProps<{
  content: string;
  reasoning?: string;
  sources?: AiSourceRef[];
  title?: string;
  loading?: boolean;
  showActions?: boolean;
  canSave?: boolean;
  canExport?: boolean;
  canRegenerate?: boolean;
  regenerating?: boolean;
  emptyText?: string;
  footerNote?: string;
}>(), {
  sources: () => [],
  loading: false,
  showActions: true,
  canSave: false,
  canExport: true,
  canRegenerate: false,
  regenerating: false,
  emptyText: '暂无内容',
});

const emit = defineEmits<{
  (e: 'save'): void;
  (e: 'export'): void;
  (e: 'regenerate'): void;
}>();

const router = useRouter();
const renderedHtml = computed(() => renderAiMarkdown(props.content || ''));

function sourceTypeLabel(type: string): string {
  const map: Record<string, string> = {
    feed: '动态', comment: '评论', topic: '话题', user: '用户', product: '产品',
    analysis: 'AI 分析', report: '报告', markdown: '外部文档', note: '笔记', daily_digest: '每日摘要',
  };
  return map[type] || type;
}

async function copyContent() {
  try {
    await navigator.clipboard.writeText(props.content || '');
    showToast('已复制到剪贴板', 'success');
  } catch {
    // 旧 WebView 回退
    const textarea = document.createElement('textarea');
    textarea.value = props.content || '';
    textarea.style.position = 'fixed';
    textarea.style.opacity = '0';
    document.body.appendChild(textarea);
    textarea.select();
    try {
      document.execCommand('copy');
      showToast('已复制到剪贴板', 'success');
    } catch {
      showToast('复制失败，请手动选择文本', 'error');
    }
    textarea.remove();
  }
}

function coolapkRouteFromUrl(url: string): string | null {
  // 评论定位链接：/feed/{feedId}/replies/{replyId}
  const replyPath = url.match(/coolapk\.com\/feed\/(\d+)\/replies\/(\d+)/i);
  if (replyPath) return `/feed/${replyPath[1]}/replies/${replyPath[2]}`;
  const match = url.match(/coolapk\.com\/feed\/(\d+)/i) || url.match(/coolapk\.com\/mp\/do\?[^#]*\bid=(\d+)/i);
  if (!match) return null;
  let replyId = '';
  try {
    const parsed = new URL(url);
    replyId = parsed.searchParams.get('replyId') || parsed.searchParams.get('rid') || '';
  } catch {
    const query = url.split('?')[1] || '';
    const params = new URLSearchParams(query);
    replyId = params.get('replyId') || params.get('rid') || '';
  }
  if (replyId && /^\d+$/.test(replyId)) return `/feed/${match[1]}?replyId=${replyId}&scrollTo=comments`;
  return `/feed/${match[1]}`;
}

function handleContentClick(event: MouseEvent) {
  const target = event.target as HTMLElement | null;
  const anchor = target?.closest('a');
  if (!anchor) return;
  const href = anchor.getAttribute('href') || '';
  const route = coolapkRouteFromUrl(href);
  if (route) {
    event.preventDefault();
    event.stopPropagation();
    void router.push(route);
  }
}

function handleSourceClick(event: MouseEvent, url: string) {
  const route = coolapkRouteFromUrl(url);
  if (route) {
    event.preventDefault();
    void router.push(route);
  }
}
</script>

<style scoped>
.ai-result-view { display: flex; flex-direction: column; gap: 10px; min-width: 0; }
.ai-result-toolbar { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; justify-content: space-between; }
.ai-result-title { font-size: 14px; color: var(--text-primary); }
.ai-result-actions { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; margin-left: auto; }
.ai-mini-btn { display: inline-flex; align-items: center; gap: 5px; padding: 5px 9px; border-radius: 8px; border: 1px solid var(--border-light); background: var(--surface); color: var(--text-secondary); font: inherit; font-size: 12px; cursor: pointer; transition: all .15s; }
.ai-mini-btn:hover:not(:disabled) { color: var(--brand-primary); border-color: var(--brand-primary); background: var(--brand-soft); }
.ai-mini-btn:disabled { opacity: .55; cursor: default; }
.ai-loading-state { display: flex; align-items: center; gap: 8px; color: var(--text-secondary); font-size: 13px; padding: 10px 0; }
.ai-reasoning-box { font-size: 12px; color: var(--text-secondary); background: var(--surface-hover); border: 1px solid var(--border-light); border-radius: 10px; padding: 8px 10px; }
.ai-reasoning-box summary { cursor: pointer; color: var(--brand-primary); }
.ai-reasoning-text { white-space: pre-wrap; word-break: break-word; margin-top: 6px; line-height: 1.6; }
.ai-markdown-body { font-size: 14px; line-height: 1.7; color: var(--text-primary); word-break: break-word; overflow-wrap: anywhere; }
.ai-markdown-body :deep(h2), .ai-markdown-body :deep(h3), .ai-markdown-body :deep(h4), .ai-markdown-body :deep(h5), .ai-markdown-body :deep(h6) { margin: 14px 0 6px; line-height: 1.35; color: var(--text-primary); }
.ai-markdown-body :deep(h2) { font-size: 18px; } .ai-markdown-body :deep(h3) { font-size: 16px; } .ai-markdown-body :deep(h4) { font-size: 15px; }
.ai-markdown-body :deep(p) { margin: 6px 0; }
.ai-markdown-body :deep(ul), .ai-markdown-body :deep(ol) { margin: 6px 0; padding-left: 22px; }
.ai-markdown-body :deep(li) { margin: 3px 0; }
.ai-markdown-body :deep(blockquote) { margin: 8px 0; padding: 6px 12px; border-left: 3px solid var(--brand-primary); background: var(--brand-soft); border-radius: 0 8px 8px 0; color: var(--text-secondary); }
.ai-markdown-body :deep(code) { padding: 1px 5px; border-radius: 5px; background: var(--surface-hover); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: .9em; }
.ai-markdown-body :deep(pre.ai-code-block) { margin: 10px 0; padding: 12px; border-radius: 10px; background: #1e1e2e; color: #e4e4ef; overflow-x: auto; font-size: 12px; line-height: 1.55; }
.ai-markdown-body :deep(pre.ai-code-block code) { background: transparent; color: inherit; padding: 0; font-size: inherit; }
.ai-markdown-body :deep(.ai-table-wrap) { overflow-x: auto; margin: 10px 0; }
.ai-markdown-body :deep(.ai-markdown-table) { border-collapse: collapse; width: 100%; font-size: 13px; }
.ai-markdown-body :deep(.ai-markdown-table th), .ai-markdown-body :deep(.ai-markdown-table td) { border: 1px solid var(--border-light); padding: 7px 9px; text-align: left; vertical-align: top; }
.ai-markdown-body :deep(.ai-markdown-table th) { background: var(--surface-hover); font-weight: 600; }
.ai-markdown-body :deep(a) { color: var(--brand-primary); text-decoration: underline; text-underline-offset: 2px; }
.ai-markdown-body :deep(.ai-citation) { color: var(--brand-primary); font-size: .85em; font-weight: 600; padding: 0 2px; }
.ai-markdown-body :deep(hr) { border: 0; border-top: 1px solid var(--border-light); margin: 12px 0; }
.ai-empty-result { color: var(--text-tertiary); font-size: 13px; padding: 8px 0; }
.ai-sources { border-top: 1px dashed var(--border-light); padding-top: 10px; }
.ai-sources-title { font-size: 13px; font-weight: 600; color: var(--text-primary); margin-bottom: 6px; display: flex; align-items: center; gap: 6px; }
.ai-sources-list { margin: 0; padding-left: 18px; display: flex; flex-direction: column; gap: 8px; font-size: 12px; }
.ai-sources-list li { color: var(--text-secondary); }
.ai-source-label { display: inline-block; margin-right: 5px; font-weight: 600; color: var(--brand-primary); }
.ai-source-link { color: var(--brand-primary); word-break: break-all; }
.ai-source-title { color: var(--text-primary); }
.ai-source-meta { margin-left: 6px; color: var(--text-tertiary); }
.ai-source-snippet { margin: 3px 0 0; color: var(--text-tertiary); line-height: 1.5; }
.ai-result-footnote { font-size: 12px; color: var(--text-tertiary); line-height: 1.5; }
</style>
