import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Search } from 'lucide-react';
import { chatDisplayName } from '@/entities/chat';
import { cn } from '@/shared/lib/cn';
import { useLatest } from '@/shared/lib/useLatest';
import { Modal, Pill, Spinner } from '@/shared/ui';

export type ChatSearchScope = 'chat' | 'character' | 'all';

export interface ChatSearchHit {
  characterName: string;
  fileName: string;
  chatTitle: string;
  /** Zero-based message floor index. */
  index: number;
  snippet: string;
  isUser?: boolean;
}

export interface ChatSearchModalProps {
  open: boolean;
  onClose: () => void;
  onSearch: (
    query: string,
    scope: ChatSearchScope,
  ) => readonly ChatSearchHit[] | Promise<readonly ChatSearchHit[]>;
  onSelectHit: (hit: ChatSearchHit) => void;
  initialScope?: ChatSearchScope;
  debounceMs?: number;
  className?: string;
}

const SCOPES: readonly { value: ChatSearchScope; label: string }[] = [
  { value: 'chat', label: '当前对话' },
  { value: 'character', label: '当前角色' },
  { value: 'all', label: '全部对话' },
];

type Status = 'idle' | 'loading' | 'done' | 'error';

function highlight(text: string, query: string): ReactNode {
  const trimmed = query.trim();
  if (!trimmed) return text;
  const escaped = trimmed.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const parts = text.split(new RegExp(`(${escaped})`, 'gi'));
  if (parts.length === 1) return text;
  const needle = trimmed.toLowerCase();
  return parts.map((part, index) =>
    part.toLowerCase() === needle ? (
      <mark key={`${part}-${index}`} className="rounded bg-accent-soft px-0.5 text-fg">
        {part}
      </mark>
    ) : (
      part
    ),
  );
}

/** Glass cross-chat search dialog with scope switching, debounce and hit highlighting. */
export function ChatSearchModal({
  open,
  onClose,
  onSearch,
  onSelectHit,
  initialScope = 'chat',
  debounceMs = 250,
  className,
}: ChatSearchModalProps) {
  const [query, setQuery] = useState('');
  const [scope, setScope] = useState<ChatSearchScope>(initialScope);
  const [hits, setHits] = useState<readonly ChatSearchHit[]>([]);
  const [status, setStatus] = useState<Status>('idle');
  const [error, setError] = useState<string | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const requestSeq = useRef(0);
  const onSearchRef = useLatest(onSearch);

  useEffect(() => {
    if (!open) return;
    setQuery('');
    setScope(initialScope);
    setHits([]);
    setStatus('idle');
    setError(null);
    const timer = setTimeout(() => inputRef.current?.focus(), 0);
    return () => clearTimeout(timer);
  }, [open, initialScope]);

  useEffect(() => {
    const seq = ++requestSeq.current;
    if (!open) return;
    const trimmed = query.trim();
    if (!trimmed) {
      setHits([]);
      setStatus('idle');
      setError(null);
      return;
    }
    setStatus('loading');
    setError(null);
    const timer = setTimeout(() => {
      Promise.resolve()
        .then(() => onSearchRef.current(trimmed, scope))
        .then((result) => {
          if (requestSeq.current !== seq) return;
          setHits(result);
          setStatus('done');
        })
        .catch((cause: unknown) => {
          if (requestSeq.current !== seq) return;
          setError(cause instanceof Error ? cause.message : '搜索失败');
          setStatus('error');
        });
    }, debounceMs);
    return () => clearTimeout(timer);
  }, [open, query, scope, debounceMs, onSearchRef]);

  const trimmed = query.trim();
  const showList = status === 'done' && hits.length > 0;

  return (
    <Modal open={open} onClose={onClose} title="搜索聊天" className={cn('max-w-lg', className)}>
      <div className="flex flex-col gap-3">
        <div className="relative">
          <Search size={16} aria-hidden="true" className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-fg-faint" />
          <input
            ref={inputRef}
            type="search"
            aria-label="搜索关键词"
            placeholder="输入关键词搜索聊天记录…"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            className="h-11 w-full rounded-2xl border border-line bg-input pr-3 pl-9 text-sm text-fg outline-none placeholder:text-fg-faint focus:border-accent"
          />
        </div>
        <div
          role="group"
          aria-label="搜索范围"
          className="inline-flex w-fit rounded-full border border-line bg-input p-0.5"
        >
          {SCOPES.map((option) => (
            <button
              key={option.value}
              type="button"
              aria-pressed={scope === option.value}
              onClick={() => setScope(option.value)}
              className={cn('rounded-full px-3 py-1.5 text-xs font-medium transition-colors', scope === option.value ? 'bg-accent text-white shadow-glow' : 'text-fg-muted hover:text-fg')}
            >
              {option.label}
            </button>
          ))}
        </div>
        {status === 'loading' ? (
          <p className="flex items-center gap-2 py-2 text-xs text-fg-muted"><Spinner /> 搜索中…</p>
        ) : null}
        {status === 'error' ? (
          <p role="alert" className="text-xs text-danger">{error ?? '搜索失败'}</p>
        ) : null}
        {status === 'idle' ? (
          <p className="py-2 text-xs text-fg-faint">输入关键词开始搜索</p>
        ) : null}
        {status === 'done' && hits.length === 0 ? (
          <p className="py-2 text-xs text-fg-faint">没有找到匹配的消息</p>
        ) : null}
        {showList ? (
          <ul aria-label="搜索结果" className="flex flex-col gap-1.5">
            {hits.map((hit, index) => (
              <li key={`${hit.fileName}:${hit.index}:${index}`}>
                <button
                  type="button"
                  onClick={() => {
                    onSelectHit(hit);
                    onClose();
                  }}
                  className="flex w-full flex-col gap-1 rounded-2xl border border-line bg-surface px-3 py-2.5 text-left transition-colors hover:border-accent/50 hover:bg-surface-hover"
                >
                  <span className="flex flex-wrap items-center gap-1.5 text-xs">
                    <span className="font-medium text-fg">{hit.characterName}</span>
                    <span aria-hidden="true" className="text-fg-faint">·</span>
                    <span className="text-fg-muted">{hit.chatTitle || chatDisplayName(hit.fileName)}</span>
                    <Pill size="xs" tone={hit.isUser ? 'accent' : 'neutral'} className="ml-auto">
                      #{hit.index}
                    </Pill>
                  </span>
                  <span className="line-clamp-2 text-sm text-fg-muted">
                    {highlight(hit.snippet, trimmed)}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        ) : null}
      </div>
    </Modal>
  );
}
