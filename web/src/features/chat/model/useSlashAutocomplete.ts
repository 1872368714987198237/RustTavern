import { useCallback, useMemo, useState } from 'react';
import type { CommandSpec } from '@/generated';
import { completeSlash, filterSlashCommands, slashTrigger } from '../lib/slashCommands';
import { useSlashCommands } from './useSlashCommands';

const EMPTY_COMMANDS: readonly CommandSpec[] = [];

/** Minimal key event surface shared by React synthetic events and DOM events. */
export interface SlashKeyEvent {
  key: string;
  shiftKey?: boolean;
  nativeEvent?: { isComposing?: boolean };
  isComposing?: boolean;
  preventDefault: () => void;
}

export interface SlashCompletion {
  value: string;
  cursor: number;
  command: CommandSpec;
}

export interface UseSlashAutocompleteOptions {
  /** Current composer draft. */
  value: string;
  /** Caret offset inside `value`; defaults to the end. */
  cursor?: number;
  /** Write `value` and `cursor` back to the composer when a command is chosen. */
  onInsert: (completion: SlashCompletion) => void;
}

export interface UseSlashAutocompleteResult {
  /** Popover should render (triggered and not dismissed). */
  open: boolean;
  /** Text typed after `/` before the caret. */
  query: string;
  items: readonly CommandSpec[];
  activeIndex: number;
  activeCommand: CommandSpec | null;
  isLoading: boolean;
  isError: boolean;
  setActiveIndex: (index: number) => void;
  select: (command?: CommandSpec) => void;
  dismiss: () => void;
  /** Returns `true` when the key was consumed by the popover. */
  handleKeyDown: (event: SlashKeyEvent) => boolean;
}

/**
 * State and keyboard control for the slash-command popover. Integrators bind
 * `handleKeyDown` to the composer textarea before the normal Enter-to-send path.
 */
export function useSlashAutocomplete({
  value,
  cursor,
  onInsert,
}: UseSlashAutocompleteOptions): UseSlashAutocompleteResult {
  const caret = cursor ?? value.length;
  const trigger = slashTrigger(value, caret);
  const query = trigger?.query ?? '';
  const commandsQuery = useSlashCommands({ enabled: trigger !== null });
  const commands = commandsQuery.data ?? EMPTY_COMMANDS;
  const items = useMemo(() => filterSlashCommands(commands, query), [commands, query]);

  // Escape remembers the exact draft it dismissed; any edit reopens the popover.
  const [dismissedValue, setDismissedValue] = useState<string | null>(null);
  const dismissed = dismissedValue === value;

  // Tag the active row with its query so a new query starts at row 0 without an effect.
  const [selection, setSelection] = useState<{ query: string; index: number }>({
    query: '',
    index: 0,
  });
  const rawIndex = selection.query === query ? selection.index : 0;
  const activeIndex = items.length === 0 ? 0 : Math.min(rawIndex, items.length - 1);
  const activeCommand = items[activeIndex] ?? null;
  const open = trigger !== null && !dismissed;

  const setActiveIndex = useCallback(
    (index: number) => {
      if (items.length === 0) return;
      const wrapped = ((index % items.length) + items.length) % items.length;
      setSelection({ query, index: wrapped });
    },
    [items.length, query],
  );

  const dismiss = useCallback(() => setDismissedValue(value), [value]);

  const select = useCallback(
    (command?: CommandSpec) => {
      const chosen = command ?? activeCommand;
      if (!chosen) return;
      const completion = completeSlash(value, chosen.name);
      onInsert({ ...completion, command: chosen });
    },
    [activeCommand, onInsert, value],
  );

  const handleKeyDown = useCallback(
    (event: SlashKeyEvent): boolean => {
      if (!open) return false;
      if (event.key === 'Escape') {
        event.preventDefault();
        dismiss();
        return true;
      }
      if (items.length === 0) return false;
      if (event.key === 'ArrowDown') {
        event.preventDefault();
        setActiveIndex(activeIndex + 1);
        return true;
      }
      if (event.key === 'ArrowUp') {
        event.preventDefault();
        setActiveIndex(activeIndex - 1);
        return true;
      }
      if (event.key === 'Tab' && !event.shiftKey) {
        event.preventDefault();
        select();
        return true;
      }
      if (event.key === 'Enter') {
        const composing = event.nativeEvent?.isComposing ?? event.isComposing ?? false;
        if (composing) return false;
        event.preventDefault();
        select();
        return true;
      }
      return false;
    },
    [activeIndex, dismiss, items.length, open, select, setActiveIndex],
  );

  return {
    open,
    query,
    items,
    activeIndex,
    activeCommand,
    isLoading: trigger !== null && commandsQuery.isPending,
    isError: trigger !== null && commandsQuery.isError,
    setActiveIndex,
    select,
    dismiss,
    handleKeyDown,
  };
}
