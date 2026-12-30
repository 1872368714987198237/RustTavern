import { useEffect, useId, type RefObject } from 'react';
import { cn } from '@/shared/lib/cn';
import { commandArgs } from '../lib/slashCommands';
import { useSlashAutocomplete, type SlashCompletion } from '../model/useSlashAutocomplete';

export interface SlashAutocompleteProps {
  /** Current composer draft. */
  value: string;
  /** Caret offset inside `value`; defaults to the end. */
  cursor?: number;
  onInsert: (completion: SlashCompletion) => void;
  /**
   * Optional composer textarea. While the popover is open, ArrowUp/ArrowDown,
   * Tab, Enter and Escape are captured on it and stop before the composer's
   * own submit handler.
   */
  textareaRef?: RefObject<HTMLTextAreaElement | null>;
  className?: string;
}

/**
 * Dark-glass slash command popover rendered above the composer. Anchor it in a
 * `relative` wrapper around the composer: the root is absolutely positioned.
 */
export function SlashAutocomplete({
  value,
  cursor,
  onInsert,
  textareaRef,
  className,
}: SlashAutocompleteProps) {
  const state = useSlashAutocomplete({ value, cursor, onInsert });
  const listId = useId();
  const { open, handleKeyDown } = state;

  useEffect(() => {
    const input = textareaRef?.current;
    if (!open || !input) return;
    function onKeyDown(event: KeyboardEvent) {
      if (!handleKeyDown(event)) return;
      // The native listener runs before React's root-delegated handlers.
      event.stopPropagation();
    }
    input.addEventListener('keydown', onKeyDown);
    return () => input.removeEventListener('keydown', onKeyDown);
  }, [handleKeyDown, open, textareaRef]);

  if (!state.open) return null;

  return (
    <div
      id={listId}
      role="listbox"
      aria-label="斜杠命令"
      className={cn(
        'absolute inset-x-0 bottom-full z-20 mb-2 max-h-72 overflow-y-auto overscroll-contain rounded-2xl glass-strong p-1.5 shadow-float',
        className,
      )}
    >
      {state.isError ? (
        <p role="alert" className="px-3 py-3 text-sm text-danger">
          命令列表加载失败
        </p>
      ) : state.isLoading ? (
        <p className="px-3 py-3 text-sm text-fg-muted">正在加载命令…</p>
      ) : state.items.length === 0 ? (
        <p className="px-3 py-3 text-sm text-fg-muted">没有匹配的命令</p>
      ) : (
        state.items.map((command, index) => {
          const active = index === state.activeIndex;
          const aliases = command.aliases ?? [];
          const args = commandArgs(command);
          return (
            <button
              key={command.name}
              type="button"
              id={`${listId}-${index}`}
              role="option"
              aria-selected={active}
              onMouseEnter={() => state.setActiveIndex(index)}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => state.select(command)}
              className={cn(
                'flex w-full flex-col gap-0.5 rounded-xl px-2.5 py-2 text-left transition-colors duration-100',
                active ? 'bg-accent-soft' : 'hover:bg-surface-hover',
              )}
            >
              <span className="flex min-w-0 items-baseline gap-2">
                <span className="shrink-0 font-mono text-sm font-semibold text-fg">
                  /{command.name}
                </span>
                {args ? (
                  <span className="truncate font-mono text-xs text-fg-faint">{args}</span>
                ) : null}
                {aliases.length > 0 ? (
                  <span className="ml-auto shrink-0 font-mono text-[0.6875rem] text-fg-faint">
                    别名 {aliases.map((alias) => `/${alias}`).join(' ')}
                  </span>
                ) : null}
              </span>
              <span className="line-clamp-1 text-xs text-fg-muted">{command.help}</span>
            </button>
          );
        })
      )}
    </div>
  );
}
