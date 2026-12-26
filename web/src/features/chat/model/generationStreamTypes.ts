import type { ChatAttachment } from '@/generated';
import type { GenerationOperation } from '../api';
import type { GenerationStartResult } from '../api';

export interface StartGenerationInput {
  operation?: GenerationOperation;
  text?: string;
  quietPrompt?: string;
  attachments?: ChatAttachment[];
}

export type DelegatedToolHandler = (
  generationId: string,
  callId: string,
  name: string,
  args: string,
) => Promise<void>;

/** Imperative stream controls exposed to the page-level interactive bridge. */
export interface ChatStreamControls {
  start: (input?: StartGenerationInput) => Promise<GenerationStartResult | null>;
  abort: () => Promise<void>;
  isStreaming: boolean;
}

/** Full return contract of `useGenerationStream`. */
export interface GenerationStreamControls extends ChatStreamControls {
  /** Detach a remote follow without aborting the server generation. */
  detach: () => void;
}
