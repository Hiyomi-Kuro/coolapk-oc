<template>
  <div class="ai-analysis-backdrop" @click.self="emit('close')">
    <div class="ai-analysis-panel" role="dialog" aria-modal="true" aria-label="动态 AI 分析">
      <header class="analysis-head">
        <div class="analysis-head-title">
          <span class="analysis-mark"><i class="fas fa-wand-magic-sparkles"></i></span>
          <div>
            <strong>动态 AI 分析</strong>
            <span class="analysis-feed-title">{{ feedTitle }}</span>
          </div>
        </div>
        <div class="analysis-head-actions">
          <router-link v-if="feedId" :to="`/ai?tab=buttons`" class="ai-mini-btn" @click="emit('close')"><i class="fas fa-sliders"></i> 管理按钮</router-link>
          <button type="button" class="ai-icon-btn" aria-label="关闭" @click="emit('close')"><i class="fas fa-xmark"></i></button>
        </div>
      </header>

      <div class="analysis-buttons-wrap">
        <div v-if="loadingButtons" class="ai-loading-state"><i class="fas fa-spinner fa-spin"></i> 加载分析按钮…</div>
        <div v-else-if="!buttons.length" class="ai-empty-mini">没有可用的分析按钮，请到“AI 按钮管理”创建或启用按钮。</div>
        <div v-else class="analysis-buttons custom-scrollbar">
          <button
            v-for="button in buttons"
            :key="button.id"
            type="button"
            class="analysis-button"
            :class="{ 'is-active': selectedButtonId === button.id, 'is-running': running && selectedButtonId === button.id }"
            :disabled="running && selectedButtonId === button.id"
            :title="button.description"
            @click="runButton(button)"
          >
            <i :class="button.icon || 'fas fa-wand-magic-sparkles'"></i>
            <span>{{ button.name }}</span>
          </button>
        </div>
      </div>

      <div class="analysis-body custom-scrollbar">
        <div v-if="selectedButton" class="analysis-selected-info">
          <span><strong>{{ selectedButton.name }}</strong> · {{ selectedButton.description }}</span>
          <span v-if="selectedButton.allowComments" class="info-tag"><i class="far fa-comments"></i> 读取评论</span>
          <span v-if="selectedButton.knowledgeEnabled" class="info-tag"><i class="fas fa-book"></i> 结合知识库</span>
          <span v-if="selectedButton.modelOverride" class="info-tag"><i class="fas fa-microchip"></i> {{ selectedButton.modelOverride }}</span>
        </div>

        <div v-if="error" class="ai-error-box"><i class="fas fa-circle-exclamation"></i> {{ error }}</div>

        <template v-if="activeTask && activeTask.status !== 'done'">
          <AiToolSteps :steps="activeTask.toolSteps" :stage="activeTask.stage" :detail="activeTask.detail" :active="activeTask.status === 'running' || activeTask.status === 'starting'" />
          <div v-if="activeTask.status === 'running' && !activeTask.content" class="ai-loading-state"><i class="fas fa-spinner fa-spin"></i> 正在分析动态与评论，请稍候…</div>
          <AiResultView v-if="activeTask.content" :content="activeTask.content" :reasoning="activeTask.reasoning" :sources="activeTask.sources" :show-actions="false" />
          <div v-if="activeTask.status === 'running'" class="analysis-running-actions">
            <button v-if="activeTask.content" type="button" class="ai-mini-btn" @click="copyResult(activeTask.content)"><i class="far fa-copy"></i> 复制已生成部分</button>
            <button type="button" class="ai-mini-btn" @click="scrollToBottom"><i class="fas fa-arrow-down"></i> 滚动到底部</button>
            <button type="button" class="ai-stop-btn" @click="stopTask"><i class="fas fa-stop"></i> 停止分析</button>
          </div>
          <div v-if="activeTask.status === 'error'" class="ai-error-box">
            <i class="fas fa-circle-exclamation"></i> {{ activeTask.error }}
            <button type="button" class="ai-mini-btn" @click="retry"><i class="fas fa-rotate-right"></i> 重试</button>
          </div>
          <div v-if="activeTask.status === 'cancelled'" class="ai-cancelled-box"><i class="fas fa-circle-stop"></i> 已停止分析</div>
        </template>

        <template v-else-if="result">
          <div class="analysis-result-meta">
            <span v-if="result.cached" class="cached-badge"><i class="fas fa-bolt"></i> 缓存结果</span>
            <span v-else class="fresh-badge"><i class="fas fa-check"></i> 分析完成</span>
            <span v-if="result.analysisMeta?.commentSampleCount" class="sample-info">
              评论样本：{{ result.analysisMeta.commentSampleCount }} 条
              <template v-if="result.analysisMeta.commentPagesRead">（翻页 {{ result.analysisMeta.commentPagesRead }} 页）</template>
              <template v-if="result.analysisMeta.commentTotal"> / 动态显示约 {{ result.analysisMeta.commentTotal }} 条</template>
            </span>
            <span v-else-if="result.analysisMeta && result.analysisMeta.commentsAllowed === false" class="sample-info">该按钮未读取评论区</span>
            <span v-if="result.analysisMeta?.knowledgeMode" class="sample-info">知识库：{{ result.analysisMeta.knowledgeMode === 'hybrid' ? '混合检索' : '全文检索' }}</span>
            <span v-if="result.createdAt" class="sample-info">{{ result.cached ? '缓存于' : '生成于' }} {{ formatAiTime(result.createdAt) }}</span>
          </div>
          <p v-if="result.analysisMeta?.knowledgeWarning" class="analysis-inline-warning"><i class="fas fa-circle-info"></i> {{ result.analysisMeta.knowledgeWarning }}</p>
          <details v-if="lastSteps.length" class="analysis-steps-history">
            <summary>查看分析过程（{{ lastSteps.length }} 个工具步骤）</summary>
            <AiToolSteps :steps="lastSteps" :active="false" />
          </details>
          <AiResultView
            :content="result.content"
            :reasoning="result.reasoning || ''"
            :sources="result.sources || []"
            :show-actions="true"
            :can-save="true"
            :can-export="true"
            :can-regenerate="true"
            :regenerating="running"
            @save="saveResultToKnowledge"
            @export="exportResultMarkdown"
            @regenerate="rerunCurrent"
          />
          <p class="analysis-disclaimer"><i class="fas fa-circle-info"></i> AI 分析基于动态与所读取的评论样本，样本可能不完整；评论数量不等于观点正确性。事实性主张未经外部核查时请自行核实。</p>
        </template>

        <div v-else-if="!activeTask && !loadingButtons" class="analysis-idle">
          <i class="fas fa-wand-magic-sparkles"></i>
          <p>选择一个分析按钮开始。Agent 会先读取当前动态；需要评论区的按钮会分页读取并分批摘要，分析过程会显示在面板中。</p>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue';
import { AiApi, aiTaskStates, cancelAiTask, isAiBackendAvailable, normalizeAiError, registerAiTask } from '../../api/ai';
import type { AiButton, AiSourceRef, AiToolStep } from '../../types/ai';
import { exportTextFile, formatAiTime } from '../../utils/aiExport';
import { showToast } from '../../utils/toast';
import AiResultView from './AiResultView.vue';
import AiToolSteps from './AiToolSteps.vue';

defineOptions({ name: 'AiFeedAnalysis' });

const props = withDefaults(defineProps<{
  feed: any;
  feedId?: string;
  selectedText?: string;
  contextType?: 'feed' | 'feed_detail';
}>(), {
  feedId: '',
  selectedText: '',
  contextType: 'feed_detail',
});

const emit = defineEmits<{ (e: 'close'): void }>();

interface AnalysisResult {
  content: string;
  reasoning?: string;
  sources?: AiSourceRef[];
  analysisMeta?: any;
  createdAt?: number;
  cached?: boolean;
}

const buttons = ref<AiButton[]>([]);
const loadingButtons = ref(false);
const selectedButtonId = ref('');
const activeTaskId = ref('');
const result = ref<AnalysisResult | null>(null);
const lastSteps = ref<AiToolStep[]>([]);
const error = ref('');
const exportMeta = ref<any>(null);
const running = computed(() => Boolean(activeTask.value && (activeTask.value.status === 'running' || activeTask.value.status === 'starting')));
const activeTask = computed(() => (activeTaskId.value ? aiTaskStates[activeTaskId.value] : null));
const selectedButton = computed(() => buttons.value.find((b) => b.id === selectedButtonId.value) || null);

const resolvedFeedId = computed(() => String(props.feedId || props.feed?.id || props.feed?.entityId || ''));
const feedTitle = computed(() => {
  const raw = props.feed?.message || props.feed?.message_raw_output || props.feed?.title || '';
  const clean = String(raw).replace(/<[^>]+>/g, '').replace(/\s+/g, ' ').trim();
  return clean ? clean.slice(0, 48) : (resolvedFeedId.value ? `动态 ${resolvedFeedId.value}` : '当前动态');
});

async function loadButtons() {
  if (!isAiBackendAvailable) {
    error.value = '当前 Web 版未启用本地 AI 后端，请使用桌面或 Android 客户端。';
    return;
  }
  loadingButtons.value = true;
  try {
    const res = await AiApi.listButtons(props.contextType, false);
    buttons.value = res.buttons || [];
    if (!selectedButtonId.value && buttons.value.length) selectedButtonId.value = buttons.value[0].id;
  } catch (err) {
    error.value = normalizeAiError(err);
  } finally {
    loadingButtons.value = false;
  }
}

async function runButton(button: AiButton) {
  if (running.value) return;
  selectedButtonId.value = button.id;
  await execute(false);
}

async function rerunCurrent() {
  if (!selectedButton.value || running.value) return;
  await execute(true);
}

async function retry() {
  if (!selectedButton.value) return;
  await execute(false);
}

async function execute(force: boolean) {
  const button = selectedButton.value;
  if (!button) return;
  if (!resolvedFeedId.value) { error.value = '缺少动态 ID，无法分析'; return; }
  error.value = '';
  result.value = null;
  lastSteps.value = [];
  try {
    const res = await AiApi.startFeedAnalysis({
      buttonId: button.id,
      feedId: resolvedFeedId.value,
      feed: props.feed || undefined,
      selectedText: props.selectedText || undefined,
      context: {
        kind: props.contextType,
        feedId: resolvedFeedId.value,
        feed: props.feed || undefined,
        selectedText: props.selectedText || undefined,
        comments: undefined,
        feed_content: undefined,
      },
      force,
    });
    if (res.cached) {
      const cachedResult = res.result || {};
      result.value = {
        content: String(cachedResult.content || ''),
        reasoning: cachedResult.reasoning || '',
        sources: Array.isArray(cachedResult.sources) ? cachedResult.sources : [],
        analysisMeta: cachedResult.meta,
        createdAt: Number(res.createdAt || 0),
        cached: true,
      };
      return;
    }
    if (res.taskId) {
      activeTaskId.value = res.taskId;
      registerAiTask(res.taskId, res.conversationId || '', 'feed_analysis');
    }
  } catch (err) {
    error.value = normalizeAiError(err);
  }
}

function stopTask() {
  if (activeTask.value) void cancelAiTask(activeTask.value.taskId);
}

watch(
  () => activeTask.value?.status,
  (status) => {
    const task = activeTask.value;
    if (!task || !status) return;
    if (status === 'done') {
      result.value = {
        content: task.content,
        reasoning: task.reasoning,
        sources: task.sources,
        analysisMeta: task.analysisMeta,
        createdAt: Date.now(),
        cached: false,
      };
      lastSteps.value = [...task.toolSteps];
      delete aiTaskStates[task.taskId];
      activeTaskId.value = '';
      exportMeta.value = task.analysisMeta;
    } else if (status === 'error' || status === 'cancelled') {
      if (status === 'cancelled' && task.content) {
        result.value = { content: task.content, reasoning: task.reasoning, sources: task.sources, analysisMeta: task.analysisMeta, createdAt: Date.now() };
        lastSteps.value = [...task.toolSteps];
      }
      if (status === 'cancelled') {
        delete aiTaskStates[task.taskId];
        activeTaskId.value = '';
      }
    }
  },
);

function scrollToBottom() {
  const el = document.querySelector('.ai-analysis-panel .analysis-body') as HTMLElement | null;
  if (el) el.scrollTop = el.scrollHeight;
}
watch(() => activeTask.value?.content, scrollToBottom);

async function copyResult(content: string) {
  try {
    await navigator.clipboard.writeText(content);
    showToast('已复制分析结果', 'success');
  } catch {
    showToast('复制失败，请手动选择文本', 'error');
  }
}

async function saveResultToKnowledge() {
  if (!result.value || !selectedButton.value) return;
  const feed = props.feed || {};
  const rawMessage = feed.message || feed.message_raw_output || '';
  const images = String(feed.pic || '').split(',').map((s: string) => s.trim()).filter(Boolean);
  const topics: string[] = [];
  const products: string[] = [];
  for (const row of feed.targetRows || feed.target_rows || []) {
    const title = row?.title;
    if (!title) continue;
    const type = String(row?.entityType || row?.entity_type || '');
    if (type.includes('product')) products.push(title);
    else if (type.includes('tag')) topics.push(title);
  }
  try {
    await AiApi.saveKnowledge({
      title: `AI 分析：${selectedButton.value.name} · ${feedTitle.value}`,
      content: rawMessage || feedTitle.value,
      summary: result.value.content.replace(/\s+/g, ' ').slice(0, 180),
      sourceType: 'feed',
      sourceUrl: `https://www.coolapk.com/feed/${resolvedFeedId.value}`,
      sourceId: resolvedFeedId.value,
      author: String(feed.username || feed.userInfo?.username || ''),
      tags: [selectedButton.value.name, 'AI 分析'],
      category: 'AI 分析',
      topics,
      products,
      images,
      analysis: result.value.content,
      enrich: false,
    });
    showToast('已保存到个人知识库（含原始动态与分析结果）', 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function exportResultMarkdown() {
  if (!result.value || !selectedButton.value) return;
  const srcLinks = (result.value.sources || []).map((s, i) => `- [${s.label || `K${i + 1}`}] ${s.title || ''} ${s.sourceUrl || ''}`).join('\n');
  const md = `# ${selectedButton.value.name} · ${feedTitle.value}\n\n- 动态链接：https://www.coolapk.com/feed/${resolvedFeedId.value}\n- 分析时间：${new Date().toLocaleString()}\n\n${result.value.content}\n\n${srcLinks ? `## 引用来源\n\n${srcLinks}\n` : ''}`;
  try {
    const path = await exportTextFile(`coolapk-ai-analysis-${resolvedFeedId.value}-${Date.now()}.md`, md);
    if (path) showToast(`已导出：${path}`, 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

onMounted(loadButtons);
</script>

<style scoped>
.ai-analysis-backdrop { position: fixed; inset: 0; z-index: 1300; background: rgba(0,0,0,.46); display: flex; align-items: center; justify-content: center; padding: 16px; }
.ai-analysis-panel { width: min(860px, 100%); height: min(88vh, 900px); background: var(--surface); border: 1px solid var(--border-light); border-radius: 16px; box-shadow: 0 26px 70px rgba(0,0,0,.34); display: flex; flex-direction: column; overflow: hidden; }
.analysis-head { display: flex; align-items: center; justify-content: space-between; gap: 10px; padding: 12px 14px; border-bottom: 1px solid var(--border-light); background: var(--surface); }
.analysis-head-title { display: flex; align-items: center; gap: 9px; min-width: 0; }
.analysis-mark { width: 34px; height: 34px; border-radius: 10px; display: grid; place-items: center; background: linear-gradient(135deg, var(--brand-primary), #8b5cf6); color: #fff; flex: 0 0 34px; }
.analysis-head-title > div { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
.analysis-head-title strong { font-size: 14px; color: var(--text-primary); }
.analysis-feed-title { font-size: 11.5px; color: var(--text-tertiary); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 520px; }
.analysis-head-actions { display: flex; align-items: center; gap: 6px; }
.analysis-buttons-wrap { padding: 9px 14px; border-bottom: 1px solid var(--border-light); background: var(--surface); flex: 0 0 auto; }
.analysis-buttons { display: flex; gap: 6px; overflow-x: auto; padding-bottom: 2px; }
.analysis-button { display: inline-flex; align-items: center; gap: 6px; padding: 6px 11px; border-radius: 999px; border: 1px solid var(--border-light); background: var(--background-secondary); color: var(--text-secondary); font: inherit; font-size: 12px; cursor: pointer; white-space: nowrap; flex: 0 0 auto; transition: all .15s; }
.analysis-button:hover { border-color: var(--brand-primary); color: var(--brand-primary); }
.analysis-button.is-active { background: var(--brand-primary); border-color: var(--brand-primary); color: #fff; font-weight: 600; }
.analysis-button.is-active.is-running { opacity: .8; }
.analysis-body { flex: 1; min-height: 0; overflow-y: auto; padding: 14px 16px 18px; display: flex; flex-direction: column; gap: 10px; background: var(--background-secondary); }
.analysis-selected-info { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; font-size: 12px; color: var(--text-secondary); }
.info-tag { display: inline-flex; align-items: center; gap: 4px; padding: 2px 7px; border-radius: 999px; background: var(--surface); border: 1px solid var(--border-light); font-size: 11px; color: var(--text-secondary); }
.analysis-idle { display: flex; flex-direction: column; align-items: center; gap: 10px; padding: 42px 20px; text-align: center; color: var(--text-tertiary); font-size: 13px; line-height: 1.7; }
.analysis-idle i { font-size: 32px; opacity: .45; color: var(--brand-primary); }
.analysis-idle p { max-width: 520px; margin: 0; }
.ai-loading-state { display: flex; align-items: center; gap: 8px; color: var(--text-secondary); font-size: 13px; padding: 10px 0; }
.analysis-running-actions { display: flex; gap: 8px; flex-wrap: wrap; align-items: center; }
.ai-stop-btn { display: inline-flex; align-items: center; gap: 6px; border: 1px solid color-mix(in srgb, var(--danger, #e5484d) 45%, var(--border-light)); color: var(--danger, #e5484d); background: var(--surface); border-radius: 9px; padding: 5px 10px; font: inherit; font-size: 12px; cursor: pointer; }
.ai-error-box { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; background: color-mix(in srgb, var(--danger, #e5484d) 9%, var(--surface)); border: 1px solid color-mix(in srgb, var(--danger, #e5484d) 35%, var(--border-light)); color: var(--danger, #e5484d); border-radius: 10px; padding: 9px 12px; font-size: 13px; }
.ai-cancelled-box { display: flex; align-items: center; gap: 8px; color: var(--text-secondary); font-size: 13px; }
.analysis-result-meta { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; font-size: 11.5px; color: var(--text-tertiary); }
.cached-badge { color: #0369a1; background: color-mix(in srgb, #0ea5e9 14%, transparent); padding: 2px 7px; border-radius: 999px; }
.fresh-badge { color: #047857; background: color-mix(in srgb, #10b981 14%, transparent); padding: 2px 7px; border-radius: 999px; }
.sample-info { background: var(--surface); border: 1px solid var(--border-light); padding: 2px 7px; border-radius: 999px; }
.analysis-inline-warning { margin: 0; font-size: 12px; color: #92400e; background: color-mix(in srgb, #f59e0b 10%, var(--surface)); border: 1px solid color-mix(in srgb, #f59e0b 30%, var(--border-light)); border-radius: 9px; padding: 7px 9px; }
.analysis-steps-history { background: var(--surface); border: 1px solid var(--border-light); border-radius: 10px; padding: 8px 10px; font-size: 12px; color: var(--text-secondary); }
.analysis-steps-history summary { cursor: pointer; color: var(--brand-primary); }
.analysis-disclaimer { margin: 0; font-size: 11.5px; color: var(--text-tertiary); line-height: 1.6; }
.ai-mini-btn { display: inline-flex; align-items: center; gap: 5px; padding: 5px 9px; border-radius: 8px; border: 1px solid var(--border-light); background: var(--surface); color: var(--text-secondary); font: inherit; font-size: 12px; cursor: pointer; text-decoration: none; white-space: nowrap; }
.ai-mini-btn:hover { color: var(--brand-primary); border-color: var(--brand-primary); }
.ai-icon-btn { width: 30px; height: 30px; display: inline-flex; align-items: center; justify-content: center; border: 0; border-radius: 8px; background: transparent; color: var(--text-secondary); cursor: pointer; }
.ai-icon-btn:hover { background: var(--surface-hover); color: var(--brand-primary); }
.ai-empty-mini { font-size: 12px; color: var(--text-tertiary); padding: 4px 0; }
@media (max-width: 760px) {
  .ai-analysis-backdrop { padding: 0; align-items: flex-end; }
  .ai-analysis-panel { width: 100%; height: 92vh; border-radius: 18px 18px 0 0; max-height: 92vh; }
  .analysis-body { padding: 12px 12px 16px; }
  .analysis-feed-title { max-width: 200px; }
  .analysis-buttons-wrap { padding: 8px 12px; }
}
</style>
