import { beforeEach, describe, expect, it } from 'vitest';
import { aiTaskStates, handleAiEvent, registerAiTask } from '../ai';
import type { AiEvent } from '../../types/ai';

function ev(taskId: string, event: string, data: any, conversationId = 'conv1'): AiEvent {
  return { taskId, conversationId, event, data };
}

describe('AI 任务事件状态机', () => {
  beforeEach(() => {
    for (const key of Object.keys(aiTaskStates)) delete aiTaskStates[key];
  });

  it('按事件顺序累积工具步骤、流式内容与最终回答', () => {
    registerAiTask('t1', 'conv1', 'chat');
    handleAiEvent(ev('t1', 'status', { stage: 'understanding', detail: '正在理解任务' }));
    expect(aiTaskStates.t1.stage).toBe('understanding');

    handleAiEvent(ev('t1', 'tool_start', { callId: 'c1', name: 'coolapk_search', arguments: { q: 'Android' } }));
    expect(aiTaskStates.t1.toolSteps).toHaveLength(1);
    expect(aiTaskStates.t1.toolSteps[0].status).toBe('running');

    handleAiEvent(ev('t1', 'tool_result', { callId: 'c1', name: 'coolapk_search', success: true, result: { summary: '返回 10 条', preview: '...' }, durationMs: 42 }));
    expect(aiTaskStates.t1.toolSteps[0].status).toBe('done');
    expect(aiTaskStates.t1.toolSteps[0].summary).toBe('返回 10 条');
    expect(aiTaskStates.t1.toolSteps[0].durationMs).toBe(42);

    handleAiEvent(ev('t1', 'delta', { content: '过渡文本' }));
    handleAiEvent(ev('t1', 'turn_reset', { content: '过渡文本' }));
    expect(aiTaskStates.t1.content).toBe('');
    handleAiEvent(ev('t1', 'delta', { content: '最终' }));
    handleAiEvent(ev('t1', 'delta', { content: '答案' }));
    handleAiEvent(ev('t1', 'done', {
      messageId: 'm1',
      content: '最终答案',
      reasoning: '推理',
      usage: { total_tokens: 10 },
      model: 'mock-model',
      sources: [{ label: 'K1', title: '资料' }],
      analysisMeta: { commentSampleCount: 5 },
    }));
    const state = aiTaskStates.t1;
    expect(state.status).toBe('done');
    expect(state.content).toBe('最终答案');
    expect(state.reasoning).toBe('推理');
    expect(state.messageId).toBe('m1');
    expect(state.sources).toHaveLength(1);
    expect(state.analysisMeta.commentSampleCount).toBe(5);
    expect(state.toolSteps).toHaveLength(1);
  });

  it('工具失败与任务取消/错误状态正确记录', () => {
    registerAiTask('t2', 'conv2', 'smart_search');
    handleAiEvent(ev('t2', 'tool_start', { callId: 'c2', name: 'coolapk_feed_detail', arguments: { id: '1' } }, 'conv2'));
    handleAiEvent(ev('t2', 'tool_result', { callId: 'c2', name: 'coolapk_feed_detail', success: false, error: 'captcha_required' }, 'conv2'));
    expect(aiTaskStates.t2.toolSteps[0].status).toBe('error');
    expect(aiTaskStates.t2.toolSteps[0].error).toBe('captcha_required');
    handleAiEvent(ev('t2', 'cancelled', { message: '任务已取消' }, 'conv2'));
    expect(aiTaskStates.t2.status).toBe('cancelled');

    registerAiTask('t3', 'conv3', 'chat');
    handleAiEvent(ev('t3', 'error', { message: '网络错误' }, 'conv3'));
    expect(aiTaskStates.t3.status).toBe('error');
    expect(aiTaskStates.t3.error).toBe('网络错误');
  });

  it('事件先于 invoke 返回到达时，registerAiTask 不会重置已完成状态', () => {
    handleAiEvent(ev('t4', 'done', { content: 'ok', messageId: 'm4' }, 'conv4'));
    expect(aiTaskStates.t4.status).toBe('done');
    registerAiTask('t4', 'conv4', 'chat');
    expect(aiTaskStates.t4.status).toBe('done');
    expect(aiTaskStates.t4.content).toBe('ok');
  });
});
