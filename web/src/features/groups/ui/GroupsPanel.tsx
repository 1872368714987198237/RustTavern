import { useEffect, useState } from 'react';
import { Plus, Users } from 'lucide-react';
import { toast } from '@/shared/model/uiStore';
import { Button, EmptyState, GlassCard, Spinner } from '@/shared/ui';
import { createGroup, deleteGroup, listGroups, updateGroup } from '../api';
import {
  groupErrorMessage,
  groupUpsertBody,
  toGroupWithDescription,
  type GroupCharacterOption,
  type GroupEditorValue,
  type GroupUpdateBody,
  type GroupWithDescription,
} from '../types';
import { GroupCard } from './GroupCard';
import { GroupEditorModal } from './GroupEditorModal';

export interface GroupsPanelProps {
  /** Character library used to resolve member avatars/names and populate the editor picker. */
  availableCharacters: readonly GroupCharacterOption[];
  /** Called when the user chooses 「进入群聊」. */
  onEnterGroup?: (group: GroupWithDescription) => void;
}

/** Applies an optional description without storing an explicit `undefined` key. */
function withDescription(
  group: GroupWithDescription,
  description: string | null | undefined,
): GroupWithDescription {
  return typeof description === 'string' ? { ...group, description } : group;
}

/** SillyTavern group chat management: list, create, edit, delete and enter groups. */
export function GroupsPanel({ availableCharacters, onEnterGroup }: GroupsPanelProps) {
  const [groups, setGroups] = useState<GroupWithDescription[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);
  const [editorOpen, setEditorOpen] = useState(false);
  const [editingGroup, setEditingGroup] = useState<GroupWithDescription | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setLoadError(null);
    void (async () => {
      try {
        const items = await listGroups();
        if (cancelled) return;
        if (!Array.isArray(items)) throw new Error('群聊列表响应格式无效');
        setGroups(items.map((item) => toGroupWithDescription(item)));
        setLoading(false);
      } catch (error) {
        if (cancelled) return;
        setLoadError(groupErrorMessage(error));
        setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [reloadKey]);

  function openCreate() {
    setEditingGroup(null);
    setEditorOpen(true);
  }

  function openEdit(group: GroupWithDescription) {
    setEditingGroup(group);
    setEditorOpen(true);
  }

  function closeEditor() {
    setEditorOpen(false);
    setEditingGroup(null);
  }

  async function handleCreate(value: GroupEditorValue) {
    setBusyId('new');
    try {
      const body = groupUpsertBody(value);
      const created = await createGroup(body);
      const createdGroup = toGroupWithDescription(created);
      setGroups((prev) => [
        ...prev,
        withDescription(createdGroup, createdGroup.description ?? body.description),
      ]);
      closeEditor();
      toast.success('群聊已创建', { description: created.name });
    } finally {
      setBusyId(null);
    }
  }

  async function handleUpdate(group: GroupWithDescription, value: GroupEditorValue) {
    setBusyId(group.id);
    try {
      const body: GroupUpdateBody = {
        ...groupUpsertBody(value),
        description: value.description.trim(),
      };
      const updated = await updateGroup(group.id, body);
      const updatedGroup = toGroupWithDescription(updated);
      setGroups((prev) =>
        prev.map((item) =>
          item.id === group.id
            ? withDescription(updatedGroup, updatedGroup.description ?? body.description)
            : item,
        ),
      );
      closeEditor();
      toast.success('群聊已保存', { description: updatedGroup.name });
    } finally {
      setBusyId(null);
    }
  }

  async function handleDelete(group: GroupWithDescription) {
    setBusyId(group.id);
    try {
      await deleteGroup(group.id);
      setGroups((prev) => prev.filter((item) => item.id !== group.id));
      toast.success('群聊已删除', { description: group.name });
    } catch (error) {
      toast.error('删除群聊失败', { description: groupErrorMessage(error) });
    } finally {
      setBusyId(null);
    }
  }

  return (
    <section aria-label="群聊管理" className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="min-w-0">
          <h2 className="text-sm font-semibold text-fg">群聊</h2>
          <p className="mt-0.5 text-xs text-fg-muted">让多个角色在同一场聊天中互动。</p>
        </div>
        <Button size="sm" onClick={openCreate} disabled={loading}>
          <Plus size={15} aria-hidden="true" />
          新建群聊
        </Button>
      </div>

      {loading && groups.length === 0 ? (
        <GlassCard className="flex items-center gap-2 p-4 text-sm text-fg-muted">
          <Spinner />
          正在加载群聊…
        </GlassCard>
      ) : loadError ? (
        <GlassCard className="flex flex-wrap items-center justify-between gap-3 p-4">
          <p role="alert" className="text-sm text-danger">
            读取群聊失败：{loadError}
          </p>
          <Button size="sm" variant="secondary" onClick={() => setReloadKey((key) => key + 1)}>
            重试
          </Button>
        </GlassCard>
      ) : groups.length === 0 ? (
        <EmptyState
          icon={<Users size={22} aria-hidden="true" />}
          title="还没有群聊"
          description="创建群聊，把 2 位以上角色放进同一场对话里。"
          action={
            <Button size="sm" onClick={openCreate}>
              <Plus size={15} aria-hidden="true" />
              新建群聊
            </Button>
          }
        />
      ) : (
        <div className="space-y-2.5">
          {groups.map((group) => (
            <GroupCard
              key={group.id}
              group={group}
              availableCharacters={availableCharacters}
              busy={busyId === group.id}
              onEnter={(item) => onEnterGroup?.(item)}
              onEdit={openEdit}
              onDelete={(item) => void handleDelete(item)}
            />
          ))}
        </div>
      )}

      {editorOpen ? (
        <GroupEditorModal
          initial={editingGroup}
          availableCharacters={availableCharacters}
          onClose={closeEditor}
          onSubmit={(value) =>
            editingGroup ? handleUpdate(editingGroup, value) : handleCreate(value)
          }
        />
      ) : null}
    </section>
  );
}
