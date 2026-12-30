import { useMemo } from 'react';
import { ArrowDown, ArrowUp, Plus, X } from 'lucide-react';
import { characterAvatarUrl } from '@/entities/character';
import { Avatar, IconButton, Pill } from '@/shared/ui';
import { addMember, moveMember, removeMember } from '../lib/groupMembers';
import type { GroupCharacterOption } from '../types';

export interface GroupMemberEditorProps {
  members: string[];
  availableCharacters: readonly GroupCharacterOption[];
  onChange: (members: string[]) => void;
}

/** Ordered member picker with up/down reorder and add/remove controls. */
export function GroupMemberEditor({ members, availableCharacters, onChange }: GroupMemberEditorProps) {
  const byAvatar = useMemo(
    () => new Map(availableCharacters.map((character) => [character.avatar, character])),
    [availableCharacters],
  );
  const memberName = (avatar: string) => byAvatar.get(avatar)?.name ?? avatar;
  const available = availableCharacters.filter((character) => !members.includes(character.avatar));

  return (
    <div className="space-y-2">
      <div className="flex items-center justify-between gap-2">
        <span className="text-xs font-medium text-fg-muted">群聊成员（至少 2 位）</span>
        <Pill size="xs" tone={members.length >= 2 ? 'success' : 'warning'}>
          {members.length} 位已选
        </Pill>
      </div>
      {members.length === 0 ? (
        <p className="rounded-xl border border-dashed border-line px-3 py-3 text-xs text-fg-faint">
          还没有成员，从下方选择角色加入群聊。
        </p>
      ) : (
        <ul className="space-y-1.5" aria-label="已选成员">
          {members.map((avatar, index) => {
            const name = memberName(avatar);
            return (
              <li
                key={avatar}
                className="flex items-center gap-2 rounded-xl border border-line bg-surface px-2 py-1.5"
              >
                <Avatar name={name} src={characterAvatarUrl(avatar) ?? undefined} size="sm" />
                <span className="min-w-0 flex-1 truncate text-sm text-fg">{name}</span>
                <IconButton
                  label={`上移 ${name}`}
                  size="sm"
                  disabled={index === 0}
                  onClick={() => onChange(moveMember(members, index, -1))}
                >
                  <ArrowUp size={14} aria-hidden="true" />
                </IconButton>
                <IconButton
                  label={`下移 ${name}`}
                  size="sm"
                  disabled={index === members.length - 1}
                  onClick={() => onChange(moveMember(members, index, 1))}
                >
                  <ArrowDown size={14} aria-hidden="true" />
                </IconButton>
                <IconButton
                  label={`移除 ${name}`}
                  size="sm"
                  onClick={() => onChange(removeMember(members, avatar))}
                >
                  <X size={14} aria-hidden="true" />
                </IconButton>
              </li>
            );
          })}
        </ul>
      )}
      <div className="space-y-1">
        <span className="text-xs font-medium text-fg-muted">从角色库添加</span>
        {available.length === 0 ? (
          <p className="text-xs text-fg-faint">
            {availableCharacters.length === 0 ? '角色库为空，先创建或导入角色。' : '角色库里的角色都已加入群聊。'}
          </p>
        ) : (
          <div className="flex flex-wrap gap-1.5">
            {available.map((character) => (
              <button
                key={character.avatar}
                type="button"
                aria-label={`添加 ${character.name}`}
                onClick={() => onChange(addMember(members, character.avatar))}
                className="inline-flex items-center gap-1.5 rounded-full border border-line bg-surface py-1 pr-3 pl-1 text-xs text-fg-muted transition-colors hover:bg-surface-hover hover:text-fg"
              >
                <Avatar
                  name={character.name}
                  src={characterAvatarUrl(character.avatar) ?? undefined}
                  size="sm"
                />
                {character.name}
                <Plus size={12} aria-hidden="true" />
              </button>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
