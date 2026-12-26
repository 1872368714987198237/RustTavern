import { useState } from 'react';
import { MessageCircle } from 'lucide-react';
import type { Character, CharacterSummary } from '@/entities/character';
import { Button, GlassCard, ListRow, Modal } from '@/shared/ui';
import type { CharacterCreatePayload } from '../api';
import {
  cleanGreetings,
  describeError,
  parseTagList,
  useCreateCharacter,
} from '../model/useCharacterQueries';
import { AlternateGreetingsField } from './AlternateGreetingsField';
import { CharacterArt } from './CharacterCard';
import { CharacterField } from './CharacterField';

export interface CharacterCreateModalProps {
  open: boolean;
  onClose: () => void;
  onStartChat?: (character: CharacterSummary) => void;
}

/** Create a new character card from a compact form and optionally start chatting. */
export function CharacterCreateModal({ open, onClose, onStartChat }: CharacterCreateModalProps) {
  const [name, setName] = useState('');
  const [tagsText, setTagsText] = useState('');
  const [description, setDescription] = useState('');
  const [personality, setPersonality] = useState('');
  const [scenario, setScenario] = useState('');
  const [firstMes, setFirstMes] = useState('');
  const [greetings, setGreetings] = useState<string[]>([]);
  const [systemPrompt, setSystemPrompt] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [created, setCreated] = useState<Character | null>(null);
  const mutation = useCreateCharacter();
  const busy = mutation.isPending;

  function resetForm(): void {
    setName('');
    setTagsText('');
    setDescription('');
    setPersonality('');
    setScenario('');
    setFirstMes('');
    setGreetings([]);
    setSystemPrompt('');
    setError(null);
    setCreated(null);
    mutation.reset();
  }

  function handleClose(): void {
    if (busy) return;
    resetForm();
    onClose();
  }

  function handleSubmit(): void {
    if (busy || created) return;
    const trimmedName = name.trim();
    if (!trimmedName) {
      setError('角色名不能为空');
      return;
    }
    setError(null);
    const payload: CharacterCreatePayload = {
      name: trimmedName,
      description,
      personality,
      scenario,
      first_mes: firstMes,
      mes_example: '',
      tags: parseTagList(tagsText),
      alternate_greetings: cleanGreetings(greetings),
      system_prompt: systemPrompt,
    };
    mutation.mutate(payload, {
      onSuccess: (character) => setCreated(character),
      onError: (cause) => setError(describeError(cause)),
    });
  }

  function handleStartChat(): void {
    if (!created) return;
    onStartChat?.(created);
    handleClose();
  }

  const footer = created ? (
    <Button variant="secondary" size="sm" onClick={handleClose}>
      关闭
    </Button>
  ) : (
    <>
      <Button variant="secondary" size="sm" onClick={handleClose} disabled={busy}>
        取消
      </Button>
      <Button size="sm" pending={busy} onClick={handleSubmit}>
        创建角色
      </Button>
    </>
  );

  return (
    <Modal
      open={open}
      onClose={handleClose}
      title="新建角色"
      description="填写角色卡基础设定，创建后可立即开始聊天"
      className="max-w-lg"
      footer={footer}
    >
      {created ? (
        <div className="flex flex-col gap-3">
          <p role="status" className="text-sm text-success">
            已创建「{created.name}」
          </p>
          <GlassCard className="overflow-hidden">
            <ListRow
              leading={<CharacterArt character={created} className="size-11 shrink-0 rounded-full" monogramClassName="text-base" />}
              title={created.name}
              description={created.tags.length > 0 ? created.tags.join(' · ') : '角色卡已保存'}
              trailing={
                onStartChat ? (
                  <Button size="sm" onClick={handleStartChat}>
                    <MessageCircle size={15} aria-hidden="true" />
                    开始聊天
                  </Button>
                ) : undefined
              }
            />
          </GlassCard>
        </div>
      ) : (
        <form
          className="flex flex-col gap-4"
          onSubmit={(event) => {
            event.preventDefault();
            handleSubmit();
          }}
        >
          <CharacterField
            label="名称"
            value={name}
            disabled={busy}
            placeholder="例如：黑杰克"
            hint="必填"
            onChange={(value) => {
              setName(value);
              if (error) setError(null);
            }}
          />
          <CharacterField
            label="标签"
            value={tagsText}
            disabled={busy}
            hint="用逗号分隔多个标签"
            onChange={setTagsText}
          />
          <CharacterField label="角色设定" value={description} multiline rows={4} disabled={busy} onChange={setDescription} />
          <CharacterField label="性格" value={personality} multiline rows={2} disabled={busy} onChange={setPersonality} />
          <CharacterField label="场景" value={scenario} multiline rows={2} disabled={busy} onChange={setScenario} />
          <CharacterField label="开场白" value={firstMes} multiline rows={4} disabled={busy} onChange={setFirstMes} />
          <AlternateGreetingsField value={greetings} disabled={busy} onChange={setGreetings} />
          <CharacterField label="系统提示词" value={systemPrompt} multiline rows={3} disabled={busy} onChange={setSystemPrompt} />
          {error ? <p role="alert" className="text-xs text-danger">{error}</p> : null}
        </form>
      )}
    </Modal>
  );
}
