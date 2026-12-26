import { useId } from 'react';
import type { SamplingInputs, SamplingKey } from '../model/presetDraft';

const FIELDS: readonly { key: SamplingKey; step: string }[] = [
  { key: 'temperature', step: '0.01' },
  { key: 'openai_max_context', step: '1' },
  { key: 'openai_max_tokens', step: '1' },
  { key: 'top_p', step: '0.01' },
  { key: 'frequency_penalty', step: '0.01' },
  { key: 'presence_penalty', step: '0.01' },
];

const FIELD =
  'w-full rounded-xl border border-line bg-white/5 px-3 py-2 text-sm text-fg placeholder:text-fg-faint outline-none transition-colors focus:border-accent/60 focus:bg-white/8';

export interface PresetSamplingFieldsProps {
  values: SamplingInputs;
  onChange: (key: SamplingKey, value: string) => void;
}

export function PresetSamplingFields({ values, onChange }: PresetSamplingFieldsProps) {
  const baseId = useId();
  return (
    <div className="grid grid-cols-2 gap-2.5">
      {FIELDS.map((field) => (
        <div key={field.key} className="space-y-1">
          <label htmlFor={`${baseId}-${field.key}`} className="block text-[0.6875rem] font-medium text-fg-muted">
            {field.key}
          </label>
          <input
            id={`${baseId}-${field.key}`}
            type="number"
            step={field.step}
            value={values[field.key]}
            onChange={(event) => onChange(field.key, event.target.value)}
            className={FIELD}
          />
        </div>
      ))}
    </div>
  );
}
