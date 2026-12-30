import { useMemo, useState } from 'react';
import { GitBranch, MessageSquare } from 'lucide-react';
import { chatDisplayName, chatSummaryDate, chatSummaryPreview, type ChatSummary } from '@/entities/chat';
import { cn } from '@/shared/lib/cn';
import { Button, Drawer, EmptyState, Pill } from '@/shared/ui';

export interface BranchTreeDrawerProps {
  open: boolean;
  onClose: () => void;
  character?: string | null;
  chats: readonly ChatSummary[];
  activeFileName?: string | null;
  onSelectChat: (fileName: string) => void;
  /** Creates a branch from `floor` (zero-based message index) of `fileName`. */
  onCreateBranch: (fileName: string, floor: number) => void | Promise<void>;
  busy?: boolean;
}

interface BranchGroup {
  key: string;
  root: ChatSummary | null;
  branches: ChatSummary[];
}

function readMainChat(summary: ChatSummary): string | null {
  const metadata = summary.chat_metadata;
  if (!metadata || typeof metadata !== 'object' || Array.isArray(metadata)) return null;
  const raw = (metadata as Record<string, unknown>).main_chat;
  return typeof raw === 'string' && raw.trim() ? chatDisplayName(raw.trim()) : null;
}

function parseBranchName(name: string): { root: string; ordinal: number } | null {
  const suffix = /^(.+?)\s+-\s+Branch\s+#(\d+)$/i.exec(name);
  if (suffix?.[1] && suffix[2]) return { root: suffix[1].trim(), ordinal: Number(suffix[2]) };
  const legacy = /^Branch\s+#(\d+)\s+-\s+(.+)$/i.exec(name);
  return legacy?.[1] && legacy[2] ? { root: legacy[2].trim(), ordinal: Number(legacy[1]) } : null;
}

function resolveGroupKey(
  display: string,
  mainKey: string | null,
  parents: ReadonlyMap<string, string | null>,
): string {
  const seen = new Set<string>([display]);
  let key = mainKey ?? display;
  while (!seen.has(key)) {
    seen.add(key);
    const next = parents.get(key);
    if (!next || next === key) break;
    key = next;
  }
  return key;
}

function buildGroups(chats: readonly ChatSummary[]): BranchGroup[] {
  const indexed = chats.map((chat) => {
    const display = chatDisplayName(chat.file_name);
    return { chat, display, mainKey: readMainChat(chat) ?? parseBranchName(display)?.root ?? null };
  });
  const parents = new Map(indexed.map((item) => [item.display, item.mainKey] as const));
  const groups = new Map<string, BranchGroup>();
  for (const item of indexed) {
    const key = resolveGroupKey(item.display, item.mainKey, parents);
    const group = groups.get(key) ?? { key, root: null, branches: [] };
    groups.set(key, group);
    if (item.mainKey && item.mainKey !== item.display) group.branches.push(item.chat);
    else if (!group.root) group.root = item.chat;
    else group.branches.push(item.chat);
  }
  const titleOf = (group: BranchGroup) => (group.root ? chatDisplayName(group.root.file_name) : group.key);
  const latest = (group: BranchGroup) =>
    Math.max(group.root ? (chatSummaryDate(group.root) ?? 0) : 0, ...group.branches.map((b) => chatSummaryDate(b) ?? 0));
  const ordinal = (fileName: string) =>
    parseBranchName(chatDisplayName(fileName))?.ordinal ?? Number.MAX_SAFE_INTEGER;
  for (const group of groups.values()) {
    group.branches.sort(
      (a, b) =>
        ordinal(a.file_name) - ordinal(b.file_name) ||
        (chatSummaryDate(a) ?? 0) - (chatSummaryDate(b) ?? 0) ||
        a.file_name.localeCompare(b.file_name),
    );
  }
  return [...groups.values()].sort((a, b) => latest(b) - latest(a) || titleOf(a).localeCompare(titleOf(b)));
}

function clampFloor(raw: string, maxFloor: number): number {
  const parsed = Number(raw);
  return Number.isFinite(parsed) ? Math.min(Math.max(Math.trunc(parsed), 0), maxFloor) : maxFloor;
}

interface BranchRowProps {
  chat: ChatSummary;
  active: boolean;
  nested: boolean;
  busy: boolean;
  onSelectChat: (fileName: string) => void;
  onCreateBranch: (fileName: string, floor: number) => void | Promise<void>;
}

function BranchRow({ chat, active, nested, busy, onSelectChat, onCreateBranch }: BranchRowProps) {
  const fileName = chat.file_name;
  const title = chatDisplayName(fileName);
  const count = chat.message_count;
  const maxFloor = Math.max(0, count - 1);
  const [floorText, setFloorText] = useState(String(maxFloor));
  const floor = clampFloor(floorText, maxFloor);
  const preview = chatSummaryPreview(chat).trim();

  return (
    <li className={cn('flex flex-col gap-1.5', nested && 'ml-3 border-l border-line pl-2.5')}>
      <button
        type="button"
        aria-current={active ? 'true' : undefined}
        onClick={() => onSelectChat(fileName)}
        className={cn('w-full rounded-2xl border px-3 py-2 text-left transition-colors', active ? 'border-accent/60 bg-accent-soft' : 'border-transparent hover:bg-surface-hover')}
      >
        <span className="flex items-center gap-1.5">
          <span className="min-w-0 flex-1 truncate text-sm font-medium text-fg">{title}</span>
          {active ? <Pill size="xs" tone="accent">当前</Pill> : null}
          <span className="shrink-0 text-[0.6875rem] text-fg-faint">{count} 条</span>
        </span>
        <span className="mt-0.5 line-clamp-2 block text-xs text-fg-muted">{preview || '（无消息）'}</span>
      </button>
      <div className="flex items-center gap-2 px-1">
        <label className="flex items-center gap-1 text-[0.6875rem] text-fg-faint">
          #
          <input type="number" aria-label={`${title} 分支楼层`} min={0} max={maxFloor} value={floorText} onChange={(event) => setFloorText(event.target.value)} className="h-8 w-14 rounded-lg border border-line bg-input px-2 text-xs text-fg outline-none focus:border-accent" />
        </label>
        <Button size="sm" variant="secondary" aria-label={`从 ${title} 第 ${floor} 层创建分支`} disabled={busy || count === 0} onClick={() => void onCreateBranch(fileName, floor)} className="h-8 px-3 text-xs">
          从 #{floor} 层分支
        </Button>
      </div>
    </li>
  );
}

/** Slide-over tree of chats and derived branches for the current character. */
export function BranchTreeDrawer({
  open,
  onClose,
  character,
  chats,
  activeFileName,
  onSelectChat,
  onCreateBranch,
  busy = false,
}: BranchTreeDrawerProps) {
  const groups = useMemo(() => buildGroups(chats), [chats]);
  const rowProps = { busy, onSelectChat, onCreateBranch };

  return (
    <Drawer open={open} onClose={onClose} title="分支树" description={character ? `角色：${character}` : undefined} variant="side">
      {groups.length === 0 ? (
        <EmptyState icon={<MessageSquare size={22} aria-hidden="true" />} title="暂无聊天分支" description="创建新对话或从任意楼层分支后，这里会显示完整的对话树。" />
      ) : (
        <div className="flex flex-col gap-4 px-2 py-2">
          {groups.map((group) => {
            const title = group.root ? chatDisplayName(group.root.file_name) : group.key;
            return (
              <section key={group.key} aria-label={`分支组 ${title}`} className="flex flex-col gap-1.5">
                <header className="flex items-center gap-1.5 px-1">
                  <GitBranch size={14} aria-hidden="true" className="text-accent-hover" />
                  <h3 className="min-w-0 flex-1 truncate text-sm font-semibold text-fg">{title}</h3>
                  {group.branches.length > 0 ? <Pill size="xs" tone="accent">{group.branches.length} 个分支</Pill> : null}
                </header>
                <ul className="flex flex-col gap-2">
                  {group.root ? (
                    <BranchRow key={group.root.file_name} chat={group.root} active={activeFileName === group.root.file_name} nested={false} {...rowProps} />
                  ) : null}
                  {group.branches.map((branch) => (
                    <BranchRow key={branch.file_name} chat={branch} active={activeFileName === branch.file_name} nested {...rowProps} />
                  ))}
                </ul>
              </section>
            );
          })}
        </div>
      )}
    </Drawer>
  );
}
