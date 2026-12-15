import { reactive } from 'vue';
import { invoke, isWebBuild } from './runtime';
import { isTauri } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { showToast } from '../utils/toast';
import { desktopNotify } from '../utils/desktopNotify';
import type {
  AiButton,
  AiCallRecord,
  AiConversation,
  AiEvent,
  AiFeedRecommendation,
  AiInterest,
  AiMessageRecord,
  AiNotification,
  AiReport,
  AiSettings,
  AiSettingsStatus,
  AiStartResult,
  AiTaskStreamState,
  AiToolCallRecord,
  AiTracker,
  AiTrackerRun,
  AiModelInfo,
  AiSecretStatus,
  KnowledgeDraft,
  KnowledgeItem,
  RetrievalOutcome,
} from '../types/ai';

/** AI 后端由 Tauri 原生进程提供；纯 Web 构建没有本地模型密钥与 SQLite 后端。 */
export const isAiBackendAvailable = !isWebBuild || isTauri();

function ensureAvailable() {
  if (!isAiBackendAvailable) {
    throw new Error('当前 Web 网页版未启用本地 AI 后端（需要桌面端或 Android 客户端）。请使用桌面/Android 客户端运行 Coolapk AI。');
  }
}

async function call<T>(command: string, args: Record<string, unknown> = {}): Promise<T> {
  ensureAvailable();
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw new Error(normalizeAiError(error));
  }
}

export function normalizeAiError(error: unknown): string {
  if (typeof error === 'string') return error;
  if (error instanceof Error) return error.message;
  if (error && typeof error === 'object' && 'message' in error) return String((error as any).message);
  return String(error ?? '未知错误');
}

function clean<T extends Record<string, unknown>>(obj: T): T {
  const out: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(obj)) {
    if (value !== undefined) out[key] = value;
  }
  return out as T;
}

export const AiApi = {
  // Settings & provider
  getSettings: () => call<AiSettingsStatus>('ai_get_settings'),
  saveSettings: (settings: AiSettings) => call<{ settings: AiSettings; secrets: AiSecretStatus; policy: string }>('ai_save_settings', { settings }),
  setSecret: (kind: 'provider' | 'embedding', value: string) => call<AiSecretStatus>('ai_set_secret', { kind, value }),
  getSecretStatus: () => call<AiSecretStatus>('ai_get_secret_status'),
  listModels: (force = false) => call<{ models: AiModelInfo[]; source: string; fetchedAt?: number | null; warning?: string }>('ai_list_models', { force }),
  testConnection: (testChat = true) => call<any>('ai_test_connection', { testChat }),
  testEmbedding: () => call<any>('ai_test_embedding'),
  getUsage: () => call<{ usage: any }>('ai_get_usage'),

  // Conversations
  listConversations: (query?: string, limit?: number) => call<{ conversations: AiConversation[] }>('ai_list_conversations', clean({ query, limit })),
  getConversation: (id: string) => call<{ conversation: AiConversation; messages: AiMessageRecord[]; toolCalls: AiToolCallRecord[] }>('ai_get_conversation', { id }),
  renameConversation: (id: string, title: string) => call<{ ok: boolean }>('ai_rename_conversation', { id, title }),
  deleteConversation: (id: string) => call<{ ok: boolean }>('ai_delete_conversation', { id }),
  exportConversationMarkdown: (id: string) => call<{ markdown: string; filename: string }>('ai_export_conversation_markdown', { id }),

  // Agent / tasks
  startChat: (payload: {
    prompt: string;
    conversationId?: string;
    model?: string;
    toolsEnabled?: boolean;
    context?: any;
    sendContext?: boolean;
    regenerate?: boolean;
  }) =>
    call<AiStartResult>(
      'ai_start_chat',
      clean({
        prompt: payload.prompt,
        conversationId: payload.conversationId,
        model: payload.model,
        toolsEnabled: payload.toolsEnabled,
        context: payload.context,
        sendContext: payload.sendContext,
        regenerate: payload.regenerate,
      }),
    ),
  startSmartSearch: (payload: {
    query: string;
    conversationId?: string;
    model?: string;
    filters?: Record<string, any>;
    allowedTools?: string[];
  }) =>
    call<AiStartResult>(
      'ai_start_smart_search',
      clean({
        query: payload.query,
        conversationId: payload.conversationId,
        model: payload.model,
        filters: payload.filters,
        allowedTools: payload.allowedTools,
      }),
    ),
  startFeedAnalysis: (payload: {
    buttonId: string;
    feedId: string;
    feed?: any;
    selectedText?: string;
    context?: any;
    model?: string;
    force?: boolean;
  }) =>
    call<AiStartResult>(
      'ai_start_feed_analysis',
      clean({
        buttonId: payload.buttonId,
        feedId: payload.feedId,
        feed: payload.feed,
        selectedText: payload.selectedText,
        context: payload.context,
        model: payload.model,
        force: payload.force,
      }),
    ),
  generateCreation: (payload: {
    input: string;
    mode: string;
    model?: string;
    versions?: number;
    context?: string;
    knowledgeEnabled?: boolean;
    conversationId?: string;
    buttonId?: string;
  }) =>
    call<AiStartResult>(
      'ai_generate_creation',
      clean({
        input: payload.input,
        mode: payload.mode,
        model: payload.model,
        versions: payload.versions,
        context: payload.context,
        knowledgeEnabled: payload.knowledgeEnabled,
        conversationId: payload.conversationId,
        buttonId: payload.buttonId,
      }),
    ),
  startProductResearch: (payload: { products: string[]; dimensions?: string[]; model?: string }) =>
    call<AiStartResult>(
      'ai_start_product_research',
      clean({ products: payload.products, dimensions: payload.dimensions, model: payload.model }),
    ),
  startKnowledgeQa: (payload: {
    question: string;
    conversationId?: string;
    model?: string;
    sourceType?: string;
    category?: string;
    tag?: string;
    fromMs?: number;
    toMs?: number;
  }) =>
    call<AiStartResult>(
      'ai_start_knowledge_qa',
      clean({
        question: payload.question,
        conversationId: payload.conversationId,
        model: payload.model,
        sourceType: payload.sourceType,
        category: payload.category,
        tag: payload.tag,
        fromMs: payload.fromMs,
        toMs: payload.toMs,
      }),
    ),
  startReportFollowup: (payload: { reportId: string; question: string; conversationId?: string; model?: string }) =>
    call<AiStartResult>(
      'ai_start_report_followup',
      clean({
        reportId: payload.reportId,
        question: payload.question,
        conversationId: payload.conversationId,
        model: payload.model,
      }),
    ),
  cancelTask: (taskId: string) => call<{ cancelled: boolean }>('ai_cancel_task', { taskId }),
  cancelAllTasks: () => call<{ cancelled: boolean }>('ai_cancel_all_tasks'),
  listTasks: (limit?: number) => call<{ tasks: any[]; activeTaskIds: string[] }>('ai_list_tasks', clean({ limit })),
  listToolCalls: (conversationId?: string, taskId?: string, limit?: number) =>
    call<{ toolCalls: AiToolCallRecord[] }>('ai_list_tool_calls', clean({ conversationId, taskId, limit })),
  getAnalysisCache: (cacheKey: string) => call<{ cached: any }>('ai_get_analysis_cache', { cacheKey }),

  // Custom buttons
  listButtons: (context?: string, includeDisabled = true) =>
    call<{ buttons: AiButton[] }>('ai_list_buttons', clean({ context, includeDisabled })),
  saveButton: (button: Partial<AiButton>) => call<{ button: AiButton }>('ai_save_button', { button }),
  deleteButton: (id: string) => call<{ ok: boolean }>('ai_delete_button', { id }),
  reorderButtons: (ids: string[]) => call<{ ok: boolean }>('ai_reorder_buttons', { ids }),
  exportButtons: () => call<{ version: number; exportedAt: string; buttons: AiButton[] }>('ai_export_buttons'),
  importButtons: (config: any, replace = false) => call<{ imported: number; buttons: AiButton[] }>('ai_import_buttons', clean({ config, replace })),

  // Knowledge & RAG
  saveKnowledge: (draft: KnowledgeDraft) =>
    call<{ item: KnowledgeItem; embeddingWarning?: string | null }>('ai_knowledge_save', { draft }),
  listKnowledge: (params: {
    query?: string;
    sourceType?: string;
    category?: string;
    tag?: string;
    fromMs?: number;
    toMs?: number;
    limit?: number;
    offset?: number;
  } = {}) => call<{ items: KnowledgeItem[]; total: number; categories: Array<{ category: string; count: number }> }>('ai_knowledge_list', clean(params)),
  getKnowledge: (id: string) => call<{ item: KnowledgeItem; chunks: any[] }>('ai_knowledge_get', { id }),
  updateKnowledge: (id: string, patch: Partial<KnowledgeDraft> & { analysis?: string }) =>
    call<{ item: KnowledgeItem }>('ai_knowledge_update', { id, patch }),
  deleteKnowledge: (id: string) => call<{ ok: boolean }>('ai_knowledge_delete', { id }),
  knowledgeCategories: () => call<{ categories: Array<{ category: string; count: number }> }>('ai_knowledge_categories'),
  renameCategory: (from: string, to: string) => call<{ ok: boolean }>('ai_knowledge_rename_category', { from, to }),
  deleteCategory: (category: string) => call<{ ok: boolean }>('ai_knowledge_delete_category', { category }),
  importFavorites: (maxPages = 2) => call<{ imported: number; skipped: number; errors: string[] }>('ai_knowledge_import_favorites', { maxPages }),
  importMarkdown: (files: Array<{ name: string; content: string }>) =>
    call<{ imported: number; ids: string[]; errors: string[] }>('ai_knowledge_import_markdown', { files }),
  reindexAll: () => call<any>('ai_knowledge_reindex_all'),
  buildEmbeddings: () => call<any>('ai_knowledge_build_embeddings'),
  clearEmbeddings: () => call<{ cleared: number; stats: any }>('ai_knowledge_clear_embeddings'),
  embeddingStatus: () => call<any>('ai_knowledge_embedding_status'),
  searchKnowledge: (params: {
    query: string;
    sourceType?: string;
    category?: string;
    tag?: string;
    fromMs?: number;
    toMs?: number;
    limit?: number;
  }) => call<RetrievalOutcome>('ai_knowledge_search', clean(params)),
  obsidianExport: (itemIds?: string[], force = false, downloadImages = false) =>
    call<any>('ai_obsidian_export', clean({ itemIds, force, downloadImages })),
  obsidianExportMarkdown: (id: string) => call<{ markdown: string; filename: string }>('ai_obsidian_export_markdown', { id }),

  // Reports
  saveReport: (report: Partial<AiReport>) => call<{ report: AiReport }>('ai_save_report', { report }),
  listReports: (limit?: number) => call<{ reports: AiReport[] }>('ai_list_reports', clean({ limit })),
  getReport: (id: string) => call<{ report: AiReport }>('ai_get_report', { id }),
  deleteReport: (id: string) => call<{ ok: boolean }>('ai_delete_report', { id }),
  exportReportMarkdown: (id: string) => call<{ markdown: string; filename: string }>('ai_export_report_markdown', { id }),

  // Trackers / scheduler / notifications
  listTrackers: (includeDisabled = true) => call<{ trackers: AiTracker[]; unreadNotifications: number }>('ai_list_trackers', { includeDisabled }),
  saveTracker: (tracker: Record<string, any>) => call<{ tracker: AiTracker }>('ai_save_tracker', { tracker }),
  deleteTracker: (id: string) => call<{ ok: boolean }>('ai_delete_tracker', { id }),
  toggleTracker: (id: string, enabled: boolean) => call<{ tracker: AiTracker }>('ai_toggle_tracker', { id, enabled }),
  runTrackerNow: (id: string) => call<any>('ai_run_tracker_now', { id }),
  schedulerTick: () => call<any>('ai_scheduler_tick'),
  schedulerStatus: () => call<any>('ai_scheduler_status'),
  listTrackerRuns: (trackerId?: string, limit?: number) => call<{ runs: AiTrackerRun[] }>('ai_list_tracker_runs', clean({ trackerId, limit })),
  listNotifications: (unreadOnly = false, limit = 100) =>
    call<{ notifications: AiNotification[]; unread: number }>('ai_list_notifications', { unreadOnly, limit }),
  unreadNotificationCount: () => call<{ unread: number }>('ai_unread_notification_count'),
  markNotificationRead: (id?: string) => call<{ ok: boolean; unread: number }>('ai_mark_notification_read', clean({ id })),
  deleteNotification: (id: string) => call<{ ok: boolean }>('ai_delete_notification', { id }),
  clearNotifications: () => call<{ ok: boolean }>('ai_clear_notifications'),

  // AI feed & interests
  getFeed: (category?: string, limit?: number) =>
    call<{ items: AiFeedRecommendation[]; interests: AiInterest[] }>('ai_get_feed', clean({ category, limit })),
  refreshFeed: () => call<{ items: AiFeedRecommendation[]; interests: AiInterest[] }>('ai_refresh_feed'),
  feedAction: (feedId: string, action: string, text?: string) =>
    call<{ ok: boolean }>('ai_feed_action', clean({ feedId, action, text })),
  listInterests: () => call<{ interests: AiInterest[] }>('ai_list_interests'),
  saveInterest: (value: string, kind = 'topic', weight = 1) =>
    call<{ interests: AiInterest[] }>('ai_save_interest', clean({ kind, value, weight })),
  deleteInterest: (id: string) => call<{ interests: AiInterest[] }>('ai_delete_interest', { id }),

  // Logs & cleanup
  getCallHistory: (limit?: number) =>
    call<{ history: AiCallRecord[]; errors: AiCallRecord[] }>('ai_get_call_history', clean({ limit })),
  clearCallHistory: () => call<{ ok: boolean }>('ai_clear_call_history'),
  clearHistory: () => call<{ ok: boolean }>('ai_clear_history'),
  clearKnowledge: () => call<{ ok: boolean }>('ai_clear_knowledge'),
  suggestTitle: (content: string) => call<{ title: string; source: string }>('ai_suggest_title', { content }),
};

// ---------- 任务事件中心（模块级单例，供所有 AI 页面共享） ----------

export const aiTaskStates = reactive<Record<string, AiTaskStreamState>>({});

function ensureTask(taskId: string, conversationId = '', kind = ''): AiTaskStreamState {
  if (!aiTaskStates[taskId]) {
    aiTaskStates[taskId] = {
      taskId,
      conversationId,
      kind,
      stage: 'starting',
      detail: '',
      content: '',
      reasoning: '',
      toolSteps: [],
      status: 'starting',
      error: '',
      sources: [],
      startedAt: Date.now(),
    };
  }
  return aiTaskStates[taskId];
}

export function registerAiTask(taskId: string, conversationId = '', kind = '') {
  const state = ensureTask(taskId, conversationId, kind);
  if (conversationId) state.conversationId = conversationId;
  if (kind) state.kind = kind;
  // 事件可能先于 invoke 返回到达；已结束的任务不要被重置为 running。
  if (state.status === 'starting') state.status = 'running';
  return state;
}

export function handleAiEvent(event: AiEvent) {
  if (!event?.taskId) return;
  const state = ensureTask(event.taskId, event.conversationId || '', '');
  if (event.conversationId) state.conversationId = event.conversationId;
  const data = event.data || {};
  switch (event.event) {
    case 'status':
      state.stage = String(data.stage || '');
      state.detail = String(data.detail || '');
      break;
    case 'delta':
      state.content += String(data.content || '');
      break;
    case 'reasoning_delta':
      state.reasoning += String(data.content || '');
      break;
    case 'turn_reset':
      // 工具调用前的过渡文本不属于最终回答，清空当前可见内容；工具步骤仍保留在时间线中。
      state.content = '';
      break;
    case 'reasoning_turn':
      break;
    case 'tool_start': {
      const callId = String(data.callId || `call_${state.toolSteps.length}`);
      state.toolSteps.push({
        callId,
        name: String(data.name || 'tool'),
        arguments: data.arguments,
        status: 'running',
        startedAt: Date.now(),
      });
      break;
    }
    case 'tool_result': {
      const callId = String(data.callId || '');
      const step = [...state.toolSteps].reverse().find((item) => item.callId === callId) || [...state.toolSteps].reverse().find((item) => item.status === 'running');
      if (step) {
        step.status = data.success === false || data.error ? 'error' : 'done';
        step.summary = String(data.summary || data.result?.summary || '');
        step.preview = typeof data.preview === 'string' ? data.preview : (data.result?.preview ? String(data.result.preview) : undefined);
        step.error = data.error ? String(data.error) : (data.result?.error ? String(data.result.error) : undefined);
        step.durationMs = Number(data.durationMs ?? data.result?.durationMs ?? 0);
        step.requiresConfirmation = Boolean(data.requiresConfirmation);
      } else {
        state.toolSteps.push({
          callId: callId || `call_${state.toolSteps.length}`,
          name: String(data.name || 'tool'),
          arguments: undefined,
          status: data.success === false || data.error ? 'error' : 'done',
          summary: String(data.summary || data.result?.summary || ''),
          error: data.error ? String(data.error) : undefined,
          durationMs: Number(data.durationMs ?? 0),
          startedAt: Date.now(),
        });
      }
      break;
    }
    case 'done': {
      state.status = 'done';
      state.content = String(data.content || state.content || '');
      if (data.reasoning) state.reasoning = String(data.reasoning);
      state.messageId = data.messageId ? String(data.messageId) : undefined;
      state.model = data.model ? String(data.model) : state.model;
      state.usage = data.usage;
      state.sources = Array.isArray(data.sources) ? data.sources : [];
      state.analysisMeta = data.analysisMeta || data.meta;
      state.extra = data;
      state.finishedAt = Date.now();
      state.stage = 'done';
      break;
    }
    case 'error': {
      state.status = 'error';
      state.error = String(data.message || '任务执行失败');
      state.finishedAt = Date.now();
      break;
    }
    case 'cancelled': {
      state.status = 'cancelled';
      state.error = String(data.message || '任务已取消');
      state.finishedAt = Date.now();
      break;
    }
    default:
      break;
  }
}

export async function cancelAiTask(taskId: string) {
  try {
    await AiApi.cancelTask(taskId);
  } catch (error) {
    showToast(normalizeAiError(error), 'error');
  }
}

let listeners: UnlistenFn[] = [];
let registered = false;
let unreadCount = 0;
const unreadListeners = new Set<(count: number) => void>();

export function getAiUnreadCount() {
  return unreadCount;
}

export function onAiUnreadChange(listener: (count: number) => void) {
  unreadListeners.add(listener);
  return () => unreadListeners.delete(listener);
}

function updateUnread(count: number) {
  unreadCount = Math.max(0, count);
  for (const listener of unreadListeners) listener(unreadCount);
}

export async function registerAiGlobalListeners() {
  if (registered || !isAiBackendAvailable) return;
  registered = true;
  try {
    listeners.push(
      await listen<AiEvent>('ai:event', (event) => {
        handleAiEvent(event.payload);
      }),
    );
    listeners.push(
      await listen<AiNotification>('ai:notification', async (event) => {
        const payload = event.payload;
        showToast(`${payload.title}${payload.body ? ` · ${payload.body.slice(0, 80)}` : ''}`, 'info', 6000);
        unreadCount += 1;
        updateUnread(unreadCount);
        try {
          await desktopNotify({ title: payload.title, body: payload.body, route: '/ai?tab=tracking' });
        } catch {
          // 系统通知失败不影响应用内通知中心
        }
      }),
    );
    listeners.push(
      await listen<{ count?: number }>('ai:notifications-changed', async () => {
        try {
          const result = await AiApi.unreadNotificationCount();
          updateUnread(Number(result.unread || 0));
          if (result.unread > 0) {
            const list = await AiApi.listNotifications(true, 30);
            for (const item of list.notifications) {
              if (!seenRealtimeNotifications.has(item.id)) {
                seenRealtimeNotifications.add(item.id);
              }
            }
          }
        } catch {
          // 未初始化时忽略
        }
      }),
    );
    try {
      const result = await AiApi.unreadNotificationCount();
      updateUnread(Number(result.unread || 0));
    } catch {
      // 忽略首次读取失败
    }
  } catch {
    registered = false;
  }
}

export function unregisterAiGlobalListeners() {
  for (const unlisten of listeners) {
    try { unlisten(); } catch { /* ignore */ }
  }
  listeners = [];
  registered = false;
}

const seenRealtimeNotifications = new Set<string>();

/** 将事件中心里的任务状态清出内存（不影响数据库持久化）。 */
export function clearAiTaskState(taskId: string) {
  delete aiTaskStates[taskId];
}
