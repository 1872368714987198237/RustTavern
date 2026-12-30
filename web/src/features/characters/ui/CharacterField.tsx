import { useId } from 'react';

export interface CharacterFieldProps {
  label: string;
  value: string;
  onChange: (value: string) => void;
  multiline?: boolean;
  rows?: number;
  hint?: string;
  placeholder?: string;
  disabled?: boolean;
}

/** Labeled single-line or multiline input used by the character forms. */
export function CharacterField({
  label,
  value,
  onChange,
  multiline = false,
  rows = 3,
  hint,
  placeholder,
  disabled = false,
}: CharacterFieldProps) {
  const id = useId();
  const className =
    'w-full rounded-xl border border-line bg-surface px-3 py-2 text-sm text-fg placeholder:text-fg-faint focus:border-accent focus:outline-none disabled:opacity-60';
  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={id} className="text-xs font-medium text-fg-muted">
        {label}
      </label>
      {multiline ? (
        <textarea
          id={id}
          value={value}
          rows={rows}
          placeholder={placeholder}
          disabled={disabled}
          className={`${className} resize-y`}
          onChange={(event) => onChange(event.target.value)}
        />
      ) : (
        <input
          id={id}
          type="text"
          value={value}
          placeholder={placeholder}
          disabled={disabled}
          className={className}
          onChange={(event) => onChange(event.target.value)}
        />
      )}
      {hint ? <p className="text-[0.6875rem] text-fg-faint">{hint}</p> : null}
    </div>
  );
}
