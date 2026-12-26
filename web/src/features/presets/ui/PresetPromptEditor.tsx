import { useId } from 'react';
import { ChevronDown, ChevronUp } from 'lucide-react';
import { cn } from '@/shared/lib/cn';
import { IconButton } from '@/shared/ui/IconButton';
import { Pill } from '@/shared/ui/Pill';
import { SwitchKnob } from '@/shared/ui/ToggleRow';
import type { PromptDraft } from '../model/presetDraft';

const FIELD =
  'w-full rounded-xl border border-line bg-white/5 px-3 py-2 text-xs text-fg placeholder:text-fg-faint outline-none transition-colors focus:border-accent/60 focus:bg-white/8';

export interface PresetPromptEditorProps {
  prompts: readonly PromptDraft[];
  selectedId: string | null;
  onSelect: (identifier: string) => void;
  onToggle: (identifier: string, enabled: boolean) => void;
  onMove: (identifier: string, direction: -1 | 1) => void;
  onContentChange: (identifier: string, content: string) => void;
}

export function PresetPromptEditor({
  prompts,
  selectedId,
  onSelect,
  onToggle,
  onMove,
  onContentChange,
}: PresetPromptEditorProps) {
  const baseId = useId();

  if (prompts.length === 0) {
    return (
      <p className="rounded-xl border border-dashed border-line px-3 py-6 text-center text-xs text-fg-muted">
        这个预设还没有提示词条目。
      </p>
    );
  }

  return (
    <ul className="space-y-2">
      {prompts.map((prompt, index) => {
        const selected = prompt.identifier === selectedId;
        const contentId = `${baseId}-${index}-content`;
        return (
          <li
            key={prompt.identifier}
            className={cn(
              'rounded-2xl border p-2.5 transition-colors',
              selected ? 'border-accent/50 bg-accent-soft/40' : 'border-line bg-white/3',
            )}
          >
            <div className="flex items-center gap-1.5">
              <div className="flex shrink-0 flex-col">
                <IconButton
                  label="上移"
                  size="sm"
                  className="size-7"
                  disabled={index === 0}
                  onClick={() => onMove(prompt.identifier, -1)}
                >
                  <ChevronUp size={15} aria-hidden="true" />
                </IconButton>
                <IconButton
                  label="下移"
                  size="sm"
                  className="size-7"
                  disabled={index === prompts.length - 1}
                  onClick={() => onMove(prompt.identifier, 1)}
                >
                  <ChevronDown size={15} aria-hidden="true" />
                </IconButton>
              </div>

              <button
                type="button"
                onClick={() => onSelect(prompt.identifier)}
                aria-expanded={selected}
                className="min-w-0 flex-1 rounded-lg px-1.5 py-1 text-left transition-colors hover:bg-white/5"
              >
                <span className="flex items-center gap-1.5">
                  <span className="truncate text-sm font-medium text-fg">{prompt.name}</span>
                  {prompt.marker ? (
                    <Pill size="xs" tone="neutral">
                      marker
                    </Pill>
                  ) : null}
                </span>
                <span className="mt-0.5 block truncate font-mono text-[0.6875rem] text-fg-faint">
                  {prompt.identifier}
                </span>
              </button>

              <button
                type="button"
                role="switch"
                aria-checked={prompt.enabled}
                aria-label={`启用 ${prompt.name}`}
                onClick={() => onToggle(prompt.identifier, !prompt.enabled)}
                className="shrink-0 rounded-full p-1"
              >
                <SwitchKnob checked={prompt.enabled} />
              </button>
            </div>

            {selected ? (
              <div className="mt-2 space-y-1">
                <label htmlFor={contentId} className="block text-[0.6875rem] font-medium text-fg-muted">
                  提示词内容
                </label>
                <textarea
                  id={contentId}
                  rows={4}
                  value={prompt.content}
                  onChange={(event) => onContentChange(prompt.identifier, event.target.value)}
                  className={cn(FIELD, 'resize-y leading-relaxed')}
                  placeholder={prompt.marker ? 'Marker 条目通常不需要内容' : '输入提示词内容…'}
                />
              </div>
            ) : null}
          </li>
        );
      })}
    </ul>
  );
}
