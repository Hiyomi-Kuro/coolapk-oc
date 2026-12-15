<template>
  <div class="ai-research-panel">
    <div class="research-scroll custom-scrollbar">
      <div class="research-header">
        <div>
          <h3><i class="fas fa-microscope"></i> 数码产品智能研究中心</h3>
          <p>基于酷安产品资料、相关动态与评论，整理产品口碑、优缺点、常见问题与竞品横向对比。结果会注明采集时间、来源与样本范围；所有内容来自社区讨论整理，不是实验测试数据。</p>
        </div>
      </div>

      <div class="research-form card-block">
        <div class="form-row">
          <label class="ai-field grow">
            <span>添加产品（名称或产品 ID）</span>
            <div class="product-input-row">
              <input v-model="productInput" class="ai-text-input" placeholder="例如：小米 15、Redmi K70、一加 13" @keydown.enter.prevent="addProduct()" />
              <button type="button" class="ai-mini-btn" :disabled="!productInput.trim()" @click="addProduct()"><i class="fas fa-plus"></i> 添加</button>
            </div>
          </label>
        </div>
        <div v-if="products.length" class="product-chips">
          <span v-for="(product, idx) in products" :key="`${product}-${idx}`" class="product-chip">
            <i class="fas fa-mobile-screen-button"></i> {{ product }}
            <button type="button" aria-label="移除产品" @click="products.splice(idx, 1)"><i class="fas fa-xmark"></i></button>
          </span>
        </div>
        <div class="quick-products">
          <span class="ai-muted">快速添加：</span>
          <button v-for="sample in quickProducts" :key="sample" type="button" class="ai-mini-btn" @click="addProduct(sample)">{{ sample }}</button>
        </div>
        <div class="form-row">
          <span class="field-label">对比维度</span>
          <div class="dimension-grid">
            <label v-for="dim in allDimensions" :key="dim" class="dimension-check"><input v-model="selectedDimensions" type="checkbox" :value="dim" /> {{ dim }}</label>
          </div>
        </div>
        <div class="form-row options-row">
          <label>研究模型
            <select v-model="model" class="ai-select">
              <option value="">默认研究模型</option>
              <option v-for="item in chatModels" :key="item.id" :value="item.id">{{ item.name || item.id }}</option>
              <option v-if="model && !chatModels.some(m => m.id === model)" :value="model">{{ model }}</option>
            </select>
          </label>
          <label>版本/价格信息
            <span class="ai-muted">Agent 会按需调用产品版本与到手价查询工具（只读）</span>
          </label>
        </div>
        <div class="form-actions">
          <button type="button" class="ai-primary-btn" :disabled="!products.length || running || !isAiBackendAvailable" @click="startResearch">
            <i v-if="running" class="fas fa-spinner fa-spin"></i><i v-else class="fas fa-play"></i>
            {{ running ? '正在检索与分析…' : products.length > 1 ? '开始竞品对比研究' : '开始产品口碑研究' }}
          </button>
          <button v-if="running" type="button" class="ai-mini-btn" @click="stopResearch"><i class="fas fa-stop"></i> 停止</button>
          <span class="ai-muted">耗时会根据产品数量与评论读取量增加；可随时停止。</span>
        </div>
      </div>

      <div v-if="activeTask" class="card-block result-block">
        <AiToolSteps :steps="activeTask.toolSteps" :stage="activeTask.stage" :detail="activeTask.detail" :active="activeTask.status === 'running' || activeTask.status === 'starting'" />
        <div v-if="activeTask.status === 'running' && !activeTask.content" class="ai-loading-state"><i class="fas fa-spinner fa-spin"></i> 正在检索产品资料与酷安讨论…</div>
        <AiResultView
          v-if="activeTask.content"
          :content="activeTask.content"
          :reasoning="activeTask.reasoning"
          :sources="activeTask.sources"
          :loading="activeTask.status === 'running' && !activeTask.content"
          :show-actions="activeTask.status === 'done'"
          :can-save="activeTask.status === 'done'"
          :can-export="activeTask.status === 'done'"
          @save="saveCurrentToKnowledge"
        />
        <div v-if="activeTask.status === 'running'" class="ai-streaming-actions"><button type="button" class="ai-stop-btn" @click="stopResearch"><i class="fas fa-stop"></i> 停止研究</button></div>
        <div v-if="activeTask.status === 'error'" class="ai-error-box"><i class="fas fa-circle-exclamation"></i> {{ activeTask.error }}</div>
        <div v-if="activeTask.status === 'done'" class="report-save-bar">
          <input v-model="reportTitle" class="ai-text-input" placeholder="报告标题" />
          <input v-model="reportTopic" class="ai-text-input" placeholder="研究主题/产品" />
          <button type="button" class="ai-primary-btn" :disabled="savingReport" @click="saveReport"><i v-if="savingReport" class="fas fa-spinner fa-spin"></i><i v-else class="fas fa-floppy-disk"></i> 保存为研究报告</button>
          <button type="button" class="ai-mini-btn" @click="goReports"><i class="fas fa-folder-open"></i> 前往报告中心</button>
        </div>
        <p v-if="activeTask.status === 'done'" class="ai-result-footnote">数据说明：以上为酷安社区用户讨论的归纳整理，已注明来源与采样范围，不代表实验室测试或官方数据。采集时间：{{ new Date().toLocaleString() }}。</p>
      </div>

      <div v-if="history.length" class="history-list card-block">
        <h4>本次会话的产品研究记录</h4>
        <div v-for="item in history" :key="item.id" class="history-item">
          <div class="history-head">
            <strong>{{ item.title }}</strong>
            <span class="ai-muted">{{ formatAiTime(item.createdAt) }}</span>
            <div class="history-actions">
              <button type="button" class="ai-mini-btn" @click="restoreHistory(item)">查看</button>
              <button type="button" class="ai-mini-btn" @click="saveHistoryAsReport(item)"><i class="fas fa-floppy-disk"></i> 保存报告</button>
            </div>
          </div>
          <p class="history-snippet">{{ item.content.replace(/[#*`>|-]/g, ' ').slice(0, 180) }}…</p>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue';
import { useRouter } from 'vue-router';
import { AiApi, aiTaskStates, cancelAiTask, isAiBackendAvailable, normalizeAiError, registerAiTask } from '../../api/ai';
import type { AiModelInfo } from '../../types/ai';
import { exportTextFile, formatAiTime } from '../../utils/aiExport';
import { showToast } from '../../utils/toast';
import AiResultView from './AiResultView.vue';
import AiToolSteps from './AiToolSteps.vue';

defineOptions({ name: 'AiResearchPanel' });

const router = useRouter();
const productInput = ref('');
const products = ref<string[]>([]);
const allDimensions = ['性能', '屏幕', '续航', '发热', '系统体验', '用户满意度', '常见问题', '价格配置'];
const selectedDimensions = ref([...allDimensions]);
const quickProducts = ['小米 15', 'Redmi K70', '一加 13', 'iPhone 16'];
const model = ref('');
const models = ref<AiModelInfo[]>([]);
const activeTaskId = ref('');
const reportTitle = ref('');
const reportTopic = ref('');
const savingReport = ref(false);
const history = ref<Array<{ id: string; title: string; createdAt: number; content: string; reasoning?: string; sources?: any[]; conversationId?: string; products: string[]; dimensions: string[] }>>([]);
let lastRequestProducts: string[] = [];
let lastRequestDimensions: string[] = [];

const activeTask = computed(() => (activeTaskId.value ? aiTaskStates[activeTaskId.value] : null));
const running = computed(() => activeTask.value && (activeTask.value.status === 'running' || activeTask.value.status === 'starting'));
const chatModels = computed(() => models.value.filter((m) => !m.type || m.type === 'chat' || m.kind === 'chat'));

function addProduct(value?: string) {
  const raw = (value ?? productInput.value).trim();
  if (!raw) return;
  const items = raw.split(/[,，、;；\n]/).map((s) => s.trim()).filter(Boolean);
  for (const item of items) {
    if (!products.value.includes(item) && products.value.length < 5) products.value.push(item);
  }
  productInput.value = '';
}

async function loadModels() {
  if (!isAiBackendAvailable) return;
  try {
    const res = await AiApi.listModels(false);
    models.value = res.models || [];
  } catch { /* 忽略 */ }
}

async function startResearch() {
  if (!products.value.length || running.value) return;
  if (!isAiBackendAvailable) { showToast('当前环境未启用本地 AI 后端', 'error'); return; }
  lastRequestProducts = [...products.value];
  lastRequestDimensions = selectedDimensions.value.length ? [...selectedDimensions.value] : [...allDimensions];
  reportTitle.value = `${lastRequestProducts.join(' / ')} 社区口碑研究报告`;
  reportTopic.value = lastRequestProducts.join('、');
  try {
    const res = await AiApi.startProductResearch({
      products: lastRequestProducts,
      dimensions: lastRequestDimensions,
      model: model.value || undefined,
    });
    if (res.taskId) {
      activeTaskId.value = res.taskId;
      registerAiTask(res.taskId, res.conversationId || '', 'product_research');
    }
  } catch (err) {
    showToast(normalizeAiError(err), 'error', 6000);
  }
}

function stopResearch() {
  if (activeTask.value) void cancelAiTask(activeTask.value.taskId);
}

watch(
  () => activeTask.value?.status,
  (status) => {
    const task = activeTask.value;
    if (!task || !status) return;
    if (status === 'done') {
      history.value.unshift({
        id: task.messageId || `research_${Date.now()}`,
        title: `${lastRequestProducts.join(' / ')} 研究报告`,
        createdAt: Date.now(),
        content: task.content,
        reasoning: task.reasoning,
        sources: task.sources,
        conversationId: task.conversationId,
        products: [...lastRequestProducts],
        dimensions: [...lastRequestDimensions],
      });
      // 保留 task 状态供展示“查看/保存报告”
    } else if (status === 'cancelled') {
      delete aiTaskStates[task.taskId];
      activeTaskId.value = '';
    }
  },
);

function restoreHistory(item: { id: string; title: string; createdAt: number; content: string; reasoning?: string; sources?: any[]; conversationId?: string; products: string[]; dimensions: string[] }) {
  activeTaskId.value = '';
  // 用独立结果区展示历史记录过于复杂；这里把内容放入本地伪任务用于统一展示。
  aiTaskStates[`history_${item.id}`] = {
    taskId: `history_${item.id}`,
    conversationId: item.conversationId || '',
    kind: 'product_research',
    stage: 'done',
    detail: '',
    content: item.content,
    reasoning: item.reasoning || '',
    toolSteps: [],
    status: 'done',
    error: '',
    sources: item.sources || [],
    startedAt: item.createdAt,
    finishedAt: item.createdAt,
  };
  activeTaskId.value = `history_${item.id}`;
  reportTitle.value = item.title;
  reportTopic.value = item.products.join('、');
}

async function saveReport() {
  if (!activeTask.value || activeTask.value.status !== 'done') return;
  savingReport.value = true;
  try {
    const res = await AiApi.saveReport({
      title: reportTitle.value.trim() || `${lastRequestProducts.join(' / ')} 社区口碑研究报告`,
      kind: 'product_research',
      topic: reportTopic.value.trim() || lastRequestProducts.join('、'),
      question: `基于酷安社区讨论研究 ${lastRequestProducts.join('、')} 的口碑、优缺点与常见问题`,
      contentMarkdown: activeTask.value.content,
      sources: activeTask.value.sources || [],
      tags: ['产品研究', ...lastRequestProducts],
      conversationId: activeTask.value.conversationId || undefined,
    });
    showToast('报告已保存，可在“研究报告”中继续编辑、追问与导出', 'success', 5000);
    void res;
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  } finally {
    savingReport.value = false;
  }
}

function saveHistoryAsReport(item: { title: string; content: string; sources?: any[]; conversationId?: string; products: string[]; dimensions: string[] }) {
  reportTitle.value = item.title;
  reportTopic.value = item.products.join('、');
  restoreHistory({ ...item, id: item.title + Date.now(), createdAt: Date.now(), content: item.content });
  void saveReport();
}

async function saveCurrentToKnowledge() {
  if (!activeTask.value) return;
  try {
    await AiApi.saveKnowledge({
      title: reportTitle.value || `${lastRequestProducts.join(' / ')} 产品研究`,
      content: activeTask.value.content,
      sourceType: 'analysis',
      sourceId: activeTask.value.conversationId,
      tags: ['产品研究', ...lastRequestProducts],
      category: '产品研究',
      analysis: activeTask.value.content,
      enrich: false,
    });
    showToast('研究结果已保存到知识库', 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function exportActive() {
  if (!activeTask.value) return;
  try {
    const path = await exportTextFile(`coolapk-ai-product-research-${Date.now()}.md`, activeTask.value.content);
    if (path) showToast(`已导出：${path}`, 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

function goReports() {
  void router.push({ path: '/ai', query: { tab: 'reports' } });
}

onMounted(loadModels);
</script>

<style scoped>
.ai-research-panel { height: 100%; min-height: 0; background: var(--background-secondary); border: 1px solid var(--border-light); border-radius: 14px; overflow: hidden; }
.research-scroll { height: 100%; overflow-y: auto; padding: 16px; display: flex; flex-direction: column; gap: 12px; }
.research-header h3 { margin: 0 0 6px; font-size: 17px; color: var(--text-primary); display: flex; align-items: center; gap: 7px; }
.research-header p { margin: 0; font-size: 12.5px; color: var(--text-secondary); line-height: 1.65; max-width: 860px; }
.card-block { background: var(--surface); border: 1px solid var(--border-light); border-radius: 13px; padding: 12px; display: flex; flex-direction: column; gap: 10px; }
.form-row { display: flex; flex-direction: column; gap: 6px; }
.field-label { font-size: 12px; color: var(--text-secondary); }
.product-input-row { display: flex; gap: 8px; }
.ai-field { display: flex; flex-direction: column; gap: 5px; font-size: 12px; color: var(--text-secondary); }
.ai-text-input, .ai-select { border: 1px solid var(--border-light); border-radius: 9px; background: var(--background-secondary); color: var(--text-primary); font: inherit; font-size: 13px; padding: 8px 10px; outline: none; box-sizing: border-box; min-width: 0; }
.ai-text-input { flex: 1; }
.ai-text-input:focus, .ai-select:focus { border-color: var(--brand-primary); }
.product-chips { display: flex; flex-wrap: wrap; gap: 6px; }
.product-chip { display: inline-flex; align-items: center; gap: 6px; padding: 5px 8px 5px 10px; border-radius: 999px; background: var(--brand-soft); color: var(--brand-primary); font-size: 12px; font-weight: 600; }
.product-chip button { border: 0; background: transparent; color: inherit; cursor: pointer; padding: 0 2px; }
.quick-products { display: flex; gap: 6px; flex-wrap: wrap; align-items: center; }
.dimension-grid { display: flex; flex-wrap: wrap; gap: 8px; }
.dimension-check { display: inline-flex; align-items: center; gap: 4px; font-size: 12px; color: var(--text-secondary); background: var(--background-secondary); border: 1px solid var(--border-light); border-radius: 8px; padding: 5px 9px; cursor: pointer; }
.options-row { flex-direction: row; flex-wrap: wrap; gap: 14px; align-items: flex-end; font-size: 12px; color: var(--text-secondary); }
.options-row label { display: flex; flex-direction: column; gap: 4px; }
.form-actions { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.ai-primary-btn { display: inline-flex; align-items: center; justify-content: center; gap: 6px; border: 0; border-radius: 10px; padding: 9px 16px; background: var(--brand-primary); color: #fff; font: inherit; font-size: 13px; font-weight: 600; cursor: pointer; }
.ai-primary-btn:disabled { opacity: .5; cursor: default; }
.ai-mini-btn { display: inline-flex; align-items: center; gap: 5px; padding: 6px 10px; border-radius: 8px; border: 1px solid var(--border-light); background: var(--surface); color: var(--text-secondary); font: inherit; font-size: 12px; cursor: pointer; }
.ai-mini-btn:hover:not(:disabled) { color: var(--brand-primary); border-color: var(--brand-primary); }
.ai-muted { color: var(--text-tertiary); font-size: 12px; }
.result-block { border-color: color-mix(in srgb, var(--brand-primary) 25%, var(--border-light)); }
.ai-loading-state { display: flex; align-items: center; gap: 8px; color: var(--text-secondary); font-size: 13px; padding: 6px 0; }
.ai-streaming-actions { display: flex; }
.ai-stop-btn { display: inline-flex; align-items: center; gap: 6px; border: 1px solid color-mix(in srgb, var(--danger, #e5484d) 45%, var(--border-light)); color: var(--danger, #e5484d); background: transparent; border-radius: 9px; padding: 5px 10px; font: inherit; font-size: 12px; cursor: pointer; }
.ai-error-box { display: flex; align-items: center; gap: 8px; background: color-mix(in srgb, var(--danger, #e5484d) 9%, var(--surface)); border: 1px solid color-mix(in srgb, var(--danger, #e5484d) 35%, var(--border-light)); color: var(--danger, #e5484d); border-radius: 10px; padding: 9px 12px; font-size: 13px; }
.report-save-bar { display: flex; gap: 8px; flex-wrap: wrap; align-items: center; border-top: 1px dashed var(--border-light); padding-top: 10px; }
.report-save-bar .ai-text-input { flex: 1 1 180px; }
.ai-result-footnote { margin: 0; font-size: 12px; color: var(--text-tertiary); line-height: 1.55; }
.history-list h4 { margin: 0; font-size: 13px; color: var(--text-primary); }
.history-item { border-top: 1px dashed var(--border-light); padding-top: 8px; display: flex; flex-direction: column; gap: 4px; }
.history-head { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; font-size: 12.5px; }
.history-actions { margin-left: auto; display: flex; gap: 6px; }
.history-snippet { margin: 0; font-size: 12px; color: var(--text-secondary); line-height: 1.55; }
@media (max-width: 760px) {
  .research-scroll { padding: 10px; }
  .product-input-row { flex-wrap: wrap; }
}
</style>
