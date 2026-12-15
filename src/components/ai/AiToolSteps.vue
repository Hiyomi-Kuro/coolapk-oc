<template>
  <div v-if="stage || detail || steps.length" class="ai-tool-steps">
    <div v-if="stage || detail" class="ai-stage-line" :class="{ 'is-active': active }">
      <span class="ai-stage-dot" :class="{ 'is-loading': active }"></span>
      <span class="ai-stage-text">{{ stageLabel }}</span>
      <span v-if="detail && detail !== stage" class="ai-stage-detail">{{ detail }}</span>
    </div>
    <div v-for="(step, index) in steps" :key="step.callId || index" class="ai-tool-step" :class="`is-${step.status}`">
      <div class="ai-tool-step-head">
        <span class="ai-tool-status">
          <i v-if="step.status === 'running'" class="fas fa-spinner fa-spin"></i>
          <i v-else-if="step.status === 'error'" class="fas fa-circle-exclamation"></i>
          <i v-else class="fas fa-circle-check"></i>
        </span>
        <span class="ai-tool-name">{{ toolLabel(step.name) }}</span>
        <span v-if="step.requiresConfirmation" class="ai-tool-badge">需确认</span>
        <span v-if="step.durationMs !== undefined" class="ai-tool-time">{{ step.durationMs }}ms</span>
        <span class="ai-tool-raw-name">{{ step.name }}</span>
      </div>
      <details v-if="hasDetails(step)" class="ai-tool-details">
        <summary>查看调用参数与结果</summary>
        <div v-if="step.arguments !== undefined" class="ai-tool-block">
          <strong>参数</strong>
          <pre>{{ prettyJson(step.arguments) }}</pre>
        </div>
        <div v-if="step.summary" class="ai-tool-summary">{{ step.summary }}</div>
        <div v-if="step.error" class="ai-tool-error">{{ step.error }}</div>
        <pre v-if="step.preview" class="ai-tool-preview">{{ step.preview }}</pre>
      </details>
      <div v-else-if="step.status === 'running'" class="ai-tool-running-hint">正在执行…</div>
      <div v-else-if="step.error" class="ai-tool-error">{{ step.error }}</div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import type { AiToolStep } from '../../types/ai';

const props = defineProps<{
  steps: AiToolStep[];
  stage?: string;
  detail?: string;
  active?: boolean;
}>();

const stageLabels: Record<string, string> = {
  starting: '正在准备任务',
  understanding: '正在理解任务',
  thinking: '正在分析结果',
  tool: '正在调用酷安工具',
  writing: '正在整理回答',
  retry: '正在重试',
  done: '已完成',
  notice: '提示',
};

const toolNames: Record<string, string> = {
  coolapk_search: '搜索酷安内容',
  coolapk_feed_detail: '读取动态详情',
  coolapk_feed_replies: '读取评论区',
  coolapk_reply_thread: '读取楼中楼',
  coolapk_user_profile: '查询用户资料',
  coolapk_user_feeds: '查询用户动态',
  coolapk_topic_detail: '查询话题详情',
  coolapk_topic_feeds: '读取话题动态',
  coolapk_product_detail: '查询产品详情',
  coolapk_product_feeds: '读取产品动态',
  coolapk_product_versions: '查询产品版本与价格',
  coolapk_hot_feeds: '读取热门动态',
  coolapk_latest_feeds: '读取最新快讯',
  coolapk_following_feeds: '读取关注时间线',
  coolapk_favorites: '读取收藏',
  coolapk_collections: '读取收藏单',
  coolapk_collection_items: '读取收藏单内容',
  coolapk_notifications: '读取通知',
  coolapk_me: '读取当前账号资料',
  coolapk_publish_feed: '发布动态',
  coolapk_reply_feed: '发表评论',
  coolapk_forward_feed: '转发动态',
  coolapk_like_feed: '点赞动态',
  coolapk_follow_user: '关注用户',
  coolapk_send_message: '发送私信',
  coolapk_delete_feed: '删除动态',
  coolapk_delete_reply: '删除评论',
};

const stageLabel = computed(() => stageLabels[props.stage || ''] || props.stage || '处理中');

function toolLabel(name: string): string {
  return toolNames[name] || name;
}

function hasDetails(step: AiToolStep): boolean {
  return step.arguments !== undefined || Boolean(step.summary) || Boolean(step.preview) || Boolean(step.error);
}

function prettyJson(value: unknown): string {
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return String(value);
  }
}
</script>

<style scoped>
.ai-tool-steps { display: flex; flex-direction: column; gap: 8px; margin: 10px 0; }
.ai-stage-line { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; font-size: 13px; color: var(--text-secondary); padding: 8px 10px; background: var(--surface-hover); border: 1px solid var(--border-light); border-radius: 10px; }
.ai-stage-text { font-weight: 600; color: var(--text-primary); }
.ai-stage-detail { color: var(--text-tertiary); font-size: 12px; }
.ai-stage-dot { width: 8px; height: 8px; border-radius: 50%; background: var(--text-tertiary); flex: 0 0 auto; }
.ai-stage-dot.is-loading { background: var(--brand-primary); box-shadow: 0 0 0 4px color-mix(in srgb, var(--brand-primary) 18%, transparent); animation: ai-pulse 1.2s ease-in-out infinite; }
.ai-tool-step { border: 1px solid var(--border-light); border-radius: 10px; padding: 8px 10px; background: var(--surface); }
.ai-tool-step.is-error { border-color: color-mix(in srgb, var(--danger, #e5484d) 45%, var(--border-light)); }
.ai-tool-step.is-done { border-color: color-mix(in srgb, var(--brand-primary) 25%, var(--border-light)); }
.ai-tool-step-head { display: flex; align-items: center; gap: 8px; font-size: 13px; flex-wrap: wrap; }
.ai-tool-status { width: 16px; display: inline-flex; justify-content: center; color: var(--brand-primary); }
.ai-tool-step.is-error .ai-tool-status { color: var(--danger, #e5484d); }
.ai-tool-name { font-weight: 600; color: var(--text-primary); }
.ai-tool-raw-name { margin-left: auto; color: var(--text-tertiary); font-size: 11px; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
.ai-tool-badge { font-size: 11px; padding: 1px 6px; border-radius: 999px; background: color-mix(in srgb, #f59e0b 18%, transparent); color: #b45309; }
.ai-tool-time { font-size: 11px; color: var(--text-tertiary); }
.ai-tool-details { margin-top: 6px; font-size: 12px; color: var(--text-secondary); }
.ai-tool-details summary { cursor: pointer; color: var(--brand-primary); }
.ai-tool-block strong { display: block; margin: 6px 0 3px; }
.ai-tool-details pre { margin: 4px 0; padding: 8px; background: var(--surface-hover); border-radius: 8px; overflow: auto; max-height: 220px; white-space: pre-wrap; word-break: break-word; font-size: 11px; }
.ai-tool-summary { margin-top: 6px; }
.ai-tool-error { margin-top: 6px; color: var(--danger, #e5484d); word-break: break-word; }
.ai-tool-running-hint { margin-top: 4px; font-size: 12px; color: var(--text-tertiary); }
@keyframes ai-pulse { 0%, 100% { opacity: 1; } 50% { opacity: .45; } }
</style>
