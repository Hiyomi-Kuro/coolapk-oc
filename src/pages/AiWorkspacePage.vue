<template>
  <div class="ai-workspace-page">
    <header class="ai-workspace-header">
      <div class="ai-workspace-brand">
        <span class="ai-brand-mark"><i class="fas fa-wand-magic-sparkles"></i></span>
        <div>
          <h1>Coolapk AI 工作台</h1>
          <p>对话 · 分析 · 搜索 · 知识库 · 创作 · 研究 · 追踪 · 信息流</p>
        </div>
      </div>
      <div class="ai-workspace-header-actions">
        <button type="button" class="ai-header-tab-btn" :class="{ active: activeTab === 'tracking' }" title="通知中心" @click="setTab('tracking')">
          <i class="fas fa-bell"></i><span v-if="unread > 0" class="ai-header-badge">{{ unread > 99 ? '99+' : unread }}</span>
        </button>
        <router-link to="/settings/ai" class="ai-header-tab-btn"><i class="fas fa-gear"></i> AI 设置</router-link>
        <router-link to="/" class="ai-header-tab-btn"><i class="fas fa-house"></i> 返回酷安</router-link>
      </div>
    </header>

    <nav class="ai-workspace-tabs custom-scrollbar" aria-label="AI 功能导航">
      <button
        v-for="tab in tabs"
        :key="tab.id"
        type="button"
        class="ai-workspace-tab"
        :class="{ active: activeTab === tab.id }"
        @click="setTab(tab.id)"
      >
        <i :class="tab.icon"></i>
        <span>{{ tab.label }}</span>
        <span v-if="tab.id === 'tracking' && unread > 0" class="tab-unread">{{ unread > 99 ? '99+' : unread }}</span>
      </button>
    </nav>

    <div class="ai-workspace-body">
      <KeepAlive>
        <component :is="activeComponent" :key="activeTab" />
      </KeepAlive>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, onUnmounted, ref, watch } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import { getAiUnreadCount, onAiUnreadChange } from '../api/ai';
import { usePageTabTitle } from '../composables/usePageTabTitle';

const AiChatPanel = defineAsyncComponent(() => import('../components/ai/AiChatPanel.vue'));
const AiSearchPanel = defineAsyncComponent(() => import('../components/ai/AiSearchPanel.vue'));
const AiKnowledgePanel = defineAsyncComponent(() => import('../components/ai/AiKnowledgePanel.vue'));
const AiCreationPanel = defineAsyncComponent(() => import('../components/ai/AiCreationPanel.vue'));
const AiResearchPanel = defineAsyncComponent(() => import('../components/ai/AiResearchPanel.vue'));
const AiReportsPanel = defineAsyncComponent(() => import('../components/ai/AiReportsPanel.vue'));
const AiTrackingPanel = defineAsyncComponent(() => import('../components/ai/AiTrackingPanel.vue'));
const AiFeedPanel = defineAsyncComponent(() => import('../components/ai/AiFeedPanel.vue'));
const AiButtonsPanel = defineAsyncComponent(() => import('../components/ai/AiButtonsPanel.vue'));

const route = useRoute();
const router = useRouter();
const tabs = [
  { id: 'chat', label: 'AI 对话', icon: 'fas fa-comments' },
  { id: 'search', label: '智能搜索', icon: 'fas fa-magnifying-glass-chart' },
  { id: 'knowledge', label: '知识库', icon: 'fas fa-book-bookmark' },
  { id: 'creation', label: '创作中心', icon: 'fas fa-pen-nib' },
  { id: 'research', label: '产品研究', icon: 'fas fa-microscope' },
  { id: 'reports', label: '研究报告', icon: 'fas fa-file-signature' },
  { id: 'tracking', label: '追踪通知', icon: 'fas fa-satellite-dish' },
  { id: 'feed', label: 'AI 信息流', icon: 'fas fa-rss' },
  { id: 'buttons', label: 'AI 按钮管理', icon: 'fas fa-wand-magic-sparkles' },
];
const componentMap: Record<string, any> = {
  chat: AiChatPanel,
  search: AiSearchPanel,
  knowledge: AiKnowledgePanel,
  creation: AiCreationPanel,
  research: AiResearchPanel,
  reports: AiReportsPanel,
  tracking: AiTrackingPanel,
  feed: AiFeedPanel,
  buttons: AiButtonsPanel,
};
const validIds = new Set(tabs.map((t) => t.id));
const routeTab = computed(() => {
  const raw = String(route.query.tab || '');
  return validIds.has(raw) ? raw : 'chat';
});
const activeTab = ref(routeTab.value);
const activeComponent = computed(() => componentMap[activeTab.value] || AiChatPanel);
const unread = ref(getAiUnreadCount());
let stopUnread: (() => void) | null = null;

usePageTabTitle(computed(() => `AI · ${tabs.find((t) => t.id === activeTab.value)?.label || '工作台'}`));

function setTab(tab: string) {
  if (!validIds.has(tab)) return;
  activeTab.value = tab;
  if (String(route.query.tab || '') !== tab) {
    void router.replace({ path: '/ai', query: { ...route.query, tab } });
  }
}

watch(routeTab, (tab) => {
  if (tab !== activeTab.value) activeTab.value = tab;
});

onMounted(() => {
  stopUnread = onAiUnreadChange((count) => { unread.value = count; });
});
onUnmounted(() => { stopUnread?.(); });
</script>

<style scoped>
.ai-workspace-page { height: 100%; min-height: 0; display: flex; flex-direction: column; background: var(--background-secondary); box-sizing: border-box; padding: 12px 16px 14px; gap: 10px; overflow: hidden; }
.ai-workspace-header { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; flex: 0 0 auto; }
.ai-workspace-brand { display: flex; align-items: center; gap: 10px; min-width: 0; }
.ai-brand-mark { width: 38px; height: 38px; border-radius: 12px; display: grid; place-items: center; background: linear-gradient(135deg, var(--brand-primary), #8b5cf6); color: #fff; font-size: 17px; flex: 0 0 38px; box-shadow: 0 6px 16px color-mix(in srgb, var(--brand-primary) 25%, transparent); }
.ai-workspace-brand h1 { margin: 0; font-size: 18px; color: var(--text-primary); line-height: 1.3; }
.ai-workspace-brand p { margin: 1px 0 0; font-size: 11.5px; color: var(--text-tertiary); }
.ai-workspace-header-actions { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
.ai-header-tab-btn { position: relative; display: inline-flex; align-items: center; gap: 5px; border: 1px solid var(--border-light); background: var(--surface); color: var(--text-secondary); border-radius: 9px; padding: 6px 10px; font: inherit; font-size: 12px; text-decoration: none; cursor: pointer; }
.ai-header-tab-btn:hover, .ai-header-tab-btn.active { color: var(--brand-primary); border-color: var(--brand-primary); background: var(--brand-soft); }
.ai-header-badge { position: absolute; top: -6px; right: -6px; min-width: 16px; height: 16px; padding: 0 4px; border-radius: 999px; background: var(--danger, #e5484d); color: #fff; font-size: 10px; display: inline-grid; place-items: center; }
.ai-workspace-tabs { display: flex; gap: 6px; overflow-x: auto; flex: 0 0 auto; padding-bottom: 2px; }
.ai-workspace-tab { display: inline-flex; align-items: center; gap: 6px; padding: 7px 12px; border-radius: 10px; border: 1px solid var(--border-light); background: var(--surface); color: var(--text-secondary); font: inherit; font-size: 12.5px; cursor: pointer; white-space: nowrap; flex: 0 0 auto; transition: all .15s; }
.ai-workspace-tab:hover { color: var(--brand-primary); border-color: var(--brand-primary); }
.ai-workspace-tab.active { background: var(--brand-primary); color: #fff; border-color: var(--brand-primary); font-weight: 600; box-shadow: 0 3px 10px color-mix(in srgb, var(--brand-primary) 25%, transparent); }
.tab-unread { min-width: 16px; height: 16px; padding: 0 4px; border-radius: 999px; background: var(--danger, #e5484d); color: #fff; font-size: 10px; display: inline-grid; place-items: center; }
.ai-workspace-tab.active .tab-unread { background: rgba(255,255,255,.28); }
.ai-workspace-body { flex: 1; min-height: 0; overflow: hidden; }
.ai-workspace-body > :deep(*) { height: 100%; }
@media (max-width: 760px) {
  .ai-workspace-page { padding: 8px 8px 10px; gap: 8px; }
  .ai-workspace-brand h1 { font-size: 16px; }
  .ai-brand-mark { width: 32px; height: 32px; flex-basis: 32px; font-size: 14px; border-radius: 10px; }
  .ai-workspace-brand p { display: none; }
  .ai-header-tab-btn span span { display: none; }
}
</style>
