import { useEffect, useState, type FormEvent } from 'react';
import { NotebookPen, X } from 'lucide-react';
import type { ChatMetadata } from '@/entities/chat';
import type { JsonValue } from '@/generated';
import { cn } from '@/shared/lib/cn';
import { Button } from '@/shared/ui';

export interface AuthorNote {
  prompt: string;
  depth: number;
  interval: number;
}

export interface AuthorNotePopoverProps {
  metadata?: ChatMetadata | null;
  onSave: (note: AuthorNote) => void | Promise<void>;
  /** Optional dedicated clear handler; defaults to saving an empty note. */
  onClear?: () => void | Promise<void>;
  disabled?: boolean;
  className?: string;
}

export const DEFAULT_AUTHOR_NOTE_DEPTH = 4;
export const DEFAULT_AUTHOR_NOTE_INTERVAL = 1;

type JsonRecord = { [key: string]: JsonValue };

function asJsonRecord(value: JsonValue | null | undefined): JsonRecord {
  return value !== null && typeof value === 'object' && !Array.isArray(value)
    ? (value as JsonRecord)
    : {};
}

function readInt(value: unknown, fallback: number, min: number): number {
  const parsed = typeof value === 'number' ? value : typeof value === 'string' && value.trim() ? Number(value) : Number.NaN;
  return Number.isFinite(parsed) ? Math.max(min, Math.trunc(parsed)) : fallback;
}

/**
 * Reads `chat_metadata.extensions.rusttavern.author_note` first (matches the
 * prompt assembler), falling back to legacy `note_prompt / note_depth /
 * note_interval` fields with UI defaults.
 */
export function readAuthorNote(metadata: ChatMetadata | null | undefined): AuthorNote {
  const root = asJsonRecord(metadata);
  const custom = asJsonRecord(asJsonRecord(asJsonRecord(root.extensions).rusttavern).author_note);
  const customPrompt = typeof custom.prompt === 'string' ? custom.prompt : '';
  if (customPrompt.trim().length > 0) {
    return {
      prompt: customPrompt,
      depth: readInt(custom.depth, readInt(root.note_depth, DEFAULT_AUTHOR_NOTE_DEPTH, 0), 0),
      interval: readInt(custom.interval, DEFAULT_AUTHOR_NOTE_INTERVAL, 1),
    };
  }
  return {
    prompt: typeof root.note_prompt === 'string' ? root.note_prompt : '',
    depth: readInt(root.note_depth, DEFAULT_AUTHOR_NOTE_DEPTH, 0),
    interval: readInt(root.note_interval, DEFAULT_AUTHOR_NOTE_INTERVAL, 1),
  };
}

/** Writes the author note under `extensions.rusttavern.author_note`, preserving sibling metadata. */
export function withAuthorNoteMetadata(
  metadata: ChatMetadata | null | undefined,
  note: AuthorNote,
): ChatMetadata {
  const root = asJsonRecord(metadata);
  const extensions = asJsonRecord(root.extensions);
  const rusttavern = asJsonRecord(extensions.rusttavern);
  return {
    ...root,
    extensions: {
      ...extensions,
      rusttavern: {
        ...rusttavern,
        author_note: {
          prompt: note.prompt,
          depth: note.depth,
          interval: note.interval,
        },
      },
    },
  };
}

/** Top-bar popover for editing the chat-level 作者注 (Author's Note). */
export function AuthorNotePopover({ metadata, onSave, onClear, disabled = false, className }: AuthorNotePopoverProps) {
  const [open, setOpen] = useState(false);
  const [prompt, setPrompt] = useState('');
  const [depthText, setDepthText] = useState(String(DEFAULT_AUTHOR_NOTE_DEPTH));
  const [intervalText, setIntervalText] = useState(String(DEFAULT_AUTHOR_NOTE_INTERVAL));
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const hasNote = readAuthorNote(metadata).prompt.trim().length > 0;

  useEffect(() => {
    if (!open) return;
    function onKeyDown(event: KeyboardEvent) {
      if (event.key === 'Escape') setOpen(false);
    }
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open]);

  function openPopover() {
    const latest = readAuthorNote(metadata);
    setPrompt(latest.prompt);
    setDepthText(String(latest.depth));
    setIntervalText(String(latest.interval));
    setError(null);
    setOpen(true);
  }

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const depth = Number(depthText.trim());
    const interval = Number(intervalText.trim());
    if (!Number.isInteger(depth) || depth < 0) {
      setError('深度必须是非负整数');
      return;
    }
    if (!Number.isInteger(interval) || interval < 1) {
      setError('间隔必须是至少为 1 的整数');
      return;
    }
    setPending(true);
    setError(null);
    try {
      await onSave({ prompt: prompt.trim(), depth, interval });
      setOpen(false);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : '保存作者注失败');
    } finally {
      setPending(false);
    }
  }

  async function clear() {
    setPending(true);
    setError(null);
    try {
      if (onClear) await onClear();
      else await onSave({ prompt: '', depth: DEFAULT_AUTHOR_NOTE_DEPTH, interval: DEFAULT_AUTHOR_NOTE_INTERVAL });
      setOpen(false);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : '清空作者注失败');
    } finally {
      setPending(false);
    }
  }

  return (
    <div className={cn('relative', className)}>
      <button
        type="button"
        aria-label="作者注"
        aria-haspopup="dialog"
        aria-expanded={open}
        disabled={disabled}
        onClick={() => (open ? setOpen(false) : openPopover())}
        className="glass flex h-10 shrink-0 items-center gap-1.5 whitespace-nowrap rounded-full border border-line px-3 text-xs font-medium text-fg transition-colors hover:bg-surface-hover disabled:opacity-40"
      >
        <NotebookPen size={14} aria-hidden="true" />
        <span>作者注</span>
        {hasNote ? <span aria-hidden="true" className="size-1.5 rounded-full bg-accent shadow-[0_0_6px_currentColor]" /> : null}
      </button>
      {open ? (
        <form role="dialog" aria-label="作者注" noValidate onSubmit={(event) => void save(event)} className="glass-strong shadow-float absolute top-full right-0 z-50 mt-2 flex w-[min(20rem,calc(100vw-1.5rem))] flex-col gap-3 rounded-2xl p-3.5">
          <div className="flex items-center justify-between gap-2">
            <h2 className="text-sm font-semibold text-fg">作者注</h2>
            <button type="button" aria-label="关闭作者注" onClick={() => setOpen(false)} className="grid size-8 place-items-center rounded-full text-fg-muted hover:bg-surface-hover hover:text-fg">
              <X size={15} aria-hidden="true" />
            </button>
          </div>
          <label className="flex flex-col gap-1 text-xs text-fg-muted">
            作者注内容
            <textarea aria-label="作者注内容" rows={4} value={prompt} placeholder="留空则不注入作者注" onChange={(event) => setPrompt(event.target.value)} className="resize-y rounded-xl border border-line bg-input px-3 py-2 text-sm text-fg outline-none placeholder:text-fg-faint focus:border-accent" />
          </label>
          <div className="grid grid-cols-2 gap-2">
            <label className="flex flex-col gap-1 text-xs text-fg-muted">
              深度（距末尾消息数）
              <input aria-label="作者注深度" type="number" min={0} step={1} value={depthText} onChange={(event) => setDepthText(event.target.value)} className="h-10 rounded-xl border border-line bg-input px-3 text-sm text-fg outline-none focus:border-accent" />
            </label>
            <label className="flex flex-col gap-1 text-xs text-fg-muted">
              间隔（每 N 条用户消息）
              <input aria-label="作者注间隔" type="number" min={1} step={1} value={intervalText} onChange={(event) => setIntervalText(event.target.value)} className="h-10 rounded-xl border border-line bg-input px-3 text-sm text-fg outline-none focus:border-accent" />
            </label>
          </div>
          {error ? <p role="alert" className="text-xs text-danger">{error}</p> : null}
          <div className="flex items-center justify-end gap-2">
            <Button type="button" size="sm" variant="ghost" disabled={pending} onClick={() => void clear()}>清空</Button>
            <Button type="submit" size="sm" pending={pending}>保存</Button>
          </div>
        </form>
      ) : null}
    </div>
  );
}
