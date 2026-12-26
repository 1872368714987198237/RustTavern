import type { ReactNode, RefObject } from 'react';
import type { ChatHostContext } from '../model/chatStore';
import type { ChatStreamControls, DelegatedToolHandler } from '../model/generationStreamTypes';
import type { RenderHtmlBlock } from './ChatMessageItem';
import type { QuickReplySetData } from './QuickRepliesBar';

export interface ChatWorkspaceProps {
  character: string | null;
  /** Controlled chat file name; omit to select through the chat store. */
  fileName?: string | null;
  characterTitle?: string;
  characterSubtitle?: string;
  characterTag?: string;
  backgroundUrl?: string;
  userName?: string | null;
  preset?: string | null;
  /** Optional statusbar runtime renderer; falls back to a `<pre>` preview. */
  renderHtmlBlock?: RenderHtmlBlock;
  /** Optional compact widget in the stage top bar (model/preset pill, …). */
  topBarExtra?: ReactNode;
  /** Extra quick-action chips appended to the built-in chip row. */
  quickActionExtras?: ReactNode;
  /** Quick reply sets rendered above the composer; clicks submit through the composer. */
  quickReplySets?: readonly QuickReplySetData[];
  /** Interactive panel trigger rendered in the top bar. */
  interactiveTrigger?: ReactNode;
  /** Queue bar rendered directly above the composer capsule. */
  eventQueueBar?: ReactNode;
  /** Optional host-side Pi slash command handler; returning `true` handles it. */
  onCustomSlashCommand?: (raw: string) => Promise<boolean>;
  /** OpenAI tool schemas executed by the host extension runtime. */
  delegatedTools?: readonly unknown[];
  onDelegatedToolCall?: DelegatedToolHandler;
  /** Exposes generation controls to the page-level interactive bridge. */
  streamControlsRef?: RefObject<ChatStreamControls | null>;
  autoSelectFirst?: boolean;
  /** Called whenever the active chat snapshot changes (statusbar hostContext). */
  onContextChange?: (context: ChatHostContext) => void;
  onChatSelected?: (fileName: string) => void;
  onMenu?: () => void;
}
