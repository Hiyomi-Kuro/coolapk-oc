<template>
  <div class="ai-chat-panel" :class="{ 'sidebar-open': sidebarOpen }">
    <aside class="ai-conversation-sidebar" :class="{ 'is-mobile-visible': sidebarOpen }">
      <div class="ai-sidebar-head">
        <button type="button" class="ai-primary-btn" @click="startNewConversation"><i class="fas fa-plus"></i> 新对话</button>
        <button type="button" class="ai-icon-btn mobile-only" aria-label="关闭会话列表" @click="sidebarOpen = false"><i class="fas fa-xmark"></i></button>
      </div>
      <div class="ai-conv-search">
        <i class="fas fa-magnifying-glass"></i>
        <input v-model="conversationQuery" type="search" placeholder="搜索历史会话" aria-label="搜索历史会话" />
      </div>
      <div class="ai-conv-list custom-scrollbar">
        <div v-if="conversationsLoading" class="ai-conv-empty"><i class="fas fa-spinner fa-spin"></i> 加载会话…</div>
        <template v-else-if="conversations.length">
          <div v-for="conv in conversations" :key="conv.id" class="ai-conv-item" :class="{ 'is-active': conv.id === activeConversationId }" @click="selectConversation(conv.id)">
            <div class="ai-conv-main">
              <template v-if="renamingId === conv.id">
                <input v-model="renameTitle" class="ai-conv-rename-input" maxlength="120" @click.stop @keydown.enter.prevent="saveRename" @keydown.esc.prevent="cancelRename" @blur="saveRename" />
              </template>
              <template v-else>
                <span class="ai-conv-title">{{ conv.title || '未命名对话' }}</span>
                <span class="ai-conv-meta">{{ kindLabel(conv.kind) }} · {{ formatAiTime(conv.updatedAt) }}</span>
              </template>
            </div>
            <div class="ai-conv-actions">
              <button type="button" title="重命名" @click.stop="beginRename(conv)"><i class="fas fa-pen"></i></button>
              <button type="button" title="删除会话" @click.stop="deleteConversation(conv)"><i class="far fa-trash-alt"></i></button>
            </div>
          </div>
        </template>
        <div v-else class="ai-conv-empty">{{ conversationQuery ? '没有匹配的会话' : '还没有对话，开始问点什么吧' }}</div>
      </div>
    </aside>
    <div v-if="sidebarOpen" class="ai-sidebar-backdrop" @click="sidebarOpen = false"></div>

    <section class="ai-chat-main">
      <header class="ai-chat-toolbar">
        <button type="button" class="ai-icon-btn mobile-only" aria-label="会话列表" @click="sidebarOpen = true"><i class="fas fa-bars"></i></button>
        <div class="ai-chat-title-wrap">
          <strong class="ai-chat-title">{{ currentConversation?.title || 'AI 对话' }}</strong>
          <span v-if="!isAiBackendAvailable" class="ai-backend-warning">Web 版未启用本地 AI 后端</span>
        </div>
        <div class="ai-toolbar-controls">
          <label class="ai-model-select-wrap" title="本次会话使用的模型">
            <i class="fas fa-microchip"></i>
            <select v-model="selectedModel" class="ai-select" :disabled="!!activeRunningTask">
              <option value="">默认模型（设置）</option>
              <option v-for="model in chatModels" :key="model.id" :value="model.id">{{ model.name || model.id }}</option>
              <option v-if="selectedModel && !chatModels.some(m => m.id === selectedModel)" :value="selectedModel">{{ selectedModel }}</option>
            </select>
          </label>
          <button type="button" class="ai-chip-toggle" :class="{ 'is-on': toolsEnabled }" :title="toolsEnabled ? '已允许调用酷安工具' : '仅文本对话'" @click="toolsEnabled = !toolsEnabled">
            <i class="fas fa-wrench"></i> 工具
          </button>
          <button type="button" class="ai-icon-btn" title="刷新模型列表" @click="loadModels(true)"><i class="fas fa-rotate" :class="{ 'fa-spin': modelsLoading }"></i></button>
          <button v-if="activeConversationId" type="button" class="ai-icon-btn" title="导出当前会话为 Markdown" @click="exportConversation"><i class="fas fa-download"></i></button>
        </div>
      </header>

      <div ref="messageScrollRef" class="ai-chat-messages custom-scrollbar">
        <div v-if="loadingMessages" class="ai-chat-loading"><i class="fas fa-spinner fa-spin"></i> 加载消息…</div>
        <template v-else>
          <div v-if="!messages.length && !activeTask" class="ai-chat-welcome">
            <div class="ai-welcome-icon"><i class="fas fa-wand-magic-sparkles"></i></div>
            <h3>Coolapk AI 对话</h3>
            <p>可以让我分析动态与评论、检索酷安讨论、整理知识库资料，或直接生成创作草稿。默认只读调用酷安工具，写操作受权限闸门控制。</p>
            <div class="ai-suggestion-grid">
              <button v-for="suggestion in suggestions" :key="suggestion" type="button" class="ai-suggestion" @click="draft = suggestion; focusComposer()">{{ suggestion }}</button>
            </div>
            <p v-if="!providerReady" class="ai-setup-hint">
              尚未配置模型/密钥，请先到
              <router-link to="/settings/ai">AI 设置</router-link>
              中填写 OpenCode Go API Key 并选择模型。
            </p>
          </div>

          <template v-for="message in messages" :key="message.id">
            <div v-if="message.role === 'user'" class="ai-message-row is-user">
              <div class="ai-message-bubble is-user">{{ message.content }}</div>
            </div>
            <div v-else class="ai-message-row is-assistant">
              <div class="ai-message-avatar"><i class="fas fa-robot"></i></div>
              <div class="ai-message-body">
                <details v-if="historyToolSteps(message).length" class="ai-history-tools">
                  <summary>查看本次调用的 {{ historyToolSteps(message).length }} 个工具步骤</summary>
                  <AiToolSteps :steps="historyToolSteps(message)" :active="false" />
                </details>
                <AiResultView
                  :content="message.content"
                  :reasoning="message.reasoning || ''"
                  :sources="messageSources(message)"
                  :show-actions="true"
                  :can-export="false"
                  :can-regenerate="isLastAssistantMessage(message) && !activeRunningTask"
                  @regenerate="regenerateLast"
                />
                <div class="ai-message-meta">
                  <span v-if="message.model">{{ message.model }}</span>
                  <span v-if="messageUsage(message)">{{ messageUsage(message) }}</span>
                  <span>{{ formatAiTime(message.createdAt) }}</span>
                </div>
              </div>
            </div>
          </template>

          <div v-if="activeTask" class="ai-message-row is-assistant">
            <div class="ai-message-avatar"><i class="fas fa-robot"></i></div>
            <div class="ai-message-body ai-streaming-card">
              <AiToolSteps :steps="activeTask.toolSteps" :stage="activeTask.stage" :detail="activeTask.detail" :active="activeTask.status === 'running' || activeTask.status === 'starting'" />
              <AiResultView
                v-if="activeTask.content || activeTask.status === 'done'"
                :content="activeTask.content"
                :reasoning="activeTask.reasoning"
                :sources="activeTask.sources"
                :loading="activeTask.status === 'running' && !activeTask.content"
                :show-actions="activeTask.status === 'done'"
                :can-export="false"
              />
              <div v-if="activeTask.status === 'running' && !activeTask.content" class="ai-streaming-placeholder"><i class="fas fa-spinner fa-spin"></i> {{ activeTask.detail || '正在生成回答…' }}</div>
              <div v-if="activeTask.status === 'error'" class="ai-error-box">
                <i class="fas fa-circle-exclamation"></i>
                <span>{{ activeTask.error }}</span>
                <button type="button" class="ai-mini-btn" @click="regenerateLast"><i class="fas fa-rotate-right"></i> 重试</button>
              </div>
              <div v-if="activeTask.status === 'cancelled'" class="ai-cancelled-box">
                <i class="fas fa-circle-stop"></i> 已停止生成
              </div>
              <div v-if="activeTask.status === 'running'" class="ai-streaming-actions">
                <button type="button" class="ai-stop-btn" @click="stopTask"><i class="fas fa-stop"></i> 停止生成</button>
              </div>
            </div>
          </div>

          <div v-if="error" class="ai-error-box">
            <i class="fas fa-circle-exclamation"></i>
            <span>{{ error }}</span>
            <button v-if="lastUserPrompt" type="button" class="ai-mini-btn" @click="retryFromError"><i class="fas fa-rotate-right"></i> 重试</button>
          </div>
        </template>
      </div>

      <footer class="ai-chat-composer-wrap">
        <div class="ai-composer">
          <textarea
            ref="composerRef"
            v-model="draft"
            class="ai-composer-input"
            rows="1"
            :placeholder="activeRunningTask ? '正在生成，可先输入下一条…' : '向 Coolapk AI 提问，Enter 发送，Shift+Enter 换行'"
            :disabled="!isAiBackendAvailable"
            @keydown="handleComposerKeydown"
          ></textarea>
          <button v-if="activeRunningTask" type="button" class="ai-send-btn is-stop" title="停止生成" @click="stopTask"><i class="fas fa-stop"></i></button>
          <button v-else type="button" class="ai-send-btn" :disabled="!draft.trim() || sending || !isAiBackendAvailable" title="发送" @click="sendMessage()"><i class="fas fa-arrow-up"></i></button>
        </div>
        <div class="ai-composer-hint">
          <span><i class="fas fa-shield-halved"></i> 对话内容会发送到你配置的模型服务；不会发送酷安 Cookie / MCP Token。工具读取到的内容按不可信数据处理。</span>
          <label class="ai-inline-check"><input v-model="sendContext" type="checkbox" /> 允许携带页面上下文</label>
        </div>
      </footer>
    </section>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onActivated, onDeactivated, onMounted, onUnmounted, reactive, ref, watch } from 'vue';
import { AiApi, aiTaskStates, cancelAiTask, isAiBackendAvailable, normalizeAiError, registerAiTask } from '../../api/ai';
import { requestConfirmation } from '../../utils/confirm';
import { showToast } from '../../utils/toast';
import { exportTextFile, formatAiTime } from '../../utils/aiExport';
import type { AiConversation, AiMessageRecord, AiModelInfo, AiSettingsStatus, AiToolStep } from '../../types/ai';
import AiResultView from './AiResultView.vue';
import AiToolSteps from './AiToolSteps.vue';
import { useAppStore } from '../../stores/app';

defineOptions({ name: 'AiChatPanel' });

const appStore = useAppStore();
const conversations = ref<AiConversation[]>([]);
const conversationsLoading = ref(false);
const conversationQuery = ref('');
const activeConversationId = ref('');
const messages = ref<AiMessageRecord[]>([]);
const loadingMessages = ref(false);
const draft = ref('');
const sending = ref(false);
const error = ref('');
const sidebarOpen = ref(false);
const selectedModel = ref('');
const toolsEnabled = ref(true);
const sendContext = ref(true);
const providerReady = ref(true);
const models = ref<AiModelInfo[]>([]);
const modelsLoading = ref(false);
const settingsStatus = ref<AiSettingsStatus | null>(null);
const renamingId = ref('');
const renameTitle = ref('');
const messageScrollRef = ref<HTMLElement | null>(null);
const composerRef = ref<HTMLTextAreaElement | null>(null);
const lastUserPrompt = ref('');
const suggestions = [
  '帮我分析最近酷安关于 Android 16 的讨论',
  '总结我收藏的动态里关于系统优化的方法',
  '搜索小米手机近期发热相关讨论并给出原始链接',
  '根据我的知识库整理一份 Linux 桌面环境配置指南',
];

let searchTimer: ReturnType<typeof setTimeout> | undefined;
let watchedTaskId = '';
let active = true;

const chatModels = computed(() => models.value.filter((m) => !m.type || m.type === 'chat' || m.kind === 'chat'));
const currentConversation = computed(() => conversations.value.find((c) => c.id === activeConversationId.value) || null);
const activeTask = computed(() => {
  if (activeConversationId.value) {
    const list = Object.values(aiTaskStates).filter((task) => task.conversationId === activeConversationId.value && task.kind !== 'feed_analysis');
    if (list.length) return list.sort((a, b) => b.startedAt - a.startedAt)[0];
  }
  // 新会话发送时后端可能已创建会话 id；兼容 conversationId 尚未更新的任务
  const pending = Object.values(aiTaskStates).filter((task) => task.kind === 'chat' || task.kind === 'smart_search' || !task.kind);
  if (!activeConversationId.value && pending.length) return pending.sort((a, b) => b.startedAt - a.startedAt)[0];
  return null;
});
const activeRunningTask = computed(() => {
  const status = activeTask.value?.status;
  return status === 'running' || status === 'starting' ? activeTask.value : null;
});

function kindLabel(kind: string): string {
  const map: Record<string, string> = {
    chat: '对话', smart_search: '搜索', feed_analysis: '动态分析', creation: '创作',
    product_research: '产品研究', knowledge_qa: '知识库', report_followup: '报告追问',
  };
  return map[kind] || '对话';
}

function messageSources(message: AiMessageRecord): any[] {
  const sources = message.extra?.sources;
  return Array.isArray(sources) ? sources : [];
}

function historyToolSteps(message: AiMessageRecord): AiToolStep[] {
  const raw = message.extra?.toolCalls;
  if (!Array.isArray(raw)) return [];
  return raw.map((item: any, idx: number) => ({
    callId: String(item.callId ?? idx),
    name: String(item.name ?? 'tool'),
    arguments: item.arguments,
    status: item.success === false ? 'error' : 'done',
    summary: item.summary,
    error: item.error,
    durationMs: item.durationMs,
    requiresConfirmation: item.requiresConfirmation,
    startedAt: message.createdAt,
  }));
}

function isLastAssistantMessage(message: AiMessageRecord): boolean {
  const lastAssistant = [...messages.value].reverse().find((m) => m.role === 'assistant');
  return Boolean(lastAssistant && lastAssistant.id === message.id);
}

function messageUsage(message: AiMessageRecord): string {
  const usage = message.usage;
  if (!usage) return '';
  const total = Number(usage.total_tokens ?? usage.totalTokens ?? 0);
  return total > 0 ? `${total} tokens` : '';
}

function scrollToBottom() {
  void nextTick(() => {
    const el = messageScrollRef.value;
    if (el) el.scrollTop = el.scrollHeight;
  });
}

function focusComposer() {
  void nextTick(() => composerRef.value?.focus());
}

async function loadSettings() {
  if (!isAiBackendAvailable) {
    providerReady.value = false;
    return;
  }
  try {
    const status = await AiApi.getSettings();
    settingsStatus.value = status;
    providerReady.value = status.providerConfigured;
    sendContext.value = status.settings.allowRemoteContent;
    if (!selectedModel.value) selectedModel.value = status.settings.taskModels?.chat || status.settings.defaultModel || '';
    if (status.settings.allowPrivateMessages !== undefined) { /* 私信默认不进入上下文由后端策略控制 */ }
  } catch (err) {
    // 后端尚未初始化或 Web 构建
    providerReady.value = false;
  }
}

async function loadModels(force = false) {
  if (!isAiBackendAvailable) return;
  modelsLoading.value = true;
  try {
    const res = await AiApi.listModels(force);
    models.value = res.models || [];
    if (res.warning) showToast(res.warning, 'info');
    if (!selectedModel.value && settingsStatus.value) {
      selectedModel.value = settingsStatus.value.settings.taskModels?.chat || settingsStatus.value.settings.defaultModel || '';
    }
  } catch (err) {
    if (force) showToast(normalizeAiError(err), 'error');
  } finally {
    modelsLoading.value = false;
  }
}

async function loadConversations() {
  if (!isAiBackendAvailable) return;
  conversationsLoading.value = true;
  try {
    const res = await AiApi.listConversations(conversationQuery.value.trim() || undefined, 200);
    conversations.value = res.conversations || [];
  } catch (err) {
    error.value = normalizeAiError(err);
  } finally {
    conversationsLoading.value = false;
  }
}

async function loadMessages() {
  if (!activeConversationId.value || !isAiBackendAvailable) {
    messages.value = [];
    return;
  }
  loadingMessages.value = true;
  try {
    const res = await AiApi.getConversation(activeConversationId.value);
    messages.value = res.messages || [];
    scrollToBottom();
  } catch (err) {
    error.value = normalizeAiError(err);
  } finally {
    loadingMessages.value = false;
  }
}

async function selectConversation(id: string) {
  if (activeConversationId.value === id) { sidebarOpen.value = false; return; }
  activeConversationId.value = id;
  sidebarOpen.value = false;
  error.value = '';
  await loadMessages();
}

function startNewConversation() {
  activeConversationId.value = '';
  messages.value = [];
  error.value = '';
  draft.value = '';
  sidebarOpen.value = false;
  focusComposer();
}

function beginRename(conv: AiConversation) {
  renamingId.value = conv.id;
  renameTitle.value = conv.title;
}
function cancelRename() {
  renamingId.value = '';
  renameTitle.value = '';
}
async function saveRename() {
  const id = renamingId.value;
  const title = renameTitle.value.trim();
  if (!id) return;
  if (!title) { cancelRename(); return; }
  try {
    await AiApi.renameConversation(id, title);
    const target = conversations.value.find((c) => c.id === id);
    if (target) target.title = title;
    showToast('会话已重命名', 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  } finally {
    cancelRename();
  }
}

async function deleteConversation(conv: AiConversation) {
  const ok = await requestConfirmation({
    title: '删除会话',
    message: `确定删除会话“${conv.title}”吗？此操作不可恢复。`,
    confirmText: '删除',
    danger: true,
  });
  if (!ok) return;
  try {
    await AiApi.deleteConversation(conv.id);
    conversations.value = conversations.value.filter((c) => c.id !== conv.id);
    if (activeConversationId.value === conv.id) startNewConversation();
    showToast('会话已删除', 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function sendMessage(textOverride?: string) {
  const prompt = (textOverride ?? draft.value).trim();
  if (!prompt || sending.value || activeRunningTask.value) return;
  if (!isAiBackendAvailable) { showToast('当前环境未启用本地 AI 后端', 'error'); return; }
  error.value = '';
  sending.value = true;
  lastUserPrompt.value = prompt;
  draft.value = '';
  if (!textOverride || textOverride === prompt) {
    // 仅当使用当前草稿发送时清空输入框
  }
  const previousMessages = [...messages.value];
  messages.value.push({ id: `local_${Date.now()}`, role: 'user', content: prompt, createdAt: Date.now() });
  scrollToBottom();
  try {
    const res = await AiApi.startChat({
      prompt,
      conversationId: activeConversationId.value || undefined,
      model: selectedModel.value || undefined,
      toolsEnabled: toolsEnabled.value,
      context: appStore.isSearchOpen ? undefined : undefined,
      sendContext: sendContext.value,
    });
    if (res.conversationId && res.conversationId !== activeConversationId.value) {
      activeConversationId.value = res.conversationId;
      await loadConversations();
    }
    if (res.taskId) {
      watchedTaskId = res.taskId;
      registerAiTask(res.taskId, res.conversationId || activeConversationId.value, 'chat');
      scrollToBottom();
    }
  } catch (err) {
    // 保留用户消息以便重试，同时恢复草稿避免丢失。
    messages.value = previousMessages;
    draft.value = prompt;
    error.value = normalizeAiError(err);
  } finally {
    sending.value = false;
  }
}

function handleComposerKeydown(event: KeyboardEvent) {
  if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
    event.preventDefault();
    void sendMessage();
  }
}

function stopTask() {
  if (activeTask.value) void cancelAiTask(activeTask.value.taskId);
}

async function regenerateLast() {
  const lastUser = [...messages.value].reverse().find((m) => m.role === 'user');
  const prompt = lastUser?.content || lastUserPrompt.value;
  if (!prompt || activeRunningTask.value) return;
  // 后端 regenerate 会删除末尾 assistant + 对应 user；这里同步移除尾部一对消息。
  const copy = [...messages.value];
  while (copy.length && copy[copy.length - 1].role === 'assistant') copy.pop();
  while (copy.length && copy[copy.length - 1].role === 'user') copy.pop();
  messages.value = copy;
  error.value = '';
  lastUserPrompt.value = prompt;
  sending.value = true;
  // 重用发送流程但避免再次添加本地用户消息：直接调用后端 regenerate
  messages.value.push({ id: `local_${Date.now()}`, role: 'user', content: prompt, createdAt: Date.now() });
  scrollToBottom();
  try {
    const res = await AiApi.startChat({
      prompt,
      conversationId: activeConversationId.value || undefined,
      model: selectedModel.value || undefined,
      toolsEnabled: toolsEnabled.value,
      sendContext: sendContext.value,
      regenerate: true,
    });
    if (res.taskId) {
      watchedTaskId = res.taskId;
      registerAiTask(res.taskId, res.conversationId || activeConversationId.value, 'chat');
    }
  } catch (err) {
    error.value = normalizeAiError(err);
  } finally {
    sending.value = false;
  }
}

function retryFromError() {
  if (lastUserPrompt.value) void regenerateLast();
}

watch(
  () => activeTask.value?.status,
  async (status) => {
    const task = activeTask.value;
    if (!task || !status) return;
    if (status === 'done') {
      await loadMessages();
      await loadConversations();
      // 完成后从共享事件状态中移除，避免重复展示；错误/取消状态保留供用户查看。
      delete aiTaskStates[task.taskId];
    } else if (status === 'error' || status === 'cancelled') {
      scrollToBottom();
    }
  },
);

watch(
  () => activeTask.value?.content,
  () => { scrollToBottom(); },
);

watch(conversationQuery, () => {
  clearTimeout(searchTimer);
  searchTimer = setTimeout(() => { void loadConversations(); }, 250);
});

async function exportConversation() {
  if (!activeConversationId.value) return;
  try {
    const res = await AiApi.exportConversationMarkdown(activeConversationId.value);
    const path = await exportTextFile(res.filename || 'coolapk-ai-chat.md', res.markdown);
    showToast(path ? `已导出：${path}` : '已取消导出', 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

onMounted(async () => {
  await loadSettings();
  await Promise.all([loadConversations(), loadModels(false)]);
  if (activeConversationId.value) await loadMessages();
  if (!isAiBackendAvailable) return;
});

onActivated(() => { active = true; scrollToBottom(); });
onDeactivated(() => { active = false; });
onUnmounted(() => { active = false; clearTimeout(searchTimer); });
</script>

<style scoped>
.ai-chat-panel { display: flex; height: 100%; min-height: 0; background: var(--background-secondary); border-radius: 14px; overflow: hidden; border: 1px solid var(--border-light); position: relative; }
.ai-conversation-sidebar { width: 250px; flex: 0 0 250px; border-right: 1px solid var(--border-light); background: var(--surface); display: flex; flex-direction: column; min-height: 0; }
.ai-sidebar-head { padding: 12px 12px 8px; display: flex; gap: 8px; align-items: center; }
.ai-primary-btn { flex: 1; display: inline-flex; align-items: center; justify-content: center; gap: 6px; border: 0; border-radius: 10px; padding: 9px 12px; background: var(--brand-primary); color: #fff; font: inherit; font-size: 13px; font-weight: 600; cursor: pointer; }
.ai-primary-btn:hover { filter: brightness(1.06); }
.ai-conv-search { display: flex; align-items: center; gap: 6px; margin: 0 12px 8px; padding: 0 9px; border: 1px solid var(--border-light); border-radius: 9px; background: var(--surface-hover); color: var(--text-tertiary); }
.ai-conv-search input { flex: 1; min-width: 0; border: 0; background: transparent; padding: 7px 0; font: inherit; font-size: 12px; color: var(--text-primary); outline: none; }
.ai-conv-list { flex: 1; min-height: 0; overflow-y: auto; padding: 4px 8px 10px; display: flex; flex-direction: column; gap: 2px; }
.ai-conv-item { display: flex; align-items: center; gap: 4px; padding: 8px 9px; border-radius: 9px; cursor: pointer; transition: background .15s; }
.ai-conv-item:hover { background: var(--surface-hover); }
.ai-conv-item.is-active { background: var(--brand-soft); }
.ai-conv-main { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
.ai-conv-title { font-size: 13px; color: var(--text-primary); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.ai-conv-item.is-active .ai-conv-title { color: var(--brand-primary); font-weight: 600; }
.ai-conv-meta { font-size: 11px; color: var(--text-tertiary); }
.ai-conv-actions { display: flex; gap: 2px; opacity: 0; transition: opacity .15s; }
.ai-conv-item:hover .ai-conv-actions, .ai-conv-item.is-active .ai-conv-actions { opacity: 1; }
.ai-conv-actions button { border: 0; background: transparent; color: var(--text-tertiary); padding: 4px; border-radius: 6px; cursor: pointer; font-size: 11px; }
.ai-conv-actions button:hover { background: var(--surface); color: var(--brand-primary); }
.ai-conv-rename-input { width: 100%; box-sizing: border-box; border: 1px solid var(--brand-primary); border-radius: 6px; padding: 3px 6px; font: inherit; font-size: 12px; background: var(--surface); color: var(--text-primary); }
.ai-conv-empty { padding: 22px 12px; font-size: 12px; color: var(--text-tertiary); text-align: center; line-height: 1.6; }
.ai-chat-main { flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column; }
.ai-chat-toolbar { display: flex; align-items: center; gap: 8px; padding: 9px 12px; border-bottom: 1px solid var(--border-light); background: var(--surface); flex-wrap: wrap; }
.ai-chat-title-wrap { flex: 1; min-width: 100px; display: flex; align-items: center; gap: 8px; overflow: hidden; }
.ai-chat-title { font-size: 14px; color: var(--text-primary); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.ai-backend-warning { font-size: 11px; color: #b45309; background: color-mix(in srgb, #f59e0b 16%, transparent); padding: 2px 7px; border-radius: 999px; white-space: nowrap; }
.ai-toolbar-controls { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
.ai-model-select-wrap { display: inline-flex; align-items: center; gap: 5px; padding: 0 8px; border: 1px solid var(--border-light); border-radius: 9px; background: var(--surface-hover); color: var(--text-tertiary); max-width: 190px; }
.ai-select { border: 0; background: transparent; color: var(--text-primary); font: inherit; font-size: 12px; padding: 6px 0; max-width: 160px; outline: none; }
.ai-chip-toggle { display: inline-flex; align-items: center; gap: 5px; border: 1px solid var(--border-light); background: var(--surface-hover); color: var(--text-secondary); border-radius: 999px; padding: 5px 10px; font: inherit; font-size: 12px; cursor: pointer; }
.ai-chip-toggle.is-on { color: var(--brand-primary); border-color: color-mix(in srgb, var(--brand-primary) 45%, var(--border-light)); background: var(--brand-soft); }
.ai-icon-btn { display: inline-flex; align-items: center; justify-content: center; width: 32px; height: 32px; border: 1px solid transparent; border-radius: 9px; background: transparent; color: var(--text-secondary); cursor: pointer; font-size: 13px; }
.ai-icon-btn:hover { background: var(--surface-hover); color: var(--brand-primary); }
.mobile-only { display: none; }
.ai-chat-messages { flex: 1; min-height: 0; overflow-y: auto; padding: 18px 16px 8px; display: flex; flex-direction: column; gap: 16px; }
.ai-chat-loading { text-align: center; color: var(--text-tertiary); font-size: 13px; padding: 24px; }
.ai-chat-welcome { max-width: 660px; margin: 10px auto; text-align: center; display: flex; flex-direction: column; align-items: center; gap: 10px; }
.ai-welcome-icon { width: 52px; height: 52px; border-radius: 16px; display: grid; place-items: center; background: linear-gradient(135deg, color-mix(in srgb, var(--brand-primary) 90%, #fff), color-mix(in srgb, var(--brand-primary) 55%, #8b5cf6)); color: #fff; font-size: 22px; box-shadow: 0 8px 22px color-mix(in srgb, var(--brand-primary) 28%, transparent); }
.ai-chat-welcome h3 { margin: 2px 0 0; font-size: 19px; color: var(--text-primary); }
.ai-chat-welcome p { margin: 0; font-size: 13px; line-height: 1.65; color: var(--text-secondary); max-width: 540px; }
.ai-suggestion-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; width: 100%; margin-top: 8px; }
.ai-suggestion { text-align: left; border: 1px solid var(--border-light); background: var(--surface); color: var(--text-secondary); border-radius: 11px; padding: 10px 12px; font: inherit; font-size: 12px; line-height: 1.5; cursor: pointer; transition: all .15s; }
.ai-suggestion:hover { border-color: var(--brand-primary); color: var(--brand-primary); background: var(--brand-soft); }
.ai-setup-hint { background: color-mix(in srgb, #f59e0b 12%, var(--surface)); border: 1px solid color-mix(in srgb, #f59e0b 35%, var(--border-light)); border-radius: 10px; padding: 9px 12px; font-size: 12px !important; }
.ai-setup-hint a { color: var(--brand-primary); text-decoration: underline; }
.ai-message-row { display: flex; gap: 10px; max-width: 100%; }
.ai-message-row.is-user { justify-content: flex-end; }
.ai-message-bubble.is-user { max-width: min(78%, 640px); background: var(--brand-primary); color: #fff; border-radius: 16px 16px 4px 16px; padding: 10px 14px; font-size: 14px; line-height: 1.65; white-space: pre-wrap; word-break: break-word; box-shadow: 0 3px 10px color-mix(in srgb, var(--brand-primary) 18%, transparent); }
.ai-message-row.is-assistant { align-items: flex-start; }
.ai-message-avatar { width: 30px; height: 30px; border-radius: 10px; flex: 0 0 30px; display: grid; place-items: center; background: var(--brand-soft); color: var(--brand-primary); font-size: 14px; margin-top: 2px; }
.ai-message-body { flex: 1; min-width: 0; background: var(--surface); border: 1px solid var(--border-light); border-radius: 4px 16px 16px 16px; padding: 12px 14px; display: flex; flex-direction: column; gap: 8px; }
.ai-message-meta { display: flex; gap: 10px; font-size: 11px; color: var(--text-tertiary); flex-wrap: wrap; }
.ai-history-tools { font-size: 12px; color: var(--text-secondary); }
.ai-history-tools summary { cursor: pointer; color: var(--brand-primary); padding: 2px 0; }
.ai-streaming-card { min-height: 48px; }
.ai-streaming-placeholder { display: flex; align-items: center; gap: 8px; color: var(--text-secondary); font-size: 13px; }
.ai-streaming-actions { display: flex; justify-content: flex-start; }
.ai-stop-btn { display: inline-flex; align-items: center; gap: 6px; border: 1px solid color-mix(in srgb, var(--danger, #e5484d) 45%, var(--border-light)); background: color-mix(in srgb, var(--danger, #e5484d) 8%, var(--surface)); color: var(--danger, #e5484d); border-radius: 9px; padding: 5px 10px; font: inherit; font-size: 12px; cursor: pointer; }
.ai-error-box { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; background: color-mix(in srgb, var(--danger, #e5484d) 9%, var(--surface)); border: 1px solid color-mix(in srgb, var(--danger, #e5484d) 35%, var(--border-light)); color: var(--danger, #e5484d); border-radius: 10px; padding: 9px 12px; font-size: 13px; }
.ai-cancelled-box { display: flex; align-items: center; gap: 8px; color: var(--text-secondary); font-size: 13px; }
.ai-mini-btn { display: inline-flex; align-items: center; gap: 5px; padding: 5px 9px; border-radius: 8px; border: 1px solid var(--border-light); background: var(--surface); color: var(--text-secondary); font: inherit; font-size: 12px; cursor: pointer; }
.ai-mini-btn:hover { color: var(--brand-primary); border-color: var(--brand-primary); }
.ai-chat-composer-wrap { padding: 10px 14px 12px; border-top: 1px solid var(--border-light); background: var(--surface); }
.ai-composer { display: flex; align-items: flex-end; gap: 8px; border: 1px solid var(--border-light); background: var(--background-secondary); border-radius: 16px; padding: 8px 8px 8px 12px; transition: border-color .15s; }
.ai-composer:focus-within { border-color: var(--brand-primary); box-shadow: 0 0 0 3px color-mix(in srgb, var(--brand-primary) 12%, transparent); }
.ai-composer-input { flex: 1; min-width: 0; border: 0; background: transparent; resize: none; outline: none; color: var(--text-primary); font: inherit; font-size: 14px; line-height: 1.6; max-height: 160px; min-height: 24px; padding: 2px 0; }
.ai-send-btn { width: 34px; height: 34px; border: 0; border-radius: 11px; background: var(--brand-primary); color: #fff; display: grid; place-items: center; cursor: pointer; font-size: 14px; flex: 0 0 34px; }
.ai-send-btn:disabled { opacity: .45; cursor: default; }
.ai-send-btn.is-stop { background: var(--danger, #e5484d); }
.ai-composer-hint { display: flex; justify-content: space-between; gap: 10px; flex-wrap: wrap; margin-top: 7px; font-size: 11px; color: var(--text-tertiary); line-height: 1.5; }
.ai-inline-check { display: inline-flex; align-items: center; gap: 4px; cursor: pointer; white-space: nowrap; }
.ai-sidebar-backdrop { display: none; }
@media (max-width: 760px) {
  .mobile-only { display: inline-flex; }
  .ai-conversation-sidebar { position: absolute; z-index: 20; inset: 0 auto 0 0; width: min(280px, 84%); transform: translateX(-105%); transition: transform .2s ease; box-shadow: 0 10px 30px rgba(0,0,0,.25); }
  .ai-conversation-sidebar.is-mobile-visible { transform: translateX(0); }
  .ai-sidebar-backdrop { display: block; position: absolute; inset: 0; z-index: 15; background: rgba(0,0,0,.28); }
  .ai-suggestion-grid { grid-template-columns: 1fr; }
  .ai-chat-messages { padding: 12px 10px 6px; }
  .ai-message-body { padding: 10px; }
  .ai-composer-hint > span:first-child { flex: 1 1 100%; }
}
</style>
