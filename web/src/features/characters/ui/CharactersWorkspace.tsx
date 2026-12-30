import { useId, useMemo, useState } from 'react';
import { Plus, Search, SearchX, UserPlus, Users, X } from 'lucide-react';
import type { CharacterSummary } from '@/entities/character';
import { Button, EmptyState, IconButton, Pill, Spinner } from '@/shared/ui';
import {
  collectTags,
  describeError,
  filterCharacters,
  useCharacters,
} from '../model/useCharacterQueries';
import { CharacterCreateModal } from './CharacterCreateModal';
import { CharacterDetailDrawer } from './CharacterDetailDrawer';
import { CharacterGrid } from './CharacterGrid';
import { CharacterImportModal } from './CharacterImportModal';

const EMPTY: readonly CharacterSummary[] = [];

export interface CharactersWorkspaceProps {
  /** Called when the user chooses to chat with a character. */
  onStartChat: (character: CharacterSummary) => void;
}

/** Character library: search, tag filters, portrait grid, import and editing. */
export function CharactersWorkspace({ onStartChat }: CharactersWorkspaceProps) {
  const searchId = useId();
  const [search, setSearch] = useState('');
  const [tag, setTag] = useState<string | null>(null);
  const [selectedName, setSelectedName] = useState<string | null>(null);
  const [importOpen, setImportOpen] = useState(false);
  const [createOpen, setCreateOpen] = useState(false);

  const charactersQuery = useCharacters();
  const characters = charactersQuery.data ?? EMPTY;
  const tags = useMemo(() => collectTags(characters), [characters]);
  const filtered = useMemo(
    () => filterCharacters(characters, { query: search, tag }),
    [characters, search, tag],
  );
  const hasFilters = search.trim().length > 0 || tag !== null;

  function handleStartChat(character: CharacterSummary): void {
    setSelectedName(null);
    onStartChat(character);
  }

  function clearFilters(): void {
    setSearch('');
    setTag(null);
  }

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-col gap-3">
        <div className="flex flex-wrap items-center gap-2">
          <div className="relative min-w-0 flex-1 basis-52">
            <label htmlFor={searchId} className="sr-only">
              搜索角色
            </label>
            <Search
              size={16}
              aria-hidden="true"
              className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-fg-faint"
            />
            <input
              id={searchId}
              type="search"
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              placeholder="搜索角色名、标签或备注…"
              className="h-11 w-full rounded-full border border-line bg-surface pr-10 pl-9 text-sm text-fg placeholder:text-fg-faint focus:border-accent focus:outline-none"
            />
            {search ? (
              <IconButton
                label="清除搜索"
                size="sm"
                className="absolute top-1/2 right-1 -translate-y-1/2"
                onClick={() => setSearch('')}
              >
                <X size={15} aria-hidden="true" />
              </IconButton>
            ) : null}
          </div>
          <div className="flex items-center gap-2">
            <Button onClick={() => setCreateOpen(true)}>
              <UserPlus size={16} aria-hidden="true" />
              新建角色
            </Button>
            <Button variant="secondary" onClick={() => setImportOpen(true)}>
              <Plus size={16} aria-hidden="true" />
              导入角色卡
            </Button>
          </div>
        </div>

        {tags.length > 0 ? (
          <div className="flex flex-wrap items-center gap-2" role="group" aria-label="按标签筛选">
            <button
              type="button"
              aria-pressed={tag === null}
              onClick={() => setTag(null)}
              className="rounded-full"
            >
              <Pill tone={tag === null ? 'accent' : 'neutral'}>全部</Pill>
            </button>
            {tags.map((item) => {
              const active = tag === item;
              return (
                <button
                  key={item}
                  type="button"
                  aria-pressed={active}
                  onClick={() => setTag(active ? null : item)}
                  className="rounded-full"
                >
                  <Pill tone={active ? 'accent' : 'neutral'}>{item}</Pill>
                </button>
              );
            })}
          </div>
        ) : null}

        {hasFilters && !charactersQuery.isLoading && !charactersQuery.isError && characters.length > 0 ? (
          <p aria-live="polite" className="text-xs text-fg-faint">
            显示 {filtered.length} / {characters.length} 位角色
          </p>
        ) : null}
      </div>

      {charactersQuery.isLoading ? (
        <div
          role="status"
          className="flex items-center justify-center gap-2 py-16 text-sm text-fg-muted"
        >
          <Spinner /> 正在加载角色…
        </div>
      ) : charactersQuery.isError ? (
        <EmptyState
          icon={<Users size={22} aria-hidden="true" />}
          title="无法加载角色"
          description={describeError(charactersQuery.error)}
          action={
            <Button size="sm" variant="secondary" onClick={() => void charactersQuery.refetch()}>
              重试
            </Button>
          }
        />
      ) : characters.length === 0 ? (
        <EmptyState
          icon={<Users size={22} aria-hidden="true" />}
          title="还没有角色卡"
          description="新建一张角色卡，或导入 SillyTavern V2 角色卡（JSON 或 PNG）开始聊天。"
          action={
            <>
              <Button size="sm" onClick={() => setCreateOpen(true)}>
                <UserPlus size={16} aria-hidden="true" />
                新建角色
              </Button>
              <Button size="sm" variant="secondary" onClick={() => setImportOpen(true)}>
                <Plus size={16} aria-hidden="true" />
                导入角色卡
              </Button>
            </>
          }
        />
      ) : filtered.length === 0 ? (
        <EmptyState
          icon={<SearchX size={22} aria-hidden="true" />}
          title="没有匹配的角色"
          description="换个关键词或清除标签筛选。"
          action={
            <Button size="sm" variant="secondary" onClick={clearFilters}>
              清除筛选
            </Button>
          }
        />
      ) : (
        <CharacterGrid
          characters={filtered}
          onOpen={(character) => setSelectedName(character.name)}
          onStartChat={handleStartChat}
        />
      )}

      <CharacterCreateModal
        open={createOpen}
        onClose={() => setCreateOpen(false)}
        onStartChat={handleStartChat}
      />
      <CharacterImportModal
        open={importOpen}
        onClose={() => setImportOpen(false)}
        onStartChat={handleStartChat}
      />
      <CharacterDetailDrawer
        characterName={selectedName}
        onClose={() => setSelectedName(null)}
        onSaved={(updated) => setSelectedName(updated.name)}
        onStartChat={handleStartChat}
      />
    </div>
  );
}
