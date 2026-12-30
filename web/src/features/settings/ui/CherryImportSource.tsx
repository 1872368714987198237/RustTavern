import { useId, useState, type ChangeEvent, type DragEvent } from 'react';
import { FileJson, Upload } from 'lucide-react';
import { Button, Spinner } from '@/shared/ui';
import { cn } from '@/shared/lib/cn';
import type { CherryBusyState } from '../model/cherryImport';

export interface CherryImportSourceProps {
  jsonText: string;
  onJsonTextChange: (text: string) => void;
  onFile: (file: File) => void;
  onPastePreview: () => void;
  busy: CherryBusyState;
  error: string | null;
}

/** Drop/pick `.json` backup file or paste JSON; runs preview on demand. */
export function CherryImportSource({
  jsonText,
  onJsonTextChange,
  onFile,
  onPastePreview,
  busy,
  error,
}: CherryImportSourceProps) {
  const inputId = useId();
  const errorId = `${inputId}-error`;
  const [dragActive, setDragActive] = useState(false);

  function handleFileChange(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    // Allow re-selecting the same file after an error.
    event.target.value = '';
    if (file) onFile(file);
  }

  function handleDrop(event: DragEvent<HTMLDivElement>) {
    event.preventDefault();
    setDragActive(false);
    const file = Array.from(event.dataTransfer?.files ?? [])[0];
    if (file) onFile(file);
  }

  return (
    <div className="flex flex-col gap-4">
      <div
        onDragOver={(event) => {
          event.preventDefault();
          setDragActive(true);
        }}
        onDragLeave={() => setDragActive(false)}
        onDrop={handleDrop}
      >
        <label
          htmlFor={inputId}
          className={cn(
            'flex cursor-pointer items-center gap-3 rounded-2xl border border-dashed px-4 py-4 transition-colors focus-within:border-accent',
            dragActive
              ? 'border-accent bg-accent-soft'
              : 'border-line-strong bg-surface hover:bg-surface-hover',
          )}
        >
          <span className="grid size-10 shrink-0 place-items-center rounded-full bg-accent-soft text-accent-hover">
            {busy === 'preview' ? <Spinner /> : <Upload size={18} aria-hidden="true" />}
          </span>
          <span className="min-w-0 flex-1">
            <span className="block text-sm font-medium text-fg">选择或拖入 Cherry Studio 备份 .json</span>
            <span className="mt-0.5 block text-xs text-fg-muted">选择后自动解析并预览</span>
          </span>
          <input
            id={inputId}
            data-testid="cherry-import-input"
            type="file"
            accept=".json,application/json"
            className="sr-only"
            disabled={busy !== null}
            aria-describedby={error ? errorId : undefined}
            onChange={handleFileChange}
          />
        </label>
      </div>

      <div className="flex items-center gap-3 text-xs text-fg-faint">
        <span className="h-px flex-1 bg-line" />
        或者粘贴 JSON
        <span className="h-px flex-1 bg-line" />
      </div>

      <label className="flex flex-col gap-1">
        <span className="text-xs font-medium text-fg-muted">Cherry Studio 导出 JSON</span>
        <textarea
          aria-label="Cherry Studio JSON"
          value={jsonText}
          onChange={(event) => onJsonTextChange(event.target.value)}
          rows={5}
          placeholder='{"topics":[...]}'
          disabled={busy !== null}
          className="w-full resize-y rounded-xl border border-line bg-surface px-3 py-2 font-mono text-xs text-fg placeholder:text-fg-faint focus:border-accent focus:outline-none disabled:opacity-60"
        />
      </label>
      <div className="flex justify-end">
        <Button
          size="sm"
          variant="secondary"
          pending={busy === 'preview'}
          disabled={!jsonText.trim() || busy !== null}
          onClick={onPastePreview}
        >
          <FileJson size={15} aria-hidden="true" />
          预览导入内容
        </Button>
      </div>
    </div>
  );
}
