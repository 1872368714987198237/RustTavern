import { Square, ArrowUp } from 'lucide-react';
import {
  useEffect,
  useRef,
  useState,
  type ChangeEvent,
  type ClipboardEvent,
  type CompositionEvent,
  type DragEvent,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
} from 'react';
import { cn } from '@/shared/lib/cn';

export interface StageComposerProps {
  status: 'idle' | 'streaming';
  onSend?: (text: string) => void;
  onStop?: () => void;
  /** Slot left of the input (attach, persona, quick replies…). */
  leading?: ReactNode;
  /** Optional node above the capsule (attachment tray, slash autocomplete popover). */
  above?: ReactNode;
  placeholder?: string;
  /** Controlled draft; omit to keep the draft inside the composer. */
  value?: string;
  /** Receives `(value, caret)` whenever the textarea or a completion changes. */
  onValueChange?: (value: string, cursor: number) => void;
  /** Shared with the parent so slash autocomplete can listen for keys. */
  textareaRef?: RefObject<HTMLTextAreaElement | null>;
  /** Receives pasted and dropped files (images or text attachments). */
  onFiles?: (files: File[]) => void;
  /** Allow submitting an empty draft (attachments are pending). */
  allowEmptySend?: boolean;
}

export type StageComposerExtras = Omit<StageComposerProps, 'status' | 'onSend' | 'onStop'>;

const MIN_HEIGHT_PX = 44;
const MAX_HEIGHT_PX = 180;

function applyHeight(input: HTMLTextAreaElement | null): void {
  if (!input) return;
  if (typeof CSS !== 'undefined' && typeof CSS.supports === 'function' && CSS.supports('field-sizing', 'content')) {
    input.style.height = '';
    input.style.minHeight = `${MIN_HEIGHT_PX}px`;
    return;
  }
  input.style.height = 'auto';
  const measured = Number.isFinite(input.scrollHeight) ? input.scrollHeight : 0;
  // Never collapse to 0px: an empty textarea keeps the comfortable 44px row.
  input.style.height = `${Math.max(MIN_HEIGHT_PX, Math.min(MAX_HEIGHT_PX, measured))}px`;
}

/**
 * Frosted capsule: auto-growing textarea, Enter sends, Shift+Enter breaks,
 * circular send/stop. The textarea stays permanently mounted and enabled so
 * mobile IME sessions (Huawei / Android / iOS) are never torn down.
 */
export function StageComposer({
  status,
  onSend,
  onStop,
  leading,
  above,
  placeholder = '说点什么…',
  value,
  onValueChange,
  textareaRef,
  onFiles,
  allowEmptySend = false,
}: StageComposerProps) {
  const controlled = value !== undefined;
  // Local buffer mirrors controlled `value` outside IME composition so mobile
  // composition text is never clobbered by a stale parent render.
  const [localValue, setLocalValue] = useState(value ?? '');
  const [dropActive, setDropActive] = useState(false);
  const isComposingRef = useRef(false);
  const innerRef = useRef<HTMLTextAreaElement>(null);
  const inputRef = textareaRef ?? innerRef;
  const streaming = status === 'streaming';
  const canSend = !streaming && (localValue.trim().length > 0 || allowEmptySend);

  useEffect(() => {
    if (!controlled) return;
    if (isComposingRef.current) return;
    if (localValue !== value) setLocalValue(value);
  }, [controlled, localValue, value]);

  useEffect(() => {
    applyHeight(inputRef.current);
  }, [inputRef, localValue]);

  function updateDraft(next: string, cursor: number) {
    setLocalValue(next);
    onValueChange?.(next, cursor);
  }

  function submit() {
    if (streaming || isComposingRef.current) return;
    const text = localValue.trim();
    if (!text && !allowEmptySend) return;
    onSend?.(text);
    if (!controlled) setLocalValue('');
    applyHeight(inputRef.current);
  }

  function onKeyDown(event: KeyboardEvent<HTMLTextAreaElement>) {
    // Enter that confirms an IME candidate (including keyCode 229) must not send.
    const composing =
      event.nativeEvent.isComposing || isComposingRef.current || event.keyCode === 229;
    if (event.key === 'Enter' && !event.shiftKey && !composing) {
      event.preventDefault();
      submit();
    }
  }

  function onChange(event: ChangeEvent<HTMLTextAreaElement>) {
    const next = event.target.value;
    setLocalValue(next);
    if (!isComposingRef.current) {
      onValueChange?.(next, event.target.selectionStart ?? next.length);
    }
    applyHeight(event.target);
  }

  function onCompositionStart() {
    isComposingRef.current = true;
  }

  function onCompositionEnd(event: CompositionEvent<HTMLTextAreaElement>) {
    isComposingRef.current = false;
    const input = event.currentTarget;
    const next = input.value;
    updateDraft(next, input.selectionStart ?? next.length);
    applyHeight(input);
  }

  function onPaste(event: ClipboardEvent<HTMLTextAreaElement>) {
    const files = Array.from(event.clipboardData?.files ?? []);
    if (files.length === 0 || !onFiles) return;
    event.preventDefault();
    onFiles(files);
  }

  function onDrop(event: DragEvent<HTMLDivElement>) {
    if (!onFiles) return;
    const files = Array.from(event.dataTransfer?.files ?? []);
    if (files.length === 0) return;
    event.preventDefault();
    setDropActive(false);
    onFiles(files);
  }

  function onDragOver(event: DragEvent<HTMLDivElement>) {
    if (!onFiles) return;
    event.preventDefault();
    setDropActive(true);
  }

  return (
    <div
      role="group"
      aria-label="消息输入区"
      className="relative flex w-full max-w-[44rem] flex-col gap-2"
      onDragOver={onDragOver}
      onDragLeave={() => setDropActive(false)}
      onDrop={onDrop}
    >
      {above}
      <form
        className={cn('stage-composer', dropActive && 'ring-2 ring-accent')}
        onSubmit={(event) => {
          event.preventDefault();
          submit();
        }}
      >
        {leading}
        <textarea
          ref={inputRef}
          rows={1}
          name="message"
          autoComplete="off"
          enterKeyHint="send"
          aria-label="输入消息"
          placeholder={placeholder}
          value={localValue}
          disabled={false}
          readOnly={false}
          onChange={onChange}
          onKeyDown={onKeyDown}
          onCompositionStart={onCompositionStart}
          onCompositionEnd={onCompositionEnd}
          onPaste={onPaste}
        />
        {streaming ? (
          <button type="button" className="stage-send" aria-label="停止生成" onClick={onStop}>
            <Square size={15} fill="currentColor" aria-hidden="true" />
          </button>
        ) : (
          <button type="submit" className="stage-send" aria-label="发送" disabled={!canSend}>
            <ArrowUp size={20} strokeWidth={2.5} aria-hidden="true" />
          </button>
        )}
      </form>
    </div>
  );
}
