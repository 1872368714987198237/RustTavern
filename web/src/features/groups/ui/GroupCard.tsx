import { Pencil, Trash2 } from 'lucide-react';
import { characterAvatarUrl } from '@/entities/character';
import { Avatar, Button, GlassCard, IconButton, Pill } from '@/shared/ui';
import { activationStrategyLabel, type GroupCharacterOption, type GroupWithDescription } from '../types';

export interface GroupCardProps {
  group: GroupWithDescription;
  availableCharacters: readonly GroupCharacterOption[];
  busy?: boolean;
  onEnter: (group: GroupWithDescription) => void;
  onEdit: (group: GroupWithDescription) => void;
  onDelete: (group: GroupWithDescription) => void;
}

/** One group row: strategy badge, member avatar/name pills and actions. */
export function GroupCard({
  group,
  availableCharacters,
  busy = false,
  onEnter,
  onEdit,
  onDelete,
}: GroupCardProps) {
  return (
    <GlassCard className="p-4">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <h3 className="text-base font-semibold text-fg">{group.name}</h3>
            <Pill tone="accent" size="xs">
              {activationStrategyLabel(group.activation_strategy)}
            </Pill>
            <Pill size="xs">{group.members.length} 位成员</Pill>
          </div>
          {group.description ? (
            <p className="mt-1 line-clamp-2 text-sm text-fg-muted">{group.description}</p>
          ) : null}
        </div>
        <div className="flex shrink-0 items-center gap-1">
          <Button
            size="sm"
            aria-label={`进入群聊 ${group.name}`}
            onClick={() => onEnter(group)}
          >
            进入群聊
          </Button>
          <IconButton label={`编辑 ${group.name}`} size="sm" onClick={() => onEdit(group)}>
            <Pencil size={15} aria-hidden="true" />
          </IconButton>
          <IconButton
            label={`删除 ${group.name}`}
            size="sm"
            disabled={busy}
            className="text-danger hover:bg-danger-soft"
            onClick={() => onDelete(group)}
          >
            <Trash2 size={15} aria-hidden="true" />
          </IconButton>
        </div>
      </div>
      {group.members.length === 0 ? (
        <p className="mt-3 text-xs text-fg-faint">暂无成员</p>
      ) : (
        <ul className="mt-3 flex flex-wrap gap-1.5" aria-label={`${group.name} 成员`}>
          {group.members.map((member) => {
            const character = availableCharacters.find((item) => item.avatar === member);
            const name = character?.name ?? member;
            return (
              <li
                key={member}
                className="inline-flex items-center gap-1.5 rounded-full border border-line bg-white/5 py-0.5 pr-2.5 pl-0.5 text-xs text-fg"
              >
                <Avatar name={name} src={characterAvatarUrl(member) ?? undefined} size="sm" />
                <span>{name}</span>
              </li>
            );
          })}
        </ul>
      )}
    </GlassCard>
  );
}
