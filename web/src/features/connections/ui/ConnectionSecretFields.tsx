import type { SecretSummary } from '@/generated';
import type { ConnectionProfileDraft } from '../lib/profileModel';

const FIELD =
  'w-full rounded-xl border border-line bg-white/5 px-3 py-2 text-sm text-fg placeholder:text-fg-faint focus:border-accent focus:outline-none';
const LABEL = 'mb-1 block text-xs font-medium text-fg-muted';

export interface ConnectionSecretFieldsProps {
  draft: ConnectionProfileDraft;
  secrets: SecretSummary[];
  unknownSecretId: string | null;
  onChange: (patch: Partial<ConnectionProfileDraft>) => void;
}

/** Write-only API key input plus bound-secret selector for a connection profile. */
export function ConnectionSecretFields({
  draft,
  secrets,
  unknownSecretId,
  onChange,
}: ConnectionSecretFieldsProps) {
  return (
    <div className="space-y-2">
      <div>
        <label htmlFor="connection-api-key" className={LABEL}>
          API 密钥
        </label>
        <input
          id="connection-api-key"
          type="password"
          value={draft.api_key}
          onChange={(event) => onChange({ api_key: event.target.value })}
          className={FIELD}
          placeholder="留空保持原密钥"
          autoComplete="new-password"
          spellCheck={false}
        />
      </div>
      <div>
        <label htmlFor="connection-secret" className={LABEL}>
          已有密钥
        </label>
        <select
          id="connection-secret"
          value={draft.secret_id}
          onChange={(event) => onChange({ secret_id: event.target.value })}
          className={FIELD}
        >
          <option value="">不使用已有密钥</option>
          {unknownSecretId ? (
            <option value={unknownSecretId}>已绑定密钥 · {unknownSecretId}</option>
          ) : null}
          {secrets.map((secret) => (
            <option key={secret.id} value={secret.id}>
              {secret.label} · {secret.masked_value}
              {secret.active ? '（当前）' : ''}
            </option>
          ))}
        </select>
      </div>
    </div>
  );
}
