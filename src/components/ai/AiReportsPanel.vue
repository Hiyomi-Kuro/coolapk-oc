<template>
  <div class="ai-reports-panel">
    <aside class="reports-sidebar" :class="{ 'is-mobile-visible': sidebarOpen }">
      <div class="reports-side-head">
        <strong>研究报告</strong>
        <div class="reports-side-actions">
          <button type="button" class="ai-mini-btn" @click="startNewReport"><i class="fas fa-plus"></i> 新建</button>
          <button type="button" class="ai-icon-btn mobile-only" aria-label="关闭报告列表" @click="sidebarOpen = false"><i class="fas fa-xmark"></i></button>
        </div>
      </div>
      <div class="reports-search">
        <i class="fas fa-magnifying-glass"></i>
        <input v-model="searchQuery" type="search" placeholder="搜索报告标题/主题/正文" />
      </div>
      <div class="reports-list custom-scrollbar">
        <button
          v-for="report in filteredReports"
          :key="report.id"
          type="button"
          class="report-list-item"
          :class="{ 'is-active': activeReport?.id === report.id }"
          @click="selectReport(report.id)"
        >
          <span class="report-list-title">{{ report.title }}</span>
          <span class="report-list-meta">{{ report.kind === 'product_research' ? '产品研究' : report.kind === 'feed_analysis' ? '动态分析' : '研究报告' }} · {{ formatAiTime(report.updatedAt) }}</span>
        </button>
        <p v-if="!filteredReports.length" class="reports-empty">{{ searchQuery ? '没有匹配的报告' : '还没有保存的研究报告。可在“产品研究”或 AI 搜索后保存，也可以新建空白报告。' }}</p>
      </div>
    </aside>
    <div v-if="sidebarOpen" class="ai-sidebar-backdrop" @click="sidebarOpen = false"></div>

    <section class="reports-main">
      <template v-if="!activeReport">
        <div class="reports-empty-main">
          <i class="fas fa-file-signature"></i>
          <h3>研究报告中心</h3>
          <p>保存、编辑、追问与导出研究报告。报告应包含：标题、执行摘要、研究问题、研究方法、核心发现、不同观点、证据与来源、不确定性、最终结论。</p>
          <button type="button" class="ai-primary-btn" @click="startNewReport"><i class="fas fa-plus"></i> 新建报告</button>
        </div>
      </template>
      <template v-else>
        <header class="report-toolbar">
          <button type="button" class="ai-icon-btn mobile-only" aria-label="报告列表" @click="sidebarOpen = true"><i class="fas fa-bars"></i></button>
          <input v-model="activeReport.title" class="report-title-input" placeholder="报告标题" maxlength="200" @input="dirty = true" />
          <div class="report-toolbar-actions">
            <button type="button" class="ai-mini-btn" :class="{ 'is-active': previewMode }" @click="previewMode = !previewMode"><i class="fas" :class="previewMode ? 'fa-pen' : 'fa-eye'"></i> {{ previewMode ? '编辑' : '预览' }}</button>
            <button type="button" class="ai-mini-btn" @click="saveReport" :disabled="saving"><i v-if="saving" class="fas fa-spinner fa-spin"></i><i v-else class="fas fa-floppy-disk"></i> 保存</button>
            <button type="button" class="ai-mini-btn" @click="exportReport"><i class="fas fa-download"></i> 导出 Markdown</button>
            <button type="button" class="ai-mini-btn" @click="copyReport"><i class="far fa-copy"></i> 复制/分享</button>
            <button type="button" class="ai-mini-btn" @click="openMaterials"><i class="fas fa-paperclip"></i> 添加资料</button>
            <button type="button" class="ai-mini-btn" @click="saveReportToKnowledge"><i class="far fa-bookmark"></i> 存入知识库</button>
            <button type="button" class="ai-mini-btn danger" @click="deleteReport"><i class="fas fa-trash"></i> 删除</button>
          </div>
        </header>
        <div class="report-body custom-scrollbar">
          <div class="report-meta-row">
            <input v-model="activeReport.topic" class="ai-text-input" placeholder="研究主题" @input="dirty = true" />
            <input v-model="activeReport.question" class="ai-text-input" placeholder="研究问题" @input="dirty = true" />
            <input v-model="tagsText" class="ai-text-input" placeholder="标签（逗号分隔）" @input="dirty = true" />
          </div>
          <div v-if="!previewMode" class="report-editor-wrap">
            <textarea v-model="activeReport.contentMarkdown" class="report-editor" placeholder="在这里撰写或编辑报告 Markdown 内容…" @input="dirty = true"></textarea>
          </div>
          <div v-else class="report-preview">
            <AiResultView :content="activeReport.contentMarkdown" :sources="activeSources" :show-actions="false" />
          </div>

          <section class="report-followup card-block">
            <div class="followup-head">
              <strong><i class="fas fa-comments"></i> 继续追问</strong>
              <span class="ai-muted">基于当前报告内容与可用工具继续研究，回答可一键追加到报告</span>
            </div>
            <div v-if="followups.length" class="followup-list">
              <div v-for="item in followups" :key="item.id" class="followup-item">
                <div class="followup-q"><i class="fas fa-user"></i> {{ item.question }}</div>
                <div class="followup-a">
                  <AiResultView :content="item.answer" :reasoning="item.reasoning" :sources="item.sources" :show-actions="true" :can-export="false" />
                  <div class="followup-actions">
                    <button type="button" class="ai-mini-btn" @click="appendFollowupToReport(item)"><i class="fas fa-plus"></i> 追加到报告正文</button>
                  </div>
                </div>
              </div>
            </div>
            <div v-if="activeTask" class="followup-task">
              <AiToolSteps :steps="activeTask.toolSteps" :stage="activeTask.stage" :detail="activeTask.detail" :active="activeTask.status === 'running'" />
              <div v-if="activeTask.status === 'running' && !activeTask.content" class="ai-loading-state"><i class="fas fa-spinner fa-spin"></i> 正在研究并生成回答…</div>
              <AiResultView v-if="activeTask.content" :content="activeTask.content" :reasoning="activeTask.reasoning" :sources="activeTask.sources" :loading="activeTask.status === 'running' && !activeTask.content" :show-actions="false" />
              <div v-if="activeTask.status === 'running'" class="ai-streaming-actions"><button type="button" class="ai-stop-btn" @click="stopFollowup"><i class="fas fa-stop"></i> 停止</button></div>
              <div v-if="activeTask.status === 'error'" class="ai-error-box"><i class="fas fa-circle-exclamation"></i> {{ activeTask.error }}</div>
            </div>
            <div class="ai-composer">
              <textarea v-model="question" class="ai-composer-input" rows="1" placeholder="针对这份报告继续追问，例如：这些结论的主要不确定性是什么？" @keydown="handleQuestionKeydown"></textarea>
              <button v-if="followupRunning" type="button" class="ai-send-btn is-stop" @click="stopFollowup"><i class="fas fa-stop"></i></button>
              <button v-else type="button" class="ai-send-btn" :disabled="!question.trim() || !isAiBackendAvailable" @click="askFollowup"><i class="fas fa-arrow-up"></i></button>
            </div>
            <div v-if="followupError" class="ai-error-box"><i class="fas fa-circle-exclamation"></i> {{ followupError }}</div>
          </section>

          <section v-if="activeSources.length" class="report-sources card-block">
            <strong>报告引用来源</strong>
            <ul>
              <li v-for="(source, idx) in activeSources" :key="idx">
                <a v-if="source.sourceUrl" :href="source.sourceUrl" target="_blank" rel="noopener noreferrer">{{ source.title || source.sourceUrl }}</a>
                <span v-else>{{ source.title || '本地资料' }}</span>
              </li>
            </ul>
          </section>
          <p class="ai-muted">导出 PDF：可在支持打印的系统 WebView 中打开报告后打印为 PDF；当前应用提供 Markdown 导出与复制分享。</p>
        </div>
      </template>
    </section>

    <div v-if="materialsOpen" class="ai-modal-backdrop" @click.self="materialsOpen = false">
      <div class="ai-modal materials-modal">
        <header class="ai-modal-head">
          <strong>从知识库添加资料到报告</strong>
          <button type="button" class="ai-icon-btn" aria-label="关闭" @click="materialsOpen = false"><i class="fas fa-xmark"></i></button>
        </header>
        <div class="ai-modal-body">
          <input v-model="materialsQuery" class="ai-text-input" placeholder="搜索知识库条目…" />
          <div class="materials-list custom-scrollbar">
            <label v-for="item in filteredMaterials" :key="item.id" class="material-item">
              <input v-model="selectedMaterialIds" type="checkbox" :value="item.id" />
              <span class="material-title">{{ item.title }}</span>
              <span class="material-meta">{{ item.sourceType }} · {{ formatAiTime(item.savedAt) }}</span>
            </label>
            <p v-if="!filteredMaterials.length" class="ai-muted">没有可添加的知识条目。</p>
          </div>
        </div>
        <footer class="ai-modal-foot">
          <button type="button" class="ai-mini-btn" @click="materialsOpen = false">取消</button>
          <button type="button" class="ai-primary-btn" :disabled="!selectedMaterialIds.length" @click="appendMaterials"><i class="fas fa-plus"></i> 添加到报告</button>
        </footer>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue';
import { AiApi, aiTaskStates, cancelAiTask, isAiBackendAvailable, normalizeAiError, registerAiTask } from '../../api/ai';
import type { AiReport, AiSourceRef, KnowledgeItem } from '../../types/ai';
import { requestConfirmation } from '../../utils/confirm';
import { showToast } from '../../utils/toast';
import { exportTextFile, copyText as copyToClipboard, formatAiTime } from '../../utils/aiExport';
import AiResultView from './AiResultView.vue';
import AiToolSteps from './AiToolSteps.vue';

defineOptions({ name: 'AiReportsPanel' });

const reports = ref<AiReport[]>([]);
const activeReport = ref<AiReport | null>(null);
const searchQuery = ref('');
const tagsText = ref('');
const previewMode = ref(false);
const dirty = ref(false);
const saving = ref(false);
const sidebarOpen = ref(false);
const question = ref('');
const followupError = ref('');
const activeTaskId = ref('');
const followups = ref<Array<{ id: string; question: string; answer: string; reasoning?: string; sources?: AiSourceRef[] }>>([]);
const conversationId = ref('');
const materialsOpen = ref(false);
const materials = ref<KnowledgeItem[]>([]);
const materialsQuery = ref('');
const selectedMaterialIds = ref<string[]>([]);
let lastQuestion = '';

const filteredReports = computed(() => {
  const q = searchQuery.value.trim().toLowerCase();
  if (!q) return reports.value;
  return reports.value.filter((r) => `${r.title} ${r.topic} ${r.question} ${r.contentMarkdown}`.toLowerCase().includes(q));
});
const activeTask = computed(() => (activeTaskId.value ? aiTaskStates[activeTaskId.value] : null));
const followupRunning = computed(() => activeTask.value && (activeTask.value.status === 'running' || activeTask.value.status === 'starting'));
const activeSources = computed<AiSourceRef[]>(() => {
  const sources = activeReport.value?.sources;
  if (Array.isArray(sources)) return sources;
  return [];
});
const filteredMaterials = computed(() => {
  const q = materialsQuery.value.trim().toLowerCase();
  return materials.value.filter((item) => !q || `${item.title} ${item.summary} ${item.content} ${item.tags.join(' ')}`.toLowerCase().includes(q));
});

async function loadReports() {
  if (!isAiBackendAvailable) return;
  try {
    const res = await AiApi.listReports(200);
    reports.value = res.reports || [];
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function selectReport(id: string) {
  if (dirty.value && activeReport.value && activeReport.value.id !== id) {
    const ok = await requestConfirmation({ title: '未保存的修改', message: '当前报告有未保存的修改，切换将丢失这些修改。是否继续？', confirmText: '放弃修改并切换', danger: true });
    if (!ok) return;
  }
  try {
    const res = await AiApi.getReport(id);
    activeReport.value = { ...res.report };
    tagsText.value = (res.report.tags || []).join(', ');
    dirty.value = false;
    previewMode.value = false;
    followups.value = [];
    conversationId.value = res.report.conversationId || '';
    activeTaskId.value = '';
    sidebarOpen.value = false;
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

function startNewReport() {
  activeReport.value = {
    id: '',
    title: '未命名研究报告',
    kind: 'research',
    topic: '',
    question: '',
    contentMarkdown: '# 执行摘要\n\n# 研究问题\n\n# 研究方法\n\n# 核心发现\n\n# 不同观点\n\n# 证据与来源\n\n# 不确定性\n\n# 最终结论\n',
    sources: [],
    tags: [],
    conversationId: null,
    createdAt: 0,
    updatedAt: 0,
  };
  tagsText.value = '';
  dirty.value = true;
  previewMode.value = false;
  followups.value = [];
  conversationId.value = '';
  activeTaskId.value = '';
  sidebarOpen.value = false;
}

async function saveReport() {
  if (!activeReport.value || !isAiBackendAvailable) return;
  saving.value = true;
  try {
    const tags = tagsText.value.split(/[,，]/).map((t) => t.trim()).filter(Boolean);
    const res = await AiApi.saveReport({
      id: activeReport.value.id || undefined,
      title: activeReport.value.title.trim() || '未命名报告',
      kind: activeReport.value.kind || 'research',
      topic: activeReport.value.topic,
      question: activeReport.value.question,
      contentMarkdown: activeReport.value.contentMarkdown,
      sources: activeReport.value.sources,
      tags,
      conversationId: activeReport.value.conversationId || conversationId.value || undefined,
    });
    activeReport.value = { ...res.report };
    dirty.value = false;
    await loadReports();
    showToast('报告已保存', 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  } finally {
    saving.value = false;
  }
}

async function deleteReport() {
  if (!activeReport.value?.id) { activeReport.value = null; return; }
  const ok = await requestConfirmation({ title: '删除报告', message: `确定删除报告“${activeReport.value.title}”吗？此操作不可恢复。`, confirmText: '删除', danger: true });
  if (!ok) return;
  try {
    await AiApi.deleteReport(activeReport.value.id);
    activeReport.value = null;
    await loadReports();
    showToast('报告已删除', 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function copyReport() {
  if (!activeReport.value) return;
  try {
    await copyToClipboard(activeReport.value.contentMarkdown);
    showToast('报告 Markdown 已复制，可直接分享', 'success');
  } catch {
    showToast('复制失败', 'error');
  }
}

async function exportReport() {
  if (!activeReport.value) return;
  try {
    const markdown = activeReport.value.id
      ? (await AiApi.exportReportMarkdown(activeReport.value.id)).markdown
      : `# ${activeReport.value.title}\n\n${activeReport.value.contentMarkdown}`;
    const filename = `${(activeReport.value.title || 'report').replace(/[\\/:*?"<>|]/g, ' ').slice(0, 48)}.md`;
    const path = await exportTextFile(filename, markdown);
    if (path) showToast(`已导出：${path}`, 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function saveReportToKnowledge() {
  if (!activeReport.value) return;
  try {
    await AiApi.saveKnowledge({
      title: `研究报告：${activeReport.value.title}`,
      content: activeReport.value.contentMarkdown,
      sourceType: 'report',
      sourceId: activeReport.value.id,
      sourceUrl: activeSources.value.find((s) => s.sourceUrl)?.sourceUrl || '',
      tags: ['研究报告', ...tagsText.value.split(/[,，]/).map((t) => t.trim()).filter(Boolean)],
      category: '研究报告',
      analysis: activeReport.value.contentMarkdown,
      enrich: false,
    });
    showToast('报告已关联并存入个人知识库', 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function askFollowup() {
  const q = question.value.trim();
  if (!q || !activeReport.value || followupRunning.value) return;
  if (!isAiBackendAvailable) { showToast('当前环境未启用本地 AI 后端', 'error'); return; }
  if (!activeReport.value.id) {
    await saveReport();
    if (!activeReport.value?.id) return;
  }
  followupError.value = '';
  lastQuestion = q;
  question.value = '';
  try {
    const res = await AiApi.startReportFollowup({
      reportId: activeReport.value.id,
      question: q,
      conversationId: conversationId.value || activeReport.value.conversationId || undefined,
    });
    if (res.conversationId) {
      conversationId.value = res.conversationId;
      activeReport.value.conversationId = res.conversationId;
    }
    if (res.taskId) {
      activeTaskId.value = res.taskId;
      registerAiTask(res.taskId, res.conversationId || conversationId.value, 'report_followup');
    }
  } catch (err) {
    question.value = q;
    followupError.value = normalizeAiError(err);
  }
}

function handleQuestionKeydown(event: KeyboardEvent) {
  if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
    event.preventDefault();
    void askFollowup();
  }
}

function stopFollowup() {
  if (activeTask.value) void cancelAiTask(activeTask.value.taskId);
}

watch(
  () => activeTask.value?.status,
  (status) => {
    const task = activeTask.value;
    if (!task || !status) return;
    if (status === 'done') {
      followups.value.push({
        id: task.messageId || `followup_${Date.now()}`,
        question: lastQuestion,
        answer: task.content,
        reasoning: task.reasoning,
        sources: task.sources,
      });
      delete aiTaskStates[task.taskId];
      activeTaskId.value = '';
    } else if (status === 'cancelled') {
      delete aiTaskStates[task.taskId];
      activeTaskId.value = '';
    }
  },
);

function appendFollowupToReport(item: { question: string; answer: string }) {
  if (!activeReport.value) return;
  activeReport.value.contentMarkdown += `\n\n## 追问：${item.question}\n\n${item.answer}\n`;
  dirty.value = true;
  showToast('已追加到报告正文，记得保存', 'success');
}

async function openMaterials() {
  selectedMaterialIds.value = [];
  materialsQuery.value = '';
  materialsOpen.value = true;
  try {
    const res = await AiApi.listKnowledge({ limit: 200 });
    materials.value = res.items || [];
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

function appendMaterials() {
  if (!activeReport.value) return;
  const chosen = materials.value.filter((item) => selectedMaterialIds.value.includes(item.id));
  if (!chosen.length) return;
  let addition = '\n\n## 参考资料（知识库）\n\n';
  for (const item of chosen) {
    addition += `### ${item.title}\n\n`;
    if (item.sourceUrl) addition += `- 来源：[${item.sourceUrl}](${item.sourceUrl})\n`;
    if (item.author) addition += `- 作者：${item.author}\n`;
    addition += `- 摘要：${item.summary || item.content.slice(0, 240)}\n\n`;
  }
  activeReport.value.contentMarkdown += addition;
  const existingSources = Array.isArray(activeReport.value.sources) ? [...activeReport.value.sources] : [];
  for (const item of chosen) {
    existingSources.push({ title: item.title, sourceUrl: item.sourceUrl, sourceType: item.sourceType, sourceId: item.sourceId });
  }
  activeReport.value.sources = existingSources;
  dirty.value = true;
  materialsOpen.value = false;
  showToast(`已添加 ${chosen.length} 条资料到报告`, 'success');
}

function updateFromRouteQuery() {
  // 预留：外部可通过 /ai?tab=reports 打开；不改动选中状态
}

onMounted(loadReports);
</script>

<style scoped>
.ai-reports-panel { display: flex; height: 100%; min-height: 0; position: relative; background: var(--background-secondary); border: 1px solid var(--border-light); border-radius: 14px; overflow: hidden; }
.reports-sidebar { width: 240px; flex: 0 0 240px; border-right: 1px solid var(--border-light); background: var(--surface); display: flex; flex-direction: column; min-height: 0; }
.reports-side-head { padding: 12px 12px 6px; display: flex; align-items: center; justify-content: space-between; gap: 8px; font-size: 13px; color: var(--text-primary); }
.reports-side-actions { display: flex; align-items: center; gap: 4px; }
.reports-search { display: flex; align-items: center; gap: 6px; margin: 0 10px 8px; padding: 0 8px; border: 1px solid var(--border-light); border-radius: 8px; background: var(--surface-hover); color: var(--text-tertiary); }
.reports-search input { flex: 1; min-width: 0; border: 0; background: transparent; outline: none; padding: 7px 0; font: inherit; font-size: 12px; color: var(--text-primary); }
.reports-list { flex: 1; min-height: 0; overflow-y: auto; padding: 0 8px 10px; display: flex; flex-direction: column; gap: 2px; }
.report-list-item { text-align: left; border: 0; background: transparent; border-radius: 8px; padding: 8px 9px; cursor: pointer; display: flex; flex-direction: column; gap: 2px; font: inherit; }
.report-list-item:hover { background: var(--surface-hover); }
.report-list-item.is-active { background: var(--brand-soft); }
.report-list-title { font-size: 12.5px; color: var(--text-primary); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.report-list-item.is-active .report-list-title { color: var(--brand-primary); font-weight: 600; }
.report-list-meta { font-size: 11px; color: var(--text-tertiary); }
.reports-empty { padding: 24px 10px; font-size: 12px; color: var(--text-tertiary); text-align: center; line-height: 1.6; }
.reports-main { flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column; }
.reports-empty-main { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px; text-align: center; padding: 24px; color: var(--text-secondary); }
.reports-empty-main > i { font-size: 36px; opacity: .45; }
.reports-empty-main h3 { margin: 0; color: var(--text-primary); }
.reports-empty-main p { margin: 0; max-width: 480px; font-size: 13px; line-height: 1.65; }
.report-toolbar { display: flex; align-items: center; gap: 8px; padding: 10px 12px; background: var(--surface); border-bottom: 1px solid var(--border-light); flex-wrap: wrap; }
.report-title-input { flex: 1; min-width: 140px; border: 1px solid transparent; background: transparent; font: inherit; font-size: 16px; font-weight: 700; color: var(--text-primary); padding: 5px 6px; border-radius: 8px; outline: none; }
.report-title-input:focus { border-color: var(--brand-primary); background: var(--background-secondary); }
.report-toolbar-actions { display: flex; gap: 5px; flex-wrap: wrap; }
.report-body { flex: 1; min-height: 0; overflow-y: auto; padding: 12px 14px 20px; display: flex; flex-direction: column; gap: 12px; }
.report-meta-row { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 8px; }
.report-editor-wrap { display: flex; }
.report-editor { width: 100%; min-height: 380px; border: 1px solid var(--border-light); border-radius: 12px; background: var(--surface); color: var(--text-primary); font: inherit; font-size: 13.5px; line-height: 1.7; padding: 12px 14px; resize: vertical; outline: none; box-sizing: border-box; font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; }
.report-editor:focus { border-color: var(--brand-primary); }
.report-preview { background: var(--surface); border: 1px solid var(--border-light); border-radius: 12px; padding: 14px 16px; min-height: 200px; }
.card-block { background: var(--surface); border: 1px solid var(--border-light); border-radius: 12px; padding: 12px; display: flex; flex-direction: column; gap: 9px; }
.followup-head { display: flex; align-items: baseline; gap: 8px; flex-wrap: wrap; font-size: 13px; color: var(--text-primary); }
.followup-list { display: flex; flex-direction: column; gap: 10px; }
.followup-item { border-top: 1px dashed var(--border-light); padding-top: 8px; display: flex; flex-direction: column; gap: 6px; }
.followup-q { font-size: 13px; font-weight: 600; color: var(--text-primary); display: flex; gap: 6px; align-items: flex-start; }
.followup-a { padding-left: 4px; }
.followup-actions { display: flex; gap: 6px; margin-top: 4px; }
.followup-task { border-top: 1px dashed var(--border-light); padding-top: 8px; }
.report-sources ul { margin: 0; padding-left: 18px; display: flex; flex-direction: column; gap: 4px; font-size: 12px; }
.report-sources a { color: var(--brand-primary); word-break: break-all; }
.ai-text-input, .ai-select { border: 1px solid var(--border-light); border-radius: 8px; background: var(--background-secondary); color: var(--text-primary); font: inherit; font-size: 12px; padding: 7px 9px; outline: none; min-width: 0; box-sizing: border-box; }
.ai-text-input:focus, .ai-select:focus { border-color: var(--brand-primary); }
.ai-primary-btn { display: inline-flex; align-items: center; justify-content: center; gap: 6px; border: 0; border-radius: 10px; padding: 8px 14px; background: var(--brand-primary); color: #fff; font: inherit; font-size: 12.5px; font-weight: 600; cursor: pointer; }
.ai-primary-btn:disabled { opacity: .5; cursor: default; }
.ai-mini-btn { display: inline-flex; align-items: center; gap: 5px; padding: 5px 9px; border-radius: 8px; border: 1px solid var(--border-light); background: var(--surface); color: var(--text-secondary); font: inherit; font-size: 12px; cursor: pointer; white-space: nowrap; }
.ai-mini-btn:hover:not(:disabled) { color: var(--brand-primary); border-color: var(--brand-primary); }
.ai-mini-btn.is-active { color: var(--brand-primary); border-color: var(--brand-primary); background: var(--brand-soft); }
.ai-mini-btn.danger { color: var(--danger, #e5484d); }
.ai-icon-btn { width: 30px; height: 30px; display: inline-flex; align-items: center; justify-content: center; border: 0; border-radius: 8px; background: transparent; color: var(--text-secondary); cursor: pointer; }
.ai-icon-btn:hover { background: var(--surface-hover); color: var(--brand-primary); }
.ai-muted { color: var(--text-tertiary); font-size: 12px; }
.ai-composer { display: flex; align-items: flex-end; gap: 8px; border: 1px solid var(--border-light); background: var(--background-secondary); border-radius: 14px; padding: 7px 8px; }
.ai-composer:focus-within { border-color: var(--brand-primary); }
.ai-composer-input { flex: 1; min-width: 0; border: 0; background: transparent; outline: none; resize: none; font: inherit; font-size: 13px; line-height: 1.6; color: var(--text-primary); padding: 2px 4px; max-height: 110px; }
.ai-send-btn { width: 32px; height: 32px; flex: 0 0 32px; border: 0; border-radius: 10px; background: var(--brand-primary); color: #fff; display: grid; place-items: center; cursor: pointer; }
.ai-send-btn:disabled { opacity: .45; cursor: default; }
.ai-send-btn.is-stop { background: var(--danger, #e5484d); }
.ai-stop-btn { display: inline-flex; align-items: center; gap: 6px; border: 1px solid color-mix(in srgb, var(--danger, #e5484d) 45%, var(--border-light)); color: var(--danger, #e5484d); background: transparent; border-radius: 9px; padding: 5px 10px; font: inherit; font-size: 12px; cursor: pointer; }
.ai-error-box { display: flex; align-items: center; gap: 8px; background: color-mix(in srgb, var(--danger, #e5484d) 9%, var(--surface)); border: 1px solid color-mix(in srgb, var(--danger, #e5484d) 35%, var(--border-light)); color: var(--danger, #e5484d); border-radius: 10px; padding: 9px 12px; font-size: 13px; }
.ai-loading-state { display: flex; align-items: center; gap: 8px; color: var(--text-secondary); font-size: 13px; padding: 4px 0; }
.ai-streaming-actions { display: flex; }
.ai-modal-backdrop { position: fixed; inset: 0; z-index: 1200; background: rgba(0,0,0,.42); display: flex; align-items: center; justify-content: center; padding: 16px; }
.ai-modal { width: min(640px, 100%); max-height: 86vh; background: var(--surface); border-radius: 16px; box-shadow: 0 24px 60px rgba(0,0,0,.32); display: flex; flex-direction: column; overflow: hidden; border: 1px solid var(--border-light); }
.ai-modal-head { display: flex; align-items: center; justify-content: space-between; padding: 12px 15px; border-bottom: 1px solid var(--border-light); }
.ai-modal-body { flex: 1; min-height: 0; overflow-y: auto; padding: 12px 15px; display: flex; flex-direction: column; gap: 9px; }
.ai-modal-foot { padding: 10px 15px; border-top: 1px solid var(--border-light); display: flex; justify-content: flex-end; gap: 8px; }
.materials-list { display: flex; flex-direction: column; gap: 4px; max-height: 360px; overflow-y: auto; }
.material-item { display: flex; align-items: center; gap: 8px; padding: 7px 8px; border: 1px solid var(--border-light); border-radius: 9px; cursor: pointer; font-size: 12.5px; }
.material-item:hover { border-color: var(--brand-primary); }
.material-title { flex: 1; min-width: 0; color: var(--text-primary); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.material-meta { color: var(--text-tertiary); font-size: 11px; }
.mobile-only { display: none; }
.ai-sidebar-backdrop { display: none; }
@media (max-width: 760px) {
  .mobile-only { display: inline-flex; }
  .reports-sidebar { position: absolute; z-index: 20; inset: 0 auto 0 0; width: min(270px, 84%); transform: translateX(-105%); transition: transform .2s; box-shadow: 0 10px 30px rgba(0,0,0,.25); }
  .reports-sidebar.is-mobile-visible { transform: translateX(0); }
  .ai-sidebar-backdrop { display: block; position: absolute; inset: 0; z-index: 15; background: rgba(0,0,0,.28); }
  .report-meta-row { grid-template-columns: 1fr; }
  .report-body { padding: 10px; }
}
</style>
