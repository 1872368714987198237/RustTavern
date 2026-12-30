import { useId, useRef, type ReactNode } from 'react';
import { cn } from '@/shared/lib/cn';
import { estimateTokens, entryDepth, entryOrder, entryRole, isDepthInjection } from '../../model/presetEntry';
import type { PromptDraft } from '../../model/presetDraft';
import type { StudioEdit } from '../../model/presetStudio';
import { MacroToolbar } from './MacroToolbar';

export const STUDIO_FIELD =
  'w-full rounded-xl border border-line bg-surface px-3 py-2 text-sm text-fg placeholder:text-fg-faint outline-none transition-colors focus:border-accent/60 focus:bg-surface-hover';

const ROLES: readonly { id: 'system' | 'user' | 'assistant'; label: string }[] = [
  { id: 'system', label: 'system' },
  { id: 'user', label: 'user' },
  { id: 'assistant', label: 'assistant' },
];

export interface EntryEditorPaneProps {
  entry: PromptDraft | null;
  shown: boolean;
  edit: (action: StudioEdit) => void;
}

/** Right pane: the spacious editor of the selected entry. */
export function EntryEditorPane({ entry, shown, edit }: EntryEditorPaneProps) {
  const id = useId();
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  if (!entry) {
    return (
      <section
        aria-label="条目编辑器"
        className={cn(
          'place-items-center rounded-3xl border border-dashed border-line px-6 py-16 text-center text-sm text-fg-muted',
          shown ? 'flex' : 'hidden md:grid',
        )}
      >
        选择左侧的条目进行编辑，或新建一个条目。
      </section>
    );
  }

  const patch = (field: string, value: unknown) => edit({ type: 'field', identifier: entry.identifier, field, value });
  const depth = isDepthInjection(entry);
  const tokens = estimateTokens(entry.content);

  return (
    <section
      aria-label="条目编辑器"
      className={`flex min-h-0 flex-col gap-3 rounded-3xl border border-line bg-surface p-4 ${shown ? 'flex' : 'hidden md:flex'}`}
    >
      <div className="grid gap-3 sm:grid-cols-2">
        <div className="space-y-1">
          <label htmlFor={`${id}-name`} className="block text-xs font-medium text-fg-muted">条目名称</label>
          <input
            id={`${id}-name`}
            value={entry.name}
            onChange={(event) => edit({ type: 'entry', identifier: entry.identifier, patch: { name: event.target.value } })}
            className={STUDIO_FIELD}
          />
        </div>
        <div className="space-y-1">
          <span className="block text-xs font-medium text-fg-muted">标识符</span>
          <code className="block truncate rounded-xl border border-line bg-surface px-3 py-2 font-mono text-xs text-fg-faint" title={entry.identifier}>
            {entry.identifier}
          </code>
        </div>
        <Field label="角色" id={`${id}-role`}>
          <select
            id={`${id}-role`}
            value={entryRole(entry)}
            onChange={(event) => patch('role', event.target.value)}
            className={STUDIO_FIELD}
            disabled={entry.marker}
          >
            {ROLES.map((role) => (
              <option key={role.id} value={role.id}>{role.label}</option>
            ))}
          </select>
        </Field>
        <Field label="注入位置" id={`${id}-position`}>
          <select
            id={`${id}-position`}
            value={depth ? 'depth' : 'relative'}
            onChange={(event) => patch('injection_position', event.target.value === 'depth' ? 1 : 0)}
            className={STUDIO_FIELD}
            disabled={entry.marker}
          >
            <option value="relative">相对顺序</option>
            <option value="depth">对话内深度注入</option>
          </select>
        </Field>
        <NumberField
          label="注入深度" id={`${id}-depth`} value={entryDepth(entry)} disabled={!depth || entry.marker}
          onChange={(value) => patch('injection_depth', value)}
        />
        <NumberField
          label="注入顺序" id={`${id}-order`} value={entryOrder(entry)} disabled={entry.marker}
          onChange={(value) => patch('injection_order', value)}
        />
      </div>

      {entry.marker ? (
        <p className="rounded-xl bg-surface px-3 py-2 text-xs text-fg-muted">
          内置 Marker：不发送内容，只标记其它内容（如聊天历史）出现的位置。
        </p>
      ) : (
        <>
          <MacroToolbar
            textareaRef={textareaRef}
            value={entry.content}
            onChange={(content) => edit({ type: 'entry', identifier: entry.identifier, patch: { content } })}
          />
          <textarea
            ref={textareaRef}
            aria-label="提示词内容"
            value={entry.content}
            onChange={(event) => edit({ type: 'entry', identifier: entry.identifier, patch: { content: event.target.value } })}
            placeholder="输入提示词内容…"
            spellCheck={false}
            className={`${STUDIO_FIELD} min-h-48 flex-1 resize-none font-mono text-[0.8125rem] leading-relaxed md:min-h-72`}
          />
          <p className="text-right text-xs tabular-nums text-fg-faint">
            {`${entry.content.length} 字符 · ~${tokens} tok`}
          </p>
        </>
      )}
    </section>
  );
}

function Field({ label, id, children }: { label: string; id: string; children: ReactNode }) {
  return (
    <div className="space-y-1">
      <label htmlFor={id} className="block text-xs font-medium text-fg-muted">{label}</label>
      {children}
    </div>
  );
}

interface NumberFieldProps {
  label: string;
  id: string;
  value: number;
  disabled: boolean;
  onChange: (value: number) => void;
}

function NumberField({ label, id, value, disabled, onChange }: NumberFieldProps) {
  return (
    <Field label={label} id={id}>
      <input
        id={id}
        type="number"
        min={0}
        disabled={disabled}
        value={value}
        onFocus={(event) => event.target.select()}
        onChange={(event) => {
          const next = Number(event.target.value);
          if (event.target.value !== '' && Number.isFinite(next)) onChange(next);
        }}
        className={STUDIO_FIELD}
      />
    </Field>
  );
}
