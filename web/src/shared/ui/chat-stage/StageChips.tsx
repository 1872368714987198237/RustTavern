import { ChevronLeft, ChevronRight, RotateCcw, Plus, Star } from 'lucide-react';
import type { LucideIcon } from 'lucide-react';

export type StageAction = 'prev' | 'next' | 'regenerate' | 'favorite' | 'more';

const ACTIONS: ReadonlyArray<{ action: StageAction; label: string; Icon: LucideIcon }> = [
  { action: 'prev', label: '上一条', Icon: ChevronLeft },
  { action: 'next', label: '下一条', Icon: ChevronRight },
  { action: 'regenerate', label: '重新生成', Icon: RotateCcw },
  { action: 'favorite', label: '收藏', Icon: Star },
  { action: 'more', label: '更多', Icon: Plus },
];

/** Glass action chips above the composer. */
export function StageChips({ onAction }: { onAction?: (action: StageAction) => void }) {
  return (
    <div role="group" aria-label="消息操作" className="stage-chips">
      {ACTIONS.map(({ action, label, Icon }) => (
        <button key={action} type="button" className="stage-chip" onClick={() => onAction?.(action)}>
          <Icon size={16} aria-hidden="true" />
          <span>{label}</span>
        </button>
      ))}
    </div>
  );
}
