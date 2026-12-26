import { useMemo, useState, type ReactNode } from 'react';
import { MessageSquare } from 'lucide-react';
import { chatDisplayName, messageSwipeId, type ChatMessage } from '@/entities/chat';
import { Button, ChatStageFrame, Drawer, EmptyState, Spinner } from '@/shared/ui';
import { errorMessage } from '../api';
import { useChatStore, type ChatHostContext } from '../model/chatStore';
import { useChatActions } from '../model/useChatActions';
import { useChatDetails, useChatList } from '../model/useChatQueries';
import { useChatWorkspaceSync } from '../model/useChatWorkspaceSync';
import { useGenerationStream } from '../model/useGenerationStream';
import { ChatMessageList, type MessageActionHandlers, type RenderHtmlBlock } from './ChatMessageList';
import { ChatQuickActions } from './ChatQuickActions';
import { ChatSidebarList } from './ChatSidebarList';
import { PromptInspectDrawer } from './PromptInspectDrawer';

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
 * quick action chips, history drawer and prompt inspector. No cross-feature
 * imports; statusbar HTML blocks arrive through `renderHtmlBlock`.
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

  let content: ReactNode;
  if (!character) {
    content = (
      <div className="flex flex-1 items-center justify-center">
        <EmptyState title="尚未选择角色" description="选择一个角色后即可开始对话。" />
      </div>
    );
  } else if (!activeFileName) {
    content =
      !isControlled && autoSelectFirst && listQuery.isPending ? (
        <div className="flex flex-1 items-center justify-center" aria-label="正在加载聊天列表">
          <Spinner className="size-5 text-fg-muted" />
        </div>
      ) : (
        <div className="flex flex-1 items-center justify-center">
          <EmptyState
            icon={<MessageSquare size={22} aria-hidden="true" />}
            title="还没有对话"
            description="新建一段对话，角色卡的开场白会自动写入。"
            action={
              <Button pending={actions.isSaving} onClick={() => void actions.newChat()}>
                新建对话
              </Button>
            }
          />
        </div>
      );
  } else if (chatQuery.isPending) {
    content = (
      <div className="flex flex-1 items-center justify-center" aria-label="正在加载聊天">
        <Spinner className="size-5 text-fg-muted" />
      </div>
    );
  } else if (chatQuery.isError) {
    content = (
      <div className="flex flex-1 items-center justify-center">
        <EmptyState
          title="聊天加载失败"
          description={errorMessage(chatQuery.error)}
          action={
            <Button size="sm" variant="secondary" onClick={() => void chatQuery.refetch()}>
              重试
            </Button>
          }
        />
      </div>
    );
  } else {
    content = (
      <ChatMessageList
        character={character}
        chatFileName={activeFileName}
        messages={messages}
        userName={resolvedUserName}
        preset={preset}
        renderHtmlBlock={renderHtmlBlock}
        actions={messageActions}
        actionsDisabled={stream.isStreaming || actions.isSaving}
      />
    );
  }

  return (
    <>
      <ChatStageFrame
        title={characterTitle ?? character ?? '聊天'}
        subtitle={characterSubtitle ?? (activeFileName ? chatDisplayName(activeFileName) : undefined)}
        tag={characterTag}
        backgroundUrl={backgroundUrl}
        status={stream.isStreaming ? 'streaming' : 'idle'}
        onSend={(text) => void actions.sendText(text)}
        onStop={() => void stream.abort()}
        onMenu={onMenu}
        onOpenHistory={character ? () => setHistoryOpen(true) : undefined}
        onNewChat={character ? () => void actions.newChat() : undefined}
        hint={stream.isStreaming ? '正在生成，可随时停止…' : undefined}
        chips={chips}
        topBarExtra={topBarExtra}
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
