import { useLayoutEffect, useRef, type RefObject } from 'react';

export const MACROS: readonly string[] = [
  '{{char}}',
  '{{user}}',
  '{{persona}}',
  '{{scenario}}',
  '{{lastMessage}}',
  '{{time}}',
  '{{roll::1d20}}',
];

export interface MacroToolbarProps {
  /** The content textarea; macros are inserted at its caret and the caret lands after the macro. */
  textareaRef: RefObject<HTMLTextAreaElement | null>;
  value: string;
  onChange: (value: string) => void;
}

/** One-click macro insertion at the caret position of the entry editor. */
export function MacroToolbar({ textareaRef, value, onChange }: MacroToolbarProps) {
  const caret = useRef<number | null>(null);

  useLayoutEffect(() => {
    const textarea = textareaRef.current;
    if (textarea && caret.current !== null) {
      textarea.focus();
      textarea.setSelectionRange(caret.current, caret.current);
    }
    caret.current = null;
  }, [value, textareaRef]);

  const insert = (macro: string) => {
    const textarea = textareaRef.current;
    if (!textarea) return;
    const start = textarea.selectionStart ?? value.length;
    const end = textarea.selectionEnd ?? start;
    caret.current = start + macro.length;
    onChange(`${value.slice(0, start)}${macro}${value.slice(end)}`);
  };

  return (
    <div className="flex flex-wrap items-center gap-1.5" role="toolbar" aria-label="快速插入宏">
      <span className="text-[0.6875rem] text-fg-faint">宏</span>
      {MACROS.map((macro) => (
        <button
          key={macro}
          type="button"
          onClick={() => insert(macro)}
          className="min-h-8 rounded-full border border-line bg-surface px-2.5 font-mono text-xs text-accent-hover transition-colors hover:border-accent/50 hover:bg-accent-soft"
        >
          {macro}
        </button>
      ))}
    </div>
  );
}
