<template>
  <div class="ai-search-panel">
    <aside class="ai-search-history" :class="{ 'is-mobile-visible': historyOpen }">
      <div class="ai-search-history-head">
        <strong>搜索记录</strong>
        <button type="button" class="ai-icon-btn mobile-only" aria-label="关闭搜索记录" @click="historyOpen = false"><i class="fas fa-xmark"></i></button>
      </div>
      <button type="button" class="ai-search-new-btn" @click="startNewSearch"><i class="fas fa-plus"></i> 新建搜索</button>
      <div class="ai-search-history-list custom-scrollbar">
        <button
          v-for="conv in searchConversations"
          :key="conv.id"
          type="button"
          class="ai-search-history-item"
          :class="{ 'is-active': conv.id === conversationId }"
          @click="openConversation(conv.id)"
        >
          <span class="history-title">{{ conv.title }}</span>
          <span class="history-meta">{{ formatAiTime(conv.updatedAt) }}</span>
        </button>
        <p v-if="!searchConversations.length" class="ai-history-empty">还没有搜索记录</p>
      </div>
    </aside>
    <div v-if="historyOpen" class="ai-sidebar-backdrop" @click="historyOpen = false"></div>

    <section class="ai-search-main">
      <div class="ai-search-scroll custom-scrollbar" ref="scrollRef">
        <div v-if="!thread.length && !activeTask" class="ai-search-hero">
          <div class="ai-welcome-icon"><i class="fas fa-magnifying-glass-chart"></i></div>
          <h3>AI 智能搜索</h3>
          <p>用自然语言提问，Agent 会自动拆解检索意图、生成多个关键词、调用酷安搜索与详情/评论工具、合并去重并生成带原始链接的研究结果。可以继续追问。</p>
          <div class="ai-search-examples">
            <button v-for="example in examples" :key="example" type="button" @click="query = example; runSearch()">{{ example }}</button>
          </div>
        </div>

        <template v-for="entry in thread" :key="entry.id">
          <div v-if="entry.role === 'user'" class="ai-search-entry is-user">
            <div class="ai-message-bubble is-user">{{ entry.content }}</div>
          </div>
          <div v-else class="ai-search-entry is-assistant">
            <div class="ai-message-avatar"><i class="fas fa-robot"></i></div>
            <div class="ai-message-body">
              <details v-if="entry.toolSteps && entry.toolSteps.length" class="ai-history-tools">
                <summary>查看 {{ entry.toolSteps.length }} 个检索步骤</summary>
                <AiToolSteps :steps="entry.toolSteps" :active="false" />
              </details>
              <AiResultView
                :content="entry.content"
                :reasoning="entry.reasoning"
                :sources="entry.sources"
                :show-actions="true"
                :can-save="true"
                :can-export="true"
                @save="saveEntryToKnowledge(entry)"
                @export="exportEntry(entry)"
              />
            </div>
          </div>
        </template>

        <div v-if="activeTask" class="ai-search-entry is-assistant">
          <div class="ai-message-avatar"><i class="fas fa-robot"></i></div>
          <div class="ai-message-body">
            <AiToolSteps :steps="activeTask.toolSteps" :stage="activeTask.stage" :detail="activeTask.detail" :active="activeTask.status === 'running' || activeTask.status === 'starting'" />
            <div v-if="activeTask.status === 'running' && !activeTask.content" class="ai-streaming-placeholder"><i class="fas fa-spinner fa-spin"></i> 正在检索并整理结果…</div>
            <AiResultView
              v-if="activeTask.content"
              :content="activeTask.content"
              :reasoning="activeTask.reasoning"
              :sources="activeTask.sources"
              :loading="activeTask.status === 'running' && !activeTask.content"
              :show-actions="activeTask.status === 'done'"
              :can-save="activeTask.status === 'done'"
              :can-export="activeTask.status === 'done'"
              @save="saveActiveTaskToKnowledge"
            />
            <div v-if="activeTask.status === 'running'" class="ai-streaming-actions">
              <button type="button" class="ai-stop-btn" @click="stopTask"><i class="fas fa-stop"></i> 停止搜索</button>
            </div>
            <div v-if="activeTask.status === 'error'" class="ai-error-box"><i class="fas fa-circle-exclamation"></i> {{ activeTask.error }}<button type="button" class="ai-mini-btn" @click="retryLast">重试</button></div>
          </div>
        </div>

        <div v-if="error" class="ai-error-box"><i class="fas fa-circle-exclamation"></i> {{ error }}</div>
      </div>

      <div class="ai-search-bottom">
        <details class="ai-search-filters">
          <summary><i class="fas fa-sliders"></i> 检索范围与筛选（时间 / 话题 / 用户 / 产品）</summary>
          <div class="ai-filter-grid">
            <label>时间范围
              <select v-model="filters.timeRange" class="ai-select">
                <option value="">不限</option>
                <option value="最近一周">最近一周</option>
                <option value="最近一个月">最近一个月</option>
                <option value="最近三个月">最近三个月</option>
                <option value="最近一年">最近一年</option>
              </select>
            </label>
            <label>话题 <input v-model="filters.topic" class="ai-text-input" placeholder="例如 Android 16" /></label>
            <label>用户 <input v-model="filters.user" class="ai-text-input" placeholder="用户名或 UID" /></label>
            <label>产品 <input v-model="filters.product" class="ai-text-input" placeholder="例如 小米 15" /></label>
            <label>模型
              <select v-model="model" class="ai-select">
                <option value="">默认搜索模型</option>
                <option v-for="item in chatModels" :key="item.id" :value="item.id">{{ item.name || item.id }}</option>
                <option v-if="model && !chatModels.some(m => m.id === model)" :value="model">{{ model }}</option>
              </select>
            </label>
          </div>
        </details>
        <div class="ai-composer">
          <button type="button" class="ai-icon-btn mobile-only" aria-label="搜索记录" @click="historyOpen = true"><i class="fas fa-clock-rotate-left"></i></button>
          <textarea
            v-model="query"
            class="ai-composer-input"
            rows="1"
            :placeholder="conversationId ? '继续追问，例如：那这些讨论里主要争议是什么？' : '用自然语言描述你想搜索的酷安内容…'"
            @keydown="handleKeydown"
          ></textarea>
          <button v-if="activeRunning" type="button" class="ai-send-btn is-stop" @click="stopTask"><i class="fas fa-stop"></i></button>
          <button v-else type="button" class="ai-send-btn" :disabled="!query.trim() || starting || !isAiBackendAvailable" @click="runSearch()"><i class="fas fa-arrow-up"></i></button>
        </div>
        <div class="ai-composer-hint"><span><i class="fas fa-link"></i> 结果会附带酷安原始动态链接，点击可直接跳转动态详情。</span></div>
      </div>
    </section>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from 'vue';
import { AiApi, aiTaskStates, cancelAiTask, isAiBackendAvailable, normalizeAiError, registerAiTask } from '../../api/ai';
import { showToast } from '../../utils/toast';
import { exportTextFile, formatAiTime } from '../../utils/aiExport';
import type { AiConversation, AiModelInfo, AiSettingsStatus, AiSourceRef, AiToolStep } from '../../types/ai';
import AiResultView from './AiResultView.vue';
import AiToolSteps from './AiToolSteps.vue';

defineOptions({ name: 'AiSearchPanel' });

interface ThreadEntry {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  reasoning?: string;
  sources?: AiSourceRef[];
  toolSteps?: AiToolStep[];
  createdAt: number;
}

const query = ref('');
const startError = ref('');
const error = ref('');
const starting = ref(false);
const conversationId = ref('');
const thread = ref<ThreadEntry[]>([]);
const conversations = ref<AiConversation[]>([]);
const activeTaskId = ref('');
const historyOpen = ref(false);
const scrollRef = ref<HTMLElement | null>(null);
const filters = ref({ timeRange: '', topic: '', user: '', product: '' });
const models = ref<AiModelInfo[]>([]);
const settingsStatus = ref<AiSettingsStatus | null>(null);
const model = ref('');
let lastQuery = '';

const examples = [
  '最近一个月酷安关于 Android 16 的主要讨论是什么？',
  '搜索小米手机近期的发热问题',
  '找出讨论 Linux 桌面环境的优质动态',
  '哪些用户持续发布 Android 开发相关内容？',
  '对比不同品牌用户对系统更新的反馈',
];

const searchConversations = computed(() => conversations.value.filter((c) => c.kind === 'smart_search'));
const chatModels = computed(() => models.value.filter((m) => !m.type || m.type === 'chat' || m.kind === 'chat'));
const activeTask = computed(() => (activeTaskId.value ? aiTaskStates[activeTaskId.value] : null));
const activeRunning = computed(() => activeTask.value && (activeTask.value.status === 'running' || activeTask.value.status === 'starting'));

function scrollToBottom() {
  void nextTick(() => {
    if (scrollRef.value) scrollRef.value.scrollTop = scrollRef.value.scrollHeight;
  });
}

async function loadConversations() {
  if (!isAiBackendAvailable) return;
  try {
    const res = await AiApi.listConversations(undefined, 200);
    conversations.value = res.conversations || [];
  } catch {
    // 忽略历史读取失败
  }
}

async function loadModels() {
  if (!isAiBackendAvailable) return;
  try {
    const status = await AiApi.getSettings();
    settingsStatus.value = status;
    const res = await AiApi.listModels(false);
    models.value = res.models || [];
  } catch {
    // 模型列表加载失败时仍可使用默认模型
  }
}

async function openConversation(id: string) {
  historyOpen.value = false;
  try {
    const res = await AiApi.getConversation(id);
    conversationId.value = id;
    thread.value = (res.messages || []).map((message) => ({
      id: message.id,
      role: message.role === 'user' ? 'user' : 'assistant',
      content: message.content,
      reasoning: message.reasoning,
      sources: Array.isArray(message.extra?.sources) ? message.extra.sources : [],
      toolSteps: Array.isArray(message.extra?.toolCalls)
        ? message.extra.toolCalls.map((item: any, idx: number) => ({
            callId: String(item.callId ?? idx),
            name: String(item.name ?? 'tool'),
            arguments: item.arguments,
            status: item.success === false ? 'error' : 'done',
            summary: item.summary,
            error: item.error,
            durationMs: item.durationMs,
            startedAt: message.createdAt,
          }))
        : [],
      createdAt: message.createdAt,
    }));
    scrollToBottom();
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

function startNewSearch() {
  conversationId.value = '';
  thread.value = [];
  error.value = '';
  historyOpen.value = false;
}

async function runSearch() {
  const q = query.value.trim();
  if (!q || starting.value || activeRunning.value) return;
  if (!isAiBackendAvailable) { showToast('当前环境未启用本地 AI 后端', 'error'); return; }
  error.value = '';
  starting.value = true;
  lastQuery = q;
  query.value = '';
  const localUser: ThreadEntry = { id: `local_${Date.now()}`, role: 'user', content: q, createdAt: Date.now() };
  thread.value.push(localUser);
  scrollToBottom();
  try {
    const filterPayload: Record<string, any> = {};
    if (filters.value.timeRange) filterPayload.timeRange = filters.value.timeRange;
    if (filters.value.topic.trim()) filterPayload.topic = filters.value.topic.trim();
    if (filters.value.user.trim()) filterPayload.user = filters.value.user.trim();
    if (filters.value.product.trim()) filterPayload.product = filters.value.product.trim();
    const res = await AiApi.startSmartSearch({
      query: q,
      conversationId: conversationId.value || undefined,
      model: model.value || undefined,
      filters: filterPayload,
    });
    if (res.conversationId) conversationId.value = res.conversationId;
    if (res.taskId) {
      activeTaskId.value = res.taskId;
      registerAiTask(res.taskId, res.conversationId || conversationId.value, 'smart_search');
    }
    scrollToBottom();
  } catch (err) {
    thread.value = thread.value.filter((item) => item.id !== localUser.id);
    query.value = q;
    error.value = normalizeAiError(err);
  } finally {
    starting.value = false;
  }
}

function handleKeydown(event: KeyboardEvent) {
  if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
    event.preventDefault();
    void runSearch();
  }
}

function stopTask() {
  if (activeTask.value) void cancelAiTask(activeTask.value.taskId);
}

function retryLast() {
  if (lastQuery) { query.value = lastQuery; void runSearch(); }
}

watch(
  () => activeTask.value?.status,
  async (status) => {
    const task = activeTask.value;
    if (!task || !status) return;
    if (status === 'done') {
      thread.value.push({
        id: task.messageId || `assistant_${Date.now()}`,
        role: 'assistant',
        content: task.content,
        reasoning: task.reasoning,
        sources: task.sources,
        toolSteps: [...task.toolSteps],
        createdAt: Date.now(),
      });
      delete aiTaskStates[task.taskId];
      activeTaskId.value = '';
      await loadConversations();
      scrollToBottom();
    } else if (status === 'error' || status === 'cancelled') {
      if (status === 'cancelled') {
        // 取消时保留已生成内容（如有），并收起运行态
        if (task.content) {
          thread.value.push({ id: `assistant_${Date.now()}`, role: 'assistant', content: task.content, reasoning: task.reasoning, sources: task.sources, toolSteps: [...task.toolSteps], createdAt: Date.now() });
        }
        delete aiTaskStates[task.taskId];
        activeTaskId.value = '';
      }
    }
  },
);
watch(() => activeTask.value?.content, scrollToBottom);
watch(() => activeTask.value?.toolSteps?.length, scrollToBottom);

async function saveAnalysis(content: string, sources: AiSourceRef[], title: string) {
  try {
    await AiApi.saveKnowledge({
      title,
      content,
      sourceType: 'analysis',
      sourceUrl: sources.find((s) => s.sourceUrl)?.sourceUrl || '',
      sourceId: conversationId.value,
      tags: ['AI 搜索', '研究报告'],
      category: 'AI 分析',
      analysis: content,
      enrich: false,
    });
    showToast('已保存到个人知识库（可离线查看）', 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function saveEntryToKnowledge(entry: ThreadEntry) {
  await saveAnalysis(entry.content, entry.sources || [], `AI 搜索：${entry.content.replace(/\s+/g, ' ').slice(0, 28)}`);
}

async function saveActiveTaskToKnowledge() {
  if (!activeTask.value) return;
  await saveAnalysis(activeTask.value.content, activeTask.value.sources || [], `AI 搜索：${activeTask.value.content.replace(/\s+/g, ' ').slice(0, 28)}`);
}

async function exportEntry(entry: ThreadEntry) {
  try {
    const md = `${entry.content}\n\n## 来源\n\n${(entry.sources || []).map((s, i) => `- [${s.label || `K${i + 1}`}] ${s.title || ''} ${s.sourceUrl || ''}`).join('\n')}`;
    const path = await exportTextFile(`coolapk-ai-search-${Date.now()}.md`, md);
    if (path) showToast(`已导出：${path}`, 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

onMounted(async () => {
  await Promise.all([loadConversations(), loadModels()]);
});
</script>

<style scoped>
.ai-search-panel { display: flex; height: 100%; min-height: 0; position: relative; background: var(--background-secondary); border: 1px solid var(--border-light); border-radius: 14px; overflow: hidden; }
.ai-search-history { width: 220px; flex: 0 0 220px; border-right: 1px solid var(--border-light); background: var(--surface); display: flex; flex-direction: column; min-height: 0; }
.ai-search-history-head { padding: 13px 14px 8px; display: flex; align-items: center; justify-content: space-between; font-size: 13px; color: var(--text-primary); }
.ai-search-new-btn { margin: 0 10px 8px; border: 0; border-radius: 9px; padding: 8px 10px; background: var(--brand-soft); color: var(--brand-primary); font: inherit; font-size: 12px; font-weight: 600; cursor: pointer; display: flex; align-items: center; justify-content: center; gap: 6px; }
.ai-search-history-list { flex: 1; min-height: 0; overflow-y: auto; padding: 0 8px 10px; display: flex; flex-direction: column; gap: 2px; }
.ai-search-history-item { text-align: left; border: 0; background: transparent; border-radius: 8px; padding: 8px 9px; cursor: pointer; display: flex; flex-direction: column; gap: 2px; color: var(--text-primary); font: inherit; }
.ai-search-history-item:hover { background: var(--surface-hover); }
.ai-search-history-item.is-active { background: var(--brand-soft); }
.history-title { font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.history-meta { font-size: 11px; color: var(--text-tertiary); }
.ai-history-empty { color: var(--text-tertiary); font-size: 12px; text-align: center; padding: 20px 8px; }
.ai-search-main { flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column; }
.ai-search-scroll { flex: 1; min-height: 0; overflow-y: auto; padding: 18px 16px; display: flex; flex-direction: column; gap: 14px; }
.ai-search-hero { max-width: 680px; margin: 12px auto; text-align: center; display: flex; flex-direction: column; align-items: center; gap: 10px; }
.ai-welcome-icon { width: 52px; height: 52px; border-radius: 16px; display: grid; place-items: center; background: linear-gradient(135deg, color-mix(in srgb, var(--brand-primary) 90%, #fff), color-mix(in srgb, var(--brand-primary) 55%, #8b5cf6)); color: #fff; font-size: 22px; }
.ai-search-hero h3 { margin: 0; font-size: 19px; color: var(--text-primary); }
.ai-search-hero p { margin: 0; font-size: 13px; color: var(--text-secondary); line-height: 1.65; }
.ai-search-examples { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; width: 100%; margin-top: 6px; }
.ai-search-examples button { text-align: left; border: 1px solid var(--border-light); background: var(--surface); color: var(--text-secondary); border-radius: 11px; padding: 10px 12px; font: inherit; font-size: 12px; line-height: 1.5; cursor: pointer; }
.ai-search-examples button:hover { border-color: var(--brand-primary); color: var(--brand-primary); background: var(--brand-soft); }
.ai-search-entry { display: flex; gap: 10px; }
.ai-search-entry.is-user { justify-content: flex-end; }
.ai-message-bubble.is-user { max-width: min(80%, 640px); background: var(--brand-primary); color: #fff; border-radius: 16px 16px 4px 16px; padding: 10px 14px; font-size: 14px; line-height: 1.6; white-space: pre-wrap; word-break: break-word; }
.ai-search-entry.is-assistant { align-items: flex-start; }
.ai-message-avatar { width: 30px; height: 30px; border-radius: 10px; display: grid; place-items: center; background: var(--brand-soft); color: var(--brand-primary); flex: 0 0 30px; font-size: 14px; margin-top: 2px; }
.ai-message-body { flex: 1; min-width: 0; background: var(--surface); border: 1px solid var(--border-light); border-radius: 4px 16px 16px 16px; padding: 12px 14px; display: flex; flex-direction: column; gap: 8px; }
.ai-history-tools { font-size: 12px; color: var(--text-secondary); }
.ai-history-tools summary { cursor: pointer; color: var(--brand-primary); }
.ai-search-bottom { padding: 10px 14px 12px; background: var(--surface); border-top: 1px solid var(--border-light); display: flex; flex-direction: column; gap: 8px; }
.ai-search-filters { font-size: 12px; color: var(--text-secondary); }
.ai-search-filters summary { cursor: pointer; color: var(--brand-primary); padding: 2px 0; }
.ai-filter-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); gap: 8px; margin-top: 8px; }
.ai-filter-grid label { display: flex; flex-direction: column; gap: 4px; font-size: 11px; color: var(--text-tertiary); }
.ai-select, .ai-text-input { border: 1px solid var(--border-light); border-radius: 8px; background: var(--surface-hover); color: var(--text-primary); font: inherit; font-size: 12px; padding: 7px 8px; outline: none; min-width: 0; }
.ai-text-input:focus, .ai-select:focus { border-color: var(--brand-primary); }
.ai-composer { display: flex; align-items: flex-end; gap: 8px; border: 1px solid var(--border-light); background: var(--background-secondary); border-radius: 16px; padding: 8px; }
.ai-composer:focus-within { border-color: var(--brand-primary); }
.ai-composer-input { flex: 1; min-width: 0; border: 0; background: transparent; outline: none; resize: none; font: inherit; font-size: 14px; line-height: 1.6; color: var(--text-primary); padding: 2px 4px; max-height: 120px; }
.ai-send-btn { width: 34px; height: 34px; flex: 0 0 34px; border: 0; border-radius: 11px; background: var(--brand-primary); color: #fff; display: grid; place-items: center; cursor: pointer; }
.ai-send-btn:disabled { opacity: .45; cursor: default; }
.ai-send-btn.is-stop { background: var(--danger, #e5484d); }
.ai-stop-btn { display: inline-flex; align-items: center; gap: 6px; border: 1px solid color-mix(in srgb, var(--danger, #e5484d) 45%, var(--border-light)); color: var(--danger, #e5484d); background: transparent; border-radius: 9px; padding: 5px 10px; font: inherit; font-size: 12px; cursor: pointer; }
.ai-error-box { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; background: color-mix(in srgb, var(--danger, #e5484d) 9%, var(--surface)); border: 1px solid color-mix(in srgb, var(--danger, #e5484d) 35%, var(--border-light)); color: var(--danger, #e5484d); border-radius: 10px; padding: 9px 12px; font-size: 13px; }
.ai-mini-btn { border: 1px solid var(--border-light); border-radius: 8px; background: var(--surface); color: var(--text-secondary); padding: 4px 9px; font: inherit; font-size: 12px; cursor: pointer; }
.ai-icon-btn { width: 30px; height: 30px; display: inline-flex; align-items: center; justify-content: center; border: 0; border-radius: 8px; background: transparent; color: var(--text-secondary); cursor: pointer; }
.ai-icon-btn:hover { background: var(--surface-hover); color: var(--brand-primary); }
.ai-streaming-placeholder { display: flex; align-items: center; gap: 8px; color: var(--text-secondary); font-size: 13px; }
.ai-streaming-actions { display: flex; }
.ai-composer-hint { font-size: 11px; color: var(--text-tertiary); }
.mobile-only { display: none; }
.ai-sidebar-backdrop { display: none; }
@media (max-width: 760px) {
  .mobile-only { display: inline-flex; }
  .ai-search-history { position: absolute; z-index: 20; inset: 0 auto 0 0; width: min(260px, 82%); transform: translateX(-105%); transition: transform .2s; box-shadow: 0 10px 30px rgba(0,0,0,.25); }
  .ai-search-history.is-mobile-visible { transform: translateX(0); }
  .ai-sidebar-backdrop { display: block; position: absolute; inset: 0; z-index: 15; background: rgba(0,0,0,.28); }
  .ai-search-examples { grid-template-columns: 1fr; }
  .ai-search-scroll { padding: 12px 10px; }
  .ai-message-body { padding: 10px; }
}
</style>
