import { useMemo, useState } from 'react';
import { Search, Users } from 'lucide-react';
import { characterAvatarUrl } from '@/entities/character';
import { useCharacters } from '@/features/characters';
import { useChatStore } from '@/features/chat';
import { cn } from '@/shared/lib/cn';
import { Avatar } from '@/shared/ui';

export interface ChatCharacterStripProps {
  onSwitched?: () => void;
}

/** Inline character quick-switcher in the chat sidebar/drawer so users never leave `/chat`. */
export function ChatCharacterStrip({ onSwitched }: ChatCharacterStripProps) {
  const activeCharacter = useChatStore((state) => state.activeCharacter);
  const selectChat = useChatStore((state) => state.selectChat);
  const { data: characters = [] } = useCharacters();
  const [query, setQuery] = useState('');

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return characters;
    return characters.filter((item) => item.name.toLowerCase().includes(q));
  }, [characters, query]);

  if (characters.length === 0) return null;

  return (
    <div className="border-b border-line px-3 pt-3 pb-2.5">
      <div className="mb-2 flex items-center justify-between gap-2">
        <span className="inline-flex items-center gap-1.5 text-xs font-medium text-fg-muted">
          <Users size={13} aria-hidden="true" />
          快速切换角色
        </span>
        <a
          href="#/characters"
          className="text-xs font-medium text-accent-hover transition-colors hover:underline"
        >
          全部 ({characters.length})
        </a>
      </div>
      {characters.length > 5 ? (
        <label className="relative mb-2 block">
          <Search size={13} aria-hidden="true" className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-fg-faint" />
          <input
            type="search"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder="筛选角色…"
            aria-label="筛选角色"
            className="w-full rounded-xl border border-line bg-input py-1.5 pr-2.5 pl-8 text-xs text-fg placeholder:text-fg-faint outline-none focus:border-accent"
          />
        </label>
      ) : null}
      <div className="flex gap-1.5 overflow-x-auto pb-0.5" role="list" aria-label="角色快切">
        {filtered.map((item) => {
          const active = item.name === activeCharacter;
          return (
            <button
              key={item.avatar}
              type="button"
              role="listitem"
              aria-pressed={active}
              onClick={() => {
                if (!active) selectChat(item.name, null);
                onSwitched?.();
              }}
              className={cn(
                'inline-flex min-h-10 shrink-0 items-center gap-1.5 rounded-full border px-2 py-1 pr-3 text-xs font-medium transition-colors active:scale-95',
                active
                  ? 'border-accent/40 bg-accent-soft text-fg'
                  : 'border-line bg-surface text-fg-muted hover:bg-surface-hover hover:text-fg',
              )}
            >
              <Avatar src={characterAvatarUrl(item.avatar) ?? undefined} name={item.name} size="sm" className="size-6 text-[0.625rem]" />
              <span className="max-w-24 truncate">{item.name}</span>
            </button>
          );
        })}
      </div>
    </div>
  );
}
