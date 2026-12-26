import { useMemo, useState } from 'react';
import { chatDisplayName, type ChatMessage } from '@/entities/chat';
import { ChatStageFrame } from '@/shared/ui';
import { isAssistantCharacter } from '../lib/assistant';
import { useChatStore } from '../model/chatStore';
import { useChatActions } from '../model/useChatActions';
import { useChatComposer } from '../model/useChatComposer';
import { useChatPagination } from '../model/useChatPagination';
import { useChatDetails, useChatList } from '../model/useChatQueries';
import { useChatWorkspaceSync } from '../model/useChatWorkspaceSync';
import { useGenerationStream } from '../model/useGenerationStream';
import { useStreamControlsBridge } from '../model/useStreamControlsBridge';
import { ChatComposerAbove } from './ChatComposerAbove';
import { ChatConflictBanner } from './ChatConflictBanner';
import { ChatEmptyStates } from './ChatEmptyStates';
import { ChatMessageList } from './ChatMessageList';
import { ChatWorkspaceChips } from './ChatWorkspaceChips';
import { ChatWorkspaceDrawers } from './ChatWorkspaceDrawers';
import { ChatWorkspaceTopExtras } from './ChatWorkspaceTopExtras';
import { RetryNoticeBanner } from './RetryNoticeBanner';
import type { ChatWorkspaceProps } from './chatWorkspaceProps';
import { useChatMessageActions } from './useChatMessageActions';

export type { HtmlBlockRenderProps, RenderHtmlBlock } from './ChatMessageItem';
export type { ChatWorkspaceProps } from './chatWorkspaceProps';

const EMPTY_MESSAGES: readonly ChatMessage[] = [];

/**
 * Full chat workspace: stage frame, virtualized messages, composer send/slash,
 * attachments, quick action chips, history drawer and prompt inspector.
 */
export function ChatWorkspace({
  character,
  fileName,
  characterTitle,
  characterSubtitle,
  characterTag,
  backgroundUrl,
  userName,
  preset,
  renderHtmlBlock,
  topBarExtra,
  quickActionExtras,
  quickReplySets,
  interactiveTrigger,
  eventQueueBar,
  onCustomSlashCommand,
  delegatedTools,
  onDelegatedToolCall,
  streamControlsRef,
  autoSelectFirst = true,
  onContextChange,
  onChatSelected,
  onMenu,
}: ChatWorkspaceProps) {
  const storeFileName = useChatStore((state) => state.activeChatFile);
  const selectChat = useChatStore((state) => state.selectChat);
  const retryNotice = useChatStore((state) => state.retryNotice);
  const isControlled = fileName !== undefined;
  const activeFileName = isControlled ? (fileName ?? null) : storeFileName;
  const [historyOpen, setHistoryOpen] = useState(false);
  const [inspectOpen, setInspectOpen] = useState(false);

  const listQuery = useChatList(character, {
    enabled: Boolean(character) && (historyOpen || (!isControlled && autoSelectFirst)),
  });
  const chatQuery = useChatDetails(character, activeFileName);
  const chat = chatQuery.data ?? null;
  const messages = chat?.messages ?? EMPTY_MESSAGES;
  const resolvedUserName = chat?.user_name ?? userName ?? null;

  const stream = useGenerationStream({
    character,
    chat: activeFileName,
    messages,
    userName: resolvedUserName,
    preset,
    delegatedTools,
    onDelegatedToolCall,
  });
  useStreamControlsBridge(streamControlsRef, stream);

  const actions = useChatActions({
    character,
    fileName: activeFileName,
    chat,
    userName: resolvedUserName,
    preset,
    onChatSelected,
    onCustomSlashCommand,
    startGeneration: stream.start,
  });
  const composer = useChatComposer({
    onSend: (text, attachments) => actions.sendText(text, attachments),
  });
  const pagination = useChatPagination({ character, fileName: activeFileName, chat });

  useChatWorkspaceSync({
    character,
    activeFileName,
    chat,
    isControlled,
    autoSelectFirst,
    firstChatFileName: listQuery.data?.[0]?.file_name,
    listPending: listQuery.isPending,
    onContextChange,
    abortStream: stream.abort,
    detachStream: stream.detach,
  });

  const messageActions = useChatMessageActions(actions, messages);
  const busy = stream.isStreaming || actions.isSaving;
  const hasAssistant = useMemo(
    () => messages.some((message) => !message.is_user && !message.is_system),
    [messages],
  );
  const showTopic = isAssistantCharacter(character) && Boolean(activeFileName);
  const topic =
    showTopic && character && activeFileName
      ? {
          character,
          fileName: activeFileName,
          metadata: chat?.chat_metadata,
          preset: preset ?? null,
          onSaveMetadata: actions.saveMetadata,
        }
      : null;

  const chips = (
    <ChatWorkspaceChips
      busy={busy}
      character={character}
      activeFileName={activeFileName}
      hasAssistant={hasAssistant}
      quickActionExtras={quickActionExtras}
      onRegenerate={() => void stream.start({ operation: 'regenerate' })}
      onContinue={() => void stream.start({ operation: 'continue' })}
      onImpersonate={() => void stream.start({ operation: 'impersonate' })}
      onBranch={() => void actions.branchAt()}
      onInspect={() => setInspectOpen(true)}
      onNewChat={() => void actions.newChat()}
    />
  );

  const showList = Boolean(character && activeFileName && !chatQuery.isPending && !chatQuery.isError);
  const content = showList ? (
    <ChatMessageList
      character={character!}
      chatFileName={activeFileName!}
      messages={messages}
      userName={resolvedUserName}
      preset={preset}
      renderHtmlBlock={renderHtmlBlock}
      actions={messageActions}
      actionsDisabled={stream.isStreaming || actions.isSaving}
      hasMore={Boolean(chat?.has_more)}
      remainingCount={chat?.offset ?? 0}
      loadingEarlier={pagination.loadingEarlier}
      onLoadEarlier={pagination.loadEarlier}
    />
  ) : (
    <ChatEmptyStates
      character={character}
      activeFileName={activeFileName}
      listPending={!isControlled && autoSelectFirst && listQuery.isPending}
      chatPending={chatQuery.isPending}
      chatError={chatQuery.error}
      saving={actions.isSaving}
      onNewChat={() => void actions.newChat()}
      onRetry={() => void chatQuery.refetch()}
    />
  );

  return (
    <>
      <ChatStageFrame
        title={characterTitle ?? character ?? '聊天'}
        subtitle={characterSubtitle ?? (activeFileName ? chatDisplayName(activeFileName) : undefined)}
        tag={characterTag}
        backgroundUrl={backgroundUrl}
        status={stream.isStreaming ? 'streaming' : 'idle'}
        onSend={composer.send}
        onStop={() => void stream.abort()}
        onMenu={onMenu}
        onOpenHistory={character ? () => setHistoryOpen(true) : undefined}
        onNewChat={character ? () => void actions.newChat() : undefined}
        hint={stream.isStreaming ? '正在生成，可随时停止…' : undefined}
        chips={chips}
        topBarExtra={
          <ChatWorkspaceTopExtras
            interactiveTrigger={interactiveTrigger}
            topBarExtra={topBarExtra}
            topic={topic}
          />
        }
        composer={{
          above: (
            <>
              {retryNotice ? (
                <RetryNoticeBanner notice={retryNotice} onCancel={() => void stream.abort()} />
              ) : null}
              <ChatComposerAbove
                eventQueueBar={eventQueueBar}
                composer={composer}
                quickReplySets={quickReplySets}
              />
            </>
          ),
          value: composer.draft,
          onValueChange: composer.setValue,
          textareaRef: composer.textareaRef,
          onFiles: composer.addFiles,
          allowEmptySend: composer.attachments.length > 0,
        }}
      >
        {actions.conflict ? (
          <ChatConflictBanner
            conflict={actions.conflict}
            busy={actions.isSaving}
            onResolve={actions.resolveConflict}
            onDismiss={actions.dismissConflict}
          />
        ) : null}
        {content}
      </ChatStageFrame>
      <ChatWorkspaceDrawers
        character={character}
        activeFileName={activeFileName}
        userName={resolvedUserName}
        preset={preset ?? null}
        historyOpen={historyOpen}
        inspectOpen={inspectOpen}
        onCloseHistory={() => setHistoryOpen(false)}
        onCloseInspect={() => setInspectOpen(false)}
        onSelectChat={(next) => {
          selectChat(character, next);
          onChatSelected?.(next);
          setHistoryOpen(false);
        }}
        onNewChat={() => {
          setHistoryOpen(false);
          void actions.newChat();
        }}
      />
    </>
  );
}
