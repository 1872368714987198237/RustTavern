import { useEffect, useMemo, useState } from 'react';
import { chatDisplayName, messageSwipeId, type ChatMessage } from '@/entities/chat';
import { ChatStageFrame } from '@/shared/ui';
import { isAssistantCharacter } from '../lib/assistant';
import { useChatStore } from '../model/chatStore';
import { useChatActions } from '../model/useChatActions';
import { useChatComposer } from '../model/useChatComposer';
import { useChatDetails, useChatList } from '../model/useChatQueries';
import { useChatWorkspaceSync } from '../model/useChatWorkspaceSync';
import { useGenerationStream } from '../model/useGenerationStream';
import { ChatComposerAbove } from './ChatComposerAbove';
import { ChatEmptyStates } from './ChatEmptyStates';
import { ChatMessageList, type MessageActionHandlers } from './ChatMessageList';
import { ChatQuickActions } from './ChatQuickActions';
import { ChatWorkspaceDrawers } from './ChatWorkspaceDrawers';
import { ChatWorkspaceTopExtras } from './ChatWorkspaceTopExtras';
import { RetryNoticeBanner } from './RetryNoticeBanner';
import type { ChatWorkspaceProps } from './chatWorkspaceProps';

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
  useEffect(() => {
    if (!streamControlsRef) return;
    streamControlsRef.current = {
      start: stream.start,
      abort: stream.abort,
      isStreaming: stream.isStreaming,
    };
    return () => {
      streamControlsRef.current = null;
    };
  }, [streamControlsRef, stream.start, stream.abort, stream.isStreaming]);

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
  });

  const messageActions: MessageActionHandlers = useMemo(
    () => ({
      onSaveMessage: (index, message) => actions.saveMessage(index, message),
      onDeleteMessage: (index) => actions.deleteMessage(index),
      onToggleHidden: (index, message) => actions.toggleHidden(index, message),
      onBranch: (index) => {
        const target = messages[index];
        const swipeId = target && !target.is_user ? messageSwipeId(target) : undefined;
        return actions.branchAt(index, swipeId);
      },
      onSelectSwipe: (index, swipeId) => actions.selectSwipe(index, swipeId),
      onGenerateSwipe: () => actions.generateSwipe(),
    }),
    [actions, messages],
  );

  const busy = stream.isStreaming || actions.isSaving;
  const hasAssistant = useMemo(
    () => messages.some((message) => !message.is_user && !message.is_system),
    [messages],
  );
  const assistantCharacter = isAssistantCharacter(character);
  const showTopic = assistantCharacter && Boolean(activeFileName);
  const topic =
    showTopic && character && activeFileName
      ? { character, fileName: activeFileName, metadata: chat?.chat_metadata }
      : null;

  const chips = (
    <ChatQuickActions
      busy={busy}
      hasCharacter={Boolean(character)}
      hasChat={Boolean(activeFileName)}
      hasAssistant={hasAssistant}
      onRegenerate={() => void stream.start({ operation: 'regenerate' })}
      onContinue={() => void stream.start({ operation: 'continue' })}
      onImpersonate={() => void stream.start({ operation: 'impersonate' })}
      onBranch={() => void actions.branchAt()}
      onInspect={() => setInspectOpen(true)}
      onNewChat={() => void actions.newChat()}
      extra={quickActionExtras}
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
