import { useRef, useState } from 'react';
import { FileImage, FileJson, MessageCircle, Trash2 } from 'lucide-react';
import type { Character, CharacterSummary } from '@/entities/character';
import { Button, Drawer, GlassCard, Spinner, buttonClasses } from '@/shared/ui';
import { exportCharacterUrl } from '../api';
import {
  characterDraftToUpdate,
  describeError,
  toCharacterDraft,
  useCharacterDetail,
  useDeleteCharacter,
  useUpdateCharacter,
  type CharacterDraft,
} from '../model/useCharacterQueries';
import { AlternateGreetingsField } from './AlternateGreetingsField';
import { CharacterArt } from './CharacterCard';
import { CharacterField } from './CharacterField';

export interface CharacterDetailDrawerProps {
  characterName: string | null;
  onClose: () => void;
  onSaved?: (character: Character) => void;
  onStartChat: (character: CharacterSummary) => void;
}

/** View, edit and delete one character card in a side drawer. */
export function CharacterDetailDrawer({ characterName, onClose, onSaved, onStartChat }: CharacterDetailDrawerProps) {
  const open = characterName !== null;
  const lastOpenName = useRef<string | null>(null);
  if (characterName !== null) lastOpenName.current = characterName;
  const activeName = characterName ?? lastOpenName.current;

  const detailQuery = useCharacterDetail(activeName, open);
  const updateMutation = useUpdateCharacter();
  const deleteMutation = useDeleteCharacter();
  const [draft, setDraft] = useState<CharacterDraft | null>(null);
  const [draftFor, setDraftFor] = useState<string | null>(null);
  const [formError, setFormError] = useState<string | null>(null);
  const [confirmingDelete, setConfirmingDelete] = useState(false);
  const [deleteChats, setDeleteChats] = useState(false);
  const [deleteError, setDeleteError] = useState<string | null>(null);

  const character = detailQuery.data;
  const currentDraft = character
    ? draftFor === character.name && draft
      ? draft
      : toCharacterDraft(character)
    : null;
  const saving = updateMutation.isPending;

  function updateDraft(patch: Partial<CharacterDraft>): void {
    if (!character || !currentDraft) return;
    setDraft({ ...currentDraft, ...patch });
    setDraftFor(character.name);
  }

  function handleClose(): void {
    setDraft(null);
    setDraftFor(null);
    setFormError(null);
    setConfirmingDelete(false);
    setDeleteChats(false);
    setDeleteError(null);
    onClose();
  }

  function handleSave(): void {
    if (!character || !currentDraft || saving) return;
    if (!currentDraft.name.trim()) {
      setFormError('角色名不能为空');
      return;
    }
    setFormError(null);
    updateMutation.mutate(
      { name: character.name, patch: characterDraftToUpdate(currentDraft) },
      {
        onSuccess: (updated) => {
          setDraft(null);
          setDraftFor(null);
          onSaved?.(updated);
        },
        onError: (cause) => setFormError(describeError(cause)),
      },
    );
  }

  function handleDelete(): void {
    if (!character || deleteMutation.isPending) return;
    setDeleteError(null);
    deleteMutation.mutate(
      { name: character.name, deleteChats },
      { onSuccess: handleClose, onError: (cause) => setDeleteError(describeError(cause)) },
    );
  }

  const deleteFooter = character ? (
    <div className="flex flex-col gap-2">
      <p className="text-xs text-fg-muted">确认删除「{character.name}」？此操作不可恢复。</p>
      <label className="flex items-center gap-2 text-xs text-fg-muted">
        <input
          type="checkbox"
          checked={deleteChats}
          onChange={(event) => setDeleteChats(event.target.checked)}
          disabled={deleteMutation.isPending}
          className="size-4 accent-accent"
        />
        同时删除该角色的聊天记录
      </label>
      {deleteError ? <p role="alert" className="text-xs text-danger">{deleteError}</p> : null}
      <div className="flex gap-2">
        <Button variant="secondary" size="sm" className="flex-1" disabled={deleteMutation.isPending} onClick={() => { setConfirmingDelete(false); setDeleteError(null); }}>
          取消
        </Button>
        <Button variant="danger" size="sm" className="flex-1" pending={deleteMutation.isPending} onClick={handleDelete}>
          确认删除
        </Button>
      </div>
    </div>
  ) : undefined;

  const actionFooter = character ? (
    <div className="flex flex-col gap-2">
      <div className="flex items-center gap-2">
        <a
          href={exportCharacterUrl(character.name, 'json')}
          download={`${character.name}.json`}
          className={buttonClasses('secondary', 'sm', 'min-w-0 flex-1')}
        >
          <FileJson size={15} aria-hidden="true" />
          导出 JSON
        </a>
        <a
          href={exportCharacterUrl(character.name, 'png')}
          download={`${character.name}.png`}
          className={buttonClasses('secondary', 'sm', 'min-w-0 flex-1')}
        >
          <FileImage size={15} aria-hidden="true" />
          导出 PNG
        </a>
      </div>
      <div className="flex items-center gap-2">
        <Button variant="secondary" size="sm" className="flex-1" onClick={() => onStartChat(character)}>
          <MessageCircle size={15} aria-hidden="true" />
          开始聊天
        </Button>
        <Button variant="danger" size="sm" onClick={() => setConfirmingDelete(true)}>
          <Trash2 size={15} aria-hidden="true" />
          删除
        </Button>
      </div>
    </div>
  ) : undefined;

  return (
    <Drawer
      open={open}
      onClose={handleClose}
      title={character?.name ?? '角色详情'}
      description={character?.creator?.trim() || '查看与编辑角色卡'}
      variant="side"
      onSave={character && currentDraft ? handleSave : undefined}
      saveLabel={saving ? '保存中…' : '保存'}
      footer={confirmingDelete ? deleteFooter : actionFooter}
    >
      {detailQuery.isLoading && !character ? (
        <div role="status" className="flex items-center justify-center gap-2 py-16 text-sm text-fg-muted">
          <Spinner /> 正在读取角色卡…
        </div>
      ) : detailQuery.isError && !character ? (
        <div role="alert" className="flex flex-col items-center gap-3 py-14 text-center">
          <p className="text-sm text-danger">{describeError(detailQuery.error)}</p>
          <Button variant="secondary" size="sm" onClick={() => void detailQuery.refetch()}>重试</Button>
        </div>
      ) : character && currentDraft ? (
        <div className="flex flex-col gap-4 px-2 pb-4">
          <GlassCard className="flex items-center gap-3 p-3">
            <CharacterArt character={character} className="size-14 shrink-0 rounded-2xl" monogramClassName="text-xl" />
            <div className="min-w-0 flex-1">
              <p className="truncate text-sm font-semibold text-fg">{character.name}</p>
              <p className="mt-0.5 text-xs text-fg-muted">
                {character.character_version?.trim() ? `版本 ${character.character_version}` : '角色卡'}
                {character.alternate_greetings?.length ? ` · ${character.alternate_greetings.length} 条备用开场白` : ''}
              </p>
            </div>
          </GlassCard>
          <CharacterField label="名字" value={currentDraft.name} disabled={saving} onChange={(value) => updateDraft({ name: value })} />
          <CharacterField label="描述" value={currentDraft.description} multiline rows={4} disabled={saving} onChange={(value) => updateDraft({ description: value })} />
          <CharacterField label="性格" value={currentDraft.personality} multiline rows={2} disabled={saving} onChange={(value) => updateDraft({ personality: value })} />
          <CharacterField label="场景" value={currentDraft.scenario} multiline rows={2} disabled={saving} onChange={(value) => updateDraft({ scenario: value })} />
          <CharacterField label="开场白" value={currentDraft.first_mes} multiline rows={5} disabled={saving} onChange={(value) => updateDraft({ first_mes: value })} />
          <AlternateGreetingsField
            value={currentDraft.alternate_greetings}
            disabled={saving}
            onChange={(next) => updateDraft({ alternate_greetings: next })}
          />
          <CharacterField label="系统提示词" value={currentDraft.system_prompt} multiline rows={3} disabled={saving} onChange={(value) => updateDraft({ system_prompt: value })} />
          <CharacterField label="作者备注" value={currentDraft.creator_notes} multiline rows={2} disabled={saving} onChange={(value) => updateDraft({ creator_notes: value })} />
          <CharacterField label="标签" value={currentDraft.tagsText} hint="用逗号分隔多个标签" disabled={saving} onChange={(value) => updateDraft({ tagsText: value })} />
          {formError ? <p role="alert" className="text-xs text-danger">{formError}</p> : null}
        </div>
      ) : null}
    </Drawer>
  );
}
