import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { SseMessage } from '@/shared/api';
import { useToastStore } from '@/shared/model/uiStore';
import { abortGeneration, openEventStream, startCompare } from '../api';
import {
  MultiModelCompareModal,
  type MultiModelCompareModalProps,
  type CompareProfileOption,
} from './MultiModelCompareModal';

vi.mock('../api', () => ({
  startCompare: vi.fn(),
  abortGeneration: vi.fn(),
  openEventStream: vi.fn(),
}));

const mockedStartCompare = vi.mocked(startCompare);
const mockedAbortGeneration = vi.mocked(abortGeneration);
const mockedOpenEventStream = vi.mocked(openEventStream);

const PROFILES: CompareProfileOption[] = [
  { id: 'p1', name: 'GPT-4', model: 'gpt-4o', format: 'openai_compat' },
  { id: 'p2', name: 'Claude', model: 'claude-3-7-sonnet', format: 'claude_messages' },
  { id: 'p3', name: 'Gemini', model: 'gemini-2.5-pro', format: 'gemini_interactions' },
  { id: 'p4', name: 'DeepSeek', model: 'deepseek-chat', format: 'openai_compat' },
  { id: 'p5', name: 'Qwen', model: 'qwen-max', format: 'openai_compat' },
];

const COMPARE_ITEMS = [
  {
    profile_id: 'p1',
    profile_name: 'GPT-4',
    model: 'gpt-4o',
    generation_id: 'gen-1',
    stream_id: 's1',
  },
  {
    profile_id: 'p2',
    profile_name: 'Claude',
    model: 'claude-3-7-sonnet',
    generation_id: 'gen-2',
    stream_id: 's2',
  },
];

interface ControlledStream {
  push: (frame: unknown) => void;
  close: () => void;
  iterate: (signal?: AbortSignal) => AsyncGenerator<SseMessage>;
  readonly aborted: boolean;
}

function createControlledStream(): ControlledStream {
  const queue: SseMessage[] = [];
  let waiter: (() => void) | null = null;
  let closed = false;
  let failure: unknown = null;
  let aborted = false;
  const wake = () => {
    const resolve = waiter;
    waiter = null;
    resolve?.();
  };
  return {
    push(frame) {
      queue.push({ event: 'message', data: JSON.stringify(frame) });
      wake();
    },
    close() {
      closed = true;
      wake();
    },
    get aborted() {
      return aborted;
    },
    async *iterate(signal?: AbortSignal) {
      const onAbort = () => {
        aborted = true;
        failure = new Error('aborted');
        closed = true;
        wake();
      };
      if (signal) {
        if (signal.aborted) onAbort();
        else signal.addEventListener('abort', onAbort, { once: true });
      }
      try {
        for (;;) {
          while (queue.length > 0) {
            const next = queue.shift();
            if (next) yield next;
          }
          if (closed) {
            if (failure) throw failure;
            return;
          }
          await new Promise<void>((resolve) => {
            waiter = resolve;
          });
        }
      } finally {
        signal?.removeEventListener('abort', onAbort);
      }
    },
  };
}

let streams: Record<string, ControlledStream>;

function useStreams(ids: string[]) {
  streams = Object.fromEntries(ids.map((id) => [id, createControlledStream()]));
}

function renderModal(overrides: Partial<MultiModelCompareModalProps> = {}) {
  const onClose = vi.fn();
  const onAdopt = vi.fn();
  const props: MultiModelCompareModalProps = {
    open: true,
    onClose,
    onAdopt,
    character: 'Alice',
    chat: 'Story.jsonl',
    profiles: PROFILES,
    initialText: '写一首关于海的诗',
    ...overrides,
  };
  const view = render(<MultiModelCompareModal {...props} />);
  return { ...view, onClose, onAdopt };
}

function selectTwoProfiles() {
  fireEvent.click(screen.getByRole('button', { name: /GPT-4/ }));
  fireEvent.click(screen.getByRole('button', { name: /Claude/ }));
}

beforeEach(() => {
  vi.clearAllMocks();
  useToastStore.setState({ toasts: [] });
  streams = {};
  mockedOpenEventStream.mockImplementation((streamId, signal) => {
    const stream = streams[streamId];
    if (!stream) throw new Error(`unexpected stream ${streamId}`);
    return stream.iterate(signal);
  });
  mockedAbortGeneration.mockResolvedValue({ aborted: true, generation_id: null });
});

afterEach(() => {
  Reflect.deleteProperty(navigator, 'clipboard');
});

describe('MultiModelCompareModal', () => {
  it('prefills the prompt and enforces 2–4 profile selection', () => {
    renderModal();
    expect(screen.getByLabelText('提示词')).toHaveValue('写一首关于海的诗');
    const start = screen.getByRole('button', { name: /开始并排对比/ });
    expect(start).toBeDisabled();
    expect(screen.getByText('请选择 2–4 个连接配置')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: /GPT-4/ }));
    expect(start).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: /Claude/ }));
    expect(start).toBeEnabled();

    fireEvent.click(screen.getByRole('button', { name: /Gemini/ }));
    fireEvent.click(screen.getByRole('button', { name: /DeepSeek/ }));
    const qwen = screen.getByRole('button', { name: /Qwen/ });
    expect(qwen).toBeDisabled();
    expect(screen.getByRole('button', { name: /GPT-4/ })).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByText('已选 4/4')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: /Claude/ }));
    expect(qwen).toBeEnabled();
    expect(screen.getByText('已选 3/4')).toBeInTheDocument();
  });

  it('streams concurrently with live metrics, reasoning, copy and adopt', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
    useStreams(['s1', 's2']);
    mockedStartCompare.mockResolvedValue({ items: COMPARE_ITEMS });
    const { onAdopt, onClose } = renderModal();
    selectTwoProfiles();
    fireEvent.click(screen.getByRole('button', { name: /开始并排对比/ }));

    await waitFor(() =>
      expect(mockedStartCompare).toHaveBeenCalledWith({
        character: 'Alice',
        chat: 'Story.jsonl',
        text: '写一首关于海的诗',
        profile_ids: ['p1', 'p2'],
      }),
    );

    const gpt = await screen.findByRole('article', { name: '对比回复 GPT-4' });
    const claude = await screen.findByRole('article', { name: '对比回复 Claude' });
    expect(within(gpt).getByText('生成中…')).toBeInTheDocument();
    expect(within(gpt).getByText('gpt-4o')).toBeInTheDocument();
    expect(within(gpt).getByText('TTFT — ms')).toBeInTheDocument();

    streams.s1?.push({ type: 'delta', text: '波浪', reasoning: '先想意象' });
    streams.s2?.push({ type: 'delta', text: '月光' });
    expect(await within(gpt).findByText('波浪')).toBeInTheDocument();
    expect(await within(claude).findByText('月光')).toBeInTheDocument();
    expect(within(gpt).getByText(/^TTFT \d+ ms$/)).toBeInTheDocument();
    expect(within(gpt).getByText(/^速度 .* tok\/s$/)).toBeInTheDocument();
    expect(within(gpt).getByText(/^\d+ tokens$/)).toBeInTheDocument();

    const expand = within(gpt).getByRole('button', { name: '展开思考过程' });
    expect(expand).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(expand);
    expect(await within(gpt).findByText('先想意象')).toBeInTheDocument();
    fireEvent.click(within(gpt).getByRole('button', { name: '收起思考过程' }));
    expect(within(gpt).queryByText('先想意象')).not.toBeInTheDocument();

    streams.s1?.push({
      type: 'done',
      status: 'finished',
      text: '波浪拍岸',
      reasoning: '先想意象',
      usage: { prompt_tokens: 8, completion_tokens: 12 },
    });
    streams.s1?.close();
    streams.s2?.push({ type: 'done', status: 'finished', text: '月光洒落', reasoning: '' });
    streams.s2?.close();

    expect(await within(gpt).findByText('波浪拍岸')).toBeInTheDocument();
    expect(await within(claude).findByText('月光洒落')).toBeInTheDocument();
    await waitFor(() => expect(within(gpt).getByText('完成')).toBeInTheDocument());
    await waitFor(() => expect(within(claude).getByText('完成')).toBeInTheDocument());
    expect(within(gpt).getByText('12 tokens')).toBeInTheDocument();

    fireEvent.click(within(gpt).getByRole('button', { name: '复制' }));
    await waitFor(() => expect(writeText).toHaveBeenCalledWith('波浪拍岸'));
    await waitFor(() =>
      expect(useToastStore.getState().toasts.some((item) => item.title === '已复制回复')).toBe(true),
    );

    fireEvent.click(within(gpt).getByRole('button', { name: '采纳此回复' }));
    expect(onAdopt).toHaveBeenCalledWith('波浪拍岸', 'gpt-4o', '先想意象');
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('stops all streams locally and asks the server to abort each generation', async () => {
    useStreams(['s1', 's2']);
    mockedStartCompare.mockResolvedValue({ items: COMPARE_ITEMS });
    renderModal();
    selectTwoProfiles();
    fireEvent.click(screen.getByRole('button', { name: /开始并排对比/ }));

    const gpt = await screen.findByRole('article', { name: '对比回复 GPT-4' });
    const claude = await screen.findByRole('article', { name: '对比回复 Claude' });
    streams.s1?.push({ type: 'delta', text: '半句' });
    expect(await within(gpt).findByText('半句')).toBeInTheDocument();

    const stop = screen.getByRole('button', { name: /全部停止/ });
    expect(stop).toBeEnabled();
    fireEvent.click(stop);

    await waitFor(() => expect(mockedAbortGeneration).toHaveBeenCalledWith('gen-1'));
    expect(mockedAbortGeneration).toHaveBeenCalledWith('gen-2');
    await waitFor(() => expect(within(gpt).getByText('已停止')).toBeInTheDocument());
    expect(within(claude).getByText('已停止')).toBeInTheDocument();
    expect(streams.s1?.aborted).toBe(true);
    expect(streams.s2?.aborted).toBe(true);
    expect(screen.getByRole('button', { name: /全部停止/ })).toBeDisabled();
  });

  it('surfaces per-model error frames and premature stream endings', async () => {
    useStreams(['s1', 's2']);
    mockedStartCompare.mockResolvedValue({ items: COMPARE_ITEMS });
    renderModal();
    selectTwoProfiles();
    fireEvent.click(screen.getByRole('button', { name: /开始并排对比/ }));

    const gpt = await screen.findByRole('article', { name: '对比回复 GPT-4' });
    const claude = await screen.findByRole('article', { name: '对比回复 Claude' });

    streams.s1?.push({ type: 'error', code: 'upstream_error', message: 'provider failed' });
    streams.s2?.close();

    expect(await within(gpt).findByText('provider failed')).toBeInTheDocument();
    expect(
      await within(claude).findByText('事件流提前结束，生成未完成'),
    ).toBeInTheDocument();
    await waitFor(() => expect(within(gpt).getByText('失败')).toBeInTheDocument());
    expect(within(claude).getByText('失败')).toBeInTheDocument();
    expect(within(gpt).getByRole('button', { name: '采纳此回复' })).toBeDisabled();
    expect(within(claude).getByRole('button', { name: '采纳此回复' })).toBeDisabled();
  });

  it('omits a blank prompt and shows start failures', async () => {
    mockedStartCompare.mockRejectedValueOnce(new Error('没有可用配置'));
    renderModal({ initialText: '' });
    fireEvent.change(screen.getByLabelText('提示词'), { target: { value: '   ' } });
    selectTwoProfiles();
    fireEvent.click(screen.getByRole('button', { name: /开始并排对比/ }));

    await waitFor(() =>
      expect(mockedStartCompare).toHaveBeenCalledWith({
        character: 'Alice',
        chat: 'Story.jsonl',
        profile_ids: ['p1', 'p2'],
      }),
    );
    expect(await screen.findByRole('alert')).toHaveTextContent('没有可用配置');
    expect(screen.queryByRole('article')).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: /开始并排对比/ })).toBeEnabled();
  });

  it('aborts active streams when the modal is closed', async () => {
    useStreams(['s1', 's2']);
    mockedStartCompare.mockResolvedValue({ items: COMPARE_ITEMS });
    const { onClose } = renderModal();
    selectTwoProfiles();
    fireEvent.click(screen.getByRole('button', { name: /开始并排对比/ }));
    await screen.findByRole('article', { name: '对比回复 GPT-4' });

    fireEvent.click(screen.getByRole('button', { name: '关闭' }));

    expect(onClose).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(mockedAbortGeneration).toHaveBeenCalledWith('gen-1'));
    expect(mockedAbortGeneration).toHaveBeenCalledWith('gen-2');
    expect(streams.s1?.aborted).toBe(true);
    expect(streams.s2?.aborted).toBe(true);
  });
});
