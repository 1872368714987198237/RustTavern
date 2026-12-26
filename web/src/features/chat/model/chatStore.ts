/**
 * Fine-grained client state for the chat feature:
 * - active chat snapshot mirrored for the statusbar `hostContext`;
 * - streaming state isolated so only the streaming row re-renders on deltas.
 */
import { create } from 'zustand';
import type { Chat, ChatMessage } from '@/entities/chat';
import type { TokenUsage } from '../lib/streamFrames';
import type { StreamMetrics } from '../lib/streamMetrics';
import { BUILTIN_TOOL_NAMES, type ToolRunView } from '../lib/interactiveTypes';
import type { GenerationOperation } from '../api';

export type { StreamMetrics };

export const DEFAULT_ENABLED_BUILTIN_TOOLS: readonly string[] = [...BUILTIN_TOOL_NAMES];

export interface RetryNotice {
  attempt: number;
  max_retries: number;
  reason: string;
  delay_ms: number;
}

export interface StreamingState {
  generationId: string | null;
  streamId: string;
  operation: GenerationOperation;
  character: string;
  chat: string | null;
  /** Row index that shows the streamed text (existing message or `messages.length`). */
  targetIndex: number;
  replaceExisting: boolean;
  text: string;
  html: string;
  reasoning: string;
  isFinal: boolean;
  status: 'starting' | 'streaming' | 'done' | 'error';
  error: { code?: string; message: string } | null;
  messageIndex: number | null;
  swipeId: number | null;
  persisted: boolean;
  usage: TokenUsage | null;
  remote: boolean;
}

export interface StartStreamingInput {
  generationId: string | null;
  streamId: string;
  operation: GenerationOperation;
  character: string;
  chat: string | null;
  targetIndex: number;
  replaceExisting: boolean;
  remote?: boolean;
}

export interface FinishStreamingInput {
  status?: string;
  text?: string;
  reasoning?: string;
  messageIndex?: number | null;
  swipeId?: number | null;
  persisted?: boolean;
  usage?: TokenUsage | null;
}

/** Context exposed to `pages/ChatPage.tsx` for the statusbar host runtime. */
export interface ChatHostContext {
  character: string | null;
  chatFileName: string | null;
  userName: string | null;
  messages: readonly ChatMessage[];
}

const EMPTY_MESSAGES: readonly ChatMessage[] = [];

const EMPTY_HOST_CONTEXT: ChatHostContext = {
  character: null,
  chatFileName: null,
  userName: null,
  messages: EMPTY_MESSAGES,
};

interface ChatStoreState {
  activeCharacter: string | null;
  activeChatFile: string | null;
  activeChat: Chat | null;
  streaming: StreamingState | null;
  /** Pending automatic retry announced by `retry_scheduled`; cleared on next frame. */
  retryNotice: RetryNotice | null;
  /** Tool calls observed in the active generation stream (reset per run). */
  streamingToolRuns: ToolRunView[];
  /** Timing/speed of the most recent generation stream. */
  lastStreamMetrics: StreamMetrics | null;
  /** Master switch for built-in + delegated tools on generation start. */
  toolsEnabled: boolean;
  enabledBuiltinTools: string[];
  selectChat: (character: string | null, fileName: string | null) => void;
  setActiveChat: (character: string | null, fileName: string | null, chat: Chat | null) => void;
  startStreaming: (input: StartStreamingInput) => void;
  applyDelta: (textDelta: string, reasoningDelta?: string) => void;
  applyHtml: (html: string, text: string, isFinal: boolean) => void;
  applyUsage: (usage: TokenUsage) => void;
  setRetryNotice: (notice: RetryNotice | null) => void;
  finishStreaming: (input: FinishStreamingInput) => void;
  failStreaming: (error: { code?: string; message: string }) => void;
  clearStreaming: () => void;
  pushStreamingToolRun: (run: ToolRunView) => void;
  setStreamingToolRuns: (runs: ToolRunView[]) => void;
  setLastStreamMetrics: (metrics: StreamMetrics | null) => void;
  setToolsEnabled: (enabled: boolean) => void;
  setEnabledBuiltinTools: (names: string[]) => void;
  toggleBuiltinTool: (name: string, enabled?: boolean) => void;
}

export const useChatStore = create<ChatStoreState>((set) => ({
  activeCharacter: null,
  activeChatFile: null,
  activeChat: null,
  streaming: null,
  retryNotice: null,
  streamingToolRuns: [],
  lastStreamMetrics: null,
  toolsEnabled: true,
  enabledBuiltinTools: [...DEFAULT_ENABLED_BUILTIN_TOOLS],
  selectChat: (character, fileName) =>
    set({ activeCharacter: character, activeChatFile: fileName }),
  setActiveChat: (character, fileName, chat) =>
    set({ activeCharacter: character, activeChatFile: fileName, activeChat: chat }),
  startStreaming: (input) =>
    set({
      streamingToolRuns: [],
      retryNotice: null,
      lastStreamMetrics: null,
      streaming: {
        generationId: input.generationId,
        streamId: input.streamId,
        operation: input.operation,
        character: input.character,
        chat: input.chat,
        targetIndex: input.targetIndex,
        replaceExisting: input.replaceExisting,
        text: '',
        html: '',
        reasoning: '',
        isFinal: false,
        status: 'starting',
        error: null,
        messageIndex: null,
        swipeId: null,
        persisted: false,
        usage: null,
        remote: input.remote ?? false,
      },
    }),
  applyDelta: (textDelta, reasoningDelta = '') =>
    set((state) => {
      if (!state.streaming) return state;
      return {
        retryNotice: null,
        streaming: {
          ...state.streaming,
          status: 'streaming',
          text: state.streaming.text + textDelta,
          reasoning: state.streaming.reasoning + reasoningDelta,
        },
      };
    }),
  applyHtml: (html, text, isFinal) =>
    set((state) => {
      if (!state.streaming) return state;
      return {
        retryNotice: null,
        streaming: {
          ...state.streaming,
          status: 'streaming',
          html,
          text: text || state.streaming.text,
          isFinal,
        },
      };
    }),
  applyUsage: (usage) =>
    set((state) => (state.streaming ? { streaming: { ...state.streaming, usage } } : state)),
  setRetryNotice: (notice) => set({ retryNotice: notice }),
  finishStreaming: (input) =>
    set((state) => {
      if (!state.streaming) return state;
      return {
        retryNotice: null,
        streaming: {
          ...state.streaming,
          status: 'done',
          error: null,
          isFinal: true,
          text: input.text ?? state.streaming.text,
          reasoning: input.reasoning ?? state.streaming.reasoning,
          messageIndex: input.messageIndex ?? state.streaming.messageIndex,
          swipeId: input.swipeId ?? state.streaming.swipeId,
          persisted: input.persisted ?? state.streaming.persisted,
          usage: input.usage ?? state.streaming.usage,
        },
      };
    }),
  failStreaming: (error) =>
    set((state) =>
      state.streaming
        ? { retryNotice: null, streaming: { ...state.streaming, status: 'error', error } }
        : state,
    ),
  clearStreaming: () => set({ streaming: null, streamingToolRuns: [], retryNotice: null }),
  pushStreamingToolRun: (run) =>
    set((state) => ({
      streamingToolRuns: [
        ...state.streamingToolRuns.filter((item) => item.call_id !== run.call_id),
        run,
      ],
    })),
  setStreamingToolRuns: (runs) => set({ streamingToolRuns: runs }),
  setLastStreamMetrics: (metrics) => set({ lastStreamMetrics: metrics }),
  setToolsEnabled: (enabled) => set({ toolsEnabled: enabled }),
  setEnabledBuiltinTools: (names) => set({ enabledBuiltinTools: names }),
  toggleBuiltinTool: (name, enabled) =>
    set((state) => {
      const active = state.enabledBuiltinTools.includes(name);
      const next = enabled ?? !active;
      if (next === active) return state;
      return {
        enabledBuiltinTools: next
          ? [...state.enabledBuiltinTools, name]
          : state.enabledBuiltinTools.filter((item) => item !== name),
      };
    }),
}));

export function useChatHostContext(): ChatHostContext {
  const character = useChatStore((state) => state.activeCharacter);
  const chatFileName = useChatStore((state) => state.activeChatFile);
  const userName = useChatStore((state) => state.activeChat?.user_name ?? null);
  const messages = useChatStore((state) => state.activeChat?.messages ?? EMPTY_MESSAGES);
  if (
    character === null &&
    chatFileName === null &&
    userName === null &&
    messages === EMPTY_MESSAGES
  ) {
    return EMPTY_HOST_CONTEXT;
  }
  return { character, chatFileName, userName, messages };
}
