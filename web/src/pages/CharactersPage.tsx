import type { CharacterSummary } from '@/entities/character';
import { CharactersWorkspace } from '@/features/characters';
import { useChatStore } from '@/features/chat';
import { PageFrame } from '@/shared/ui';
import { useUiStore } from '@/shared/model/uiStore';

/** Character library page: picking a character opens (or creates) its latest chat. */
export default function CharactersPage() {
  function handleStartChat(character: CharacterSummary): void {
    useChatStore.getState().selectChat(character.name, null);
    useUiStore.getState().setRoute('/chat');
  }

  return (
    <PageFrame title="角色" description="选择一位角色开始聊天">
      <CharactersWorkspace onStartChat={handleStartChat} />
    </PageFrame>
  );
}
