import { Drawer } from '@/shared/ui';
import { ChatSidebarList } from './ChatSidebarList';
import { PromptInspectDrawer } from './PromptInspectDrawer';

export interface ChatWorkspaceDrawersProps {
  character: string | null;
  activeFileName: string | null;
  userName: string | null;
  preset: string | null;
  historyOpen: boolean;
  inspectOpen: boolean;
  onCloseHistory: () => void;
  onCloseInspect: () => void;
  onSelectChat: (fileName: string) => void;
  onNewChat: () => void;
}

/** Chat history drawer and prompt inspection drawer for the chat workspace. */
export function ChatWorkspaceDrawers({
  character,
  activeFileName,
  userName,
  preset,
  historyOpen,
  inspectOpen,
  onCloseHistory,
  onCloseInspect,
  onSelectChat,
  onNewChat,
}: ChatWorkspaceDrawersProps) {
  return (
    <>
      <Drawer
        open={historyOpen}
        onClose={onCloseHistory}
        title="聊天历史"
        variant="side"
      >
        <ChatSidebarList
          character={character}
          activeFileName={activeFileName}
          onSelect={onSelectChat}
          onNewChat={onNewChat}
        />
      </Drawer>
      <PromptInspectDrawer
        open={inspectOpen}
        onClose={onCloseInspect}
        character={character}
        chat={activeFileName}
        userName={userName}
        preset={preset}
      />
    </>
  );
}
