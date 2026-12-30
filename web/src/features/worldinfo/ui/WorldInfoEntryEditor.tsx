import { useId } from 'react';
import { Trash2 } from 'lucide-react';
import { IconButton } from '@/shared/ui/IconButton';
import { ToggleRow } from '@/shared/ui/ToggleRow';
import { WORLD_INFO_POSITIONS, type WorldInfoEntry } from '../types';

export interface DraftWorldInfoEntry {
  uid: number;
  comment: string;
  keyText: string;
  content: string;
  constant: boolean;
  disable: boolean;
  orderText: string;
  position: number;
  depthText: string;
  raw: Record<string, unknown>;
}

export function splitKeywords(text: string): string[] {
  return text
    .split(/[,，\n]/)
    .map((item) => item.trim())
    .filter(Boolean);
}

export function toDraftEntry(entry: WorldInfoEntry): DraftWorldInfoEntry {
  return {
    uid: entry.uid,
    comment: entry.comment,
    keyText: entry.key.join(', '),
    content: entry.content,
    constant: entry.constant,
    disable: entry.disable,
    orderText: String(entry.order),
    position: entry.position,
    depthText: String(entry.depth),
    raw: { ...entry.raw },
  };
}

export function createDraftEntry(uid: number): DraftWorldInfoEntry {
  return {
    uid,
    comment: '',
    keyText: '',
    content: '',
    constant: false,
    disable: false,
    orderText: '100',
    position: 0,
    depthText: '4',
    raw: { uid },
  };
}

export function fromDraftEntry(draft: DraftWorldInfoEntry): WorldInfoEntry | null {
  const orderText = draft.orderText.trim();
  const depthText = draft.depthText.trim();
  if (orderText === '' || depthText === '') return null;
  const order = Number(orderText);
  const depth = Number(depthText);
  if (!Number.isFinite(order) || !Number.isFinite(depth)) return null;
  return {
    uid: draft.uid,
    comment: draft.comment,
    key: splitKeywords(draft.keyText),
    content: draft.content,
    constant: draft.constant,
    disable: draft.disable,
    order,
    position: draft.position,
    depth,
    raw: draft.raw,
  };
}

const FIELD =
  'w-full rounded-xl border border-line bg-surface px-3 py-2 text-sm text-fg placeholder:text-fg-faint outline-none transition-colors focus:border-accent/60 focus:bg-surface-hover';
const LABEL = 'block text-xs font-medium text-fg-muted';

export interface WorldInfoEntryEditorProps {
  entry: DraftWorldInfoEntry;
  onChange: (next: DraftWorldInfoEntry) => void;
  onDelete: () => void;
}

export function WorldInfoEntryEditor({ entry, onChange, onDelete }: WorldInfoEntryEditorProps) {
  const baseId = useId();
  const update = <K extends keyof DraftWorldInfoEntry>(field: K, value: DraftWorldInfoEntry[K]) => {
    onChange({ ...entry, [field]: value });
  };

  return (
    <section className="space-y-3 rounded-2xl border border-line bg-surface p-3">
      <header className="flex items-center justify-between gap-2">
        <div className="min-w-0">
          <h3 className="text-sm font-semibold text-fg">条目 #{entry.uid}</h3>
          <p className="text-xs text-fg-faint">编辑关键词、内容与插入位置</p>
        </div>
        <IconButton label="删除条目" size="sm" tone="ghost" onClick={onDelete}>
          <Trash2 size={16} aria-hidden="true" className="text-danger" />
        </IconButton>
      </header>

      <div className="space-y-1">
        <label htmlFor={`${baseId}-comment`} className={LABEL}>
          备注 (comment)
        </label>
        <input
          id={`${baseId}-comment`}
          value={entry.comment}
          onChange={(event) => update('comment', event.target.value)}
          className={FIELD}
          placeholder="给这个条目起个名字"
        />
      </div>

      <div className="space-y-1">
        <label htmlFor={`${baseId}-key`} className={LABEL}>
          关键词 (key)
        </label>
        <input
          id={`${baseId}-key`}
          value={entry.keyText}
          onChange={(event) => update('keyText', event.target.value)}
          className={FIELD}
          placeholder="用逗号分隔，例如：茶馆, 青岚"
        />
        <p className="text-[0.6875rem] text-fg-faint">聊天文本中出现任一关键词时会激活此条目。</p>
      </div>

      <div className="space-y-1">
        <label htmlFor={`${baseId}-content`} className={LABEL}>
          内容 (content)
        </label>
        <textarea
          id={`${baseId}-content`}
          rows={6}
          value={entry.content}
          onChange={(event) => update('content', event.target.value)}
          className={`${FIELD} resize-y leading-relaxed`}
          placeholder="写入要注入到提示词里的设定文本"
        />
      </div>

      <div className="grid grid-cols-2 gap-3">
        <div className="space-y-1">
          <label htmlFor={`${baseId}-order`} className={LABEL}>
            顺序 (order)
          </label>
          <input
            id={`${baseId}-order`}
            type="number"
            step="any"
            value={entry.orderText}
            onChange={(event) => update('orderText', event.target.value)}
            className={FIELD}
          />
        </div>
        <div className="space-y-1">
          <label htmlFor={`${baseId}-depth`} className={LABEL}>
            深度 (depth)
          </label>
          <input
            id={`${baseId}-depth`}
            type="number"
            step="any"
            value={entry.depthText}
            onChange={(event) => update('depthText', event.target.value)}
            className={FIELD}
          />
        </div>
      </div>

      <div className="space-y-1">
        <label htmlFor={`${baseId}-position`} className={LABEL}>
          位置 (position)
        </label>
        <select
          id={`${baseId}-position`}
          value={entry.position}
          onChange={(event) => update('position', Number(event.target.value))}
          className={FIELD}
        >
          {WORLD_INFO_POSITIONS.map((position) => (
            <option key={position.value} value={position.value} className="bg-panel">
              {position.label}
            </option>
          ))}
        </select>
      </div>

      <div className="divide-y divide-line overflow-hidden rounded-2xl border border-line bg-surface">
        <ToggleRow
          title="常驻 (constant)"
          description="不需要关键词匹配，始终加入上下文"
          checked={entry.constant}
          onCheckedChange={(checked) => update('constant', checked)}
        />
        <ToggleRow
          title="禁用 (disable)"
          description="停用后不会参与激活"
          checked={entry.disable}
          onCheckedChange={(checked) => update('disable', checked)}
        />
      </div>
    </section>
  );
}
