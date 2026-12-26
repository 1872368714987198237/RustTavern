import { GlassCard } from '@/shared/ui';
import type { CherryImportResponse } from '../api';
import { CHERRY_ASSISTANT_NAME, type CherryTargetMode } from '../model/cherryImport';

export interface CherryImportPreviewProps {
  preview: CherryImportResponse;
  mode: CherryTargetMode;
  assistantCount: number;
  onModeChange: (mode: CherryTargetMode) => void;
}

/** Dry-run summary: counts, target selector, warnings and topic list. */
export function CherryImportPreview({
  preview,
  mode,
  assistantCount,
  onModeChange,
}: CherryImportPreviewProps) {
  return (
    <div className="flex flex-col gap-3">
      <GlassCard className="space-y-2 p-3">
        <p role="status" className="text-sm font-medium text-fg">
          检测到 {assistantCount} 个助手、{preview.chats_imported} 个话题、{preview.messages_imported} 条消息
        </p>
        <div role="radiogroup" aria-label="导入目标" className="flex flex-wrap gap-2">
          <button
            type="button"
            role="radio"
            aria-checked={mode === 'auto'}
            className="stage-chip h-8 px-3 text-xs aria-checked:border-accent aria-checked:text-accent-hover"
            onClick={() => onModeChange('auto')}
          >
            按助手自动建卡
          </button>
          <button
            type="button"
            role="radio"
            aria-checked={mode === 'assistant'}
            className="stage-chip h-8 px-3 text-xs aria-checked:border-accent aria-checked:text-accent-hover"
            onClick={() => onModeChange('assistant')}
          >
            全部导入「{CHERRY_ASSISTANT_NAME}」话题
          </button>
        </div>
        {preview.warnings.length > 0 ? (
          <ul className="space-y-0.5 text-xs text-warning">
            {preview.warnings.map((warning, index) => (
              <li key={`${index}-${warning}`}>{warning}</li>
            ))}
          </ul>
        ) : null}
      </GlassCard>
      <div className="max-h-44 divide-y divide-line overflow-y-auto rounded-2xl border border-line">
        {preview.items.map((item, index) => (
          <div key={`${item.chat_file}-${index}`} className="flex items-center gap-2 px-3 py-2 text-xs">
            <span className="min-w-0 flex-1">
              <span className="block truncate text-fg">{item.assistant_name}</span>
              <span className="block truncate text-fg-faint">
                → {item.character_name} · {item.chat_file}
              </span>
            </span>
            <span className="shrink-0 text-fg-muted">{item.message_count} 条</span>
          </div>
        ))}
      </div>
    </div>
  );
}
