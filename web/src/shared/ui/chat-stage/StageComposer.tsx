import { Square, ArrowUp } from 'lucide-react';
import {
  useRef,
  useState,
  type ClipboardEvent,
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

const MAX_HEIGHT_PX = 120;

/** Frosted capsule: auto-growing textarea, Enter sends, Shift+Enter breaks, circular send/stop. */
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
  const [internalDraft, setInternalDraft] = useState('');
  const [dropActive, setDropActive] = useState(false);
  const innerRef = useRef<HTMLTextAreaElement>(null);
  const inputRef = textareaRef ?? innerRef;
  const controlled = value !== undefined;
  const draft = controlled ? value : internalDraft;
  const streaming = status === 'streaming';
  const canSend = !streaming && (draft.trim().length > 0 || allowEmptySend);

  function updateDraft(next: string, cursor: number) {
    if (!controlled) setInternalDraft(next);
    onValueChange?.(next, cursor);
  }

  function submit() {
    const text = draft.trim();
    if (streaming || (!text && !allowEmptySend)) return;
    onSend?.(text);
    if (!controlled) setInternalDraft('');
    if (inputRef.current) inputRef.current.style.height = '';
  }

  function onKeyDown(event: KeyboardEvent<HTMLTextAreaElement>) {
    // `isComposing`: Enter that confirms an IME candidate must not send.
    if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault();
      submit();
    }
  }

  function autoGrow() {
    const input = inputRef.current;
    if (!input) return;
    input.style.height = 'auto';
    input.style.height = `${Math.min(input.scrollHeight, MAX_HEIGHT_PX)}px`;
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
          value={draft}
          onChange={(event) => {
            updateDraft(event.target.value, event.target.selectionStart ?? event.target.value.length);
            autoGrow();
          }}
          onKeyDown={onKeyDown}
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
