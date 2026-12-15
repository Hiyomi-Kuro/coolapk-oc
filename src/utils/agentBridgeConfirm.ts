import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { CoolapkTauriAPI } from '../api/coolapk';
import { logDiagnostic, summarizeDiagnosticError } from './diagnosticLogger';
import { requestConfirmation } from './confirm';

/** 与 Rust 侧 `write::execute` 的 confirm 事件载荷保持一致。 */
export interface WriteConfirmPayload {
  id: string;
  tool: string;
  scope: string;
  summary: string;
  preview?: Record<string, unknown> | null;
  expiresInSec?: number;
}

export const WRITE_CONFIRM_EVENT = 'agent-bridge:write-confirm';
const DEFAULT_TIMEOUT_SEC = 60;

/**
 * 把一次 agent 写操作请求交给应用内确认框，并把结果回传给 Rust。
 * 弹窗异常、用户关闭窗口都按拒绝处理，确保 Rust 侧不会一直等待。
 */
function describePreview(payload: WriteConfirmPayload): string {
  const preview = payload.preview as Record<string, any> | null | undefined;
  if (!preview || typeof preview !== 'object') return '';
  const lines: string[] = [];
  if (typeof preview.message === 'string' && preview.message.trim()) lines.push(`内容：${preview.message.trim().slice(0, 600)}`);
  if (preview.uid) lines.push(`收件人 UID：${preview.uid}`);
  if (preview.feedId) lines.push(`目标动态：${preview.feedId}`);
  if (preview.feed_id) lines.push(`目标动态：${preview.feed_id}`);
  if (Array.isArray(preview.images) && preview.images.length) lines.push(`图片：${preview.images.length} 张`);
  if (preview.visibleStatus === -1) lines.push('可见范围：仅自己');
  else if (preview.visibleStatus === 1) lines.push('可见范围：公开');
  if (typeof preview.title === 'string' && preview.title.trim()) lines.push(`标题：${preview.title.trim()}`);
  if (typeof preview.tag === 'string' && preview.tag) lines.push(`话题：${preview.tag}`);
  if (typeof preview.itemId === 'string' && preview.itemId) lines.push(`条目 ID：${preview.itemId}`);
  if (!lines.length && Object.keys(preview).length) {
    try { lines.push(`参数预览：${JSON.stringify(preview).slice(0, 400)}`); } catch { /* ignore */ }
  }
  return lines.length ? `\n\n${lines.join('\n')}` : '';
}

export async function handleWriteConfirm(payload: WriteConfirmPayload): Promise<boolean> {
  if (!payload?.id) return false;
  const seconds = payload.expiresInSec && payload.expiresInSec > 0 ? payload.expiresInSec : DEFAULT_TIMEOUT_SEC;
  const toolLabel: Record<string, string> = {
    coolapk_publish_feed: '发布动态', coolapk_reply_feed: '评论动态', coolapk_update_feed: '编辑动态',
    coolapk_forward_feed: '转发动态', coolapk_delete_feed: '删除动态', coolapk_delete_reply: '删除评论',
    coolapk_send_message: '发送私信', coolapk_collection_delete: '删除收藏单',
  };
  const title = 'Agent 请求执行写操作';
  let approved = false;
  try {
    approved = await requestConfirmation({
      title,
      message: `操作：${toolLabel[payload.tool] || payload.tool}\n${payload.summary || payload.tool}${describePreview(payload)}\n\n${seconds} 秒内未操作将自动拒绝。`,
      confirmText: '允许执行',
      danger: true,
    });
  } catch (error) {
    logDiagnostic('warn', 'agent-bridge', 'write_confirm_dialog_failed', summarizeDiagnosticError(error));
  }
  try {
    await CoolapkTauriAPI.agentBridgeConfirmResult(payload.id, approved);
  } catch (error) {
    logDiagnostic('warn', 'agent-bridge', 'write_confirm_result_failed', summarizeDiagnosticError(error));
  }
  return approved;
}

/** 应用启动时注册一次；返回取消监听的函数。 */
export function registerAgentBridgeConfirm(): Promise<UnlistenFn> {
  return listen<WriteConfirmPayload>(WRITE_CONFIRM_EVENT, event => {
    void handleWriteConfirm(event.payload);
  });
}
