import { ChevronDown, Copy, Download, FilePlus2, Trash2, Upload } from 'lucide-react';
import { Button } from '@/shared/ui/Button';
import { Pill } from '@/shared/ui/Pill';
import { SaveStatusPill, type SaveStatusPillProps } from './SaveStatusPill';

const FIELD =
  'h-9 min-w-0 max-w-full rounded-full border border-line bg-surface px-3 text-sm text-fg outline-none transition-colors focus:border-accent/60 focus:bg-surface-hover';

export interface PresetStudioTopBarProps {
  name: string;
  presets: readonly string[];
  onSelect: (name: string) => void;
  onBack: () => void;
  onNew: () => void;
  onCopy: () => void;
  onExport: () => void;
  onImport: () => void;
  onDelete: () => void;
  save: SaveStatusPillProps;
}

/** Preset picker, the document actions and the live auto-save status. */
export function PresetStudioTopBar({
  name,
  presets,
  onSelect,
  onBack,
  onNew,
  onCopy,
  onExport,
  onImport,
  onDelete,
  save,
}: PresetStudioTopBarProps) {
  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" variant="ghost" onClick={onBack} aria-label="返回预设列表">
          <ChevronDown size={16} className="rotate-90" aria-hidden="true" />
          预设
        </Button>
        <select aria-label="当前预设" value={name} onChange={(event) => onSelect(event.target.value)} className={FIELD}>
          {presets.includes(name) ? null : <option value={name}>{name}</option>}
          {presets.map((preset) => (
            <option key={preset} value={preset}>
              {preset}
            </option>
          ))}
        </select>
        <Pill tone="accent">编辑中</Pill>
        <div className="ml-auto flex flex-wrap items-center gap-1.5">
          <Button size="sm" onClick={onNew}>
            <FilePlus2 size={15} aria-hidden="true" />
            新建预设
          </Button>
          <Button size="sm" variant="secondary" onClick={onCopy}>
            <Copy size={15} aria-hidden="true" />
            复制
          </Button>
          <Button size="sm" variant="secondary" onClick={onImport}>
            <Upload size={15} aria-hidden="true" />
            导入 JSON
          </Button>
          <Button size="sm" variant="secondary" onClick={onExport}>
            <Download size={15} aria-hidden="true" />
            导出 JSON
          </Button>
          <Button size="sm" variant="danger" onClick={onDelete}>
            <Trash2 size={15} aria-hidden="true" />
            删除
          </Button>
        </div>
      </div>
      <SaveStatusPill {...save} />
    </div>
  );
}
