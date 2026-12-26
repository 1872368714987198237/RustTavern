import { act, renderHook } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';
import type { Chat } from '@/entities/chat';
import { useChatHostContext, useChatStore } from './chatStore';

const sampleChat: Chat = {
  user_name: 'Bob',
  character_name: 'Alice',
  create_date: 'today',
  chat_metadata: {},
  messages: [
    { name: 'Alice', is_user: false, is_system: false, send_date: 'now', mes: 'Hi' },
  ],
};

const startInput = {
  generationId: 'gen-1',
  streamId: 'gen-1',
  operation: 'normal' as const,
  character: 'Alice',
  chat: 'Story.jsonl',
  targetIndex: 1,
  replaceExisting: false,
};

beforeEach(() => {
  useChatStore.setState({
    activeCharacter: null,
    activeChatFile: null,
    activeChat: null,
    streaming: null,
  });
});

describe('useChatStore', () => {
  it('tracks active chat selection and host context', () => {
    const { result, rerender } = renderHook(() => useChatHostContext());
    expect(result.current).toEqual({
      character: null,
      chatFileName: null,
      userName: null,
      messages: [],
    });

    act(() => {
      useChatStore.getState().setActiveChat('Alice', 'Story.jsonl', sampleChat);
    });
    rerender();
    expect(result.current.character).toBe('Alice');
    expect(result.current.chatFileName).toBe('Story.jsonl');
    expect(result.current.userName).toBe('Bob');
    expect(result.current.messages).toEqual(sampleChat.messages);

    act(() => {
      useChatStore.getState().selectChat('Alice', 'Other.jsonl');
    });
    rerender();
    expect(result.current.chatFileName).toBe('Other.jsonl');
  });

  it('applies streaming deltas, html updates, usage and finish immutably', () => {
    const store = useChatStore.getState();
    store.startStreaming(startInput);
    const first = useChatStore.getState().streaming;
    expect(first).toMatchObject({ status: 'starting', text: '', html: '', targetIndex: 1 });

    store.applyDelta('Hel', 'think ');
    store.applyDelta('lo');
    const second = useChatStore.getState().streaming;
    expect(second).not.toBe(first);
    expect(second?.text).toBe('Hello');
    expect(second?.reasoning).toBe('think ');
    expect(second?.status).toBe('streaming');

    store.applyHtml('<p>Hello</p>', 'Hello', false);
    expect(useChatStore.getState().streaming?.html).toBe('<p>Hello</p>');
    expect(useChatStore.getState().streaming?.isFinal).toBe(false);

    store.applyUsage({ prompt_tokens: 10, completion_tokens: 2 });
    expect(useChatStore.getState().streaming?.usage).toEqual({ prompt_tokens: 10, completion_tokens: 2 });

    store.setRetryNotice({ attempt: 1, max_retries: 3, reason: '空输出', delay_ms: 1500 });
    expect(useChatStore.getState().retryNotice).toEqual({
      attempt: 1,
      max_retries: 3,
      reason: '空输出',
      delay_ms: 1500,
    });
    store.applyDelta('resumed');
    expect(useChatStore.getState().retryNotice).toBeNull();

    store.setRetryNotice({ attempt: 2, max_retries: 3, reason: '空输出', delay_ms: 1500 });
    store.finishStreaming({
      status: 'finished',
      text: 'Hello!',
      messageIndex: 2,
      swipeId: 0,
      persisted: true,
      usage: { prompt_tokens: 10, completion_tokens: 3 },
    });
    expect(useChatStore.getState().streaming).toMatchObject({
      status: 'done',
      isFinal: true,
      text: 'Hello!',
      messageIndex: 2,
      swipeId: 0,
      persisted: true,
    });
    expect(useChatStore.getState().retryNotice).toBeNull();

    store.setRetryNotice({ attempt: 2, max_retries: 3, reason: '空输出', delay_ms: 1500 });
    store.failStreaming({ code: 'upstream_failure', message: 'boom' });
    expect(useChatStore.getState().streaming).toMatchObject({
      status: 'error',
      error: { code: 'upstream_failure', message: 'boom' },
    });
    expect(useChatStore.getState().retryNotice).toBeNull();

    store.clearStreaming();
    expect(useChatStore.getState().streaming).toBeNull();
  });

  it('ignores streaming updates when no generation is active', () => {
    useChatStore.getState().applyDelta('x');
    useChatStore.getState().applyHtml('<p>x</p>', 'x', true);
    useChatStore.getState().finishStreaming({ text: 'x' });
    useChatStore.getState().failStreaming({ message: 'x' });
    expect(useChatStore.getState().streaming).toBeNull();
  });
});
