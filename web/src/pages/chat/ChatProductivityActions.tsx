import { Columns2, Database, FileJson, FileText, GitBranch, Search } from 'lucide-react';
import type { ChatExportFormat } from './chatProductivityModel';

export interface ChatProductivityActionsProps {
  hasCharacter: boolean;
  hasChat: boolean;
  onOpenSearch: () => void;
  onOpenBranches: () => void;
  onOpenCompare: () => void;
  onOpenBackups: () => void;
  onExport: (format: ChatExportFormat) => void;
}

const TOOL_ITEM =
  'flex min-h-10 items-center gap-2 rounded-xl border border-line bg-surface px-3 py-2 text-left text-xs font-medium text-fg transition-colors hover:bg-surface-hover active:bg-surface-active disabled:cursor-not-allowed disabled:opacity-40';

/** Productivity tool actions mounted inside the expandable "更多工具" panel. */
export function ChatProductivityActions({
  hasCharacter,
  hasChat,
  onOpenSearch,
  onOpenBranches,
  onOpenCompare,
  onOpenBackups,
  onExport,
}: ChatProductivityActionsProps) {
  return (
    <>
      <button type="button" className={TOOL_ITEM} onClick={onOpenSearch}>
        <Search size={15} className="shrink-0 text-fg-muted" aria-hidden="true" />
        <span className="truncate">搜索</span>
      </button>
      <button type="button" className={TOOL_ITEM} disabled={!hasCharacter} onClick={onOpenBranches}>
        <GitBranch size={15} className="shrink-0 text-fg-muted" aria-hidden="true" />
        <span className="truncate">分支树</span>
      </button>
      <button type="button" className={TOOL_ITEM} onClick={onOpenCompare}>
        <Columns2 size={15} className="shrink-0 text-fg-muted" aria-hidden="true" />
        <span className="truncate">并排对比</span>
      </button>
      <button type="button" className={TOOL_ITEM} disabled={!hasChat} onClick={onOpenBackups}>
        <Database size={15} className="shrink-0 text-fg-muted" aria-hidden="true" />
        <span className="truncate">冷备份</span>
      </button>
      <button type="button" className={TOOL_ITEM} disabled={!hasChat} onClick={() => onExport('markdown')}>
        <FileText size={15} className="shrink-0 text-fg-muted" aria-hidden="true" />
        <span className="truncate">导出 MD</span>
      </button>
      <button type="button" className={TOOL_ITEM} disabled={!hasChat} onClick={() => onExport('json')}>
        <FileJson size={15} className="shrink-0 text-fg-muted" aria-hidden="true" />
        <span className="truncate">导出 JSON</span>
      </button>
    </>
  );
}
