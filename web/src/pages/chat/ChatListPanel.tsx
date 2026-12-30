import {
  ChatSidebarList,
  errorMessage,
  NewAssistantTopicButton,
  useChatStore,
  useCreateChat,
} from '@/features/chat';
import { toast, useUiStore } from '@/shared/model/uiStore';
import { ChatCharacterStrip } from './ChatCharacterStrip';

/** Middle-column chat list (desktop) / drawer content (phone). */
export function ChatListPanel() {
  const character = useChatStore((state) => state.activeCharacter);
  const activeFileName = useChatStore((state) => state.activeChatFile);
  const selectChat = useChatStore((state) => state.selectChat);
  const createChat = useCreateChat();
  const closeDrawer = useUiStore((state) => state.closeMobileDrawer);

  function handleSelect(fileName: string): void {
    if (!character) return;
    selectChat(character, fileName);
    closeDrawer();
  }

  async function handleNewChat(): Promise<void> {
    if (!character) return;
    try {
      const result = await createChat.mutateAsync({ character });
      selectChat(character, result.file_name);
      closeDrawer();
    } catch (error) {
      toast.error('新建对话失败', { description: errorMessage(error) });
    }
  }

  return (
    <div className="flex h-full min-h-0 flex-col">
      <ChatCharacterStrip />
      <div className="px-3 pt-2.5">
        <NewAssistantTopicButton className="w-full" onCreated={closeDrawer} />
      </div>
      <div className="min-h-0 flex-1 overflow-hidden">
        <ChatSidebarList
          character={character}
          activeFileName={activeFileName}
          onSelect={handleSelect}
          onNewChat={character ? () => void handleNewChat() : undefined}
          className="h-full"
        />
      </div>
    </div>
  );
}
