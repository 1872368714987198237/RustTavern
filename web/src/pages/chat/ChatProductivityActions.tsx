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

const CHIP = 'stage-chip disabled:cursor-not-allowed disabled:opacity-40';

/** Compact Wave C productivity chips appended to the quick-action row. */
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
      <button type="button" className={CHIP} onClick={onOpenSearch}>
        <Search size={16} aria-hidden="true" />
        <span>搜索</span>
      </button>
      <button
        type="button"
        className={CHIP}
        disabled={!hasCharacter}
        onClick={onOpenBranches}
      >
        <GitBranch size={16} aria-hidden="true" />
        <span>分支树</span>
      </button>
      <button type="button" className={CHIP} onClick={onOpenCompare}>
        <Columns2 size={16} aria-hidden="true" />
        <span>并排对比</span>
      </button>
      <button type="button" className={CHIP} disabled={!hasChat} onClick={onOpenBackups}>
        <Database size={16} aria-hidden="true" />
        <span>冷备份</span>
      </button>
      <button
        type="button"
        className={CHIP}
        disabled={!hasChat}
        onClick={() => onExport('markdown')}
      >
        <FileText size={16} aria-hidden="true" />
        <span>导出 MD</span>
      </button>
      <button
        type="button"
        className={CHIP}
        disabled={!hasChat}
        onClick={() => onExport('json')}
      >
        <FileJson size={16} aria-hidden="true" />
        <span>导出 JSON</span>
      </button>
    </>
  );
}
