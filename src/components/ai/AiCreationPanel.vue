<template>
  <div class="ai-creation-panel">
    <aside class="ai-creation-side custom-scrollbar">
      <h4 class="side-title">创作模式</h4>
      <div class="mode-list">
        <button
          v-for="mode in builtInModes"
          :key="mode.id"
          type="button"
          class="mode-item"
          :class="{ 'is-active': !customButtonId && modeId === mode.id }"
          @click="selectMode(mode.id)"
        >
          <i :class="mode.icon"></i>
          <span class="mode-text"><strong>{{ mode.label }}</strong><small>{{ mode.desc }}</small></span>
        </button>
      </div>
      <template v-if="customButtons.length">
        <h4 class="side-title">自定义创作按钮</h4>
        <div class="mode-list">
          <button
            v-for="button in customButtons"
            :key="button.id"
            type="button"
            class="mode-item"
            :class="{ 'is-active': customButtonId === button.id }"
            @click="selectCustomButton(button)"
          >
            <i :class="button.icon || 'fas fa-wand-magic-sparkles'"></i>
            <span class="mode-text"><strong>{{ button.name }}</strong><small>{{ button.description || '自定义 Prompt' }}</small></span>
          </button>
        </div>
      </template>
      <button type="button" class="manage-buttons-link" @click="goButtons"><i class="fas fa-sliders"></i> 管理 AI 按钮</button>
    </aside>

    <section class="ai-creation-main">
      <div class="creation-scroll custom-scrollbar">
        <div class="creation-header">
          <div>
            <h3>{{ activeModeLabel }}</h3>
            <p>{{ activeModeDesc }}</p>
          </div>
          <span class="draft-badge"><i class="fas fa-pen-nib"></i> 仅生成草稿，不会自动发布</span>
        </div>

        <div class="creation-form">
          <label class="ai-field">
            <span>{{ inputLabel }}</span>
            <textarea v-model="input" class="ai-textarea" rows="7" :placeholder="inputPlaceholder"></textarea>
          </label>
          <details class="creation-context">
            <summary>补充上下文 / 参考资料（可选）</summary>
            <textarea v-model="context" class="ai-textarea" rows="4" placeholder="粘贴需要参考的资料、产品参数或讨论内容…"></textarea>
          </details>
          <div class="creation-options">
            <label>模型
              <select v-model="model" class="ai-select">
                <option value="">默认创作模型</option>
                <option v-for="item in chatModels" :key="item.id" :value="item.id">{{ item.name || item.id }}</option>
                <option v-if="model && !chatModels.some(m => m.id === model)" :value="model">{{ model }}</option>
              </select>
            </label>
            <label>生成版本数
              <select v-model.number="versions" class="ai-select">
                <option :value="1">1 个版本</option>
                <option :value="2">2 个版本</option>
                <option :value="3">3 个版本</option>
              </select>
            </label>
            <label class="ai-inline-check"><input v-model="useKnowledge" type="checkbox" /> 结合个人知识库</label>
          </div>
          <div class="creation-actions">
            <button type="button" class="ai-primary-btn" :disabled="!input.trim() || generating || !isAiBackendAvailable" @click="generate">
              <i v-if="generating" class="fas fa-spinner fa-spin"></i><i v-else class="fas fa-wand-magic-sparkles"></i>
              {{ generating ? '正在生成草稿…' : '生成草稿' }}
            </button>
            <button v-if="generating && activeTaskId" type="button" class="ai-mini-btn" @click="stopGenerate"><i class="fas fa-stop"></i> 停止</button>
            <span class="ai-muted">所有内容默认仅作为草稿展示与编辑；发帖需你手动在发布框确认。</span>
          </div>
        </div>

        <div v-if="activeTask" class="creation-running card-block">
          <AiToolSteps :steps="activeTask.toolSteps" :stage="activeTask.stage" :detail="activeTask.detail" :active="activeTask.status === 'running'" />
          <div v-if="activeTask.status === 'running' && !activeTask.content" class="ai-loading-state"><i class="fas fa-spinner fa-spin"></i> 正在生成可编辑草稿…</div>
          <div v-if="activeTask.content" class="creation-stream-preview ai-markdown-body" v-html="renderAiMarkdown(activeTask.content)"></div>
          <div v-if="activeTask.status === 'running'" class="ai-streaming-actions"><button type="button" class="ai-stop-btn" @click="stopGenerate"><i class="fas fa-stop"></i> 停止生成</button></div>
          <div v-if="activeTask.status === 'error'" class="ai-error-box"><i class="fas fa-circle-exclamation"></i> {{ activeTask.error }}</div>
        </div>

        <div v-if="results.length" class="creation-results">
          <div v-for="(result, index) in results" :key="result.id" class="result-card card-block">
            <div class="result-card-head">
              <strong><i class="fas fa-file-lines"></i> {{ result.modeLabel }} · {{ formatAiTime(result.createdAt) }}</strong>
              <div class="result-actions">
                <button type="button" class="ai-mini-btn" :class="{ 'is-active': editorSourceId === result.id }" @click="loadIntoEditor(result)"><i class="fas fa-pen"></i> 载入编辑器</button>
                <button type="button" class="ai-mini-btn" @click="copyResult(result)"><i class="far fa-copy"></i> 复制</button>
                <button type="button" class="ai-mini-btn" @click="saveResultToKnowledge(result)"><i class="far fa-bookmark"></i> 存知识库</button>
                <button type="button" class="ai-mini-btn" @click="exportResult(result)"><i class="fas fa-download"></i> 导出</button>
                <button type="button" class="ai-mini-btn danger" @click="removeResult(index)"><i class="fas fa-trash"></i></button>
              </div>
            </div>
            <AiResultView :content="result.content" :reasoning="result.reasoning" :sources="result.sources" :show-actions="false" />
          </div>
        </div>

        <div class="draft-editor card-block">
          <div class="result-card-head">
            <strong><i class="fas fa-file-pen"></i> 草稿编辑器</strong>
            <span class="ai-muted">{{ draftText.length }} 字</span>
          </div>
          <textarea v-model="draftText" class="ai-textarea draft-textarea" rows="10" placeholder="生成的草稿会出现在这里，你可以自由修改后再复制、存入知识库或发送到发帖框。"></textarea>
          <div class="draft-actions">
            <button type="button" class="ai-mini-btn" :disabled="!draftText.trim()" @click="copyDraft"><i class="far fa-copy"></i> 复制草稿</button>
            <button type="button" class="ai-mini-btn" :disabled="!draftText.trim()" @click="saveDraftToKnowledge"><i class="far fa-bookmark"></i> 保存为知识笔记</button>
            <button type="button" class="ai-mini-btn" :disabled="!draftText.trim()" @click="exportDraft"><i class="fas fa-download"></i> 导出 Markdown</button>
            <button type="button" class="ai-primary-btn" :disabled="!draftText.trim()" @click="sendToPublisher"><i class="fas fa-paper-plane"></i> 发送到发帖框（需手动确认发布）</button>
          </div>
        </div>
      </div>
    </section>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue';
import { useRouter } from 'vue-router';
import { AiApi, aiTaskStates, cancelAiTask, isAiBackendAvailable, normalizeAiError, registerAiTask } from '../../api/ai';
import type { AiButton, AiModelInfo, AiSourceRef, AiTaskStreamState } from '../../types/ai';
import { renderAiMarkdown } from '../../utils/aiMarkdown';
import { exportTextFile, copyText as copyToClipboard, formatAiTime } from '../../utils/aiExport';
import { showToast } from '../../utils/toast';
import { useAppStore } from '../../stores/app';
import AiToolSteps from './AiToolSteps.vue';
import AiResultView from './AiResultView.vue';

defineOptions({ name: 'AiCreationPanel' });

const router = useRouter();
const appStore = useAppStore();
const builtInModes = [
  { id: 'draft', label: '动态创作', desc: '根据主题生成一条酷安动态草稿', icon: 'fas fa-pen-nib', inputLabel: '创作主题 / 需求', placeholder: '例如：分享我使用 Android 16 一周的体验，突出续航与动画变化…' },
  { id: 'title', label: '标题生成', desc: '生成多个真实不标题党的标题候选', icon: 'fas fa-heading', inputLabel: '主题 / 正文', placeholder: '输入正文或主题，生成多个标题候选…' },
  { id: 'polish', label: '内容润色', desc: '保持原意，改善表达与结构', icon: 'fas fa-wand-magic', inputLabel: '需要润色的文本', placeholder: '粘贴原文…' },
  { id: 'shorten', label: '文本缩写', desc: '压缩到约一半长度，保留核心信息', icon: 'fas fa-compress', inputLabel: '需要缩写的文本', placeholder: '粘贴需要缩写的内容…' },
  { id: 'expand', label: '文本扩写', desc: '补充解释与过渡，不编造事实', icon: 'fas fa-expand', inputLabel: '需要扩写的文本', placeholder: '粘贴需要扩写的内容…' },
  { id: 'tone', label: '语气修改', desc: '生成理性、友好、犀利三种语气版本', icon: 'fas fa-masks-theater', inputLabel: '原文', placeholder: '粘贴需要调整语气的文本…' },
  { id: 'product_review', label: '产品评测草稿', desc: '生成结构完整的数码产品评测草稿', icon: 'fas fa-mobile-screen', inputLabel: '产品与使用体验信息', placeholder: '填写产品型号、使用场景、优点、遇到的问题、版本/价格等真实信息…' },
  { id: 'reply_suggestion', label: '评论回复建议', desc: '生成多条不同语气的回复草稿', icon: 'fas fa-reply', inputLabel: '要回复的动态/评论', placeholder: '粘贴需要回复的内容或你的想法…' },
  { id: 'discussion_summary', label: '讨论总结', desc: '整理讨论主题、观点、分歧与未解决问题', icon: 'fas fa-list-check', inputLabel: '讨论内容', placeholder: '粘贴讨论内容…' },
  { id: 'kb_draft', label: '根据知识库生成动态', desc: '仅基于个人知识库资料生成草稿并标注来源', icon: 'fas fa-book-open-reader', inputLabel: '创作主题', placeholder: '例如：根据我收藏的资料，写一条 Android 省电优化经验分享…' },
] as const;

const modeId = ref<string>('draft');
const customButtonId = ref('');
const customButtons = ref<AiButton[]>([]);
const input = ref('');
const context = ref('');
const model = ref('');
const versions = ref(1);
const useKnowledge = ref(false);
const models = ref<AiModelInfo[]>([]);
const generating = ref(false);
const activeTaskId = ref('');
const lastRequest = ref<{ input: string; mode: string; buttonId?: string; versions: number } | null>(null);
const results = ref<Array<{ id: string; modeLabel: string; createdAt: number; content: string; reasoning?: string; sources?: AiSourceRef[]; taskId?: string; input: string }>>([]);
const draftText = ref('');
const editorSourceId = ref('');
let watchedTaskId = '';

const activeTask = computed(() => (activeTaskId.value ? aiTaskStates[activeTaskId.value] : null));
const activeButton = computed(() => customButtons.value.find((b) => b.id === customButtonId.value) || null);
const activeBuiltIn = computed(() => builtInModes.find((m) => m.id === modeId.value) || builtInModes[0]);
const activeModeLabel = computed(() => customButtonId.value ? activeButton.value?.name || '自定义按钮' : activeBuiltIn.value.label);
const activeModeDesc = computed(() => customButtonId.value ? activeButton.value?.description || '使用你配置的自定义 Prompt 生成草稿' : activeBuiltIn.value.desc);
const inputLabel = computed(() => customButtonId.value ? '创作内容' : (activeBuiltIn.value as any).inputLabel || '输入');
const inputPlaceholder = computed(() => customButtonId.value ? (activeButton.value?.description || '按自定义按钮的提示词输入内容…') : (activeBuiltIn.value as any).placeholder || '输入内容…');
const chatModels = computed(() => models.value.filter((m) => !m.type || m.type === 'chat' || m.kind === 'chat'));

function selectMode(id: string) {
  customButtonId.value = '';
  modeId.value = id;
  if (id === 'kb_draft') useKnowledge.value = true;
}

function selectCustomButton(button: AiButton) {
  customButtonId.value = button.id;
  useKnowledge.value = button.knowledgeEnabled;
}

function goButtons() {
  void router.push({ path: '/ai', query: { tab: 'buttons' } });
}

async function loadModels() {
  if (!isAiBackendAvailable) return;
  try {
    const res = await AiApi.listModels(false);
    models.value = res.models || [];
  } catch { /* 忽略 */ }
}

async function loadCustomButtons() {
  if (!isAiBackendAvailable) return;
  try {
    const res = await AiApi.listButtons('creation', false);
    customButtons.value = res.buttons || [];
  } catch { /* 忽略 */ }
}

async function generate() {
  const text = input.value.trim();
  if (!text || generating.value) return;
  if (!isAiBackendAvailable) { showToast('当前环境未启用本地 AI 后端', 'error'); return; }
  generating.value = true;
  const requestSnapshot = { input: text, mode: customButtonId.value ? 'custom' : modeId.value, buttonId: customButtonId.value || undefined, versions: versions.value };
  lastRequest.value = requestSnapshot;
  try {
    const res = await AiApi.generateCreation({
      input: text,
      mode: requestSnapshot.mode,
      model: model.value || undefined,
      versions: versions.value,
      context: context.value.trim() || undefined,
      knowledgeEnabled: useKnowledge.value,
      buttonId: customButtonId.value || undefined,
    } as any);
    if (res.taskId) {
      activeTaskId.value = res.taskId;
      watchedTaskId = res.taskId;
      registerAiTask(res.taskId, res.conversationId || '', 'creation');
    }
  } catch (err) {
    generating.value = false;
    showToast(normalizeAiError(err), 'error', 6000);
  }
}

function stopGenerate() {
  if (activeTask.value) void cancelAiTask(activeTask.value.taskId);
}

watch(
  () => activeTask.value?.status,
  (status) => {
    const task = activeTask.value;
    if (!task || !status) return;
    if (status === 'done') {
      const result = {
        id: task.messageId || `creation_${Date.now()}`,
        modeLabel: activeModeLabel.value,
        createdAt: Date.now(),
        content: task.content,
        reasoning: task.reasoning,
        sources: task.sources,
        taskId: task.taskId,
        input: lastRequest.value?.input || '',
      };
      results.value.unshift(result);
      draftText.value = task.content;
      editorSourceId.value = result.id;
      delete aiTaskStates[task.taskId];
      activeTaskId.value = '';
      generating.value = false;
      showToast('草稿已生成，可在下方继续编辑', 'success');
    } else if (status === 'error' || status === 'cancelled') {
      generating.value = false;
      if (status === 'cancelled' && task.content) {
        const result = { id: `creation_${Date.now()}`, modeLabel: activeModeLabel.value, createdAt: Date.now(), content: task.content, reasoning: task.reasoning, sources: task.sources, input: lastRequest.value?.input || '' };
        results.value.unshift(result);
        draftText.value = task.content;
      }
      if (status === 'cancelled') {
        delete aiTaskStates[task.taskId];
        activeTaskId.value = '';
      }
    }
  },
);

function loadIntoEditor(result: { id: string; content: string }) {
  draftText.value = result.content;
  editorSourceId.value = result.id;
}

async function copyResult(result: { content: string }) {
  try { await copyToClipboard(result.content); showToast('已复制草稿', 'success'); } catch { showToast('复制失败', 'error'); }
}

async function copyDraft() {
  try { await copyToClipboard(draftText.value); showToast('已复制草稿', 'success'); } catch { showToast('复制失败', 'error'); }
}

async function saveToKnowledge(title: string, content: string, sources?: AiSourceRef[]) {
  try {
    await AiApi.saveKnowledge({
      title,
      content,
      sourceType: 'analysis',
      sourceUrl: sources?.find((s) => s.sourceUrl)?.sourceUrl || '',
      tags: ['创作草稿', activeModeLabel.value],
      category: '创作草稿',
      sources: sources as any,
      enrich: false,
    } as any);
    showToast('草稿已保存到个人知识库', 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

function saveResultToKnowledge(result: { content: string; sources?: AiSourceRef[]; modeLabel: string }) {
  return saveToKnowledge(`${result.modeLabel}草稿：${result.content.replace(/\s+/g, ' ').slice(0, 24)}`, result.content, result.sources);
}

function saveDraftToKnowledge() {
  return saveToKnowledge(`创作草稿：${draftText.value.replace(/\s+/g, ' ').slice(0, 24)}`, draftText.value);
}

async function exportMarkdown(filename: string, content: string) {
  try {
    const path = await exportTextFile(filename, content);
    if (path) showToast(`已导出：${path}`, 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

function exportResult(result: { content: string; modeLabel: string }) {
  return exportMarkdown(`coolapk-ai-${result.modeLabel}-${Date.now()}.md`, result.content);
}

function exportDraft() {
  return exportMarkdown(`coolapk-ai-draft-${Date.now()}.md`, draftText.value);
}

function sendToPublisher() {
  if (!draftText.value.trim()) return;
  appStore.openPublish(draftText.value);
  showToast('已填入发帖框，请检查内容并手动确认发布', 'success', 4500);
}

function removeResult(index: number) {
  results.value.splice(index, 1);
}

onMounted(async () => {
  await Promise.all([loadModels(), loadCustomButtons()]);
});
</script>

<style scoped>
.ai-creation-panel { height: 100%; min-height: 0; display: flex; background: var(--background-secondary); border: 1px solid var(--border-light); border-radius: 14px; overflow: hidden; }
.ai-creation-side { width: 230px; flex: 0 0 230px; overflow-y: auto; border-right: 1px solid var(--border-light); background: var(--surface); padding: 12px 10px; display: flex; flex-direction: column; gap: 8px; }
.side-title { margin: 4px 6px 2px; font-size: 11px; color: var(--text-tertiary); font-weight: 600; letter-spacing: .04em; }
.mode-list { display: flex; flex-direction: column; gap: 3px; }
.mode-item { display: flex; align-items: flex-start; gap: 8px; text-align: left; border: 1px solid transparent; background: transparent; border-radius: 10px; padding: 8px 8px; cursor: pointer; color: var(--text-secondary); font: inherit; }
.mode-item:hover { background: var(--surface-hover); }
.mode-item.is-active { background: var(--brand-soft); color: var(--brand-primary); border-color: color-mix(in srgb, var(--brand-primary) 25%, transparent); }
.mode-item > i { width: 18px; text-align: center; margin-top: 2px; font-size: 13px; }
.mode-text { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
.mode-text strong { font-size: 12.5px; font-weight: 600; color: inherit; }
.mode-text small { font-size: 11px; color: var(--text-tertiary); line-height: 1.4; }
.manage-buttons-link { margin-top: auto; border: 0; background: transparent; color: var(--brand-primary); font: inherit; font-size: 12px; padding: 8px; cursor: pointer; text-align: left; }
.ai-creation-main { flex: 1; min-width: 0; min-height: 0; }
.creation-scroll { height: 100%; overflow-y: auto; padding: 16px; display: flex; flex-direction: column; gap: 12px; }
.creation-header { display: flex; justify-content: space-between; gap: 12px; align-items: flex-start; flex-wrap: wrap; }
.creation-header h3 { margin: 0 0 4px; font-size: 17px; color: var(--text-primary); }
.creation-header p { margin: 0; font-size: 12.5px; color: var(--text-secondary); line-height: 1.5; }
.draft-badge { font-size: 11px; padding: 4px 9px; border-radius: 999px; background: color-mix(in srgb, #10b981 14%, transparent); color: #047857; white-space: nowrap; }
.creation-form { background: var(--surface); border: 1px solid var(--border-light); border-radius: 13px; padding: 12px; display: flex; flex-direction: column; gap: 10px; }
.ai-field { display: flex; flex-direction: column; gap: 5px; font-size: 12px; color: var(--text-secondary); }
.ai-textarea, .ai-select { border: 1px solid var(--border-light); border-radius: 9px; background: var(--background-secondary); color: var(--text-primary); font: inherit; font-size: 13px; padding: 8px 10px; outline: none; box-sizing: border-box; }
.ai-textarea { width: 100%; resize: vertical; line-height: 1.65; }
.ai-textarea:focus, .ai-select:focus { border-color: var(--brand-primary); }
.creation-context summary { cursor: pointer; font-size: 12px; color: var(--brand-primary); margin-bottom: 6px; }
.creation-options { display: flex; gap: 12px; flex-wrap: wrap; align-items: center; font-size: 12px; color: var(--text-secondary); }
.creation-options label { display: flex; flex-direction: column; gap: 4px; }
.creation-options label.ai-inline-check { flex-direction: row; align-items: center; }
.creation-actions { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.ai-primary-btn { display: inline-flex; align-items: center; justify-content: center; gap: 6px; border: 0; border-radius: 10px; padding: 9px 16px; background: var(--brand-primary); color: #fff; font: inherit; font-size: 13px; font-weight: 600; cursor: pointer; }
.ai-primary-btn:disabled { opacity: .5; cursor: default; }
.ai-mini-btn { display: inline-flex; align-items: center; gap: 5px; padding: 5px 9px; border-radius: 8px; border: 1px solid var(--border-light); background: var(--surface); color: var(--text-secondary); font: inherit; font-size: 12px; cursor: pointer; }
.ai-mini-btn:hover:not(:disabled) { color: var(--brand-primary); border-color: var(--brand-primary); }
.ai-mini-btn.is-active { color: var(--brand-primary); border-color: var(--brand-primary); background: var(--brand-soft); }
.ai-mini-btn.danger { color: var(--danger, #e5484d); }
.ai-muted { color: var(--text-tertiary); font-size: 12px; }
.ai-inline-check { display: inline-flex; align-items: center; gap: 5px; cursor: pointer; }
.card-block { background: var(--surface); border: 1px solid var(--border-light); border-radius: 13px; padding: 12px; display: flex; flex-direction: column; gap: 10px; }
.creation-running { border-color: color-mix(in srgb, var(--brand-primary) 30%, var(--border-light)); }
.ai-loading-state { display: flex; align-items: center; gap: 8px; color: var(--text-secondary); font-size: 13px; padding: 6px 0; }
.ai-streaming-actions { display: flex; }
.ai-stop-btn { display: inline-flex; align-items: center; gap: 6px; border: 1px solid color-mix(in srgb, var(--danger, #e5484d) 45%, var(--border-light)); color: var(--danger, #e5484d); background: transparent; border-radius: 9px; padding: 5px 10px; font: inherit; font-size: 12px; cursor: pointer; }
.ai-error-box { display: flex; align-items: center; gap: 8px; background: color-mix(in srgb, var(--danger, #e5484d) 9%, var(--surface)); border: 1px solid color-mix(in srgb, var(--danger, #e5484d) 35%, var(--border-light)); color: var(--danger, #e5484d); border-radius: 10px; padding: 9px 12px; font-size: 13px; }
.creation-stream-preview { font-size: 13.5px; line-height: 1.7; color: var(--text-primary); white-space: pre-wrap; }
.creation-results { display: flex; flex-direction: column; gap: 10px; }
.result-card-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; flex-wrap: wrap; }
.result-card-head strong { font-size: 13px; color: var(--text-primary); display: inline-flex; align-items: center; gap: 5px; }
.result-actions { display: flex; gap: 5px; flex-wrap: wrap; }
.draft-editor { border-color: color-mix(in srgb, var(--brand-primary) 25%, var(--border-light)); }
.draft-textarea { min-height: 170px; font-size: 13.5px; }
.draft-actions { display: flex; gap: 8px; flex-wrap: wrap; align-items: center; }
@media (max-width: 760px) {
  .ai-creation-panel { flex-direction: column; }
  .ai-creation-side { width: 100%; flex: 0 0 auto; max-height: 150px; flex-direction: row; overflow-x: auto; overflow-y: hidden; align-items: center; border-right: 0; border-bottom: 1px solid var(--border-light); padding: 8px; gap: 6px; }
  .side-title { display: none; }
  .mode-list { flex-direction: row; }
  .mode-item { flex: 0 0 auto; width: 120px; }
  .mode-text small { display: none; }
  .manage-buttons-link { margin: 0; white-space: nowrap; }
  .creation-scroll { padding: 10px; }
}
</style>
