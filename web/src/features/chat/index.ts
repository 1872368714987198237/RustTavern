export {
  abortGeneration,
  assemblePrompt,
  branchChat,
  checkpointChat,
  createChat,
  deleteChat,
  ensureAssistant,
  errorMessage,
  executeSlash,
  getChat,
  listChats,
  listSlashCommands,
  patchAssistantTopic,
  renderMessage,
  saveChat,
  startGeneration,
  streamUrl,
} from './api';
export {
  deleteQuickReplySet,
  listQuickReplies,
  saveQuickReplySet,
  searchChats,
} from './productivityApi';
export {
  consumeWidgetEvents,
  getInteractiveState,
  interactiveKeys,
  listBuiltinTools,
  listWidgetEvents,
  patchInteractiveState,
  recordWidgetEvent,
  rollDice,
  rollbackInteractiveState,
  submitToolResult,
} from './interactiveApi';
export type {
  Calibration,
  ChatDetail,
  CheckpointChatRequest,
  CheckpointChatResult,
  CreateChatRequest,
  CreateChatResult,
  DeleteChatResult,
  GenerationAbortResult,
  GenerationBranchRequest,
  GenerationBranchResult,
  GenerationOperation,
  GenerationStartRequest,
  GenerationStartResult,
  EnsureAssistantRequest,
  EnsureAssistantResult,
  PatchAssistantTopicRequest,
  PatchAssistantTopicResult,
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
  GenerationRetryScheduledFrame,
  GenerationToolCall,
  GenerationToolCallRequestFrame,
  GenerationToolResultFrame,
  TokenUsage,
} from './lib/streamFrames';
export { parseGenerationFrame } from './lib/streamFrames';
export { applyToolResultFrame, parsePersistedToolRuns, pendingToolRun } from './lib/toolRunFrames';
export type { ToolCallRequestFrame, ToolResultFrame } from './lib/toolRunFrames';
export { countStatusbarBlocks, splitRenderedHtml } from './lib/htmlBlocks';
export type { HtmlSegment } from './lib/htmlBlocks';
export { DEFAULT_ENABLED_BUILTIN_TOOLS, useChatHostContext, useChatStore } from './model/chatStore';
export type {
  ChatHostContext,
  FinishStreamingInput,
  RetryNotice,
  StartStreamingInput,
  StreamMetrics,
  StreamingState,
} from './model/chatStore';
export type {
  ChatStreamControls,
  DelegatedToolHandler,
  StartGenerationInput,
} from './model/useGenerationStream';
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
export type { UseGenerationStreamOptions } from './model/useGenerationStream';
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
export { AttachmentTray } from './ui/AttachmentTray';
export type { AttachmentTrayProps } from './ui/AttachmentTray';
export { ImageLightbox } from './ui/ImageLightbox';
export type { ImageLightboxProps, LightboxImage } from './ui/ImageLightbox';
export { MessageAttachments } from './ui/MessageAttachments';
export type { MessageAttachmentsProps } from './ui/MessageAttachments';
export { NewAssistantTopicButton } from './ui/NewAssistantTopicButton';
export type { NewAssistantTopicButtonProps } from './ui/NewAssistantTopicButton';
export { TopicPromptPopover } from './ui/TopicPromptPopover';
export type { TopicPromptPopoverProps } from './ui/TopicPromptPopover';
export {
  isAssistantCharacter,
  readAssistantTopic,
  topicDisplayTitle,
} from './lib/assistant';
export type { AssistantTopic } from './lib/assistant';
export {
  MAX_ATTACHMENTS,
  MAX_IMAGE_BYTES,
  MAX_TEXT_BYTES,
  extractMessageAttachments,
  fileToAttachment,
  filesToAttachments,
  isImageFile,
  isSupportedTextFile,
} from './lib/attachments';
export type { FilesToAttachmentsResult } from './lib/attachments';
export { useEnsureAssistantTopic, usePatchAssistantTopic } from './model/useAssistantTopic';
export { useChatComposer } from './model/useChatComposer';
export type { UseChatComposerOptions } from './model/useChatComposer';
export { MessageActionsMenu } from './ui/MessageActionsMenu';
export type { MessageActionsMenuProps } from './ui/MessageActionsMenu';
export { ChatConflictBanner } from './ui/ChatConflictBanner';
export type { ChatConflictBannerProps } from './ui/ChatConflictBanner';
export type { ChatConflictState, ConflictResolution } from './model/useChatSave';
export { ChatPromptOverridesSection } from './ui/ChatPromptOverridesSection';
export type { ChatPromptOverridesSectionProps } from './ui/ChatPromptOverridesSection';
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
export { DiceRollCard } from './ui/DiceRollCard';
export type { DiceRollCardProps } from './ui/DiceRollCard';
export { InteractiveSidePanel } from './ui/InteractiveSidePanel';
export type { InteractiveSidePanelProps } from './ui/InteractiveSidePanel';
export { ToolRunCard } from './ui/ToolRunCard';
export type { ToolRunCardProps } from './ui/ToolRunCard';
export { WidgetEventQueueBar } from './ui/WidgetEventQueueBar';
export type { WidgetEventQueueBarProps } from './ui/WidgetEventQueueBar';
export { RetryNoticeBanner, retryNoticeMessage } from './ui/RetryNoticeBanner';
export type { RetryNoticeBannerProps } from './ui/RetryNoticeBanner';
export { downloadTextFile, formatChatAsJson, formatChatAsMarkdown } from './lib/exportChat';
export type { ExportChatOptions } from './lib/exportChat';
export { ContextTokenBar } from './ui/ContextTokenBar';
export type { ContextTokenBarProps, ContextTokenBreakdown } from './ui/ContextTokenBar';
export { ChatSearchModal } from './ui/ChatSearchModal';
export type { ChatSearchHit, ChatSearchModalProps, ChatSearchScope } from './ui/ChatSearchModal';
export { BranchTreeDrawer } from './ui/BranchTreeDrawer';
export type { BranchTreeDrawerProps } from './ui/BranchTreeDrawer';
export { BackupsDrawer } from './ui/BackupsDrawer';
export type { BackupsDrawerProps } from './ui/BackupsDrawer';
export {
  backupKeys,
  createBackup,
  deleteBackup,
  listBackups,
  previewBackup,
  restoreBackup,
} from './backupsApi';
export type {
  BackupCreateRequest,
  BackupDeleteResponse,
  BackupItem,
  BackupPreview,
  BackupPreviewMessage,
  BackupRestoreRequest,
  BackupRestoreResponse,
  BackupsListResponse,
  BackupScope,
} from './backupsApi';
export {
  AuthorNotePopover,
  readAuthorNote,
  withAuthorNoteMetadata,
  DEFAULT_AUTHOR_NOTE_DEPTH,
  DEFAULT_AUTHOR_NOTE_INTERVAL,
} from './ui/AuthorNotePopover';
export type { AuthorNote, AuthorNotePopoverProps } from './ui/AuthorNotePopover';
export { QuickRepliesBar } from './ui/QuickRepliesBar';
export type {
  QuickRepliesBarProps,
  QuickReplyItem,
  QuickReplySetData,
} from './ui/QuickRepliesBar';
export {
  BUILTIN_TOOL_NAMES,
  isRecord,
  type BuiltinToolName,
  type DiceRollRequest,
  type DiceRollView,
  type ExtensionToolSummary,
  type InteractiveStateView,
  type InteractiveTab,
  type ReactionMode,
  type StateSnapshotView,
  type ToolRunView,
  type ToolToggleSettings,
  type WidgetEventView,
} from './lib/interactiveTypes';
