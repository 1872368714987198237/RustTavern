import { STUDIO_FIELD } from './EntryEditorPane';
import type { ExtraField } from '../../model/presetExtras';

export interface SamplingFieldProps {
  label: string;
  /** Stable name for tests and assistive tech (the preset key). */
  fieldKey: string;
  value: string;
  onChange: (value: string) => void;
  kind?: ExtraField['kind'];
  step?: string;
  options?: readonly string[];
}

/** One sampling input: number field, select or switch. */
export function SamplingField({ label, fieldKey, value, onChange, kind = 'number', step, options }: SamplingFieldProps) {
  const base = STUDIO_FIELD;
  if (kind === 'switch') {
    return (
      <label className="flex min-h-11 items-center justify-between gap-3 rounded-xl border border-line bg-surface px-3 text-sm text-fg">
        <span className="text-xs font-medium text-fg-muted">{label}</span>
        <input
          type="checkbox"
          role="switch"
          {...({ switch: '' } as Record<string, string>)}
          aria-label={fieldKey}
          checked={value === 'true'}
          onChange={(event) => onChange(String(event.target.checked))}
          className="size-9 accent-accent focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent"
        />
      </label>
    );
  }
  return (
    <div className="space-y-1">
      <label htmlFor={fieldKey} className="block text-xs font-medium text-fg-muted">{label}</label>
      {kind === 'select' ? (
        <select id={fieldKey} aria-label={fieldKey} value={value} onChange={(event) => onChange(event.target.value)} className={base}>
          {value === '' || options?.includes(value) ? null : <option value={value}>{value}</option>}
          {options?.map((option) => (
            <option key={option || 'default'} value={option}>{option === '' ? '（跟随连接）' : option}</option>
          ))}
        </select>
      ) : (
        <input
          id={fieldKey}
          aria-label={fieldKey}
          type="number"
          step={step}
          value={value}
          onChange={(event) => onChange(event.target.value)}
          className={base}
        />
      )}
    </div>
  );
}
