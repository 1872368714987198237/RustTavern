import { useState, type FormEvent } from 'react';
import { Trash2 } from 'lucide-react';
import type { SecretCreateRequest, SecretSummary } from '@/generated';
import { Button, GlassCard, Pill } from '@/shared/ui';

const FIELD =
  'w-full rounded-xl border border-line bg-white/5 px-3 py-2 text-sm text-fg placeholder:text-fg-faint focus:border-accent focus:outline-none';
const LABEL = 'mb-1 block text-xs font-medium text-fg-muted';

export interface SecretManagerCardProps {
  secrets: SecretSummary[];
  pending: boolean;
  onCreate: (request: SecretCreateRequest) => Promise<boolean>;
  onDelete: (id: string) => void | Promise<void>;
}

/** Backend-only API key vault: lists masked `api_key_custom` entries and adds/deletes keys. */
export function SecretManagerCard({ secrets, pending, onCreate, onDelete }: SecretManagerCardProps) {
  const [label, setLabel] = useState('');
  const [value, setValue] = useState('');
  const [submitting, setSubmitting] = useState(false);

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const trimmedValue = value.trim();
    if (!trimmedValue || submitting) return;
    setSubmitting(true);
    const ok = await onCreate({ value: trimmedValue, label: label.trim() || null });
    setSubmitting(false);
    if (ok) {
      setLabel('');
      setValue('');
    }
  }

  return (
    <GlassCard className="space-y-3 p-4" aria-label="API 密钥库">
      <div>
        <h2 className="text-sm font-semibold text-fg">API 密钥库</h2>
        <p className="mt-0.5 text-xs text-fg-muted">
          密钥加密保存在后端 <code className="font-mono">api_key_custom</code>，浏览器只能看到掩码值。
        </p>
      </div>

      {secrets.length === 0 ? (
        <p className="text-xs text-fg-muted">还没有保存的 API 密钥。</p>
      ) : (
        <ul className="divide-y divide-line" aria-label="API 密钥列表">
          {secrets.map((secret) => (
            <li key={secret.id} className="flex flex-wrap items-center justify-between gap-2 py-2">
              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="truncate text-sm text-fg">{secret.label}</span>
                  {secret.active ? (
                    <Pill tone="success" size="xs" dot>
                      当前使用
                    </Pill>
                  ) : null}
                </div>
                <span className="font-mono text-xs text-fg-muted">{secret.masked_value}</span>
              </div>
              <Button
                size="sm"
                variant="ghost"
                disabled={pending}
                aria-label={`删除密钥 ${secret.label}`}
                onClick={() => void onDelete(secret.id)}
              >
                <Trash2 size={14} aria-hidden="true" />
                删除
              </Button>
            </li>
          ))}
        </ul>
      )}

      <form className="grid gap-2 border-t border-line pt-3 sm:grid-cols-[1fr_1fr_auto] sm:items-end" onSubmit={handleSubmit}>
        <div>
          <label htmlFor="secret-label" className={LABEL}>
            密钥标签
          </label>
          <input
            id="secret-label"
            type="text"
            value={label}
            onChange={(event) => setLabel(event.target.value)}
            className={FIELD}
            placeholder="例如：主力 API 密钥"
            autoComplete="off"
          />
        </div>
        <div>
          <label htmlFor="secret-value" className={LABEL}>
            新 API 密钥
          </label>
          <input
            id="secret-value"
            type="password"
            value={value}
            onChange={(event) => setValue(event.target.value)}
            className={FIELD}
            placeholder="粘贴 API 密钥"
            autoComplete="new-password"
            spellCheck={false}
          />
        </div>
        <Button type="submit" size="sm" pending={submitting} disabled={pending || !value.trim()}>
          保存密钥
        </Button>
      </form>
    </GlassCard>
  );
}
