import { useId, useRef, useState, type ChangeEvent } from 'react';
import { FileJson, MessageCircle, Upload } from 'lucide-react';
import type { Character, CharacterImportPayload, CharacterSummary } from '@/entities/character';
import { Button, GlassCard, ListRow, Modal, Spinner } from '@/shared/ui';
import { describeError, useImportCharacter } from '../model/useCharacterQueries';
import { CharacterArt } from './CharacterCard';

function parseJsonCard(text: string): Record<string, unknown> {
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    throw new Error('JSON 格式无效：请检查文件内容或粘贴的文本');
  }
  if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) {
    throw new Error('角色卡必须是一个 JSON 对象');
  }
  return parsed as Record<string, unknown>;
}

function arrayBufferToBase64(buffer: ArrayBuffer): string {
  const bytes = new Uint8Array(buffer);
  let binary = '';
  const chunkSize = 0x8000;
  for (let offset = 0; offset < bytes.length; offset += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(offset, offset + chunkSize));
  }
  return btoa(binary);
}

function fileFormat(file: File): 'json' | 'png' {
  const lower = file.name.toLowerCase();
  if (lower.endsWith('.json') || file.type === 'application/json') return 'json';
  if (lower.endsWith('.png') || file.type === 'image/png') return 'png';
  throw new Error('只支持 .json 或 .png 角色卡文件');
}

function cardName(card: Record<string, unknown>): string | null {
  const data = card.data;
  const nested =
    typeof data === 'object' && data !== null && !Array.isArray(data)
      ? (data as Record<string, unknown>).name
      : undefined;
  const candidate = nested ?? card.name;
  return typeof candidate === 'string' && candidate.trim() ? candidate.trim() : null;
}

export interface CharacterImportModalProps {
  open: boolean;
  onClose: () => void;
  onStartChat?: (character: CharacterSummary) => void;
}

/** Import a SillyTavern V2 card from a `.json` / `.png` file or pasted JSON. */
export function CharacterImportModal({ open, onClose, onStartChat }: CharacterImportModalProps) {
  const inputId = useId();
  const errorId = `${inputId}-error`;
  const fileInputRef = useRef<HTMLInputElement>(null);
  const [jsonText, setJsonText] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [reading, setReading] = useState(false);
  const [imported, setImported] = useState<Character | null>(null);
  const mutation = useImportCharacter();
  const busy = reading || mutation.isPending;

  function clearInput(): void {
    if (fileInputRef.current) fileInputRef.current.value = '';
  }

  function resetForm(): void {
    setJsonText('');
    setError(null);
    setReading(false);
    setImported(null);
    mutation.reset();
    clearInput();
  }

  function handleClose(): void {
    if (busy) return;
    resetForm();
    onClose();
  }

  function runImport(payload: CharacterImportPayload): void {
    setError(null);
    setImported(null);
    mutation.mutate(payload, {
      onSuccess: (character) => {
        setImported(character);
        setJsonText('');
        clearInput();
      },
      onError: (cause) => {
        setError(describeError(cause));
        clearInput();
      },
    });
  }

  async function handleFileChange(event: ChangeEvent<HTMLInputElement>): Promise<void> {
    const file = event.target.files?.[0];
    if (!file) return;
    setError(null);
    setImported(null);
    setReading(true);
    try {
      const format = fileFormat(file);
      if (format === 'json') {
        const card = parseJsonCard(await file.text());
        runImport({ format: 'json', file_name: file.name, card });
      } else {
        const data_base64 = arrayBufferToBase64(await file.arrayBuffer());
        runImport({ format: 'png', file_name: file.name, data_base64 });
      }
    } catch (cause) {
      setError(describeError(cause));
      clearInput();
    } finally {
      setReading(false);
    }
  }

  function handlePasteImport(): void {
    if (busy || !jsonText.trim()) return;
    try {
      const card = parseJsonCard(jsonText);
      const name = cardName(card);
      runImport({ format: 'json', file_name: name ? `${name}.json` : 'pasted-card.json', card });
    } catch (cause) {
      setError(describeError(cause));
    }
  }

  function handleStartChat(character: Character): void {
    onStartChat?.(character);
    handleClose();
  }

  return (
    <Modal
      open={open}
      onClose={handleClose}
      title="导入角色卡"
      description="支持 SillyTavern V2 的 JSON 或 PNG 角色卡"
      footer={<Button variant="secondary" size="sm" onClick={handleClose} disabled={busy}>关闭</Button>}
    >
      <div className="flex flex-col gap-4">
        {imported ? (
          <div className="flex flex-col gap-2">
            <p role="status" className="text-sm text-success">
              已导入「{imported.name}」
            </p>
            <GlassCard className="overflow-hidden">
              <ListRow
                leading={<CharacterArt character={imported} className="size-11 shrink-0 rounded-full" monogramClassName="text-base" />}
                title={imported.name}
                description={imported.tags.length > 0 ? imported.tags.join(' · ') : '角色卡已保存'}
                trailing={
                  onStartChat ? (
                    <Button size="sm" onClick={() => handleStartChat(imported)}>
                      <MessageCircle size={15} aria-hidden="true" />
                      立即聊天
                    </Button>
                  ) : undefined
                }
              />
            </GlassCard>
          </div>
        ) : null}

        <div className="flex flex-col gap-2">
          <label
            htmlFor={inputId}
            className="flex cursor-pointer items-center gap-3 rounded-2xl border border-dashed border-line-strong bg-surface px-4 py-4 transition-colors hover:bg-surface-hover focus-within:border-accent"
          >
            <span className="grid size-10 shrink-0 place-items-center rounded-full bg-accent-soft text-accent-hover">
              {busy ? <Spinner /> : <Upload size={18} aria-hidden="true" />}
            </span>
            <span className="min-w-0 flex-1">
              <span className="block text-sm font-medium text-fg">{busy ? '正在导入…' : '选择角色卡文件'}</span>
              <span className="mt-0.5 block text-xs text-fg-muted">支持 .json 与 .png，选择后自动导入</span>
            </span>
            <input
              ref={fileInputRef}
              id={inputId}
              data-testid="character-import-input"
              type="file"
              accept=".json,.png"
              className="sr-only"
              disabled={busy}
              aria-describedby={error ? errorId : undefined}
              onChange={(event) => void handleFileChange(event)}
            />
          </label>
          {error ? <p id={errorId} role="alert" className="text-xs text-danger">{error}</p> : null}
        </div>

        <div className="flex items-center gap-3 text-xs text-fg-faint">
          <span className="h-px flex-1 bg-line" />
          或者粘贴 JSON
          <span className="h-px flex-1 bg-line" />
        </div>

        <div className="flex flex-col gap-2">
          <label className="flex flex-col gap-1">
            <span className="text-xs font-medium text-fg-muted">角色卡 JSON</span>
            <textarea
              value={jsonText}
              onChange={(event) => setJsonText(event.target.value)}
              rows={5}
              placeholder='{"spec":"chara_card_v2","data":{"name":"…"}}'
              disabled={busy}
              className="w-full resize-y rounded-xl border border-line bg-surface px-3 py-2 font-mono text-xs text-fg placeholder:text-fg-faint focus:border-accent focus:outline-none disabled:opacity-60"
            />
          </label>
          <div className="flex justify-end">
            <Button
              size="sm"
              variant="secondary"
              pending={busy}
              disabled={!jsonText.trim() || busy}
              onClick={handlePasteImport}
            >
              <FileJson size={15} aria-hidden="true" />
              导入粘贴的 JSON
            </Button>
          </div>
        </div>
      </div>
    </Modal>
  );
}
