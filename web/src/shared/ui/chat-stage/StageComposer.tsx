import { Square, ArrowUp } from 'lucide-react';
import { useRef, useState, type KeyboardEvent, type ReactNode } from 'react';

export interface StageComposerProps {
  status: 'idle' | 'streaming';
  onSend?: (text: string) => void;
  onStop?: () => void;
  /** Slot left of the input (attach, persona, quick replies…). */
  leading?: ReactNode;
  placeholder?: string;
}

const MAX_HEIGHT_PX = 120;

/** Frosted capsule: auto-growing textarea, Enter sends, Shift+Enter breaks, circular send/stop. */
export function StageComposer({
  status,
  onSend,
  onStop,
  leading,
  placeholder = '说点什么…',
}: StageComposerProps) {
  const [draft, setDraft] = useState('');
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const streaming = status === 'streaming';
  const canSend = !streaming && draft.trim().length > 0;

  function submit() {
    const text = draft.trim();
    if (!text || streaming) return;
    onSend?.(text);
    setDraft('');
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

  return (
    <form
      className="stage-composer"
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
          setDraft(event.target.value);
          autoGrow();
        }}
        onKeyDown={onKeyDown}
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
  );
}
