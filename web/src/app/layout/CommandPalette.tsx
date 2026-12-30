import {
  Fragment,
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
} from 'react';
import { Search } from 'lucide-react';
import { cn } from '@/shared/lib/cn';
import { applyTheme, usePrefsStore } from '@/shared/model/uiStore';
import { filterPaletteItems, GROUP_LABEL, type PaletteItem } from './commandPaletteModel';
import { usePaletteItems } from './usePaletteItems';

/** Dispatch on `window` to open an uncontrolled palette from anywhere. */
export const OPEN_COMMAND_PALETTE_EVENT = 'rusttavern:open-palette';

export interface CommandPaletteProps {
  /** Controlled open state. Omit to listen for Ctrl/Meta+K and the open event. */
  open?: boolean;
  onClose?: () => void;
}

/**
 * Global command palette: navigation, character switching and quick actions.
 * Keyboard: Ctrl/Meta+K opens, arrows move, Enter runs, Escape closes.
 */
export function CommandPalette({ open: controlledOpen, onClose }: CommandPaletteProps) {
  const isControlled = controlledOpen !== undefined;
  const [uncontrolledOpen, setUncontrolledOpen] = useState(false);
  const open = isControlled ? controlledOpen : uncontrolledOpen;

  const close = useCallback(() => {
    if (!isControlled) setUncontrolledOpen(false);
    onClose?.();
  }, [isControlled, onClose]);

  useEffect(() => {
    if (isControlled) return;
    function onKeyDown(event: globalThis.KeyboardEvent) {
      if (event.altKey || event.isComposing) return;
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
        event.preventDefault();
        setUncontrolledOpen(true);
      }
    }
    const onOpenEvent = () => setUncontrolledOpen(true);
    window.addEventListener('keydown', onKeyDown);
    window.addEventListener(OPEN_COMMAND_PALETTE_EVENT, onOpenEvent);
    return () => {
      window.removeEventListener('keydown', onKeyDown);
      window.removeEventListener(OPEN_COMMAND_PALETTE_EVENT, onOpenEvent);
    };
  }, [isControlled]);

  const theme = usePrefsStore((state) => state.theme);
  useEffect(() => applyTheme(theme), [theme]);
  const items = usePaletteItems(open);

  const [query, setQuery] = useState('');
  const [activeIndex, setActiveIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const listId = useId();

  useEffect(() => {
    if (!open) return;
    setQuery('');
    setActiveIndex(0);
    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    inputRef.current?.focus();
    return () => {
      if (opener?.isConnected) opener.focus();
    };
  }, [open]);

  const filtered = useMemo(() => filterPaletteItems(items, query), [items, query]);
  const active = filtered.length === 0 ? 0 : Math.min(activeIndex, filtered.length - 1);
  const activeItem = filtered[active] ?? null;
  const optionId = (index: number) => `${listId}-option-${index}`;

  useEffect(() => {
    if (!open || !activeItem) return;
    document.getElementById(optionId(active))?.scrollIntoView?.({ block: 'nearest' });
  }, [active, activeItem, listId, open]);

  function runItem(item: PaletteItem | null) {
    if (!item) return;
    close();
    void item.run();
  }

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (event.key === 'Escape') {
      event.preventDefault();
      close();
      return;
    }
    if (event.key === 'Tab') {
      event.preventDefault();
      inputRef.current?.focus();
      return;
    }
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      if (filtered.length > 0) setActiveIndex((active + 1) % filtered.length);
      return;
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      if (filtered.length > 0) setActiveIndex((active - 1 + filtered.length) % filtered.length);
      return;
    }
    if (event.key === 'Enter' && !event.nativeEvent.isComposing) {
      event.preventDefault();
      runItem(activeItem);
    }
  }

  if (!open) return null;

  return (
    <div
      className="fixed inset-0 z-(--z-modal) flex items-start justify-center p-4 pt-[12vh]"
      onKeyDown={onKeyDown}
    >
      <div aria-hidden="true" className="absolute inset-0 bg-scrim" onClick={close} />
      <div
        role="dialog"
        aria-modal="true"
        aria-label="命令面板"
        className="relative flex max-h-[min(75dvh,32rem)] w-full max-w-xl flex-col overflow-hidden rounded-3xl glass-strong shadow-float"
      >
        <div className="flex items-center gap-2 border-b border-line px-4">
          <Search size={16} aria-hidden="true" className="shrink-0 text-fg-faint" />
          <input
            ref={inputRef}
            type="text"
            role="combobox"
            aria-expanded="true"
            aria-controls={listId}
            aria-autocomplete="list"
            aria-activedescendant={activeItem ? optionId(active) : undefined}
            aria-label="搜索命令和操作"
            placeholder="搜索页面、角色或快捷操作…"
            autoComplete="off"
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              setActiveIndex(0);
            }}
            className="h-12 min-w-0 flex-1 bg-transparent text-sm text-fg placeholder:text-fg-faint focus:outline-none"
          />
          <kbd className="hidden shrink-0 rounded-md border border-line px-1.5 py-0.5 text-[0.6875rem] text-fg-faint sm:block">
            Esc
          </kbd>
        </div>
        <div
          id={listId}
          role="listbox"
          aria-label="可用操作"
          className="min-h-0 flex-1 overflow-y-auto overscroll-contain p-1.5"
        >
          {filtered.length === 0 ? (
            <p className="px-3 py-8 text-center text-sm text-fg-muted">没有匹配的操作</p>
          ) : (
            filtered.map((item, index) => {
              const showHeader = index === 0 || filtered[index - 1]?.group !== item.group;
              const selected = index === active;
              return (
                <Fragment key={item.id}>
                  {showHeader ? (
                    <div
                      role="presentation"
                      className="px-2.5 pt-2.5 pb-1 text-[0.6875rem] font-semibold tracking-wide text-fg-faint"
                    >
                      {GROUP_LABEL[item.group]}
                    </div>
                  ) : null}
                  <button
                    type="button"
                    id={optionId(index)}
                    role="option"
                    aria-selected={selected}
                    onMouseEnter={() => setActiveIndex(index)}
                    onClick={() => runItem(item)}
                    className={cn(
                      'flex w-full items-center gap-3 rounded-xl px-2.5 py-2 text-left text-sm transition-colors',
                      selected ? 'bg-accent-soft text-fg' : 'text-fg-muted hover:bg-surface-hover hover:text-fg',
                    )}
                  >
                    <span
                      aria-hidden="true"
                      className={cn(
                        'grid size-7 shrink-0 place-items-center rounded-lg border border-line',
                        selected ? 'bg-accent/20 text-accent-hover' : 'bg-surface',
                      )}
                    >
                      <item.Icon size={15} strokeWidth={1.8} />
                    </span>
                    <span className="min-w-0 flex-1">
                      <span className="block truncate font-medium">{item.label}</span>
                      {item.hint ? (
                        <span className="block truncate text-xs text-fg-faint">{item.hint}</span>
                      ) : null}
                    </span>
                  </button>
                </Fragment>
              );
            })
          )}
        </div>
      </div>
    </div>
  );
}
