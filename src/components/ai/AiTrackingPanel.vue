<template>
  <div class="ai-tracking-panel">
    <div class="tracking-topbar">
      <div class="tracking-tabs">
        <button type="button" :class="{ active: tab === 'trackers' }" @click="tab = 'trackers'"><i class="fas fa-satellite-dish"></i> 追踪任务</button>
        <button type="button" :class="{ active: tab === 'notifications' }" @click="switchTab('notifications')"><i class="fas fa-bell"></i> 通知中心 <span v-if="unreadCount > 0" class="unread-badge">{{ unreadCount > 99 ? '99+' : unreadCount }}</span></button>
        <button type="button" :class="{ active: tab === 'logs' }" @click="switchTab('logs')"><i class="fas fa-list-check"></i> 调度日志</button>
      </div>
      <div class="tracking-top-actions">
        <button type="button" class="ai-mini-btn" :disabled="ticking" @click="tickScheduler"><i class="fas fa-bolt" :class="{ 'fa-spin': ticking }"></i> 立即调度一次</button>
        <button type="button" class="ai-mini-btn" @click="refreshAll"><i class="fas fa-rotate" :class="{ 'fa-spin': loading }"></i> 刷新</button>
      </div>
    </div>

    <div v-if="schedulerStatus" class="scheduler-status-bar">
      <span><i class="fas fa-tower-broadcast"></i> 已启用 {{ schedulerStatus.trackersEnabled }} / {{ schedulerStatus.trackersTotal }} 个追踪</span>
      <span v-if="schedulerStatus.nextRunAt"><i class="far fa-clock"></i> 下次执行：{{ formatAiTime(schedulerStatus.nextRunAt) }}</span>
      <span v-if="schedulerStatus.pausedCaptcha > 0" class="is-warning"><i class="fas fa-circle-pause"></i> {{ schedulerStatus.pausedCaptcha }} 个因验证码暂停</span>
      <span v-if="schedulerStatus.quietNow" class="is-muted"><i class="fas fa-moon"></i> 当前处于勿扰时段</span>
      <span class="platform-note">{{ schedulerStatus.platformNote }}</span>
      <router-link to="/settings/ai" class="ai-link-btn">通知与调度设置</router-link>
    </div>

    <div class="tracking-body custom-scrollbar">
      <template v-if="tab === 'trackers'">
        <div class="tracker-form card-block">
          <div class="form-head">
            <strong><i class="fas fa-plus-circle"></i> {{ editingId ? '编辑追踪任务' : '新增追踪任务' }}</strong>
            <button v-if="editingId" type="button" class="ai-mini-btn" @click="resetForm">取消编辑</button>
          </div>
          <div class="form-grid">
            <label>追踪类型
              <select v-model="form.trackerType" class="ai-select" @change="onTypeChange">
                <option value="topic">话题（如 Android / Linux / AI）</option>
                <option value="user">酷安用户（UID 或用户名）</option>
                <option value="product">数码产品（名称或产品 ID）</option>
                <option value="keyword">关键词监控</option>
              </select>
            </label>
            <label>{{ form.trackerType === 'user' ? '用户 UID / 用户名' : form.trackerType === 'product' ? '产品名称 / 产品 ID' : form.trackerType === 'topic' ? '话题名称' : '主关键词 / 查询' }}
              <input v-model="form.target" class="ai-text-input" :placeholder="form.trackerType === 'topic' ? '例如：Android' : form.trackerType === 'user' ? '例如：123456 或 用户名' : form.trackerType === 'product' ? '例如：小米 15' : '例如：小米 发热'" />
            </label>
            <label>显示名称（可选）
              <input v-model="form.label" class="ai-text-input" placeholder="默认使用追踪目标" />
            </label>
            <label>检查间隔（分钟）
              <input v-model.number="form.intervalMinutes" class="ai-text-input" type="number" min="5" max="10080" />
            </label>
            <label>通知级别
              <select v-model="form.notifyLevel" class="ai-select"><option value="info">全部新内容</option><option value="important">仅重要内容</option></select>
            </label>
            <label class="check-label"><input v-model="form.notifyEnabled" type="checkbox" /> 开启通知</label>
          </div>
          <div v-if="form.trackerType === 'keyword'" class="keyword-filters">
            <label>必须包含关键词（逗号分隔）<input v-model="form.keywordsText" class="ai-text-input" placeholder="多个词需同时出现" /></label>
            <label>任一关键词（逗号分隔）<input v-model="form.anyKeywordsText" class="ai-text-input" placeholder="满足任意一个即可" /></label>
            <label>排除关键词（逗号分隔）<input v-model="form.excludeKeywordsText" class="ai-text-input" placeholder="命中则忽略" /></label>
            <label>最低点赞数<input v-model.number="form.minLikes" class="ai-text-input" type="number" min="0" /></label>
          </div>
          <div class="form-actions">
            <button type="button" class="ai-primary-btn" :disabled="!form.target.trim() || savingTracker" @click="saveTracker"><i v-if="savingTracker" class="fas fa-spinner fa-spin"></i><i v-else class="fas fa-floppy-disk"></i> {{ editingId ? '保存修改' : '添加追踪' }}</button>
            <span class="ai-muted">追踪结果会自动去重并保留上次检查时间；遇到酷安验证码会暂停追踪并提示，不会绕过或自动重试。</span>
          </div>
        </div>

        <div v-if="loading && !trackers.length" class="ai-loading-state"><i class="fas fa-spinner fa-spin"></i> 加载追踪任务…</div>
        <div v-else-if="!trackers.length" class="ai-empty-state">
          <i class="fas fa-satellite-dish"></i>
          <p>还没有追踪任务。可以追蹤感兴趣的酷安用户、话题、数码产品或关键词，应用运行期间会在后台定时检查新内容并生成摘要与通知。</p>
        </div>
        <div v-else class="tracker-grid">
          <article v-for="tracker in trackers" :key="tracker.id" class="tracker-card" :class="{ 'is-disabled': !tracker.enabled, 'is-paused': tracker.lastStatus === 'paused_captcha' }">
            <div class="tracker-head">
              <span class="tracker-type-icon"><i :class="typeIcon(tracker.trackerType)"></i></span>
              <div class="tracker-title-wrap">
                <strong>{{ tracker.label }}</strong>
                <span class="tracker-target">{{ typeLabel(tracker.trackerType) }} · {{ tracker.extra?.productTitle || tracker.extra?.username || tracker.target }}</span>
              </div>
              <span class="tracker-status-badge" :class="statusClass(tracker)">{{ statusLabel(tracker) }}</span>
            </div>
            <div class="tracker-meta-grid">
              <span>间隔：{{ tracker.intervalMinutes }} 分钟</span>
              <span>上次检查：{{ formatAiTime(tracker.lastCheckedAt) || '尚未执行' }}</span>
              <span>下次执行：{{ tracker.enabled ? (formatAiTime(tracker.nextRunAt) || '等待调度') : '已暂停' }}</span>
              <span>通知：{{ tracker.notifyEnabled ? (tracker.notifyLevel === 'important' ? '仅重要' : '开启') : '关闭' }}</span>
            </div>
            <div v-if="tracker.filters && Object.keys(tracker.filters).length" class="tracker-filters">
              <span v-if="tracker.filters.keywords?.length">包含：{{ tracker.filters.keywords.join('、') }}</span>
              <span v-if="tracker.filters.anyKeywords?.length">任一：{{ tracker.filters.anyKeywords.join('、') }}</span>
              <span v-if="tracker.filters.excludeKeywords?.length">排除：{{ tracker.filters.excludeKeywords.join('、') }}</span>
              <span v-if="tracker.filters.minLikes > 0">最低赞：{{ tracker.filters.minLikes }}</span>
            </div>
            <p v-if="tracker.lastError" class="tracker-error"><i class="fas fa-circle-exclamation"></i> {{ tracker.lastError }}</p>
            <div v-if="tracker.recentSeen?.length" class="tracker-seen">
              <div class="seen-title">最近新发现（{{ tracker.recentSeen.length }}）</div>
              <div v-for="seen in tracker.recentSeen.slice(0, 3)" :key="seen.feedId" class="seen-item">
                <a href="#" @click.prevent="openFeed(seen.feedId)">{{ seen.summary || `动态 ${seen.feedId}` }}</a>
                <span v-if="seen.worthReading" class="worth-badge">值得读</span>
              </div>
            </div>
            <div class="tracker-actions">
              <button type="button" class="ai-mini-btn" :disabled="runningId === tracker.id" @click="runNow(tracker)"><i class="fas fa-play" :class="{ 'fa-spin': runningId === tracker.id }"></i> 立即检查</button>
              <button type="button" class="ai-mini-btn" @click="toggleTracker(tracker)"><i :class="tracker.enabled ? 'fas fa-pause' : 'fas fa-play'"></i> {{ tracker.enabled ? '暂停' : '恢复' }}</button>
              <button type="button" class="ai-mini-btn" @click="editTracker(tracker)"><i class="fas fa-pen"></i> 编辑</button>
              <button type="button" class="ai-mini-btn" @click="showLogs(tracker.id)"><i class="fas fa-list"></i> 日志</button>
              <button type="button" class="ai-mini-btn danger" @click="deleteTracker(tracker)"><i class="fas fa-trash"></i> 删除</button>
            </div>
          </article>
        </div>
      </template>

      <template v-else-if="tab === 'notifications'">
        <div class="notifications-toolbar">
          <label class="check-label"><input v-model="unreadOnly" type="checkbox" @change="loadNotifications" /> 仅看未读</label>
          <span class="ai-muted">共 {{ notifications.length }} 条通知 · 未读 {{ unreadCount }} 条</span>
          <button type="button" class="ai-mini-btn" :disabled="!unreadCount" @click="markAllRead"><i class="fas fa-check-double"></i> 全部标为已读</button>
          <button type="button" class="ai-mini-btn danger" :disabled="!notifications.length" @click="clearAllNotifications"><i class="fas fa-trash"></i> 清空通知</button>
        </div>
        <div v-if="!notifications.length" class="ai-empty-state"><i class="fas fa-bell-slash"></i><p>暂无通知。追踪任务发现新动态、重要内容或每日摘要时会出现在这里。</p></div>
        <div v-else class="notification-list">
          <article v-for="n in notifications" :key="n.id" class="notification-item" :class="{ 'is-unread': !n.read, 'is-important': n.level === 'important' }">
            <div class="notification-icon"><i :class="notificationIcon(n.notificationType)"></i></div>
            <div class="notification-main">
              <div class="notification-title-row">
                <strong>{{ n.title }}</strong>
                <span v-if="n.level === 'important'" class="important-badge">重要</span>
                <span class="notification-time">{{ formatAiTime(n.createdAt) }}</span>
              </div>
              <p class="notification-body">{{ n.body }}</p>
              <div class="notification-actions">
                <button v-if="n.feedId" type="button" class="ai-mini-btn" @click="openFeed(n.feedId!)"><i class="fas fa-arrow-up-right-from-square"></i> 查看动态</button>
                <button v-if="!n.read" type="button" class="ai-mini-btn" @click="markRead(n)"><i class="fas fa-check"></i> 标为已读</button>
                <button type="button" class="ai-mini-btn danger" @click="deleteNotification(n)"><i class="fas fa-trash"></i> 删除</button>
              </div>
            </div>
          </article>
        </div>
      </template>

      <template v-else>
        <div class="logs-toolbar">
          <label>筛选追踪任务
            <select v-model="logTrackerId" class="ai-select" @change="loadRuns">
              <option value="">全部追踪任务</option>
              <option v-for="t in trackers" :key="t.id" :value="t.id">{{ t.label }}</option>
            </select>
          </label>
          <button type="button" class="ai-mini-btn" @click="loadRuns"><i class="fas fa-rotate"></i> 刷新日志</button>
        </div>
        <div v-if="!runs.length" class="ai-empty-state"><i class="fas fa-list-check"></i><p>暂无调度执行记录。</p></div>
        <div v-else class="runs-table-wrap">
          <table class="runs-table">
            <thead><tr><th>开始时间</th><th>追踪任务</th><th>状态</th><th>结果</th><th>发现/新增</th></tr></thead>
            <tbody>
              <tr v-for="run in runs" :key="run.id">
                <td>{{ formatAiTime(run.startedAt) }}</td>
                <td>{{ trackerLabel(run.trackerId) }}</td>
                <td><span class="run-status" :class="`is-${run.status}`">{{ runStatusLabel(run.status) }}</span></td>
                <td class="run-message">{{ run.message }}</td>
                <td>{{ run.itemsFound }} / {{ run.newItems }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </template>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import { AiApi, isAiBackendAvailable, normalizeAiError, onAiUnreadChange } from '../../api/ai';
import type { AiNotification, AiTracker, AiTrackerRun } from '../../types/ai';
import { requestConfirmation } from '../../utils/confirm';
import { showToast } from '../../utils/toast';
import { formatAiTime } from '../../utils/aiExport';

defineOptions({ name: 'AiTrackingPanel' });

const route = useRoute();
const router = useRouter();
const tab = ref<'trackers' | 'notifications' | 'logs'>('trackers');
const loading = ref(false);
const ticking = ref(false);
const trackers = ref<AiTracker[]>([]);
const schedulerStatus = ref<any>(null);
const notifications = ref<AiNotification[]>([]);
const unreadOnly = ref(false);
const unreadCount = ref(0);
const runs = ref<AiTrackerRun[]>([]);
const logTrackerId = ref('');
const runningId = ref('');
const editingId = ref('');
const savingTracker = ref(false);
const form = reactive({
  trackerType: 'topic',
  target: '',
  label: '',
  intervalMinutes: 60,
  notifyEnabled: true,
  notifyLevel: 'info',
  keywordsText: '',
  anyKeywordsText: '',
  excludeKeywordsText: '',
  minLikes: 0,
});
let stopUnread: (() => void) | null = null;

const trackerMap = computed(() => Object.fromEntries(trackers.value.map((t) => [t.id, t])));

function typeIcon(type: string): string {
  return ({ topic: 'fas fa-hashtag', user: 'fas fa-user', product: 'fas fa-mobile-screen-button', keyword: 'fas fa-key' } as Record<string, string>)[type] || 'fas fa-satellite-dish';
}
function typeLabel(type: string): string {
  return ({ topic: '话题', user: '用户', product: '产品', keyword: '关键词' } as Record<string, string>)[type] || type;
}
function statusLabel(tracker: AiTracker): string {
  if (!tracker.enabled) return '已暂停';
  if (tracker.lastStatus === 'paused_captcha') return '需验证码';
  if (tracker.lastStatus === 'error') return '上次失败';
  if (tracker.lastStatus === 'ok') return '正常';
  return '待运行';
}
function statusClass(tracker: AiTracker): string {
  if (!tracker.enabled) return 'is-disabled';
  if (tracker.lastStatus === 'paused_captcha' || tracker.lastStatus === 'error') return 'is-warning';
  if (tracker.lastStatus === 'ok') return 'is-ok';
  return 'is-idle';
}
function trackerLabel(id: string): string {
  return trackerMap.value[id]?.label || id;
}
function notificationIcon(type: string): string {
  return ({ tracker_item: 'fas fa-satellite-dish', daily_digest: 'fas fa-calendar-day', captcha: 'fas fa-shield-halved' } as Record<string, string>)[type] || 'fas fa-bell';
}
function runStatusLabel(status: string): string {
  return ({ ok: '成功', error: '失败', running: '执行中', paused_captcha: '验证码暂停' } as Record<string, string>)[status] || status;
}

function onTypeChange() {
  form.label = '';
}

function resetForm() {
  editingId.value = '';
  Object.assign(form, { trackerType: 'topic', target: '', label: '', intervalMinutes: 60, notifyEnabled: true, notifyLevel: 'info', keywordsText: '', anyKeywordsText: '', excludeKeywordsText: '', minLikes: 0 });
}

function editTracker(tracker: AiTracker) {
  editingId.value = tracker.id;
  const f = tracker.filters || {};
  Object.assign(form, {
    trackerType: tracker.trackerType,
    target: tracker.trackerType === 'product' && tracker.extra?.productTitle ? tracker.extra.productTitle : tracker.target,
    label: tracker.label,
    intervalMinutes: tracker.intervalMinutes,
    notifyEnabled: tracker.notifyEnabled,
    notifyLevel: tracker.notifyLevel || 'info',
    keywordsText: Array.isArray(f.keywords) ? f.keywords.join(', ') : '',
    anyKeywordsText: Array.isArray(f.anyKeywords) ? f.anyKeywords.join(', ') : '',
    excludeKeywordsText: Array.isArray(f.excludeKeywords) ? f.excludeKeywords.join(', ') : '',
    minLikes: Number(f.minLikes || 0),
  });
  window.scrollTo({ top: 0, behavior: 'smooth' });
}

function splitList(text: string): string[] {
  return text.split(/[,，\n]/).map((s) => s.trim()).filter(Boolean);
}

async function refreshAll() {
  if (!isAiBackendAvailable) return;
  loading.value = true;
  try {
    const [trackerRes, statusRes, notifRes] = await Promise.all([
      AiApi.listTrackers(true),
      AiApi.schedulerStatus(),
      AiApi.listNotifications(unreadOnly.value, 100),
    ]);
    trackers.value = trackerRes.trackers || [];
    unreadCount.value = Number(trackerRes.unreadNotifications || notifRes.unread || 0);
    schedulerStatus.value = statusRes;
    notifications.value = notifRes.notifications || [];
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  } finally {
    loading.value = false;
  }
}

async function loadNotifications() {
  if (!isAiBackendAvailable) return;
  try {
    const res = await AiApi.listNotifications(unreadOnly.value, 100);
    notifications.value = res.notifications || [];
    unreadCount.value = Number(res.unread || 0);
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function loadRuns() {
  if (!isAiBackendAvailable) return;
  try {
    const res = await AiApi.listTrackerRuns(logTrackerId.value || undefined, 100);
    runs.value = res.runs || [];
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function switchTab(next: 'trackers' | 'notifications' | 'logs') {
  tab.value = next;
  if (next === 'notifications') await loadNotifications();
  if (next === 'logs') await loadRuns();
}

async function saveTracker() {
  if (!form.target.trim() || savingTracker.value) return;
  savingTracker.value = true;
  try {
    const filters: Record<string, any> = {};
    if (form.trackerType === 'keyword') {
      const keywords = splitList(form.keywordsText);
      const anyKeywords = splitList(form.anyKeywordsText);
      const excludeKeywords = splitList(form.excludeKeywordsText);
      if (keywords.length) filters.keywords = keywords;
      if (anyKeywords.length) filters.anyKeywords = anyKeywords;
      if (excludeKeywords.length) filters.excludeKeywords = excludeKeywords;
      if (form.minLikes > 0) filters.minLikes = form.minLikes;
    }
    const payload: Record<string, any> = {
      id: editingId.value || undefined,
      trackerType: form.trackerType,
      target: form.target.trim(),
      label: form.label.trim() || undefined,
      intervalMinutes: form.intervalMinutes,
      notifyEnabled: form.notifyEnabled,
      notifyLevel: form.notifyLevel,
      enabled: true,
      filters,
    };
    const res = await AiApi.saveTracker(payload);
    showToast(editingId.value ? '追踪任务已更新' : `已添加追踪：${res.tracker.label}`, 'success');
    resetForm();
    await refreshAll();
  } catch (err) {
    showToast(normalizeAiError(err), 'error', 6000);
  } finally {
    savingTracker.value = false;
  }
}

async function toggleTracker(tracker: AiTracker) {
  try {
    await AiApi.toggleTracker(tracker.id, !tracker.enabled);
    tracker.enabled = !tracker.enabled;
    await refreshAll();
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function deleteTracker(tracker: AiTracker) {
  const ok = await requestConfirmation({ title: '删除追踪任务', message: `确定删除追踪“${tracker.label}”吗？其历史记录与已处理动态去重表也会删除。`, confirmText: '删除', danger: true });
  if (!ok) return;
  try {
    await AiApi.deleteTracker(tracker.id);
    showToast('追踪任务已删除', 'success');
    await refreshAll();
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function runNow(tracker: AiTracker) {
  if (runningId.value) return;
  runningId.value = tracker.id;
  try {
    const res = await AiApi.runTrackerNow(tracker.id);
    showToast(res.status === 'ok' ? `检查完成：读取 ${res.itemsFound} 条，新增 ${res.newItems} 条` : res.message, res.status === 'ok' ? 'success' : 'info', 5000);
    await refreshAll();
    if (res.notifications) await loadNotifications();
  } catch (err) {
    showToast(normalizeAiError(err), 'error', 6000);
  } finally {
    runningId.value = '';
  }
}

async function tickScheduler() {
  ticking.value = true;
  try {
    const res = await AiApi.schedulerTick();
    showToast(`调度完成：处理 ${res.processed || 0} 个到期任务`, 'success');
    await refreshAll();
  } catch (err) {
    showToast(normalizeAiError(err), 'error', 6000);
  } finally {
    ticking.value = false;
  }
}

async function markRead(n: AiNotification) {
  try {
    const res = await AiApi.markNotificationRead(n.id);
    n.read = true;
    unreadCount.value = Number(res.unread || 0);
    if (unreadOnly.value) notifications.value = notifications.value.filter((item) => item.id !== n.id);
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function markAllRead() {
  try {
    const res = await AiApi.markNotificationRead();
    unreadCount.value = Number(res.unread || 0);
    if (unreadOnly.value) notifications.value = [];
    else notifications.value.forEach((n) => { n.read = true; });
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function deleteNotification(n: AiNotification) {
  try {
    await AiApi.deleteNotification(n.id);
    notifications.value = notifications.value.filter((item) => item.id !== n.id);
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function clearAllNotifications() {
  const ok = await requestConfirmation({ title: '清空通知', message: '确定清空所有 AI 通知吗？此操作不影响追踪任务和已处理动态记录。', confirmText: '清空', danger: true });
  if (!ok) return;
  try {
    await AiApi.clearNotifications();
    notifications.value = [];
    unreadCount.value = 0;
    showToast('通知已清空', 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

function openFeed(feedId: string) {
  void router.push(`/feed/${feedId}`);
}

function showLogs(trackerId: string) {
  logTrackerId.value = trackerId;
  void switchTab('logs');
}

watch(
  () => route.query.tab,
  (tabQuery) => {
    if (tabQuery === 'notifications') void switchTab('notifications');
    else if (tabQuery === 'logs') void switchTab('logs');
  },
);

onMounted(async () => {
  stopUnread = onAiUnreadChange((count) => { unreadCount.value = count; });
  await refreshAll();
  await loadRuns();
});
</script>

<style scoped>
.ai-tracking-panel { height: 100%; min-height: 0; display: flex; flex-direction: column; background: var(--background-secondary); border: 1px solid var(--border-light); border-radius: 14px; overflow: hidden; }
.tracking-topbar { display: flex; align-items: center; justify-content: space-between; gap: 10px; flex-wrap: wrap; padding: 10px 14px; background: var(--surface); border-bottom: 1px solid var(--border-light); }
.tracking-tabs { display: inline-flex; gap: 4px; background: var(--surface-hover); padding: 3px; border-radius: 10px; }
.tracking-tabs button { border: 0; background: transparent; color: var(--text-secondary); border-radius: 8px; padding: 6px 11px; font: inherit; font-size: 13px; cursor: pointer; display: inline-flex; align-items: center; gap: 5px; white-space: nowrap; }
.tracking-tabs button.active { background: var(--surface); color: var(--brand-primary); font-weight: 600; box-shadow: 0 1px 4px rgba(0,0,0,.08); }
.unread-badge { min-width: 16px; height: 16px; padding: 0 4px; border-radius: 999px; background: var(--brand-primary); color: #fff; font-size: 10px; display: inline-grid; place-items: center; }
.tracking-top-actions { display: flex; gap: 6px; flex-wrap: wrap; }
.scheduler-status-bar { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; padding: 8px 14px; background: var(--surface); border-bottom: 1px solid var(--border-light); font-size: 12px; color: var(--text-secondary); }
.scheduler-status-bar .is-warning { color: #b45309; }
.scheduler-status-bar .is-muted { color: var(--text-tertiary); }
.platform-note { color: var(--text-tertiary); font-size: 11px; flex: 1 1 280px; line-height: 1.5; }
.tracking-body { flex: 1; min-height: 0; overflow-y: auto; padding: 14px; display: flex; flex-direction: column; gap: 12px; }
.card-block { background: var(--surface); border: 1px solid var(--border-light); border-radius: 13px; padding: 12px; display: flex; flex-direction: column; gap: 10px; }
.form-head { display: flex; align-items: center; justify-content: space-between; font-size: 13px; color: var(--text-primary); }
.form-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr)); gap: 9px; }
.form-grid label, .keyword-filters label, .logs-toolbar label { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--text-secondary); }
.check-label { display: inline-flex !important; flex-direction: row !important; align-items: center; gap: 5px; font-size: 12px; color: var(--text-secondary); cursor: pointer; align-self: end; padding-bottom: 6px; }
.keyword-filters { display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr)); gap: 9px; border-top: 1px dashed var(--border-light); padding-top: 9px; }
.form-actions { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.ai-text-input, .ai-select { border: 1px solid var(--border-light); border-radius: 8px; background: var(--background-secondary); color: var(--text-primary); font: inherit; font-size: 12.5px; padding: 7px 9px; outline: none; min-width: 0; box-sizing: border-box; }
.ai-text-input:focus, .ai-select:focus { border-color: var(--brand-primary); }
.ai-primary-btn { display: inline-flex; align-items: center; justify-content: center; gap: 6px; border: 0; border-radius: 10px; padding: 8px 14px; background: var(--brand-primary); color: #fff; font: inherit; font-size: 12.5px; font-weight: 600; cursor: pointer; }
.ai-primary-btn:disabled { opacity: .5; cursor: default; }
.ai-mini-btn { display: inline-flex; align-items: center; gap: 5px; padding: 5px 9px; border-radius: 8px; border: 1px solid var(--border-light); background: var(--surface); color: var(--text-secondary); font: inherit; font-size: 12px; cursor: pointer; white-space: nowrap; }
.ai-mini-btn:hover:not(:disabled) { color: var(--brand-primary); border-color: var(--brand-primary); }
.ai-mini-btn:disabled { opacity: .5; cursor: default; }
.ai-mini-btn.danger { color: var(--danger, #e5484d); }
.ai-muted { color: var(--text-tertiary); font-size: 12px; }
.ai-link-btn { color: var(--brand-primary); font-size: 12px; text-decoration: underline; white-space: nowrap; }
.ai-loading-state { display: flex; align-items: center; justify-content: center; gap: 8px; color: var(--text-secondary); font-size: 13px; padding: 20px; }
.ai-empty-state { display: flex; flex-direction: column; align-items: center; gap: 10px; padding: 44px 20px; text-align: center; color: var(--text-tertiary); font-size: 13px; line-height: 1.7; }
.ai-empty-state > i { font-size: 30px; opacity: .5; }
.ai-empty-state p { max-width: 560px; margin: 0; }
.tracker-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(330px, 1fr)); gap: 10px; }
.tracker-card { background: var(--surface); border: 1px solid var(--border-light); border-radius: 13px; padding: 12px; display: flex; flex-direction: column; gap: 8px; }
.tracker-card.is-disabled { opacity: .72; }
.tracker-card.is-paused { border-color: color-mix(in srgb, #f59e0b 45%, var(--border-light)); }
.tracker-head { display: flex; align-items: center; gap: 8px; }
.tracker-type-icon { width: 32px; height: 32px; border-radius: 10px; display: grid; place-items: center; background: var(--brand-soft); color: var(--brand-primary); flex: 0 0 32px; }
.tracker-title-wrap { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 1px; }
.tracker-title-wrap strong { font-size: 13.5px; color: var(--text-primary); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.tracker-target { font-size: 11px; color: var(--text-tertiary); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.tracker-status-badge { font-size: 11px; padding: 2px 8px; border-radius: 999px; white-space: nowrap; }
.tracker-status-badge.is-ok { background: color-mix(in srgb, #10b981 15%, transparent); color: #047857; }
.tracker-status-badge.is-warning { background: color-mix(in srgb, #f59e0b 16%, transparent); color: #b45309; }
.tracker-status-badge.is-idle { background: var(--surface-hover); color: var(--text-secondary); }
.tracker-status-badge.is-disabled { background: var(--surface-hover); color: var(--text-tertiary); }
.tracker-meta-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 4px 10px; font-size: 11.5px; color: var(--text-secondary); }
.tracker-filters { display: flex; gap: 6px; flex-wrap: wrap; font-size: 11px; color: var(--text-tertiary); }
.tracker-filters span { background: var(--surface-hover); padding: 2px 6px; border-radius: 6px; }
.tracker-error { margin: 0; padding: 7px 9px; border-radius: 8px; background: color-mix(in srgb, #f59e0b 12%, var(--surface)); color: #92400e; font-size: 11.5px; line-height: 1.5; }
.tracker-seen { border-top: 1px dashed var(--border-light); padding-top: 7px; display: flex; flex-direction: column; gap: 4px; font-size: 12px; }
.seen-title { color: var(--text-tertiary); font-size: 11px; }
.seen-item { display: flex; align-items: center; gap: 6px; }
.seen-item a { color: var(--text-secondary); text-decoration: none; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; flex: 1; }
.seen-item a:hover { color: var(--brand-primary); text-decoration: underline; }
.worth-badge { font-size: 10px; padding: 1px 6px; border-radius: 999px; background: var(--brand-soft); color: var(--brand-primary); white-space: nowrap; }
.tracker-actions { display: flex; gap: 5px; flex-wrap: wrap; border-top: 1px dashed var(--border-light); padding-top: 8px; }
.notifications-toolbar { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; font-size: 12px; }
.notification-list { display: flex; flex-direction: column; gap: 8px; }
.notification-item { display: flex; gap: 10px; background: var(--surface); border: 1px solid var(--border-light); border-radius: 12px; padding: 11px 12px; }
.notification-item.is-unread { border-color: color-mix(in srgb, var(--brand-primary) 35%, var(--border-light)); }
.notification-item.is-important .notification-icon { color: #b45309; background: color-mix(in srgb, #f59e0b 14%, transparent); }
.notification-icon { width: 32px; height: 32px; border-radius: 10px; flex: 0 0 32px; display: grid; place-items: center; background: var(--surface-hover); color: var(--text-secondary); }
.notification-main { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 5px; }
.notification-title-row { display: flex; align-items: center; gap: 7px; flex-wrap: wrap; font-size: 13px; color: var(--text-primary); }
.important-badge { font-size: 10px; padding: 1px 6px; border-radius: 999px; background: color-mix(in srgb, #f59e0b 18%, transparent); color: #b45309; }
.notification-time { margin-left: auto; font-size: 11px; color: var(--text-tertiary); }
.notification-body { margin: 0; font-size: 12.5px; color: var(--text-secondary); line-height: 1.6; white-space: pre-wrap; word-break: break-word; }
.notification-actions { display: flex; gap: 6px; flex-wrap: wrap; }
.logs-toolbar { display: flex; align-items: flex-end; gap: 10px; flex-wrap: wrap; }
.runs-table-wrap { overflow-x: auto; border: 1px solid var(--border-light); border-radius: 12px; background: var(--surface); }
.runs-table { width: 100%; border-collapse: collapse; font-size: 12px; }
.runs-table th, .runs-table td { padding: 8px 10px; border-bottom: 1px solid var(--border-light); text-align: left; vertical-align: top; }
.runs-table th { background: var(--surface-hover); color: var(--text-secondary); font-weight: 600; white-space: nowrap; }
.runs-table td { color: var(--text-secondary); }
.run-message { max-width: 420px; word-break: break-word; }
.run-status { padding: 2px 7px; border-radius: 999px; font-size: 11px; background: var(--surface-hover); }
.run-status.is-ok { color: #047857; background: color-mix(in srgb, #10b981 14%, transparent); }
.run-status.is-error, .run-status.is-paused_captcha { color: #b45309; background: color-mix(in srgb, #f59e0b 14%, transparent); }
@media (max-width: 760px) {
  .tracking-body { padding: 10px; }
  .tracker-grid { grid-template-columns: 1fr; }
  .tracking-topbar { padding: 8px 10px; }
  .scheduler-status-bar { padding: 7px 10px; }
}
</style>
