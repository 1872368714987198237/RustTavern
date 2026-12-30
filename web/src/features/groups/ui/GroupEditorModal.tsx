import { useId, useState } from 'react';
import { cn } from '@/shared/lib/cn';
import { Button, Modal, ToggleRow } from '@/shared/ui';
import {
  ACTIVATION_STRATEGIES,
  emptyGroupValue,
  groupEditorValueFrom,
  groupErrorMessage,
  type ActivationStrategy,
  type GroupCharacterOption,
  type GroupEditorValue,
  type GroupWithDescription,
} from '../types';
import { GroupMemberEditor } from './GroupMemberEditor';

export interface GroupEditorModalProps {
  /** `null` creates a new group. */
  initial: GroupWithDescription | null;
  availableCharacters: readonly GroupCharacterOption[];
  onClose: () => void;
  onSubmit: (value: GroupEditorValue) => Promise<void> | void;
}

const FIELD =
  'w-full rounded-xl border border-line bg-surface px-3 py-2 text-sm text-fg placeholder:text-fg-faint outline-none transition-colors focus:border-accent/60 focus:bg-surface-hover';

/** Create/edit a group chat: name, description, ordered members, activation strategy, self-responses. */
export function GroupEditorModal({
  initial,
  availableCharacters,
  onClose,
  onSubmit,
}: GroupEditorModalProps) {
  const radioName = `activation-strategy-${useId()}`;
  const initialValue = initial ? groupEditorValueFrom(initial) : emptyGroupValue();
  const [name, setName] = useState(initialValue.name);
  const [description, setDescription] = useState(initialValue.description);
  const [members, setMembers] = useState<string[]>(initialValue.members);
  const [strategy, setStrategy] = useState<ActivationStrategy>(initialValue.activation_strategy);
  const [allowSelf, setAllowSelf] = useState(initialValue.allow_self_responses);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const editing = initial !== null;
  const canSave = name.trim().length > 0 && members.length >= 2 && !saving;

  async function handleSave() {
    if (!canSave) return;
    setSaving(true);
    setSaveError(null);
    try {
      await onSubmit({
        name: name.trim(),
        description,
        members,
        activation_strategy: strategy,
        allow_self_responses: allowSelf,
      });
    } catch (error) {
      setSaveError(groupErrorMessage(error));
    } finally {
      setSaving(false);
    }
  }

  function handleClose() {
    if (saving) return;
    onClose();
  }

  return (
    <Modal
      open
      onClose={handleClose}
      title={editing ? '编辑群聊' : '新建群聊'}
      description={editing ? `修改 ${initial.name} 的名称、成员与激活策略` : '为至少 2 位角色创建一个群聊'}
      className="max-w-2xl"
      footer={
        <>
          <Button variant="ghost" size="sm" onClick={handleClose} disabled={saving}>
            取消
          </Button>
          <Button size="sm" onClick={() => void handleSave()} disabled={!canSave} pending={saving}>
            {editing ? '保存修改' : '创建群聊'}
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        <label className="block space-y-1">
          <span className="text-xs font-medium text-fg-muted">群聊名称</span>
          <input
            aria-label="群聊名称"
            className={FIELD}
            value={name}
            placeholder="例如：深夜茶话会"
            onChange={(event) => setName(event.target.value)}
          />
        </label>

        <label className="block space-y-1">
          <span className="text-xs font-medium text-fg-muted">群聊描述（可选）</span>
          <textarea
            aria-label="群聊描述"
            rows={2}
            className={`${FIELD} resize-y`}
            value={description}
            placeholder="这个群聊的场景或氛围"
            onChange={(event) => setDescription(event.target.value)}
          />
        </label>

        <GroupMemberEditor
          members={members}
          availableCharacters={availableCharacters}
          onChange={setMembers}
        />

        <fieldset className="space-y-1.5">
          <legend className="text-xs font-medium text-fg-muted">激活策略</legend>
          <div className="grid gap-1.5 sm:grid-cols-2">
            {ACTIVATION_STRATEGIES.map((option) => {
              const active = strategy === option.value;
              return (
                <label
                  key={option.value}
                  className={cn(
                    'flex cursor-pointer items-start gap-2 rounded-xl border px-3 py-2 transition-colors',
                    active
                      ? 'border-accent/60 bg-accent-soft text-fg'
                      : 'border-line bg-surface text-fg-muted hover:bg-surface-hover',
                  )}
                >
                  <input
                    type="radio"
                    name={radioName}
                    value={option.value}
                    checked={active}
                    onChange={() => setStrategy(option.value)}
                    className="mt-0.5 accent-accent"
                  />
                  <span className="min-w-0">
                    <span className="block text-sm font-medium text-fg">{option.label}</span>
                    <span className="block text-xs text-fg-muted">{option.hint}</span>
                  </span>
                </label>
              );
            })}
          </div>
        </fieldset>

        <div className="overflow-hidden rounded-xl border border-line bg-surface">
          <ToggleRow
            title="允许连续自我回应"
            description="允许同一角色连续回应自己刚发出的消息"
            checked={allowSelf}
            onCheckedChange={setAllowSelf}
          />
        </div>

        {saveError ? (
          <p
            role="alert"
            className="rounded-xl border border-danger/30 bg-danger-soft px-3 py-2 text-xs text-danger"
          >
            保存失败：{saveError}
          </p>
        ) : null}
      </div>
    </Modal>
  );
}
