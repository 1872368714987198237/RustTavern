import { useMemo, useState } from 'react';
import type { CharacterSummary } from '@/entities/character';
import { CharactersWorkspace, useCharacters } from '@/features/characters';
import { useChatStore } from '@/features/chat';
import { GroupsPanel, type GroupCharacterOption, type GroupWithDescription } from '@/features/groups';
import { cn } from '@/shared/lib/cn';
import { PageFrame } from '@/shared/ui';
import { toast, useUiStore } from '@/shared/model/uiStore';

type CharactersTab = 'cards' | 'groups';

const TABS: readonly { id: CharactersTab; label: string }[] = [
  { id: 'cards', label: '角色卡' },
  { id: 'groups', label: '群聊' },
];

function TabSwitcher({
  active,
  onChange,
}: {
  active: CharactersTab;
  onChange: (tab: CharactersTab) => void;
}) {
  return (
    <div
      role="tablist"
      aria-label="角色分区"
      className="glass inline-flex gap-1 rounded-full p-1"
    >
      {TABS.map((tab) => {
        const selected = active === tab.id;
        return (
          <button
            key={tab.id}
            type="button"
            role="tab"
            aria-selected={selected}
            onClick={() => onChange(tab.id)}
            className={cn(
              'inline-flex min-h-9 items-center rounded-full px-3.5 text-sm font-medium whitespace-nowrap transition-colors duration-150',
              selected ? 'bg-accent-soft text-fg' : 'text-fg-muted hover:text-fg',
            )}
          >
            {tab.label}
          </button>
        );
      })}
    </div>
  );
}

/** Character library page: character cards and group chats. */
export default function CharactersPage() {
  const [tab, setTab] = useState<CharactersTab>('cards');
  const charactersQuery = useCharacters();
  const availableCharacters = useMemo<GroupCharacterOption[]>(
    () =>
      (charactersQuery.data ?? []).map((character) => ({
        avatar: character.avatar,
        name: character.name,
      })),
    [charactersQuery.data],
  );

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
      bar={<TabSwitcher active={tab} onChange={setTab} />}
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
