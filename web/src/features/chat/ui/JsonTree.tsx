import { useState } from 'react';
import { ChevronDown, ChevronRight } from 'lucide-react';
import { cn } from '@/shared/lib/cn';
import { isRecord } from '../lib/interactiveTypes';

function primitiveText(value: unknown): string {
  if (value === null) return 'null';
  if (typeof value === 'string') return JSON.stringify(value);
  return String(value);
}

function primitiveClass(value: unknown): string {
  if (value === null || value === undefined) return 'text-fg-faint';
  if (typeof value === 'number') return 'text-accent-hover';
  if (typeof value === 'boolean') return 'text-warning';
  if (typeof value === 'string') return 'text-success';
  return 'text-fg';
}

interface JsonNodeProps {
  name?: string;
  value: unknown;
  depth: number;
  defaultOpen?: boolean;
}

function JsonNode({ name, value, depth, defaultOpen }: JsonNodeProps) {
  const entries = Array.isArray(value)
    ? value.map((item, index) => [String(index), item] as const)
    : isRecord(value)
      ? Object.entries(value)
      : null;
  const [open, setOpen] = useState(defaultOpen ?? depth < 2);

  if (!entries) {
    return (
      <div className="flex items-baseline gap-1.5 py-0.5 font-mono text-[0.6875rem] leading-relaxed">
        {name !== undefined ? <span className="shrink-0 text-fg-faint">{name}:</span> : null}
        <span className={cn('min-w-0 break-all', primitiveClass(value))}>{primitiveText(value)}</span>
      </div>
    );
  }

  const [openBracket, closeBracket] = Array.isArray(value) ? ['[', ']'] : ['{', '}'];
  return (
    <div className="min-w-0">
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen((current) => !current)}
        className="flex w-full items-center gap-1 rounded px-1 py-0.5 text-left font-mono text-[0.6875rem] text-fg-muted hover:bg-white/5"
      >
        {open ? (
          <ChevronDown size={12} aria-hidden="true" />
        ) : (
          <ChevronRight size={12} aria-hidden="true" />
        )}
        {name !== undefined ? <span className="truncate text-fg">{name}:</span> : null}
        <span className="shrink-0 text-fg-faint">
          {entries.length === 0 ? `${openBracket}${closeBracket}` : `${openBracket} ${entries.length} 项`}
        </span>
      </button>
      {open && entries.length > 0 ? (
        <div className="ml-2 border-l border-line pl-2">
          {entries.map(([key, child]) => (
            <JsonNode key={key} name={key} value={child} depth={depth + 1} defaultOpen={defaultOpen} />
          ))}
        </div>
      ) : null}
    </div>
  );
}

export interface JsonTreeProps {
  value: unknown;
  name?: string;
  defaultOpen?: boolean;
  className?: string;
}

/** Compact collapsible JSON tree for tool data and state inspection. */
export function JsonTree({ value, name, defaultOpen, className }: JsonTreeProps) {
  return (
    <div className={cn('min-w-0 overflow-x-auto', className)}>
      <JsonNode name={name} value={value} depth={0} defaultOpen={defaultOpen} />
    </div>
  );
}
