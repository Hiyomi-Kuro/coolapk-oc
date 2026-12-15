<template>
  <div class="ai-knowledge-panel">
    <div class="ai-kb-topbar">
      <div class="ai-kb-tabs">
        <button type="button" :class="{ active: subTab === 'library' }" @click="subTab = 'library'"><i class="fas fa-book-bookmark"></i> 资料库</button>
        <button type="button" :class="{ active: subTab === 'ask' }" @click="subTab = 'ask'"><i class="fas fa-comments-question-check"></i> 知识库问答</button>
      </div>
      <div class="ai-kb-stats">
        <span><i class="fas fa-file-lines"></i> {{ total }} 条</span>
        <span v-if="embeddingStatus"><i class="fas fa-layer-group"></i> {{ embeddingStatus.stats?.chunks || 0 }} 切片</span>
        <span v-if="embeddingStatus"><i class="fas fa-vector-square"></i> {{ embeddingStatus.stats?.embeddedChunks || 0 }} 已向量化</span>
        <span class="ai-kb-mode-badge" :class="{ 'is-hybrid': embeddingStatus?.ready }">
          {{ embeddingStatus?.ready ? '混合检索' : '全文检索（未配置/未启用 Embedding）' }}
        </span>
      </div>
    </div>

    <div v-if="!isAiBackendAvailable" class="ai-kb-banner is-warning"><i class="fas fa-circle-info"></i> 当前 Web 版未启用本地知识库后端，请使用桌面或 Android 客户端。</div>

    <template v-if="subTab === 'library'">
      <div class="ai-kb-toolbar">
        <div class="ai-kb-search">
          <i class="fas fa-magnifying-glass"></i>
          <input v-model="query" type="search" placeholder="全文/语义搜索标题、正文、标签…" @keydown.enter="doSearch" />
          <button v-if="query" type="button" class="ai-icon-btn" aria-label="清空搜索" @click="clearSearch"><i class="fas fa-times"></i></button>
          <button type="button" class="ai-mini-primary" :disabled="loading" @click="doSearch">搜索</button>
        </div>
        <div class="ai-kb-actions">
          <button type="button" class="ai-mini-btn" @click="openNewNote"><i class="fas fa-plus"></i> 新建笔记</button>
          <label class="ai-mini-btn file-btn"><i class="fas fa-file-import"></i> 导入 Markdown<input type="file" accept=".md,.markdown,.txt" multiple hidden @change="handleFileImport" /></label>
          <button type="button" class="ai-mini-btn" :disabled="busyImport" @click="importFavorites"><i v-if="busyImport" class="fas fa-spinner fa-spin"></i><i v-else class="fas fa-star"></i> 导入收藏</button>
          <button type="button" class="ai-mini-btn" :disabled="busyIndex" @click="reindexAll"><i class="fas fa-rotate" :class="{ 'fa-spin': busyIndex }"></i> 重建索引</button>
          <button v-if="embeddingStatus?.ready" type="button" class="ai-mini-btn" :disabled="busyEmbedding" @click="buildEmbeddings"><i class="fas fa-vector-square"></i> 生成 Embedding</button>
          <button v-if="embeddingStatus?.stats?.embeddedChunks > 0" type="button" class="ai-mini-btn" @click="clearEmbeddings"><i class="fas fa-eraser"></i> 清除向量</button>
          <button type="button" class="ai-mini-btn" @click="toggleObsidianPanel"><i class="fas fa-folder-tree"></i> Obsidian 导出</button>
        </div>
      </div>

      <div v-if="showObsidianPanel" class="ai-kb-observer-panel">
        <div class="observer-line">
          <span>Vault 目录：</span>
          <code>{{ settings?.settings.vaultPath || '尚未选择（仅在你明确选择后写入，不扫描整个设备）' }}</code>
          <router-link to="/settings/ai" class="ai-link-btn">去 AI 设置选择目录</router-link>
        </div>
        <div class="observer-actions">
          <button type="button" class="ai-mini-primary" :disabled="!settings?.settings.vaultPath || busyExport" @click="exportObsidian()"><i class="fas fa-file-export"></i> 批量导出未变更之外的全部条目</button>
          <label class="ai-inline-check"><input v-model="downloadImages" type="checkbox" /> 下载图片到 Attachments</label>
          <span v-if="lastExport" class="observer-result">新建 {{ lastExport.created?.length || 0 }} · 更新 {{ lastExport.updated?.length || 0 }} · 未变 {{ lastExport.unchanged?.length || 0 }} · 冲突 {{ lastExport.conflicts?.length || 0 }}</span>
        </div>
      </div>

      <div class="ai-kb-filters">
        <select v-model="filters.sourceType" class="ai-select" @change="loadItems"><option value="">全部来源</option><option value="feed">动态</option><option value="comment">评论</option><option value="user">用户</option><option value="topic">话题</option><option value="product">产品</option><option value="analysis">AI 分析</option><option value="markdown">外部文档</option><option value="note">笔记</option></select>
        <select v-model="filters.category" class="ai-select" @change="loadItems"><option value="">全部分类</option><option v-for="cat in categories" :key="cat.category" :value="cat.category">{{ cat.category || '未分类' }}（{{ cat.count }}）</option></select>
        <input v-model="filters.tag" class="ai-text-input" placeholder="按标签筛选" @keydown.enter="loadItems" />
        <select v-model="filters.timeRange" class="ai-select" @change="loadItems">
          <option value="">不限时间</option><option value="7">最近 7 天</option><option value="30">最近 30 天</option><option value="365">最近一年</option>
        </select>
        <button type="button" class="ai-mini-btn" @click="resetFilters">清除筛选</button>
        <button type="button" class="ai-mini-btn" @click="showCategoryManager = !showCategoryManager"><i class="fas fa-tags"></i> 分类管理</button>
      </div>
      <div v-if="showCategoryManager" class="ai-category-manager">
        <div v-for="cat in categories" :key="cat.category" class="category-row">
          <span>{{ cat.category || '未分类' }}（{{ cat.count }}）</span>
          <template v-if="cat.category && categoryRenameFrom === cat.category">
            <input v-model="categoryRenameTo" class="ai-text-input" placeholder="新的分类名称" @keydown.enter.prevent="applyRenameCategory" @keydown.esc.prevent="cancelRenameCategory" />
            <button type="button" class="ai-mini-btn" @click="applyRenameCategory">保存</button>
            <button type="button" class="ai-mini-btn" @click="cancelRenameCategory">取消</button>
          </template>
          <template v-else-if="cat.category">
            <button type="button" class="ai-mini-btn" @click="startRenameCategory(cat.category)"><i class="fas fa-pen"></i> 重命名</button>
            <button type="button" class="ai-mini-btn" @click="deleteCategory(cat.category)"><i class="fas fa-trash"></i> 清空分类</button>
          </template>
        </div>
        <p v-if="!categories.length" class="ai-muted">暂无分类</p>
      </div>

      <div class="ai-kb-body custom-scrollbar">
        <div v-if="loading" class="ai-loading-state"><i class="fas fa-spinner fa-spin"></i> 正在加载知识库…</div>
        <div v-else-if="searchOutcome" class="ai-kb-search-results">
          <div class="search-result-head">
            <span><i class="fas fa-magnifying-glass"></i> “{{ lastSearchQuery }}” 检索结果（{{ searchOutcome.hits.length }} 条）· {{ searchOutcome.mode === 'hybrid' ? '混合检索（FTS5 + 向量）' : '全文检索降级' }}</span>
            <button type="button" class="ai-mini-btn" @click="clearSearch">返回列表</button>
          </div>
          <p v-if="searchOutcome.warning" class="ai-kb-warning"><i class="fas fa-circle-info"></i> {{ searchOutcome.warning }}</p>
          <div v-for="hit in searchOutcome.hits" :key="hit.chunkId" class="ai-kb-hit" @click="openDetail(hit.itemId)">
            <div class="hit-head">
              <strong>{{ hit.title }}</strong>
              <span class="hit-score">综合 {{ (hit.score * 100).toFixed(0) }}%<template v-if="hit.semanticScore != null"> · 语义 {{ (hit.semanticScore * 100).toFixed(0) }}%</template> · 关键词 {{ (hit.keywordScore * 100).toFixed(0) }}%</span>
            </div>
            <p class="hit-snippet">{{ hit.content.slice(0, 240) }}{{ hit.content.length > 240 ? '…' : '' }}</p>
            <div class="hit-meta"><span>{{ sourceLabel(hit.sourceType) }}</span><span v-if="hit.author">{{ hit.author }}</span><span v-if="hit.sourceUrl">{{ hit.sourceUrl }}</span></div>
          </div>
          <div v-if="!searchOutcome.hits.length" class="ai-empty-state"><i class="fas fa-box-open"></i><p>没有找到相关知识条目。可尝试更换关键词、调整筛选条件，或先保存更多内容。</p></div>
        </div>
        <template v-else>
          <div v-if="!items.length" class="ai-empty-state">
            <i class="fas fa-book-bookmark"></i>
            <p>知识库还是空的。你可以在动态 AI 分析结果里点击“存知识库”，或从酷安收藏夹导入、新建笔记、导入 Markdown 文档。</p>
          </div>
          <div v-else class="ai-kb-grid">
            <article v-for="item in items" :key="item.id" class="ai-kb-card" @click="openDetail(item.id)">
              <div class="kb-card-head">
                <span class="kb-source-badge">{{ sourceLabel(item.sourceType) }}</span>
                <span v-if="item.category" class="kb-category-badge">{{ item.category }}</span>
                <span class="kb-card-time">{{ formatAiTime(item.savedAt) }}</span>
              </div>
              <h4 class="kb-card-title">{{ item.title }}</h4>
              <p class="kb-card-summary">{{ item.summary || item.content.slice(0, 160) }}</p>
              <div class="kb-card-tags"><span v-for="tag in item.tags.slice(0, 5)" :key="tag">#{{ tag }}</span></div>
              <div class="kb-card-foot">
                <span><i class="fas fa-user"></i> {{ item.author || '本地' }}</span>
                <span><i class="fas fa-layer-group"></i> {{ item.chunkCount }} 切片</span>
                <span v-if="item.embeddedCount > 0" class="is-embedded"><i class="fas fa-vector-square"></i> {{ item.embeddedCount }}</span>
              </div>
            </article>
          </div>
        </template>
      </div>
    </template>

    <template v-else>
      <div class="ai-kb-ask-wrap">
        <div class="ai-kb-ask-scroll custom-scrollbar" ref="askScrollRef">
          <div v-if="!askTurns.length && !askTask" class="ai-empty-state">
            <i class="fas fa-comments-question-check"></i>
            <p>向你的个人知识库提问。回答会优先基于已保存内容并附来源编号；没有检索到证据时会明确说明，不会凭空补充。</p>
            <div class="ai-kb-ask-examples">
              <button v-for="ex in askExamples" :key="ex" type="button" @click="askQuestion = ex; ask()">{{ ex }}</button>
            </div>
          </div>
          <template v-for="turn in askTurns" :key="turn.id">
            <div v-if="turn.role === 'user'" class="ai-message-row is-user"><div class="ai-message-bubble is-user">{{ turn.content }}</div></div>
            <div v-else class="ai-message-row is-assistant">
              <div class="ai-message-avatar"><i class="fas fa-robot"></i></div>
              <div class="ai-message-body">
                <AiResultView :content="turn.content" :reasoning="turn.reasoning" :sources="turn.sources" :show-actions="true" :can-save="true" @save="saveAskToKnowledge(turn.content, turn.sources || [])" />
                <div v-if="turn.meta?.retrievalMode" class="turn-meta">检索模式：{{ turn.meta.retrievalMode === 'hybrid' ? '混合检索' : '全文检索' }}<template v-if="turn.meta.retrievalWarning">（{{ turn.meta.retrievalWarning }}）</template></div>
              </div>
            </div>
          </template>
          <div v-if="askTask" class="ai-message-row is-assistant">
            <div class="ai-message-avatar"><i class="fas fa-robot"></i></div>
            <div class="ai-message-body">
              <AiToolSteps :steps="askTask.toolSteps" :stage="askTask.stage" :detail="askTask.detail" :active="askTask.status === 'running'" />
              <div v-if="askTask.status === 'running' && !askTask.content" class="ai-loading-state"><i class="fas fa-spinner fa-spin"></i> 正在检索个人知识库并生成回答…</div>
              <AiResultView v-if="askTask.content" :content="askTask.content" :reasoning="askTask.reasoning" :sources="askTask.sources" :loading="askTask.status === 'running' && !askTask.content" :show-actions="askTask.status === 'done'" :can-save="askTask.status === 'done'" @save="saveAskToKnowledge(askTask.content, askTask.sources || [])" />
              <div v-if="askTask.status === 'running'" class="ai-streaming-actions"><button type="button" class="ai-stop-btn" @click="stopAsk"><i class="fas fa-stop"></i> 停止</button></div>
              <div v-if="askTask.status === 'error'" class="ai-error-box"><i class="fas fa-circle-exclamation"></i> {{ askTask.error }}</div>
            </div>
          </div>
          <div v-if="askError" class="ai-error-box"><i class="fas fa-circle-exclamation"></i> {{ askError }}</div>
        </div>
        <div class="ai-kb-ask-composer">
          <div class="ai-kb-ask-filters">
            <span class="ai-muted">问答范围：</span>
            <select v-model="askFilters.sourceType" class="ai-select"><option value="">全部来源</option><option value="feed">动态</option><option value="comment">评论</option><option value="analysis">AI 分析</option><option value="markdown">外部文档</option><option value="note">笔记</option></select>
            <select v-model="askFilters.category" class="ai-select"><option value="">全部分类</option><option v-for="cat in categories" :key="cat.category" :value="cat.category">{{ cat.category || '未分类' }}</option></select>
            <button v-if="askTurns.length" type="button" class="ai-mini-btn" @click="startNewAsk">新对话</button>
          </div>
          <div class="ai-composer">
            <textarea v-model="askQuestion" class="ai-composer-input" rows="1" placeholder="例如：根据我的收藏，总结 Android 系统优化的主要方法" @keydown="handleAskKeydown"></textarea>
            <button v-if="askRunning" type="button" class="ai-send-btn is-stop" @click="stopAsk"><i class="fas fa-stop"></i></button>
            <button v-else type="button" class="ai-send-btn" :disabled="!askQuestion.trim() || !isAiBackendAvailable" @click="ask()"><i class="fas fa-arrow-up"></i></button>
          </div>
        </div>
      </div>
    </template>

    <!-- 新建/编辑模态 -->
    <div v-if="editorOpen" class="ai-modal-backdrop" @click.self="editorOpen = false">
      <div class="ai-modal ai-kb-editor-modal">
        <header class="ai-modal-head">
          <strong>{{ editorId ? '编辑知识条目' : '新建知识笔记' }}</strong>
          <button type="button" class="ai-icon-btn" aria-label="关闭" @click="editorOpen = false"><i class="fas fa-xmark"></i></button>
        </header>
        <div class="ai-modal-body custom-scrollbar">
          <label class="ai-field"><span>标题</span><input v-model="editor.title" class="ai-text-input" maxlength="200" placeholder="知识条目标题" /></label>
          <label class="ai-field"><span>正文（支持 Markdown）</span><textarea v-model="editor.content" class="ai-textarea" rows="9" placeholder="粘贴需要保存的内容或撰写笔记"></textarea></label>
          <div class="ai-field-row">
            <label class="ai-field"><span>来源类型</span>
              <select v-model="editor.sourceType" class="ai-select"><option value="note">笔记</option><option value="feed">动态</option><option value="comment">评论</option><option value="topic">话题</option><option value="user">用户</option><option value="product">产品</option><option value="analysis">AI 分析</option><option value="markdown">外部文档</option></select>
            </label>
            <label class="ai-field"><span>分类</span><input v-model="editor.category" class="ai-text-input" placeholder="例如 Android / 产品评测" /></label>
          </div>
          <div class="ai-field-row">
            <label class="ai-field"><span>标签（逗号分隔）</span><input v-model="editor.tagsText" class="ai-text-input" placeholder="Android, 系统优化" /></label>
            <label class="ai-field"><span>来源链接</span><input v-model="editor.sourceUrl" class="ai-text-input" placeholder="https://www.coolapk.com/feed/..." /></label>
          </div>
          <div class="ai-field-row">
            <label class="ai-field"><span>来源 ID</span><input v-model="editor.sourceId" class="ai-text-input" placeholder="动态 ID / 文件名" /></label>
            <label class="ai-field"><span>作者</span><input v-model="editor.author" class="ai-text-input" placeholder="作者/来源" /></label>
          </div>
          <label class="ai-field"><span>摘要（留空自动生成）</span><textarea v-model="editor.summary" class="ai-textarea" rows="3" placeholder="可选摘要"></textarea></label>
          <label class="ai-inline-check"><input v-model="editor.enrich" type="checkbox" /> 保存时调用模型自动生成摘要、标签与分类（未配置模型时本地降级）</label>
        </div>
        <footer class="ai-modal-foot">
          <button type="button" class="ai-mini-btn" @click="editorOpen = false">取消</button>
          <button type="button" class="ai-mini-primary" :disabled="editorSaving || !editor.content.trim()" @click="saveEditor"><i v-if="editorSaving" class="fas fa-spinner fa-spin"></i> 保存并入索引</button>
        </footer>
      </div>
    </div>

    <!-- 详情模态 -->
    <div v-if="detailItem" class="ai-modal-backdrop" @click.self="detailItem = null">
      <div class="ai-modal ai-kb-detail-modal">
        <header class="ai-modal-head">
          <strong>{{ detailItem.title }}</strong>
          <button type="button" class="ai-icon-btn" aria-label="关闭" @click="detailItem = null"><i class="fas fa-xmark"></i></button>
        </header>
        <div class="ai-modal-body custom-scrollbar">
          <div v-if="!detailEditing">
            <div class="detail-meta-row">
              <span class="kb-source-badge">{{ sourceLabel(detailItem.sourceType) }}</span>
              <span v-if="detailItem.category" class="kb-category-badge">{{ detailItem.category }}</span>
              <span class="ai-muted">保存于 {{ formatAiTime(detailItem.savedAt) }}<template v-if="detailItem.author"> · {{ detailItem.author }}</template></span>
            </div>
            <div class="detail-tags"><span v-for="tag in detailItem.tags" :key="tag">#{{ tag }}</span></div>
            <blockquote v-if="detailItem.summary" class="detail-summary">{{ detailItem.summary }}</blockquote>
            <AiResultView :content="detailItem.content" :show-actions="false" :can-export="false" />
            <div v-if="detailItem.analysis" class="detail-analysis">
              <h4>AI 分析结果</h4>
              <AiResultView :content="detailItem.analysis" :show-actions="false" :can-export="false" />
            </div>
            <p v-if="detailItem.sourceUrl" class="detail-source"><i class="fas fa-link"></i> <a :href="detailItem.sourceUrl" target="_blank" rel="noopener noreferrer">{{ detailItem.sourceUrl }}</a></p>
            <p class="ai-muted">索引：{{ detailItem.chunkCount }} 个切片，{{ detailItem.embeddedCount }} 个已生成向量。</p>
          </div>
          <template v-else>
            <label class="ai-field"><span>标题</span><input v-model="detailEdit.title" class="ai-text-input" /></label>
            <label class="ai-field"><span>正文</span><textarea v-model="detailEdit.content" class="ai-textarea" rows="10"></textarea></label>
            <div class="ai-field-row">
              <label class="ai-field"><span>分类</span><input v-model="detailEdit.category" class="ai-text-input" /></label>
              <label class="ai-field"><span>标签（逗号分隔）</span><input v-model="detailEdit.tagsText" class="ai-text-input" /></label>
            </div>
            <label class="ai-field"><span>摘要</span><textarea v-model="detailEdit.summary" class="ai-textarea" rows="3"></textarea></label>
            <label class="ai-field"><span>AI 分析（可选）</span><textarea v-model="detailEdit.analysis" class="ai-textarea" rows="5"></textarea></label>
          </template>
        </div>
        <footer class="ai-modal-foot">
          <template v-if="!detailEditing">
            <button type="button" class="ai-mini-btn danger" @click="deleteDetail"><i class="fas fa-trash"></i> 删除</button>
            <button type="button" class="ai-mini-btn" @click="exportSingleMarkdown(detailItem)"><i class="fas fa-download"></i> 导出 Markdown</button>
            <button type="button" class="ai-mini-btn" :disabled="!settings?.settings.vaultPath" @click="exportSingleObsidian(detailItem)"><i class="fas fa-folder-tree"></i> 写入 Obsidian</button>
            <button type="button" class="ai-mini-primary" @click="startDetailEdit(detailItem)"><i class="fas fa-pen"></i> 编辑</button>
          </template>
          <template v-else>
            <button type="button" class="ai-mini-btn" @click="detailEditing = false">取消</button>
            <button type="button" class="ai-mini-primary" :disabled="detailSaving" @click="saveDetailEdit"><i v-if="detailSaving" class="fas fa-spinner fa-spin"></i> 保存修改</button>
          </template>
        </footer>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, reactive, ref, watch } from 'vue';
import { useRouter } from 'vue-router';
import { AiApi, aiTaskStates, cancelAiTask, isAiBackendAvailable, normalizeAiError, registerAiTask } from '../../api/ai';
import type { AiSettingsStatus, AiSourceRef, KnowledgeDraft, KnowledgeItem, RetrievalOutcome } from '../../types/ai';
import { requestConfirmation } from '../../utils/confirm';
import { showToast } from '../../utils/toast';
import { exportTextFile, formatAiTime } from '../../utils/aiExport';
import AiResultView from './AiResultView.vue';
import AiToolSteps from './AiToolSteps.vue';

defineOptions({ name: 'AiKnowledgePanel' });

const router = useRouter();
const subTab = ref<'library' | 'ask'>('library');
const items = ref<KnowledgeItem[]>([]);
const total = ref(0);
const categories = ref<Array<{ category: string; count: number }>>([]);
const loading = ref(false);
const query = ref('');
const lastSearchQuery = ref('');
const searchOutcome = ref<RetrievalOutcome | null>(null);
const filters = reactive({ sourceType: '', category: '', tag: '', timeRange: '' });
const settings = ref<AiSettingsStatus | null>(null);
const embeddingStatus = ref<any>(null);
const busyImport = ref(false);
const busyIndex = ref(false);
const busyEmbedding = ref(false);
const busyExport = ref(false);
const downloadImages = ref(false);
const lastExport = ref<any>(null);
const showObsidianPanel = ref(false);
const showCategoryManager = ref(false);
const categoryRenameFrom = ref('');
const categoryRenameTo = ref('');

const editorOpen = ref(false);
const editorId = ref('');
const editorSaving = ref(false);
const editor = reactive({
  title: '', content: '', summary: '', sourceType: 'note', category: '', tagsText: '', sourceUrl: '', sourceId: '', author: '', enrich: false,
});

const detailItem = ref<KnowledgeItem | null>(null);
const detailEditing = ref(false);
const detailSaving = ref(false);
const detailEdit = reactive({ title: '', content: '', summary: '', category: '', tagsText: '', analysis: '' });

// Q&A
const askQuestion = ref('');
const askTurns = ref<Array<{ id: string; role: 'user' | 'assistant'; content: string; reasoning?: string; sources?: AiSourceRef[]; meta?: any }>>([]);
const askTaskId = ref('');
const askError = ref('');
const askConversationId = ref('');
const askFilters = reactive({ sourceType: '', category: '' });
const askScrollRef = ref<HTMLElement | null>(null);
const askExamples = [
  '根据我的收藏，总结 Android 系统优化的主要方法',
  '我收藏的手机评测中，哪些问题出现频率最高？',
  '比较我保存的两款手机的优缺点',
  '整理关于 Linux 桌面环境的知识',
  '找出之前收藏的相关评论',
  '根据已有资料生成一份研究报告',
];
let askWatched = '';
const askTask = computed(() => (askTaskId.value ? aiTaskStates[askTaskId.value] : null));
const askRunning = computed(() => askTask.value && (askTask.value.status === 'running' || askTask.value.status === 'starting'));

function sourceLabel(type: string): string {
  const map: Record<string, string> = {
    feed: '动态', comment: '评论', topic: '话题', user: '用户', product: '产品',
    analysis: 'AI 分析', report: '报告', markdown: '外部文档', note: '笔记',
  };
  return map[type] || type || '笔记';
}

function timeRangeToFromMs(range: string): number | undefined {
  const days = Number(range);
  return days > 0 ? Date.now() - days * 24 * 3600 * 1000 : undefined;
}

async function loadStatus() {
  if (!isAiBackendAvailable) return;
  try {
    settings.value = await AiApi.getSettings();
    embeddingStatus.value = await AiApi.embeddingStatus();
  } catch {
    // 忽略
  }
}

async function loadItems() {
  if (!isAiBackendAvailable) return;
  loading.value = true;
  try {
    const res = await AiApi.listKnowledge({
      sourceType: filters.sourceType || undefined,
      category: filters.category || undefined,
      tag: filters.tag.trim() || undefined,
      fromMs: timeRangeToFromMs(filters.timeRange),
      limit: 200,
    });
    items.value = res.items || [];
    total.value = res.total || 0;
    categories.value = res.categories || [];
    searchOutcome.value = null;
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  } finally {
    loading.value = false;
  }
}

async function doSearch() {
  const q = query.value.trim();
  if (!q) { await loadItems(); return; }
  loading.value = true;
  try {
    const outcome = await AiApi.searchKnowledge({
      query: q,
      sourceType: filters.sourceType || undefined,
      category: filters.category || undefined,
      tag: filters.tag.trim() || undefined,
      fromMs: timeRangeToFromMs(filters.timeRange),
      limit: 20,
    });
    searchOutcome.value = outcome;
    lastSearchQuery.value = q;
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  } finally {
    loading.value = false;
  }
}

function clearSearch() {
  query.value = '';
  searchOutcome.value = null;
  void loadItems();
}

function resetFilters() {
  filters.sourceType = '';
  filters.category = '';
  filters.tag = '';
  filters.timeRange = '';
  void loadItems();
}

async function refreshAll() {
  await Promise.all([loadItems(), loadStatus()]);
}

function openNewNote() {
  editorId.value = '';
  Object.assign(editor, { title: '', content: '', summary: '', sourceType: 'note', category: '', tagsText: '', sourceUrl: '', sourceId: '', author: '', enrich: true });
  editorOpen.value = true;
}

function toDraft(): KnowledgeDraft {
  return {
    id: editorId.value || undefined,
    title: editor.title.trim(),
    content: editor.content,
    summary: editor.summary.trim(),
    sourceType: editor.sourceType,
    category: editor.category.trim(),
    tags: editor.tagsText.split(/[,，]/).map((t) => t.trim()).filter(Boolean),
    sourceUrl: editor.sourceUrl.trim(),
    sourceId: editor.sourceId.trim(),
    author: editor.author.trim(),
    enrich: editor.enrich,
  };
}

async function saveEditor() {
  if (!editor.content.trim() && !editor.title.trim()) return;
  editorSaving.value = true;
  try {
    const res = await AiApi.saveKnowledge(toDraft());
    editorOpen.value = false;
    if (res.embeddingWarning) showToast(`已保存，但 Embedding 生成失败：${res.embeddingWarning}`, 'info', 5000);
    else showToast('已保存到知识库并建立索引', 'success');
    await refreshAll();
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  } finally {
    editorSaving.value = false;
  }
}

async function handleFileImport(event: Event) {
  const input = event.target as HTMLInputElement;
  const files = Array.from(input.files || []);
  input.value = '';
  if (!files.length) return;
  if (files.length > 30) { showToast('一次最多导入 30 个 Markdown 文件', 'error'); return; }
  busyImport.value = true;
  try {
    const payload = [];
    for (const file of files) {
      if (file.size > 5 * 1024 * 1024) { showToast(`${file.name} 超过 5MB，已跳过`, 'info'); continue; }
      payload.push({ name: file.name, content: await file.text() });
    }
    if (!payload.length) return;
    const res = await AiApi.importMarkdown(payload);
    showToast(`已导入 ${res.imported} 个文档${res.errors?.length ? `，${res.errors.length} 个失败` : ''}`, res.errors?.length ? 'info' : 'success', 5000);
    await refreshAll();
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  } finally {
    busyImport.value = false;
  }
}

async function importFavorites() {
  const ok = await requestConfirmation({
    title: '从酷安收藏夹导入',
    message: '将读取你当前账号的酷安动态收藏（默认最多 2 页），保存到本地个人知识库并生成摘要/标签（使用本地规则，不额外消耗模型额度）。是否继续？',
    confirmText: '开始导入',
  });
  if (!ok) return;
  busyImport.value = true;
  try {
    const res = await AiApi.importFavorites(2);
    showToast(`导入完成：新增 ${res.imported} 条，跳过已存在 ${res.skipped} 条${res.errors?.length ? `，${res.errors.length} 个错误` : ''}`, 'success', 5000);
    await refreshAll();
  } catch (err) {
    showToast(normalizeAiError(err), 'error', 6000);
  } finally {
    busyImport.value = false;
  }
}

async function reindexAll() {
  busyIndex.value = true;
  try {
    const res = await AiApi.reindexAll();
    showToast(`索引重建完成：${res.items || 0} 条资料，${res.chunks || 0} 个切片${res.embeddingError ? `；Embedding：${res.embeddingError}` : ''}`, res.embeddingError ? 'info' : 'success', 5000);
    await refreshAll();
  } catch (err) {
    showToast(normalizeAiError(err), 'error', 5000);
  } finally {
    busyIndex.value = false;
  }
}

async function buildEmbeddings() {
  busyEmbedding.value = true;
  try {
    const res = await AiApi.buildEmbeddings();
    showToast(`已生成 ${res.embedded || 0} 个切片的 Embedding（模型 ${res.model || ''}）`, 'success');
    await refreshAll();
  } catch (err) {
    showToast(normalizeAiError(err), 'error', 6000);
  } finally {
    busyEmbedding.value = false;
  }
}

async function clearEmbeddings() {
  const ok = await requestConfirmation({ title: '清除 Embedding 索引', message: '将清除所有本地向量，语义检索会降级为全文检索，可稍后重新生成。是否继续？', confirmText: '清除', danger: true });
  if (!ok) return;
  try {
    const res = await AiApi.clearEmbeddings();
    showToast(`已清除 ${res.cleared} 个切片向量`, 'success');
    await refreshAll();
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

function toggleObsidianPanel() {
  showObsidianPanel.value = !showObsidianPanel.value;
}

async function exportObsidian(force = false) {
  if (!settings.value?.settings.vaultPath) { showToast('请先到 AI 设置选择 Obsidian Vault 目录', 'info'); return; }
  busyExport.value = true;
  try {
    const res = await AiApi.obsidianExport(undefined, force, downloadImages.value);
    lastExport.value = res;
    if (res.conflicts?.length && !force) {
      const ok = await requestConfirmation({
        title: '检测到文件冲突',
        message: `Vault 中有 ${res.conflicts.length} 个同名文件不属于当前知识库条目，未覆盖。是否强制写入并覆盖这些文件？`,
        confirmText: '强制覆盖',
        danger: true,
      });
      if (ok) { await exportObsidian(true); return; }
    }
    showToast(`导出完成：新建 ${res.created?.length || 0}，更新 ${res.updated?.length || 0}，未变 ${res.unchanged?.length || 0}，冲突 ${res.conflicts?.length || 0}`, 'success', 5000);
  } catch (err) {
    showToast(normalizeAiError(err), 'error', 6000);
  } finally {
    busyExport.value = false;
  }
}

function startRenameCategory(category: string) {
  categoryRenameFrom.value = category;
  categoryRenameTo.value = category;
}
function cancelRenameCategory() {
  categoryRenameFrom.value = '';
  categoryRenameTo.value = '';
}
async function applyRenameCategory() {
  const from = categoryRenameFrom.value;
  const to = categoryRenameTo.value.trim();
  if (!from) return;
  if (!to) { showToast('分类名不能为空', 'error'); return; }
  try {
    if (to !== from) await AiApi.renameCategory(from, to);
    showToast('分类已重命名', 'success');
    cancelRenameCategory();
    await loadItems();
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function deleteCategory(category: string) {
  const ok = await requestConfirmation({ title: '清空分类', message: `将把分类“${category}”下的知识条目改为未分类（不会删除条目）。是否继续？`, confirmText: '确定', danger: true });
  if (!ok) return;
  try {
    await AiApi.deleteCategory(category);
    await loadItems();
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function openDetail(id: string) {
  try {
    const res = await AiApi.getKnowledge(id);
    detailItem.value = res.item;
    detailEditing.value = false;
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

function startDetailEdit(item: KnowledgeItem) {
  Object.assign(detailEdit, {
    title: item.title,
    content: item.content,
    summary: item.summary,
    category: item.category,
    tagsText: item.tags.join(', '),
    analysis: item.analysis || '',
  });
  detailEditing.value = true;
}

async function saveDetailEdit() {
  if (!detailItem.value) return;
  detailSaving.value = true;
  try {
    const res = await AiApi.updateKnowledge(detailItem.value.id, {
      title: detailEdit.title.trim(),
      content: detailEdit.content,
      summary: detailEdit.summary.trim(),
      category: detailEdit.category.trim(),
      tags: detailEdit.tagsText.split(/[,，]/).map((t) => t.trim()).filter(Boolean),
      analysis: detailEdit.analysis,
    });
    detailItem.value = res.item;
    detailEditing.value = false;
    showToast('已保存修改并更新索引', 'success');
    await loadItems();
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  } finally {
    detailSaving.value = false;
  }
}

async function deleteDetail() {
  if (!detailItem.value) return;
  const ok = await requestConfirmation({ title: '删除知识条目', message: `确定删除“${detailItem.value.title}”及其切片/向量索引吗？此操作不可恢复。`, confirmText: '删除', danger: true });
  if (!ok) return;
  try {
    await AiApi.deleteKnowledge(detailItem.value.id);
    detailItem.value = null;
    showToast('知识条目已删除', 'success');
    await loadItems();
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function exportSingleMarkdown(item: KnowledgeItem) {
  try {
    const res = await AiApi.obsidianExportMarkdown(item.id);
    const path = await exportTextFile(res.filename || `${item.id}.md`, res.markdown);
    if (path) showToast(`已导出：${path}`, 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function exportSingleObsidian(item: KnowledgeItem) {
  try {
    const res = await AiApi.obsidianExport([item.id], false, downloadImages.value);
    if (res.conflicts?.length) {
      const ok = await requestConfirmation({ title: '文件冲突', message: '目标文件同名但来自其他来源，是否强制覆盖？', confirmText: '覆盖', danger: true });
      if (ok) await AiApi.obsidianExport([item.id], true, downloadImages.value);
    }
    showToast('已写入 Obsidian Vault', 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

function saveAskToKnowledge(content: string, sources: AiSourceRef[]) {
  return (async () => {
    try {
      await AiApi.saveKnowledge({
        title: `知识库问答：${content.replace(/\s+/g, ' ').slice(0, 28)}`,
        content,
        sourceType: 'analysis',
        sourceId: askConversationId.value,
        tags: ['知识库问答'],
        category: 'AI 分析',
        enrich: false,
      });
      showToast('回答已保存到知识库', 'success');
    } catch (err) {
      showToast(normalizeAiError(err), 'error');
    }
  })();
}

function scrollAskBottom() {
  void nextTick(() => { if (askScrollRef.value) askScrollRef.value.scrollTop = askScrollRef.value.scrollHeight; });
}

async function ask() {
  const question = askQuestion.value.trim();
  if (!question || askRunning.value) return;
  if (!isAiBackendAvailable) { showToast('当前环境未启用本地 AI 后端', 'error'); return; }
  askError.value = '';
  askQuestion.value = '';
  askTurns.value.push({ id: `user_${Date.now()}`, role: 'user', content: question });
  scrollAskBottom();
  try {
    const res = await AiApi.startKnowledgeQa({
      question,
      conversationId: askConversationId.value || undefined,
      sourceType: askFilters.sourceType || undefined,
      category: askFilters.category || undefined,
    });
    if (res.conversationId) askConversationId.value = res.conversationId;
    if (res.taskId) {
      askTaskId.value = res.taskId;
      askWatched = res.taskId;
      registerAiTask(res.taskId, res.conversationId || askConversationId.value, 'knowledge_qa');
    }
  } catch (err) {
    askQuestion.value = question;
    askError.value = normalizeAiError(err);
  }
}

function handleAskKeydown(event: KeyboardEvent) {
  if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
    event.preventDefault();
    void ask();
  }
}

function stopAsk() {
  if (askTask.value) void cancelAiTask(askTask.value.taskId);
}

function startNewAsk() {
  askConversationId.value = '';
  askTurns.value = [];
  askTaskId.value = '';
  askError.value = '';
}

watch(
  () => askTask.value?.status,
  async (status) => {
    const task = askTask.value;
    if (!task || !status) return;
    if (status === 'done') {
      askTurns.value.push({
        id: task.messageId || `assistant_${Date.now()}`,
        role: 'assistant',
        content: task.content,
        reasoning: task.reasoning,
        sources: task.sources,
        meta: task.analysisMeta || task.extra,
      });
      delete aiTaskStates[task.taskId];
      askTaskId.value = '';
      scrollAskBottom();
    } else if (status === 'cancelled') {
      if (task.content) askTurns.value.push({ id: `assistant_${Date.now()}`, role: 'assistant', content: task.content, reasoning: task.reasoning, sources: task.sources });
      delete aiTaskStates[task.taskId];
      askTaskId.value = '';
    }
  },
);
watch(() => askTask.value?.content, scrollAskBottom);

onMounted(async () => {
  await refreshAll();
});
</script>

<style scoped>
.ai-knowledge-panel { height: 100%; min-height: 0; display: flex; flex-direction: column; background: var(--background-secondary); border: 1px solid var(--border-light); border-radius: 14px; overflow: hidden; }
.ai-kb-topbar { display: flex; align-items: center; justify-content: space-between; gap: 10px; flex-wrap: wrap; padding: 10px 14px; background: var(--surface); border-bottom: 1px solid var(--border-light); }
.ai-kb-tabs { display: inline-flex; gap: 4px; background: var(--surface-hover); padding: 3px; border-radius: 10px; }
.ai-kb-tabs button { border: 0; background: transparent; color: var(--text-secondary); border-radius: 8px; padding: 6px 12px; font: inherit; font-size: 13px; cursor: pointer; display: inline-flex; align-items: center; gap: 6px; }
.ai-kb-tabs button.active { background: var(--surface); color: var(--brand-primary); font-weight: 600; box-shadow: 0 1px 4px rgba(0,0,0,.08); }
.ai-kb-stats { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; font-size: 12px; color: var(--text-secondary); }
.ai-kb-mode-badge { padding: 2px 8px; border-radius: 999px; background: color-mix(in srgb, #f59e0b 15%, transparent); color: #b45309; font-size: 11px; }
.ai-kb-mode-badge.is-hybrid { background: color-mix(in srgb, var(--brand-primary) 14%, transparent); color: var(--brand-primary); }
.ai-kb-banner { margin: 10px 14px 0; padding: 9px 12px; border-radius: 10px; font-size: 12px; }
.ai-kb-banner.is-warning { background: color-mix(in srgb, #f59e0b 12%, var(--surface)); border: 1px solid color-mix(in srgb, #f59e0b 35%, var(--border-light)); color: #92400e; }
.ai-kb-toolbar { padding: 10px 14px; display: flex; flex-direction: column; gap: 8px; }
.ai-kb-search { display: flex; align-items: center; gap: 6px; border: 1px solid var(--border-light); border-radius: 11px; background: var(--surface); padding: 0 8px 0 11px; }
.ai-kb-search input { flex: 1; min-width: 0; border: 0; background: transparent; outline: none; padding: 9px 0; font: inherit; font-size: 13px; color: var(--text-primary); }
.ai-kb-actions { display: flex; gap: 6px; flex-wrap: wrap; }
.ai-mini-btn { display: inline-flex; align-items: center; gap: 5px; padding: 6px 10px; border-radius: 8px; border: 1px solid var(--border-light); background: var(--surface); color: var(--text-secondary); font: inherit; font-size: 12px; cursor: pointer; white-space: nowrap; }
.ai-mini-btn:hover:not(:disabled) { color: var(--brand-primary); border-color: var(--brand-primary); background: var(--brand-soft); }
.ai-mini-btn:disabled { opacity: .5; cursor: default; }
.ai-mini-btn.danger { color: var(--danger, #e5484d); }
.ai-mini-primary { display: inline-flex; align-items: center; gap: 5px; padding: 6px 12px; border-radius: 8px; border: 0; background: var(--brand-primary); color: #fff; font: inherit; font-size: 12px; font-weight: 600; cursor: pointer; white-space: nowrap; }
.ai-mini-primary:disabled { opacity: .5; cursor: default; }
.file-btn { cursor: pointer; }
.ai-icon-btn { width: 30px; height: 30px; display: inline-flex; align-items: center; justify-content: center; border: 0; border-radius: 8px; background: transparent; color: var(--text-secondary); cursor: pointer; }
.ai-icon-btn:hover { background: var(--surface-hover); color: var(--brand-primary); }
.ai-kb-observer-panel { margin: 0 14px 8px; padding: 10px 12px; border: 1px dashed var(--border); border-radius: 11px; background: var(--surface); display: flex; flex-direction: column; gap: 8px; font-size: 12px; color: var(--text-secondary); }
.observer-line { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
.observer-line code { background: var(--surface-hover); padding: 2px 6px; border-radius: 6px; word-break: break-all; }
.observer-actions { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.observer-result { color: var(--brand-primary); }
.ai-kb-filters { display: flex; gap: 8px; flex-wrap: wrap; padding: 0 14px 10px; align-items: center; }
.ai-select, .ai-text-input, .ai-textarea { border: 1px solid var(--border-light); border-radius: 8px; background: var(--surface); color: var(--text-primary); font: inherit; font-size: 12px; padding: 7px 9px; outline: none; min-width: 0; box-sizing: border-box; }
.ai-select:focus, .ai-text-input:focus, .ai-textarea:focus { border-color: var(--brand-primary); }
.ai-textarea { width: 100%; resize: vertical; line-height: 1.6; font-family: inherit; }
.ai-category-manager { margin: 0 14px 8px; padding: 8px 10px; background: var(--surface); border: 1px solid var(--border-light); border-radius: 10px; display: flex; flex-wrap: wrap; gap: 8px; align-items: center; font-size: 12px; }
.category-row { display: inline-flex; align-items: center; gap: 4px; background: var(--surface-hover); border-radius: 8px; padding: 3px 4px 3px 9px; }
.ai-kb-body { flex: 1; min-height: 0; overflow-y: auto; padding: 0 14px 14px; }
.ai-loading-state { display: flex; align-items: center; gap: 8px; padding: 20px; color: var(--text-secondary); font-size: 13px; justify-content: center; }
.ai-empty-state { display: flex; flex-direction: column; align-items: center; gap: 10px; padding: 44px 20px; text-align: center; color: var(--text-tertiary); font-size: 13px; line-height: 1.7; }
.ai-empty-state > i { font-size: 30px; opacity: .5; }
.ai-empty-state p { max-width: 520px; margin: 0; }
.ai-kb-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(260px, 1fr)); gap: 10px; }
.ai-kb-card { background: var(--surface); border: 1px solid var(--border-light); border-radius: 12px; padding: 12px; cursor: pointer; display: flex; flex-direction: column; gap: 6px; transition: all .15s; }
.ai-kb-card:hover { border-color: var(--brand-primary); box-shadow: 0 4px 16px rgba(0,0,0,.06); transform: translateY(-1px); }
.kb-card-head { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; font-size: 11px; }
.kb-source-badge { background: var(--brand-soft); color: var(--brand-primary); padding: 2px 7px; border-radius: 999px; font-weight: 600; }
.kb-category-badge { background: var(--surface-hover); color: var(--text-secondary); padding: 2px 7px; border-radius: 999px; }
.kb-card-time { margin-left: auto; color: var(--text-tertiary); }
.kb-card-title { margin: 0; font-size: 14px; color: var(--text-primary); line-height: 1.45; display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
.kb-card-summary { margin: 0; font-size: 12px; color: var(--text-secondary); line-height: 1.55; display: -webkit-box; -webkit-line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; }
.kb-card-tags { display: flex; flex-wrap: wrap; gap: 4px; font-size: 11px; color: var(--brand-primary); min-height: 16px; }
.kb-card-foot { display: flex; gap: 10px; flex-wrap: wrap; font-size: 11px; color: var(--text-tertiary); margin-top: 2px; }
.kb-card-foot .is-embedded { color: var(--brand-primary); }
.ai-kb-search-results { display: flex; flex-direction: column; gap: 8px; }
.search-result-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; font-size: 12px; color: var(--text-secondary); margin-bottom: 2px; }
.ai-kb-warning { margin: 0; padding: 8px 10px; border-radius: 9px; background: color-mix(in srgb, #f59e0b 10%, var(--surface)); border: 1px solid color-mix(in srgb, #f59e0b 30%, var(--border-light)); color: #92400e; font-size: 12px; line-height: 1.5; }
.ai-kb-hit { background: var(--surface); border: 1px solid var(--border-light); border-radius: 11px; padding: 10px 12px; cursor: pointer; display: flex; flex-direction: column; gap: 5px; }
.ai-kb-hit:hover { border-color: var(--brand-primary); }
.hit-head { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; font-size: 13px; }
.hit-head strong { color: var(--text-primary); }
.hit-score { font-size: 11px; color: var(--brand-primary); margin-left: auto; }
.hit-snippet { margin: 0; font-size: 12px; color: var(--text-secondary); line-height: 1.6; }
.hit-meta { display: flex; gap: 8px; flex-wrap: wrap; font-size: 11px; color: var(--text-tertiary); }
.ai-kb-ask-wrap { flex: 1; min-height: 0; display: flex; flex-direction: column; }
.ai-kb-ask-scroll { flex: 1; min-height: 0; overflow-y: auto; padding: 16px 14px; display: flex; flex-direction: column; gap: 14px; }
.ai-kb-ask-examples { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; width: min(680px, 100%); margin-top: 6px; }
.ai-kb-ask-examples button { text-align: left; border: 1px solid var(--border-light); background: var(--surface); color: var(--text-secondary); border-radius: 10px; padding: 9px 11px; font: inherit; font-size: 12px; line-height: 1.5; cursor: pointer; }
.ai-kb-ask-examples button:hover { border-color: var(--brand-primary); color: var(--brand-primary); background: var(--brand-soft); }
.ai-message-row { display: flex; gap: 10px; }
.ai-message-row.is-user { justify-content: flex-end; }
.ai-message-bubble.is-user { max-width: min(80%, 640px); background: var(--brand-primary); color: #fff; border-radius: 16px 16px 4px 16px; padding: 10px 14px; font-size: 14px; line-height: 1.6; white-space: pre-wrap; word-break: break-word; }
.ai-message-row.is-assistant { align-items: flex-start; }
.ai-message-avatar { width: 30px; height: 30px; border-radius: 10px; display: grid; place-items: center; background: var(--brand-soft); color: var(--brand-primary); flex: 0 0 30px; font-size: 14px; margin-top: 2px; }
.ai-message-body { flex: 1; min-width: 0; background: var(--surface); border: 1px solid var(--border-light); border-radius: 4px 16px 16px 16px; padding: 12px 14px; display: flex; flex-direction: column; gap: 8px; }
.turn-meta { font-size: 11px; color: var(--text-tertiary); }
.ai-kb-ask-composer { padding: 10px 14px 12px; background: var(--surface); border-top: 1px solid var(--border-light); display: flex; flex-direction: column; gap: 8px; }
.ai-kb-ask-filters { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; font-size: 12px; }
.ai-composer { display: flex; align-items: flex-end; gap: 8px; border: 1px solid var(--border-light); background: var(--background-secondary); border-radius: 16px; padding: 8px; }
.ai-composer-input { flex: 1; min-width: 0; border: 0; background: transparent; outline: none; resize: none; font: inherit; font-size: 14px; line-height: 1.6; color: var(--text-primary); padding: 2px 4px; max-height: 120px; }
.ai-send-btn { width: 34px; height: 34px; flex: 0 0 34px; border: 0; border-radius: 11px; background: var(--brand-primary); color: #fff; display: grid; place-items: center; cursor: pointer; }
.ai-send-btn:disabled { opacity: .45; cursor: default; }
.ai-send-btn.is-stop { background: var(--danger, #e5484d); }
.ai-stop-btn { display: inline-flex; align-items: center; gap: 6px; border: 1px solid color-mix(in srgb, var(--danger, #e5484d) 45%, var(--border-light)); color: var(--danger, #e5484d); background: transparent; border-radius: 9px; padding: 5px 10px; font: inherit; font-size: 12px; cursor: pointer; }
.ai-error-box { display: flex; align-items: center; gap: 8px; background: color-mix(in srgb, var(--danger, #e5484d) 9%, var(--surface)); border: 1px solid color-mix(in srgb, var(--danger, #e5484d) 35%, var(--border-light)); color: var(--danger, #e5484d); border-radius: 10px; padding: 9px 12px; font-size: 13px; }
.ai-streaming-actions { display: flex; }
.ai-muted { color: var(--text-tertiary); font-size: 12px; }
.ai-link-btn { color: var(--brand-primary); text-decoration: underline; font-size: 12px; }
.ai-empty-state .ai-kb-ask-examples { margin-top: 8px; }

/* Modal */
.ai-modal-backdrop { position: fixed; inset: 0; z-index: 1200; background: rgba(0,0,0,.42); display: flex; align-items: center; justify-content: center; padding: 16px; }
.ai-modal { width: min(720px, 100%); max-height: min(88vh, 860px); background: var(--surface); border-radius: 16px; box-shadow: 0 24px 60px rgba(0,0,0,.32); display: flex; flex-direction: column; overflow: hidden; border: 1px solid var(--border-light); }
.ai-kb-detail-modal { width: min(780px, 100%); }
.ai-modal-head { display: flex; align-items: center; justify-content: space-between; gap: 10px; padding: 13px 16px; border-bottom: 1px solid var(--border-light); }
.ai-modal-head strong { font-size: 15px; color: var(--text-primary); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.ai-modal-body { flex: 1; min-height: 0; overflow-y: auto; padding: 14px 16px; display: flex; flex-direction: column; gap: 10px; }
.ai-modal-foot { padding: 11px 16px; border-top: 1px solid var(--border-light); display: flex; justify-content: flex-end; gap: 8px; flex-wrap: wrap; background: var(--surface); }
.ai-field { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--text-secondary); flex: 1; min-width: 0; }
.ai-field-row { display: flex; gap: 10px; flex-wrap: wrap; }
.ai-inline-check { display: inline-flex; align-items: center; gap: 5px; font-size: 12px; color: var(--text-secondary); cursor: pointer; }
.detail-meta-row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; font-size: 12px; }
.detail-tags { display: flex; flex-wrap: wrap; gap: 6px; font-size: 12px; color: var(--brand-primary); }
.detail-summary { margin: 4px 0; padding: 9px 12px; background: var(--brand-soft); border-left: 3px solid var(--brand-primary); border-radius: 0 9px 9px 0; font-size: 13px; color: var(--text-secondary); line-height: 1.6; white-space: pre-wrap; }
.detail-analysis { border-top: 1px dashed var(--border-light); padding-top: 10px; }
.detail-analysis h4 { margin: 0 0 6px; font-size: 13px; color: var(--text-primary); }
.detail-source { font-size: 12px; color: var(--text-secondary); word-break: break-all; }
.detail-source a { color: var(--brand-primary); }
@media (max-width: 760px) {
  .ai-kb-ask-examples { grid-template-columns: 1fr; }
  .ai-kb-toolbar { padding: 8px 10px; }
  .ai-kb-filters, .ai-kb-body { padding-left: 10px; padding-right: 10px; }
  .ai-kb-body { padding-bottom: 10px; }
  .ai-modal { max-height: 92vh; }
}
</style>
