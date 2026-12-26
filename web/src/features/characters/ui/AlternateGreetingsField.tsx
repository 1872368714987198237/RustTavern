import { useId, useState } from 'react';
import { Plus, Trash2 } from 'lucide-react';
import { Button, GlassCard, IconButton } from '@/shared/ui';

export interface AlternateGreetingsFieldProps {
  value: readonly string[];
  onChange: (next: string[]) => void;
  disabled?: boolean;
}

/** Editable list of alternate greetings with a plain-text preview toggle. */
export function AlternateGreetingsField({ value, onChange, disabled = false }: AlternateGreetingsFieldProps) {
  const baseId = useId();
  const [previewOpen, setPreviewOpen] = useState(false);
  const nonEmpty = value.filter((greeting) => greeting.trim().length > 0);

  function updateAt(index: number, text: string): void {
    onChange(value.map((item, current) => (current === index ? text : item)));
  }

  function removeAt(index: number): void {
    onChange(value.filter((_, current) => current !== index));
  }

  function addGreeting(): void {
    onChange([...value, '']);
  }

  return (
    <div className="flex flex-col gap-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-xs font-medium text-fg-muted">备用开场白</span>
        <div className="flex items-center gap-1">
          {nonEmpty.length > 0 ? (
            <Button
              size="sm"
              variant="ghost"
              aria-expanded={previewOpen}
              onClick={() => setPreviewOpen((open) => !open)}
            >
              {previewOpen ? '收起预览' : '预览'}
            </Button>
          ) : null}
          <Button size="sm" variant="secondary" onClick={addGreeting} disabled={disabled}>
            <Plus size={14} aria-hidden="true" />
            添加备用开场白
          </Button>
        </div>
      </div>

      {value.length === 0 ? (
        <p className="text-[0.6875rem] text-fg-faint">还没有备用开场白；点击「添加备用开场白」创建一条。</p>
      ) : (
        <ul className="flex flex-col gap-2">
          {value.map((greeting, index) => (
            <li key={index} className="flex items-start gap-2">
              <label htmlFor={`${baseId}-${index}`} className="min-w-0 flex-1">
                <span className="sr-only">备用开场白 {index + 1}</span>
                <textarea
                  id={`${baseId}-${index}`}
                  value={greeting}
                  rows={3}
                  disabled={disabled}
                  placeholder={`备用开场白 ${index + 1}…`}
                  className="w-full resize-y rounded-xl border border-line bg-white/5 px-3 py-2 text-sm text-fg placeholder:text-fg-faint focus:border-accent focus:outline-none disabled:opacity-60"
                  onChange={(event) => updateAt(index, event.target.value)}
                />
              </label>
              <IconButton
                label={`移除备用开场白 ${index + 1}`}
                size="sm"
                disabled={disabled}
                onClick={() => removeAt(index)}
              >
                <Trash2 size={15} aria-hidden="true" />
              </IconButton>
            </li>
          ))}
        </ul>
      )}

      {previewOpen && nonEmpty.length > 0 ? (
        <GlassCard role="region" aria-label="备用开场白预览" className="flex flex-col gap-2 p-3">
          <p className="text-[0.6875rem] font-medium text-fg-faint">预览</p>
          <ol className="flex flex-col gap-2">
            {nonEmpty.map((greeting, index) => (
              <li key={index} className="flex flex-col gap-0.5">
                <span className="text-[0.6875rem] text-fg-faint">备用开场白 {index + 1}</span>
                <span className="whitespace-pre-wrap text-xs text-fg-muted">{greeting}</span>
              </li>
            ))}
          </ol>
        </GlassCard>
      ) : null}
    </div>
  );
}
