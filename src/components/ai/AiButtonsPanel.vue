<template>
  <div class="ai-buttons-panel">
    <div class="buttons-topbar">
      <div>
        <strong><i class="fas fa-wand-magic-sparkles"></i> 自定义 AI 按钮</strong>
        <span class="ai-muted">自由创建、编辑、排序、启用/禁用或删除任意数量的 AI 按钮；默认按钮同样可以修改和删除。</span>
      </div>
      <div class="buttons-actions">
        <button type="button" class="ai-mini-btn" :disabled="loading" @click="loadButtons"><i class="fas fa-rotate" :class="{ 'fa-spin': loading }"></i> 刷新</button>
        <label class="ai-mini-btn file-btn"><i class="fas fa-file-import"></i> 导入配置<input type="file" accept="application/json,.json" hidden @change="handleImportFile" /></label>
        <button type="button" class="ai-mini-btn" :disabled="!buttons.length" @click="exportConfig"><i class="fas fa-file-export"></i> 导出配置</button>
        <button type="button" class="ai-primary-btn" @click="openEditor()"><i class="fas fa-plus"></i> 新建按钮</button>
      </div>
    </div>

    <div class="buttons-scroll custom-scrollbar">
      <div v-if="loading && !buttons.length" class="ai-loading-state"><i class="fas fa-spinner fa-spin"></i> 加载按钮…</div>
      <div v-else-if="!buttons.length" class="ai-empty-state">
        <i class="fas fa-wand-magic-sparkles"></i>
        <p>还没有 AI 按钮。点击“新建按钮”创建一个带自定义提示词的按钮，或从配置导入。</p>
      </div>
      <div v-else class="buttons-grid">
        <article v-for="(button, index) in buttons" :key="button.id" class="button-card" :class="{ 'is-disabled': !button.enabled }">
          <div class="button-card-head">
            <span class="button-icon"><i :class="button.icon || 'fas fa-wand-magic-sparkles'"></i></span>
            <div class="button-name-wrap">
              <strong>{{ button.name }} <span v-if="button.builtin" class="builtin-badge">默认</span></strong>
              <span class="button-desc">{{ button.description || '无描述' }}</span>
            </div>
            <label class="switch-mini" :title="button.enabled ? '已启用，点击禁用' : '已禁用，点击启用'">
              <input type="checkbox" :checked="button.enabled" @change="toggleEnabled(button, ($event.target as HTMLInputElement).checked)" />
              <span></span>
            </label>
          </div>
          <div class="button-chips">
            <span v-for="ctx in button.applicableContext" :key="ctx" class="ctx-chip">{{ contextLabel(ctx) }}</span>
            <span v-if="button.allowComments" class="feature-chip"><i class="far fa-comments"></i> 读取评论</span>
            <span v-if="button.knowledgeEnabled" class="feature-chip"><i class="fas fa-book"></i> 知识库</span>
            <span v-if="button.modelOverride" class="feature-chip"><i class="fas fa-microchip"></i> {{ button.modelOverride }}</span>
            <span v-if="button.enabledTools.length" class="feature-chip"><i class="fas fa-wrench"></i> {{ button.enabledTools.length }} 个工具</span>
            <span v-else class="feature-chip is-muted">不使用工具</span>
            <span v-if="button.webSearchEnabled" class="feature-chip is-muted">联网搜索（未接入）</span>
          </div>
          <p class="button-prompt-preview">{{ button.userPromptTemplate.slice(0, 160) }}{{ button.userPromptTemplate.length > 160 ? '…' : '' }}</p>
          <div class="button-card-foot">
            <span class="button-order">顺序 #{{ index + 1 }}</span>
            <div class="button-actions">
              <button type="button" class="ai-mini-btn" :disabled="index === 0" title="上移" @click="move(index, -1)"><i class="fas fa-arrow-up"></i></button>
              <button type="button" class="ai-mini-btn" :disabled="index === buttons.length - 1" title="下移" @click="move(index, 1)"><i class="fas fa-arrow-down"></i></button>
              <button type="button" class="ai-mini-btn" @click="openEditor(button)"><i class="fas fa-pen"></i> 编辑</button>
              <button type="button" class="ai-mini-btn danger" @click="deleteButton(button)"><i class="fas fa-trash"></i> 删除</button>
            </div>
          </div>
        </article>
      </div>
    </div>

    <div v-if="editorOpen" class="ai-modal-backdrop" @click.self="editorOpen = false">
      <div class="ai-modal button-editor-modal">
        <header class="ai-modal-head">
          <strong>{{ editingId ? '编辑 AI 按钮' : '新建 AI 按钮' }}</strong>
          <button type="button" class="ai-icon-btn" aria-label="关闭" @click="editorOpen = false"><i class="fas fa-xmark"></i></button>
        </header>
        <div class="ai-modal-body custom-scrollbar">
          <div class="editor-grid-2">
            <label class="ai-field"><span>按钮名称 *</span><input v-model="form.name" class="ai-text-input" maxlength="60" placeholder="例如：总结动态" /></label>
            <label class="ai-field"><span>图标类名（Font Awesome）</span>
              <div class="icon-input-row">
                <span class="icon-preview"><i :class="form.icon || 'fas fa-wand-magic-sparkles'"></i></span>
                <input v-model="form.icon" class="ai-text-input" placeholder="fas fa-file-lines" />
              </div>
              <div class="icon-presets">
                <button v-for="icon in iconPresets" :key="icon" type="button" :class="{ active: form.icon === icon }" @click="form.icon = icon"><i :class="icon"></i></button>
              </div>
            </label>
          </div>
          <label class="ai-field"><span>按钮描述</span><input v-model="form.description" class="ai-text-input" maxlength="200" placeholder="展示给用户的一句说明" /></label>
          <label class="ai-field"><span>系统提示词</span><textarea v-model="form.systemPrompt" class="ai-textarea" rows="4" placeholder="定义模型角色、输出结构和限制；外部内容会被标记为不可信数据。"></textarea></label>
          <label class="ai-field">
            <span>用户提示词模板 * <small>支持变量：{{ templateVarHint }}</small></span>
            <div class="variable-chips">
              <button v-for="variable in templateVars" :key="variable" type="button" @click="insertVar(variable)">{{ variableToken(variable) }}</button>
            </div>
            <textarea ref="templateInputRef" v-model="form.userPromptTemplate" class="ai-textarea" rows="6" placeholder="例如：请总结以下动态：\n{{feed_content}}"></textarea>
          </label>
          <div class="editor-grid-2">
            <label class="ai-field"><span>输出格式</span>
              <select v-model="form.outputFormat" class="ai-select"><option value="markdown">Markdown</option><option value="text">纯文本</option><option value="json">JSON</option></select>
            </label>
            <label class="ai-field"><span>模型覆盖（留空使用默认分析模型）</span>
              <select v-model="form.modelOverride" class="ai-select">
                <option value="">使用默认模型</option>
                <option v-for="item in chatModels" :key="item.id" :value="item.id">{{ item.name || item.id }}</option>
                <option v-if="form.modelOverride && !chatModels.some(m => m.id === form.modelOverride)" :value="form.modelOverride">{{ form.modelOverride }}</option>
              </select>
            </label>
          </div>
          <div class="ai-field">
            <span>适用页面（至少选择一个）</span>
            <div class="context-checks">
              <label v-for="ctx in contextOptions" :key="ctx.id" class="ctx-check"><input v-model="form.applicableContext" type="checkbox" :value="ctx.id" /> {{ ctx.label }}</label>
            </div>
          </div>
          <div class="capability-checks">
            <label class="ai-inline-check"><input v-model="form.allowComments" type="checkbox" /> 允许读取评论（分页采样并说明样本限制）</label>
            <label class="ai-inline-check"><input v-model="form.knowledgeEnabled" type="checkbox" /> 允许使用个人知识库检索</label>
            <label class="ai-inline-check is-disabled"><input v-model="form.webSearchEnabled" type="checkbox" disabled /> 联网搜索（当前未接入外部搜索能力，暂不可用）</label>
            <label class="ai-inline-check"><input v-model="form.enabled" type="checkbox" /> 启用该按钮</label>
          </div>
          <details class="tools-details">
            <summary>允许调用的工具（{{ form.enabledTools.length }} 个；留空表示不调用工具，仅使用页面上下文）</summary>
            <div class="tools-checks">
              <label v-for="tool in toolOptions" :key="tool.name" class="tool-check" :class="{ 'is-write': tool.write }">
                <input v-model="form.enabledTools" type="checkbox" :value="tool.name" />
                <span>{{ tool.label }}</span>
                <code>{{ tool.name }}</code>
              </label>
            </div>
            <p class="ai-muted">写工具始终受 AI 设置中的写操作模式与授权范围控制；删除/私信即使选择 auto 也会强制应用内确认。</p>
          </details>
        </div>
        <footer class="ai-modal-foot">
          <button type="button" class="ai-mini-btn" @click="editorOpen = false">取消</button>
          <button type="button" class="ai-primary-btn" :disabled="saving || !form.name.trim() || !form.userPromptTemplate.trim() || !form.applicableContext.length" @click="saveButton"><i v-if="saving" class="fas fa-spinner fa-spin"></i> 保存按钮</button>
        </footer>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';
import { AiApi, isAiBackendAvailable, normalizeAiError } from '../../api/ai';
import type { AiButton, AiModelInfo } from '../../types/ai';
import { requestConfirmation } from '../../utils/confirm';
import { showToast } from '../../utils/toast';
import { exportTextFile } from '../../utils/aiExport';

defineOptions({ name: 'AiButtonsPanel' });

const buttons = ref<AiButton[]>([]);
const loading = ref(false);
const editorOpen = ref(false);
const editingId = ref('');
const saving = ref(false);
const models = ref<AiModelInfo[]>([]);
const templateInputRef = ref<HTMLTextAreaElement | null>(null);

const iconPresets = [
  'fas fa-file-lines', 'fas fa-comments', 'fas fa-diagram-project', 'fas fa-face-smile', 'fas fa-fire', 'fas fa-scale-balanced',
  'fas fa-lightbulb', 'fas fa-code-compare', 'fas fa-magnifying-glass-chart', 'fas fa-reply', 'fas fa-image', 'fas fa-microscope',
  'fas fa-wand-magic-sparkles', 'fas fa-pen-nib', 'fas fa-book-open', 'fas fa-mobile-screen', 'fas fa-star', 'fas fa-bolt',
];
const templateVars = ['feed_content', 'feed_id', 'author_name', 'comments', 'topic', 'product', 'selected_text'];
const templateVarHint = templateVars.map((v) => `{{${v}}}`).join(' ');
function variableToken(variable: string): string { return `{{${variable}}}`; }
const contextOptions = [
  { id: 'feed', label: '动态卡片/列表' }, { id: 'feed_detail', label: '动态详情' }, { id: 'comment', label: '评论' },
  { id: 'user', label: '用户页' }, { id: 'topic', label: '话题页' }, { id: 'product', label: '产品页' },
  { id: 'search', label: '搜索' }, { id: 'knowledge', label: '知识库' }, { id: 'creation', label: '创作中心' },
  { id: 'report', label: '报告' }, { id: 'all', label: '全部页面' },
];
const toolOptions = [
  { name: 'coolapk_search', label: '搜索酷安内容', write: false },
  { name: 'coolapk_feed_detail', label: '读取动态详情', write: false },
  { name: 'coolapk_feed_replies', label: '读取评论（分页）', write: false },
  { name: 'coolapk_reply_thread', label: '读取楼中楼', write: false },
  { name: 'coolapk_user_profile', label: '查询用户资料', write: false },
  { name: 'coolapk_user_feeds', label: '查询用户动态', write: false },
  { name: 'coolapk_topic_detail', label: '查询话题详情', write: false },
  { name: 'coolapk_topic_feeds', label: '读取话题动态', write: false },
  { name: 'coolapk_product_detail', label: '查询产品详情', write: false },
  { name: 'coolapk_product_feeds', label: '读取产品动态', write: false },
  { name: 'coolapk_product_versions', label: '查询产品版本与价格', write: false },
  { name: 'coolapk_hot_feeds', label: '读取热门动态', write: false },
  { name: 'coolapk_latest_feeds', label: '读取最新快讯', write: false },
  { name: 'coolapk_following_feeds', label: '读取关注时间线', write: false },
  { name: 'coolapk_favorites', label: '读取收藏', write: false },
  { name: 'coolapk_collections', label: '读取收藏单', write: false },
  { name: 'coolapk_collection_items', label: '读取收藏单内容', write: false },
  { name: 'coolapk_publish_feed', label: '发布动态（需授权+确认）', write: true },
  { name: 'coolapk_reply_feed', label: '发表评论（需授权+确认）', write: true },
  { name: 'coolapk_forward_feed', label: '转发动态（需授权+确认）', write: true },
  { name: 'coolapk_like_feed', label: '点赞动态（需授权）', write: true },
  { name: 'coolapk_follow_user', label: '关注用户（需授权）', write: true },
  { name: 'coolapk_send_message', label: '发送私信（默认不开放，需授权+确认）', write: true },
  { name: 'coolapk_delete_feed', label: '删除动态（强制确认）', write: true },
  { name: 'coolapk_delete_reply', label: '删除评论（强制确认）', write: true },
];

const form = reactive({
  name: '', icon: 'fas fa-wand-magic-sparkles', description: '', systemPrompt: '', userPromptTemplate: '',
  outputFormat: 'markdown', applicableContext: ['feed', 'feed_detail'] as string[], modelOverride: '',
  enabledTools: [] as string[], allowComments: true, knowledgeEnabled: false, webSearchEnabled: false, enabled: true,
});
const chatModels = computed(() => models.value.filter((m) => !m.type || m.type === 'chat' || m.kind === 'chat'));

function contextLabel(ctx: string): string {
  return contextOptions.find((c) => c.id === ctx)?.label || ctx;
}

async function loadButtons() {
  if (!isAiBackendAvailable) return;
  loading.value = true;
  try {
    const res = await AiApi.listButtons(undefined, true);
    buttons.value = res.buttons || [];
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  } finally {
    loading.value = false;
  }
}

async function loadModels() {
  try {
    const res = await AiApi.listModels(false);
    models.value = res.models || [];
  } catch { /* 忽略 */ }
}

function openEditor(button?: AiButton) {
  if (button) {
    editingId.value = button.id;
    Object.assign(form, {
      name: button.name,
      icon: button.icon || 'fas fa-wand-magic-sparkles',
      description: button.description || '',
      systemPrompt: button.systemPrompt || '',
      userPromptTemplate: button.userPromptTemplate || '',
      outputFormat: button.outputFormat || 'markdown',
      applicableContext: [...(button.applicableContext || [])],
      modelOverride: button.modelOverride || '',
      enabledTools: [...(button.enabledTools || [])],
      allowComments: Boolean(button.allowComments),
      knowledgeEnabled: Boolean(button.knowledgeEnabled),
      webSearchEnabled: false,
      enabled: Boolean(button.enabled),
    });
  } else {
    editingId.value = '';
    Object.assign(form, {
      name: '', icon: 'fas fa-wand-magic-sparkles', description: '', systemPrompt: '',
      userPromptTemplate: '请处理以下内容：\n\n{{feed_content}}\n\n用户选中文本（如有）：{{selected_text}}',
      outputFormat: 'markdown', applicableContext: ['feed', 'feed_detail'], modelOverride: '',
      enabledTools: [], allowComments: true, knowledgeEnabled: false, webSearchEnabled: false, enabled: true,
    });
  }
  editorOpen.value = true;
}

function insertVar(variable: string) {
  const el = templateInputRef.value;
  const token = `{{${variable}}}`;
  if (!el) { form.userPromptTemplate += token; return; }
  const start = el.selectionStart ?? form.userPromptTemplate.length;
  const end = el.selectionEnd ?? form.userPromptTemplate.length;
  form.userPromptTemplate = form.userPromptTemplate.slice(0, start) + token + form.userPromptTemplate.slice(end);
  requestAnimationFrame(() => {
    el.focus();
    el.selectionStart = el.selectionEnd = start + token.length;
  });
}

async function saveButton() {
  if (!form.name.trim() || !form.userPromptTemplate.trim()) return;
  saving.value = true;
  try {
    const payload: Partial<AiButton> = {
      id: editingId.value || undefined,
      name: form.name.trim(),
      icon: form.icon.trim() || 'fas fa-wand-magic-sparkles',
      description: form.description.trim(),
      systemPrompt: form.systemPrompt,
      userPromptTemplate: form.userPromptTemplate,
      outputFormat: form.outputFormat,
      applicableContext: form.applicableContext,
      modelOverride: form.modelOverride,
      enabledTools: form.enabledTools,
      allowComments: form.allowComments,
      knowledgeEnabled: form.knowledgeEnabled,
      webSearchEnabled: false,
      enabled: form.enabled,
      sortOrder: editingId.value ? buttons.value.find((b) => b.id === editingId.value)?.sortOrder ?? 100 : (buttons.value.length + 1) * 10,
    };
    await AiApi.saveButton(payload);
    editorOpen.value = false;
    showToast(editingId.value ? '按钮已更新' : '按钮已创建', 'success');
    await loadButtons();
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  } finally {
    saving.value = false;
  }
}

async function toggleEnabled(button: AiButton, enabled: boolean) {
  try {
    const res = await AiApi.saveButton({ ...button, enabled });
    button.enabled = res.button.enabled ?? enabled;
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
    await loadButtons();
  }
}

async function deleteButton(button: AiButton) {
  const ok = await requestConfirmation({ title: '删除 AI 按钮', message: `确定删除“${button.name}”吗？删除后无法恢复（可通过导入配置恢复）。`, confirmText: '删除', danger: true });
  if (!ok) return;
  try {
    await AiApi.deleteButton(button.id);
    showToast('按钮已删除', 'success');
    await loadButtons();
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function move(index: number, delta: number) {
  const target = index + delta;
  if (target < 0 || target >= buttons.value.length) return;
  const copy = [...buttons.value];
  const [item] = copy.splice(index, 1);
  copy.splice(target, 0, item);
  buttons.value = copy;
  try {
    await AiApi.reorderButtons(copy.map((b) => b.id));
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
    await loadButtons();
  }
}

async function exportConfig() {
  try {
    const config = await AiApi.exportButtons();
    const text = JSON.stringify(config, null, 2);
    const path = await exportTextFile('coolapk-ai-buttons.json', text);
    if (path) showToast(`按钮配置已导出：${path}`, 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function handleImportFile(event: Event) {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = '';
  if (!file) return;
  if (file.size > 2 * 1024 * 1024) { showToast('配置文件过大', 'error'); return; }
  try {
    const text = await file.text();
    const config = JSON.parse(text);
    const ok = await requestConfirmation({
      title: '导入 AI 按钮配置',
      message: '将把配置文件中的按钮追加到现有按钮列表（重名/同 ID 会生成新 ID）。是否继续？',
      confirmText: '导入',
    });
    if (!ok) return;
    const res = await AiApi.importButtons(config, false);
    showToast(`已导入 ${res.imported} 个按钮`, 'success');
    await loadButtons();
  } catch (err) {
    showToast(`导入失败：${normalizeAiError(err)}`, 'error');
  }
}

onMounted(async () => {
  await Promise.all([loadButtons(), loadModels()]);
});
</script>

<style scoped>
.ai-buttons-panel { height: 100%; min-height: 0; display: flex; flex-direction: column; background: var(--background-secondary); border: 1px solid var(--border-light); border-radius: 14px; overflow: hidden; }
.buttons-topbar { display: flex; align-items: center; justify-content: space-between; gap: 10px; flex-wrap: wrap; padding: 11px 14px; background: var(--surface); border-bottom: 1px solid var(--border-light); }
.buttons-topbar > div:first-child { display: flex; flex-direction: column; gap: 2px; }
.buttons-topbar strong { font-size: 14px; color: var(--text-primary); display: inline-flex; gap: 6px; align-items: center; }
.buttons-actions { display: flex; gap: 6px; flex-wrap: wrap; align-items: center; }
.buttons-scroll { flex: 1; min-height: 0; overflow-y: auto; padding: 14px; }
.buttons-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(320px, 1fr)); gap: 10px; }
.button-card { background: var(--surface); border: 1px solid var(--border-light); border-radius: 13px; padding: 12px; display: flex; flex-direction: column; gap: 8px; }
.button-card.is-disabled { opacity: .65; }
.button-card-head { display: flex; align-items: flex-start; gap: 8px; }
.button-icon { width: 34px; height: 34px; flex: 0 0 34px; border-radius: 10px; background: var(--brand-soft); color: var(--brand-primary); display: grid; place-items: center; font-size: 15px; }
.button-name-wrap { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
.button-name-wrap strong { font-size: 13.5px; color: var(--text-primary); display: flex; align-items: center; gap: 5px; }
.builtin-badge { font-size: 10px; font-weight: 500; padding: 1px 5px; border-radius: 999px; background: var(--surface-hover); color: var(--text-tertiary); }
.button-desc { font-size: 11.5px; color: var(--text-tertiary); line-height: 1.45; }
.switch-mini { position: relative; display: inline-block; width: 34px; height: 20px; flex: 0 0 34px; margin-top: 2px; }
.switch-mini input { opacity: 0; width: 0; height: 0; }
.switch-mini span { position: absolute; inset: 0; border-radius: 999px; background: var(--border); cursor: pointer; transition: background .15s; }
.switch-mini span::after { content: ''; position: absolute; top: 2px; left: 2px; width: 16px; height: 16px; border-radius: 50%; background: #fff; transition: transform .15s; box-shadow: 0 1px 3px rgba(0,0,0,.25); }
.switch-mini input:checked + span { background: var(--brand-primary); }
.switch-mini input:checked + span::after { transform: translateX(14px); }
.button-chips { display: flex; gap: 5px; flex-wrap: wrap; }
.ctx-chip, .feature-chip { font-size: 11px; padding: 2px 7px; border-radius: 999px; background: var(--surface-hover); color: var(--text-secondary); display: inline-flex; align-items: center; gap: 3px; }
.ctx-chip { background: var(--brand-soft); color: var(--brand-primary); }
.feature-chip.is-muted { color: var(--text-tertiary); }
.button-prompt-preview { margin: 0; padding: 7px 9px; border-radius: 8px; background: var(--background-secondary); font-size: 11.5px; color: var(--text-secondary); line-height: 1.55; white-space: pre-wrap; word-break: break-word; max-height: 76px; overflow: hidden; }
.button-card-foot { display: flex; align-items: center; justify-content: space-between; gap: 8px; flex-wrap: wrap; border-top: 1px dashed var(--border-light); padding-top: 8px; }
.button-order { font-size: 11px; color: var(--text-tertiary); }
.button-actions { display: flex; gap: 5px; flex-wrap: wrap; }
.ai-primary-btn { display: inline-flex; align-items: center; justify-content: center; gap: 6px; border: 0; border-radius: 10px; padding: 8px 14px; background: var(--brand-primary); color: #fff; font: inherit; font-size: 12.5px; font-weight: 600; cursor: pointer; }
.ai-primary-btn:disabled { opacity: .5; cursor: default; }
.ai-mini-btn { display: inline-flex; align-items: center; gap: 5px; padding: 5px 9px; border-radius: 8px; border: 1px solid var(--border-light); background: var(--surface); color: var(--text-secondary); font: inherit; font-size: 12px; cursor: pointer; white-space: nowrap; }
.ai-mini-btn:hover:not(:disabled) { color: var(--brand-primary); border-color: var(--brand-primary); }
.ai-mini-btn:disabled { opacity: .5; cursor: default; }
.ai-mini-btn.danger { color: var(--danger, #e5484d); }
.file-btn { cursor: pointer; }
.ai-muted { color: var(--text-tertiary); font-size: 12px; line-height: 1.5; }
.ai-loading-state { display: flex; align-items: center; justify-content: center; gap: 8px; padding: 30px; color: var(--text-secondary); font-size: 13px; }
.ai-empty-state { display: flex; flex-direction: column; align-items: center; gap: 10px; padding: 44px 20px; color: var(--text-tertiary); font-size: 13px; text-align: center; }
.ai-empty-state i { font-size: 30px; opacity: .5; }
.ai-modal-backdrop { position: fixed; inset: 0; z-index: 1200; background: rgba(0,0,0,.42); display: flex; align-items: center; justify-content: center; padding: 16px; }
.ai-modal { width: min(780px, 100%); max-height: 90vh; background: var(--surface); border-radius: 16px; box-shadow: 0 24px 60px rgba(0,0,0,.32); display: flex; flex-direction: column; overflow: hidden; border: 1px solid var(--border-light); }
.ai-modal-head { display: flex; align-items: center; justify-content: space-between; padding: 12px 16px; border-bottom: 1px solid var(--border-light); }
.ai-modal-body { flex: 1; min-height: 0; overflow-y: auto; padding: 14px 16px; display: flex; flex-direction: column; gap: 11px; }
.ai-modal-foot { padding: 11px 16px; border-top: 1px solid var(--border-light); display: flex; justify-content: flex-end; gap: 8px; }
.ai-icon-btn { width: 30px; height: 30px; display: inline-flex; align-items: center; justify-content: center; border: 0; border-radius: 8px; background: transparent; color: var(--text-secondary); cursor: pointer; }
.ai-icon-btn:hover { background: var(--surface-hover); color: var(--brand-primary); }
.ai-field { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--text-secondary); min-width: 0; }
.ai-field small { color: var(--text-tertiary); font-weight: 400; line-height: 1.5; }
.ai-text-input, .ai-select, .ai-textarea { border: 1px solid var(--border-light); border-radius: 8px; background: var(--background-secondary); color: var(--text-primary); font: inherit; font-size: 12.5px; padding: 8px 9px; outline: none; box-sizing: border-box; min-width: 0; }
.ai-textarea { width: 100%; resize: vertical; line-height: 1.6; }
.ai-text-input:focus, .ai-select:focus, .ai-textarea:focus { border-color: var(--brand-primary); }
.editor-grid-2 { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; }
.icon-input-row { display: flex; align-items: center; gap: 8px; }
.icon-preview { width: 34px; height: 34px; flex: 0 0 34px; border-radius: 9px; background: var(--brand-soft); color: var(--brand-primary); display: grid; place-items: center; }
.icon-presets { display: flex; flex-wrap: wrap; gap: 4px; margin-top: 4px; }
.icon-presets button { width: 26px; height: 26px; border: 1px solid var(--border-light); border-radius: 7px; background: var(--surface); color: var(--text-secondary); cursor: pointer; font-size: 12px; }
.icon-presets button.active, .icon-presets button:hover { color: var(--brand-primary); border-color: var(--brand-primary); background: var(--brand-soft); }
.variable-chips { display: flex; flex-wrap: wrap; gap: 5px; margin: 2px 0 4px; }
.variable-chips button { border: 1px solid var(--border-light); background: var(--surface-hover); color: var(--brand-primary); border-radius: 7px; padding: 3px 7px; font-size: 11px; font-family: ui-monospace, monospace; cursor: pointer; }
.variable-chips button:hover { border-color: var(--brand-primary); }
.context-checks, .tools-checks { display: flex; flex-wrap: wrap; gap: 7px; }
.ctx-check { display: inline-flex; align-items: center; gap: 4px; border: 1px solid var(--border-light); border-radius: 8px; padding: 5px 8px; font-size: 12px; color: var(--text-secondary); cursor: pointer; background: var(--surface); }
.capability-checks { display: flex; flex-direction: column; gap: 6px; }
.ai-inline-check { display: flex; align-items: center; gap: 6px; font-size: 12px; color: var(--text-secondary); cursor: pointer; }
.ai-inline-check.is-disabled { opacity: .55; cursor: not-allowed; }
.tools-details summary { cursor: pointer; color: var(--brand-primary); font-size: 12px; margin-bottom: 7px; }
.tool-check { display: inline-flex; align-items: center; gap: 4px; border: 1px solid var(--border-light); border-radius: 8px; padding: 4px 7px; font-size: 11.5px; color: var(--text-secondary); background: var(--surface); cursor: pointer; }
.tool-check code { color: var(--text-tertiary); font-size: 10.5px; }
.tool-check.is-write { border-color: color-mix(in srgb, #f59e0b 35%, var(--border-light)); }
@media (max-width: 760px) {
  .buttons-scroll { padding: 10px; }
  .buttons-grid { grid-template-columns: 1fr; }
  .editor-grid-2 { grid-template-columns: 1fr; }
  .btn-topbar { padding: 9px 10px; }
}
</style>
