/**
 * Fine-grained client state for the chat feature:
 * - active chat snapshot mirrored for the statusbar `hostContext`;
 * - streaming state isolated so only the streaming row re-renders on deltas.
 */
import { create } from 'zustand';
import type { Chat, ChatMessage } from '@/entities/chat';
import type { TokenUsage } from '../lib/streamFrames';
import type { GenerationOperation } from '../api';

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
}

export interface StartStreamingInput {
  generationId: string | null;
  streamId: string;
  operation: GenerationOperation;
  character: string;
  chat: string | null;
  targetIndex: number;
  replaceExisting: boolean;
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
  selectChat: (character: string | null, fileName: string | null) => void;
  setActiveChat: (character: string | null, fileName: string | null, chat: Chat | null) => void;
  startStreaming: (input: StartStreamingInput) => void;
  applyDelta: (textDelta: string, reasoningDelta?: string) => void;
  applyHtml: (html: string, text: string, isFinal: boolean) => void;
  applyUsage: (usage: TokenUsage) => void;
  finishStreaming: (input: FinishStreamingInput) => void;
  failStreaming: (error: { code?: string; message: string }) => void;
  clearStreaming: () => void;
}

export const useChatStore = create<ChatStoreState>((set) => ({
  activeCharacter: null,
  activeChatFile: null,
  activeChat: null,
  streaming: null,
  selectChat: (character, fileName) =>
    set({ activeCharacter: character, activeChatFile: fileName }),
  setActiveChat: (character, fileName, chat) =>
    set({ activeCharacter: character, activeChatFile: fileName, activeChat: chat }),
  startStreaming: (input) =>
    set({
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
      },
    }),
  applyDelta: (textDelta, reasoningDelta = '') =>
    set((state) => {
      if (!state.streaming) return state;
      return {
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
  finishStreaming: (input) =>
    set((state) => {
      if (!state.streaming) return state;
      return {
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
      state.streaming ? { streaming: { ...state.streaming, status: 'error', error } } : state,
    ),
  clearStreaming: () => set({ streaming: null }),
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
