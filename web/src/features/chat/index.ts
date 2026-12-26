export {
  abortGeneration,
  assemblePrompt,
  branchChat,
  createChat,
  deleteChat,
  errorMessage,
  executeSlash,
  getChat,
  listChats,
  listSlashCommands,
  renderMessage,
  saveChat,
  startGeneration,
  streamUrl,
} from './api';
export type {
  Calibration,
  CreateChatRequest,
  CreateChatResult,
  DeleteChatResult,
  GenerationAbortResult,
  GenerationBranchRequest,
  GenerationBranchResult,
  GenerationOperation,
  GenerationStartRequest,
  GenerationStartResult,
  RenderPlacement,
  RenderRequest,
  RenderResult,
  RenderScriptRun,
  SaveChatRequest,
  SaveChatResult,
} from './api';
export type { SlashCommandInfo, SlashCommandsResponse } from '@/entities/chat';
export type {
  GenerationDoneFrame,
  GenerationFrame,
  GenerationToolCall,
  TokenUsage,
} from './lib/streamFrames';
export { parseGenerationFrame } from './lib/streamFrames';
export { countStatusbarBlocks, splitRenderedHtml } from './lib/htmlBlocks';
export type { HtmlSegment } from './lib/htmlBlocks';
export { useChatHostContext, useChatStore } from './model/chatStore';
export type {
  ChatHostContext,
  FinishStreamingInput,
  StartStreamingInput,
  StreamingState,
} from './model/chatStore';
export {
  chatKeys,
  useChatDetails,
  useChatList,
  useCreateChat,
  useDeleteChat,
  usePromptAssemble,
  useRenderedMessage,
  useSaveChat,
} from './model/useChatQueries';
export { streamTargetFor, useGenerationStream } from './model/useGenerationStream';
export type {
  StartGenerationInput,
  UseGenerationStreamOptions,
} from './model/useGenerationStream';
export { ChatSidebarList } from './ui/ChatSidebarList';
export type { ChatSidebarListProps } from './ui/ChatSidebarList';
export { ChatMessageList } from './ui/ChatMessageList';
export type { ChatMessageListProps } from './ui/ChatMessageList';
export { ChatMessageItem } from './ui/ChatMessageItem';
export type {
  ChatMessageItemProps,
  HtmlBlockRenderProps,
  MessageActionHandlers,
  RenderHtmlBlock,
} from './ui/ChatMessageItem';
export { ChatWorkspace } from './ui/ChatWorkspace';
export type { ChatWorkspaceProps } from './ui/ChatWorkspace';
export { MessageActionsMenu } from './ui/MessageActionsMenu';
export type { MessageActionsMenuProps } from './ui/MessageActionsMenu';
export { PromptInspectDrawer } from './ui/PromptInspectDrawer';
export type { PromptInspectDrawerProps } from './ui/PromptInspectDrawer';
export { SlashAutocomplete } from './ui/SlashAutocomplete';
export type { SlashAutocompleteProps } from './ui/SlashAutocomplete';
export { slashKeys, useSlashCommands } from './model/useSlashCommands';
export type { UseSlashCommandsOptions } from './model/useSlashCommands';
export { useSlashAutocomplete } from './model/useSlashAutocomplete';
export type {
  SlashCompletion,
  SlashKeyEvent,
  UseSlashAutocompleteOptions,
  UseSlashAutocompleteResult,
} from './model/useSlashAutocomplete';
