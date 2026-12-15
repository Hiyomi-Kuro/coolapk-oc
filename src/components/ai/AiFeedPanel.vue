<template>
  <div class="ai-feed-panel" :class="{ 'is-embedded': embedded }">
    <div class="ai-feed-top">
      <div class="ai-feed-title-wrap">
        <strong><i class="fas fa-wand-magic-sparkles"></i> AI 信息流</strong>
        <span class="ai-feed-note">推荐理由由内容与你的兴趣/追踪配置生成，可随时切回原版酷安首页</span>
      </div>
      <div class="ai-feed-actions">
        <button type="button" class="ai-mini-btn" @click="showInterests = !showInterests"><i class="fas fa-heart"></i> 兴趣偏好</button>
        <button type="button" class="ai-mini-btn ai-primary-outline" :disabled="refreshing || !isAiBackendAvailable" @click="refreshFeed(false)">
          <i class="fas fa-rotate" :class="{ 'fa-spin': refreshing }"></i> {{ refreshing ? '正在刷新…' : '刷新推荐' }}
        </button>
      </div>
    </div>

    <div v-if="showInterests" class="ai-interest-panel">
      <div class="interest-add-row">
        <input v-model="newInterest" class="ai-text-input" placeholder="添加兴趣关键词或话题，例如：Android 系统优化" @keydown.enter="addInterest" />
        <button type="button" class="ai-mini-btn" :disabled="!newInterest.trim()" @click="addInterest"><i class="fas fa-plus"></i> 添加兴趣</button>
        <span class="ai-muted">兴趣会用于信息流打分与刷新候选；追踪任务会在设置中单独管理。</span>
      </div>
      <div v-if="interests.length" class="interest-chips">
        <span v-for="item in interests" :key="item.id" class="interest-chip">
          {{ item.value }}
          <button type="button" aria-label="删除兴趣" @click="removeInterest(item.id)"><i class="fas fa-xmark"></i></button>
        </span>
      </div>
      <p v-else class="ai-muted">还没有手动兴趣偏好。刷新时会根据追踪任务与通用技术话题生成候选。</p>
    </div>

    <div class="ai-feed-tabs">
      <button v-for="tab in categoryTabs" :key="tab.id" type="button" :class="{ active: category === tab.id }" @click="category = tab.id">
        {{ tab.label }}<span v-if="countFor(tab.id)">{{ countFor(tab.id) }}</span>
      </button>
    </div>

    <div class="ai-feed-scroll custom-scrollbar">
      <div v-if="error" class="ai-error-box"><i class="fas fa-circle-exclamation"></i> {{ error }}<button type="button" class="ai-mini-btn" @click="refreshFeed(true)">重试</button></div>
      <div v-if="loading" class="ai-loading-state"><i class="fas fa-spinner fa-spin"></i> 加载 AI 信息流…</div>
      <div v-else-if="!filteredItems.length" class="ai-empty-state">
        <i class="fas fa-rss"></i>
        <p>{{ items.length ? '此分类暂无推荐内容，切换其他分类看看。' : '还没有 AI 推荐内容。点击“刷新推荐”，Agent 会读取关注时间线、热门内容、追踪任务与兴趣关键词，合并去重后生成带推荐理由的信息流。' }}</p>
        <button v-if="!items.length" type="button" class="ai-primary-btn" :disabled="refreshing || !isAiBackendAvailable" @click="refreshFeed(true)"><i class="fas fa-wand-magic-sparkles"></i> 生成我的 AI 信息流</button>
      </div>
      <div v-else class="ai-feed-list">
        <article v-for="item in filteredItems" :key="item.feedId" class="ai-feed-card" @click="openFeed(item.feedId)">
          <div class="feed-card-top">
            <span class="feed-category-badge" :class="`cat-${item.category}`">{{ categoryLabel(item.category) }}</span>
            <span class="feed-score" title="综合排序分数（来源权重 + 内容质量 + 时效 + 兴趣匹配）">{{ (item.score * 100).toFixed(0) }} 分</span>
            <span class="feed-time">{{ feedTime(item) }}</span>
          </div>
          <h4 class="feed-card-title">{{ item.title || item.summary || '无标题动态' }}</h4>
          <p class="feed-card-summary">{{ item.summary }}</p>
          <div class="feed-reason"><i class="fas fa-lightbulb"></i> {{ item.reason }}</div>
          <div class="feed-card-foot">
            <span class="feed-author"><i class="fas fa-user"></i> {{ item.author || '酷安用户' }}</span>
            <span v-if="item.feed?.likenum" class="feed-stat"><i class="far fa-thumbs-up"></i> {{ item.feed.likenum }}</span>
            <span v-if="item.feed?.replynum" class="feed-stat"><i class="far fa-comment"></i> {{ item.feed.replynum }}</span>
            <div class="feed-card-actions">
              <button type="button" class="ai-mini-btn" @click.stop="openFeed(item.feedId)"><i class="fas fa-arrow-up-right-from-square"></i> 打开</button>
              <button type="button" class="ai-mini-btn" @click.stop="saveToKnowledge(item)"><i class="far fa-bookmark"></i> 存知识库</button>
              <button type="button" class="ai-mini-btn" title="不感兴趣，降低类似内容" @click.stop="notInterested(item)"><i class="fas fa-eye-slash"></i></button>
            </div>
          </div>
        </article>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { useRouter } from 'vue-router';
import { AiApi, isAiBackendAvailable, normalizeAiError } from '../../api/ai';
import type { AiFeedRecommendation, AiInterest } from '../../types/ai';
import { showToast } from '../../utils/toast';
import { formatAiTime } from '../../utils/aiExport';

defineOptions({ name: 'AiFeedPanel' });

const props = withDefaults(defineProps<{ embedded?: boolean }>(), { embedded: false });
const router = useRouter();
const items = ref<AiFeedRecommendation[]>([]);
const interests = ref<AiInterest[]>([]);
const loading = ref(false);
const refreshing = ref(false);
const error = ref('');
const category = ref('all');
const showInterests = ref(false);
const newInterest = ref('');

const categoryTabs = [
  { id: 'all', label: '全部' },
  { id: 'ai_recommended', label: 'AI 推荐' },
  { id: 'high_value', label: '高价值动态' },
  { id: 'followed_topic', label: '关注话题' },
  { id: 'tech_discussion', label: '技术讨论' },
  { id: 'product_news', label: '产品动态' },
  { id: 'latest', label: '最新快讯' },
];

const filteredItems = computed(() => {
  if (category.value === 'all') return items.value;
  return items.value.filter((item) => item.category === category.value);
});

function categoryLabel(cat: string): string {
  return ({ ai_recommended: 'AI 推荐', high_value: '高价值', followed_topic: '关注话题', tech_discussion: '技术讨论', product_news: '产品动态', latest: '最新快讯' } as Record<string, string>)[cat] || 'AI 推荐';
}

function countFor(id: string): number {
  if (id === 'all') return items.value.length;
  return items.value.filter((item) => item.category === id).length;
}

function feedTime(item: AiFeedRecommendation): string {
  const dateline = item.feed?.dateline ?? item.feed?.createTime;
  if (dateline) {
    const num = Number(dateline);
    if (Number.isFinite(num) && num > 0) return formatAiTime(num > 10_000_000_000 ? num : num * 1000);
  }
  return item.shownAt ? `推荐于 ${formatAiTime(item.shownAt)}` : '';
}

async function loadCached() {
  if (!isAiBackendAvailable) return;
  loading.value = true;
  try {
    const res = await AiApi.getFeed(undefined, 80);
    items.value = res.items || [];
    interests.value = res.interests || [];
  } catch (err) {
    error.value = normalizeAiError(err);
  } finally {
    loading.value = false;
  }
}

async function refreshFeed(force: boolean) {
  if (refreshing.value) return;
  if (!isAiBackendAvailable) { error.value = '当前环境未启用本地 AI 后端'; return; }
  refreshing.value = true;
  error.value = '';
  try {
    const res = await AiApi.refreshFeed();
    items.value = res.items || [];
    interests.value = res.interests || [];
    if (!items.value.length) error.value = '暂时没有可推荐的内容，可能需要登录酷安账号或等待追踪任务产生候选。';
    else if (force) showToast(`已生成 ${items.value.length} 条推荐`, 'success');
  } catch (err) {
    error.value = normalizeAiError(err);
  } finally {
    refreshing.value = false;
  }
}

function openFeed(feedId: string) {
  void router.push(`/feed/${feedId}`);
  void AiApi.feedAction(feedId, 'open', '').catch(() => {});
}

async function saveToKnowledge(item: AiFeedRecommendation) {
  try {
    const feed = item.feed || {};
    const images = String(feed.pic || '').split(',').map((s) => s.trim()).filter(Boolean);
    await AiApi.saveKnowledge({
      title: item.title || item.summary.slice(0, 40),
      content: thisContent(item),
      sourceType: 'feed',
      sourceUrl: item.url,
      sourceId: item.feedId,
      author: item.author,
      tags: ['AI 信息流', categoryLabel(item.category)],
      category: '社区内容',
      images,
      analysis: item.reason,
      enrich: true,
    });
    await AiApi.feedAction(item.feedId, 'save', item.summary);
    showToast('已保存到个人知识库', 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

function thisContent(item: AiFeedRecommendation): string {
  const message = item.feed?.message || item.feed?.message_raw_output;
  if (message) return String(message);
  return item.summary || item.title || '';
}

async function notInterested(item: AiFeedRecommendation) {
  items.value = items.value.filter((entry) => entry.feedId !== item.feedId);
  try {
    await AiApi.feedAction(item.feedId, 'not_interested', item.summary);
  } catch {
    // 本地移除即生效，无需阻塞
  }
}

async function addInterest() {
  const value = newInterest.value.trim();
  if (!value) return;
  try {
    const res = await AiApi.saveInterest(value, 'topic', 1.2);
    interests.value = res.interests || [];
    newInterest.value = '';
    showToast('已添加兴趣偏好，刷新信息流后生效', 'success');
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

async function removeInterest(id: string) {
  try {
    const res = await AiApi.deleteInterest(id);
    interests.value = res.interests || [];
  } catch (err) {
    showToast(normalizeAiError(err), 'error');
  }
}

onMounted(loadCached);
</script>

<style scoped>
.ai-feed-panel { height: 100%; min-height: 0; display: flex; flex-direction: column; background: var(--background-secondary); border: 1px solid var(--border-light); border-radius: 14px; overflow: hidden; }
.ai-feed-top { display: flex; align-items: center; justify-content: space-between; gap: 10px; flex-wrap: wrap; padding: 11px 14px; background: var(--surface); border-bottom: 1px solid var(--border-light); }
.ai-feed-title-wrap { display: flex; align-items: baseline; gap: 9px; flex-wrap: wrap; }
.ai-feed-title-wrap strong { font-size: 14px; color: var(--text-primary); display: inline-flex; align-items: center; gap: 6px; }
.ai-feed-note { font-size: 11px; color: var(--text-tertiary); }
.ai-feed-actions { display: flex; gap: 6px; flex-wrap: wrap; }
.ai-interest-panel { margin: 10px 14px 0; padding: 10px 12px; background: var(--surface); border: 1px solid var(--border-light); border-radius: 11px; display: flex; flex-direction: column; gap: 8px; }
.interest-add-row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
.interest-add-row .ai-text-input { flex: 1 1 220px; }
.interest-chips { display: flex; flex-wrap: wrap; gap: 6px; }
.interest-chip { display: inline-flex; align-items: center; gap: 5px; padding: 4px 6px 4px 10px; border-radius: 999px; background: var(--brand-soft); color: var(--brand-primary); font-size: 12px; }
.interest-chip button { border: 0; background: transparent; color: inherit; cursor: pointer; padding: 0 2px; }
.ai-feed-tabs { display: flex; gap: 4px; flex-wrap: wrap; padding: 9px 14px 0; }
.ai-feed-tabs button { border: 1px solid transparent; background: transparent; color: var(--text-secondary); border-radius: 999px; padding: 5px 11px; font: inherit; font-size: 12px; cursor: pointer; display: inline-flex; align-items: center; gap: 5px; }
.ai-feed-tabs button:hover { background: var(--surface-hover); }
.ai-feed-tabs button.active { background: var(--brand-soft); color: var(--brand-primary); border-color: color-mix(in srgb, var(--brand-primary) 25%, transparent); font-weight: 600; }
.ai-feed-tabs button span { font-size: 10px; opacity: .75; }
.ai-feed-scroll { flex: 1; min-height: 0; overflow-y: auto; padding: 10px 14px 14px; display: flex; flex-direction: column; gap: 10px; }
.ai-feed-list { display: grid; grid-template-columns: repeat(auto-fill, minmax(310px, 1fr)); gap: 10px; }
.ai-feed-card { background: var(--surface); border: 1px solid var(--border-light); border-radius: 13px; padding: 12px; display: flex; flex-direction: column; gap: 6px; cursor: pointer; transition: all .15s; }
.ai-feed-card:hover { border-color: var(--brand-primary); box-shadow: 0 5px 18px rgba(0,0,0,.06); transform: translateY(-1px); }
.feed-card-top { display: flex; align-items: center; gap: 7px; flex-wrap: wrap; font-size: 11px; }
.feed-category-badge { padding: 2px 8px; border-radius: 999px; background: var(--brand-soft); color: var(--brand-primary); font-weight: 600; }
.feed-category-badge.cat-high_value { background: color-mix(in srgb, #f59e0b 16%, transparent); color: #b45309; }
.feed-category-badge.cat-product_news { background: color-mix(in srgb, #8b5cf6 14%, transparent); color: #6d28d9; }
.feed-category-badge.cat-tech_discussion { background: color-mix(in srgb, #0ea5e9 14%, transparent); color: #0369a1; }
.feed-category-badge.cat-latest { background: var(--surface-hover); color: var(--text-secondary); }
.feed-score { color: var(--text-tertiary); }
.feed-time { margin-left: auto; color: var(--text-tertiary); }
.feed-card-title { margin: 0; font-size: 14.5px; line-height: 1.45; color: var(--text-primary); display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
.feed-card-summary { margin: 0; font-size: 12.5px; color: var(--text-secondary); line-height: 1.6; display: -webkit-box; -webkit-line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; }
.feed-reason { font-size: 12px; color: var(--text-secondary); background: var(--brand-soft); border-radius: 9px; padding: 7px 9px; line-height: 1.55; }
.feed-reason i { color: var(--brand-primary); margin-right: 4px; }
.feed-card-foot { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; font-size: 11.5px; color: var(--text-tertiary); margin-top: 2px; }
.feed-card-actions { margin-left: auto; display: flex; gap: 5px; flex-wrap: wrap; }
.ai-text-input { border: 1px solid var(--border-light); border-radius: 8px; background: var(--background-secondary); color: var(--text-primary); font: inherit; font-size: 12px; padding: 7px 9px; outline: none; min-width: 0; }
.ai-primary-btn { display: inline-flex; align-items: center; justify-content: center; gap: 6px; border: 0; border-radius: 10px; padding: 8px 14px; background: var(--brand-primary); color: #fff; font: inherit; font-size: 12.5px; font-weight: 600; cursor: pointer; }
.ai-primary-btn:disabled { opacity: .5; cursor: default; }
.ai-mini-btn { display: inline-flex; align-items: center; gap: 5px; padding: 5px 9px; border-radius: 8px; border: 1px solid var(--border-light); background: var(--surface); color: var(--text-secondary); font: inherit; font-size: 12px; cursor: pointer; white-space: nowrap; }
.ai-mini-btn:hover:not(:disabled) { color: var(--brand-primary); border-color: var(--brand-primary); }
.ai-mini-btn:disabled { opacity: .5; cursor: default; }
.ai-primary-outline { color: var(--brand-primary); border-color: color-mix(in srgb, var(--brand-primary) 40%, var(--border-light)); background: var(--brand-soft); }
.ai-loading-state { display: flex; align-items: center; justify-content: center; gap: 8px; color: var(--text-secondary); font-size: 13px; padding: 24px; }
.ai-empty-state { display: flex; flex-direction: column; align-items: center; gap: 10px; padding: 40px 20px; text-align: center; color: var(--text-tertiary); font-size: 13px; line-height: 1.7; }
.ai-empty-state > i { font-size: 30px; opacity: .5; }
.ai-empty-state p { max-width: 540px; margin: 0; }
.ai-error-box { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; background: color-mix(in srgb, var(--danger, #e5484d) 9%, var(--surface)); border: 1px solid color-mix(in srgb, var(--danger, #e5484d) 35%, var(--border-light)); color: var(--danger, #e5484d); border-radius: 10px; padding: 9px 12px; font-size: 13px; }
.ai-muted { color: var(--text-tertiary); font-size: 12px; }
.is-embedded { border: 0; border-radius: 0; background: transparent; }
@media (max-width: 760px) {
  .ai-feed-scroll { padding: 8px 10px 12px; }
  .ai-feed-top { padding: 9px 10px; }
  .ai-feed-tabs { padding: 8px 10px 0; }
  .ai-feed-list { grid-template-columns: 1fr; }
  .ai-interest-panel { margin: 8px 10px 0; }
}
</style>
