import { useMemo } from 'react';
import type { CharacterSummary } from '@/entities/character';
import { CharactersWorkspace, useCharacters } from '@/features/characters';
import { useChatStore } from '@/features/chat';
import { GroupsPanel, type GroupCharacterOption, type GroupWithDescription } from '@/features/groups';
import { PageFrame, SegmentedNav, type SegmentedItem } from '@/shared/ui';
import { toast, useUiStore } from '@/shared/model/uiStore';

type CharactersTab = 'cards' | 'groups';

const TABS: readonly { id: CharactersTab; label: string; href: string }[] = [
  { id: 'cards', label: '角色卡', href: '#/characters/cards' },
  { id: 'groups', label: '群聊', href: '#/characters/groups' },
];

function tabFromRoute(route: string): CharactersTab {
  const raw = route.split('/').filter(Boolean)[1];
  return raw === 'groups' ? 'groups' : 'cards';
}

/** Character library page: character cards and group chats synced with URL hash. */
export default function CharactersPage() {
  const route = useUiStore((state) => state.route);
  const tab = tabFromRoute(route);
  const charactersQuery = useCharacters();
  const availableCharacters = useMemo<GroupCharacterOption[]>(
    () =>
      (charactersQuery.data ?? []).map((character) => ({
        avatar: character.avatar,
        name: character.name,
      })),
    [charactersQuery.data],
  );
  const navItems: SegmentedItem[] = TABS.map((item) => ({
    href: item.href,
    label: item.label,
    active: item.id === tab,
  }));

  function handleStartChat(character: CharacterSummary): void {
    useChatStore.getState().selectChat(character.name, null);
    useUiStore.getState().setRoute('/chat');
  }

  function handleEnterGroup(group: GroupWithDescription): void {
    const firstAvatar = group.members[0];
    const member = firstAvatar
      ? availableCharacters.find((character) => character.avatar === firstAvatar)
      : undefined;
    if (member) useChatStore.getState().selectChat(member.name, null);
    useUiStore.getState().setRoute('/chat');
    toast.info('已进入群聊', { description: group.name });
  }

  return (
    <PageFrame
      title="角色"
      description={tab === 'groups' ? '管理群聊，与多位角色同场互动' : '选择一位角色开始聊天'}
      bar={<SegmentedNav items={navItems} label="角色分区" />}
    >
      {tab === 'cards' ? (
        <CharactersWorkspace onStartChat={handleStartChat} />
      ) : (
        <GroupsPanel
          availableCharacters={availableCharacters}
          onEnterGroup={handleEnterGroup}
        />
      )}
    </PageFrame>
  );
}
