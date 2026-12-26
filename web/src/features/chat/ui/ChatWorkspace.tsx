import { useMemo, useState, type ReactNode } from 'react';
import { chatDisplayName, messageSwipeId, type ChatMessage } from '@/entities/chat';
import { ChatStageFrame, Drawer } from '@/shared/ui';
import { isAssistantCharacter } from '../lib/assistant';
import { useChatStore, type ChatHostContext } from '../model/chatStore';
import { useChatActions } from '../model/useChatActions';
import { useChatComposer } from '../model/useChatComposer';
import { useChatDetails, useChatList } from '../model/useChatQueries';
import { useChatWorkspaceSync } from '../model/useChatWorkspaceSync';
import { useGenerationStream } from '../model/useGenerationStream';
import { AttachmentTray } from './AttachmentTray';
import { ChatEmptyStates } from './ChatEmptyStates';
import { ChatMessageList, type MessageActionHandlers, type RenderHtmlBlock } from './ChatMessageList';
import { ChatQuickActions } from './ChatQuickActions';
import { ChatSidebarList } from './ChatSidebarList';
import { PromptInspectDrawer } from './PromptInspectDrawer';
import { SlashAutocomplete } from './SlashAutocomplete';
import { TopicPromptPopover } from './TopicPromptPopover';

export type { HtmlBlockRenderProps, RenderHtmlBlock } from './ChatMessageItem';

const EMPTY_MESSAGES: readonly ChatMessage[] = [];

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
  autoSelectFirst?: boolean;
  /** Called whenever the active chat snapshot changes (statusbar hostContext). */
  onContextChange?: (context: ChatHostContext) => void;
  onChatSelected?: (fileName: string) => void;
  onMenu?: () => void;
}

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
  autoSelectFirst = true,
  onContextChange,
  onChatSelected,
  onMenu,
}: ChatWorkspaceProps) {
  const storeFileName = useChatStore((state) => state.activeChatFile);
  const selectChat = useChatStore((state) => state.selectChat);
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
  });
  const actions = useChatActions({
    character,
    fileName: activeFileName,
    chat,
    userName: resolvedUserName,
    preset,
    onChatSelected,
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
  const topExtras =
    topBarExtra || showTopic ? (
      <>
        {topBarExtra}
        {showTopic && character && activeFileName ? (
          <TopicPromptPopover
            key={`${character}:${activeFileName}`}
            character={character}
            chat={activeFileName}
            metadata={chat?.chat_metadata}
          />
        ) : null}
      </>
    ) : undefined;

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
        topBarExtra={topExtras}
        composer={{
          above: (
            <>
              <AttachmentTray attachments={composer.attachments} onRemove={composer.removeAttachment} onAddFiles={composer.addFiles} />
              <SlashAutocomplete value={composer.draft} cursor={composer.cursor} textareaRef={composer.textareaRef} onInsert={composer.insertSlash} />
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
      <Drawer open={historyOpen} onClose={() => setHistoryOpen(false)} title="聊天历史" variant="side">
        <ChatSidebarList
          character={character}
          activeFileName={activeFileName}
          onSelect={(next) => {
            selectChat(character, next);
            onChatSelected?.(next);
            setHistoryOpen(false);
          }}
          onNewChat={() => {
            setHistoryOpen(false);
            void actions.newChat();
          }}
        />
      </Drawer>
      <PromptInspectDrawer
        open={inspectOpen}
        onClose={() => setInspectOpen(false)}
        character={character}
        chat={activeFileName}
        userName={resolvedUserName}
        preset={preset}
      />
    </>
  );
}
