/**
 * Side effects that keep the chat store's active selection and hostContext
 * snapshot in sync with the workspace queries.
 */
import { useEffect } from 'react';
import type { Chat } from '@/entities/chat';
import { useChatStore, type ChatHostContext } from './chatStore';

export interface UseChatWorkspaceSyncOptions {
  character: string | null;
  activeFileName: string | null;
  chat: Chat | null;
  isControlled: boolean;
  autoSelectFirst: boolean;
  firstChatFileName: string | undefined;
  listPending: boolean;
  onContextChange?: (context: ChatHostContext) => void;
  abortStream: () => Promise<void>;
  /** Detach a read-only remote follow without aborting the remote generation. */
  detachStream?: () => void;
}

export function useChatWorkspaceSync(options: UseChatWorkspaceSyncOptions): void {
  const {
    character,
    activeFileName,
    chat,
    isControlled,
    autoSelectFirst,
    firstChatFileName,
    listPending,
    onContextChange,
    abortStream,
    detachStream,
  } = options;
  const activeCharacter = useChatStore((state) => state.activeCharacter);
  const selectChat = useChatStore((state) => state.selectChat);

  // Reset an uncontrolled selection when the character changes.
  useEffect(() => {
    if (!isControlled && character && activeCharacter !== character) {
      selectChat(character, null);
    }
  }, [character, isControlled, activeCharacter, selectChat]);

  // Auto-select the most recent chat when none is picked yet.
  useEffect(() => {
    if (isControlled || !autoSelectFirst || activeFileName || !character || listPending) return;
    if (firstChatFileName) selectChat(character, firstChatFileName);
  }, [isControlled, autoSelectFirst, activeFileName, character, listPending, firstChatFileName, selectChat]);

  // Mirror the active chat snapshot for the statusbar hostContext.
  useEffect(() => {
    const current = useChatStore.getState();
    if (
      current.activeCharacter !== character ||
      current.activeChatFile !== activeFileName ||
      current.activeChat !== chat
    ) {
      current.setActiveChat(character, activeFileName, chat);
    }
    if (character && activeFileName && chat) {
      onContextChange?.({
        character,
        chatFileName: activeFileName,
        userName: chat.user_name,
        messages: chat.messages,
      });
    }
  }, [character, activeFileName, chat, onContextChange]);

  // Switching chats stops a stream that belonged to the previous chat.
  useEffect(() => {
    const current = useChatStore.getState().streaming;
    if (current && (current.character !== character || current.chat !== activeFileName)) {
      if (current.remote) detachStream?.();
      else void abortStream();
      useChatStore.getState().clearStreaming();
    }
  }, [character, activeFileName, abortStream, detachStream]);
}
