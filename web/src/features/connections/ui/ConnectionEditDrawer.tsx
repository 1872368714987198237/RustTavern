import { useEffect, useState } from 'react';
import { KeyRound } from 'lucide-react';
import type { ConnectionProfile, ConnectionProfileUpsertRequest, SecretSummary } from '@/generated';
import { Button, Drawer, GlassCard, ToggleRow } from '@/shared/ui';
import { API_FORMATS, endpointHint, endpointPreview, FORMAT_META, parseApiFormat } from '../types';
import {
  REASONING_EFFORTS,
  REASONING_LABELS,
  buildUpsertRequest,
  draftFromProfile,
  parseReasoningEffort,
  type ConnectionProfileDraft,
} from '../lib/profileModel';
import { ConnectionModelsField } from './ConnectionModelsField';
import { ConnectionSecretFields } from './ConnectionSecretFields';

const FIELD =
  'w-full rounded-xl border border-line bg-surface px-3 py-2 text-sm text-fg placeholder:text-fg-faint focus:border-accent focus:outline-none';
const LABEL = 'mb-1 block text-xs font-medium text-fg-muted';

export interface ConnectionEditDrawerProps {
  open: boolean;
  /** `null` creates a new profile. */
  profile: ConnectionProfile | null;
  secrets: SecretSummary[];
  saving: boolean;
  onClose: () => void;
  onSave: (request: ConnectionProfileUpsertRequest, activate: boolean) => void;
}

/** Slide-over editor for one multi-provider connection profile. */
export function ConnectionEditDrawer({
  open,
  profile,
  secrets,
  saving,
  onClose,
  onSave,
}: ConnectionEditDrawerProps) {
  const [draft, setDraft] = useState<ConnectionProfileDraft>(() => draftFromProfile(profile));
  const [formError, setFormError] = useState<string | null>(null);
  const profileId = profile?.id ?? null;

  useEffect(() => {
    if (!open) return;
    setDraft(draftFromProfile(profile));
    setFormError(null);
    // Only reset on open/profile switch; background overview refetches must not clobber edits.
  }, [open, profileId]);

  function patchDraft(patch: Partial<ConnectionProfileDraft>) {
    setDraft((current) => ({ ...current, ...patch }));
  }

  function submit(activate: boolean) {
    if (saving) return;
    if (!draft.name.trim() || !draft.url.trim() || !draft.model.trim()) {
      setFormError('请填写档案名、API URL 和模型名。');
      return;
    }
    setFormError(null);
    onSave(buildUpsertRequest(draft, profile, activate), activate);
  }

  const hint = endpointHint(draft.url, draft.format);
  const preview = endpointPreview(draft.url, draft.format);
  const unknownSecretId =
    profile?.secret_id && !secrets.some((secret) => secret.id === profile.secret_id)
      ? profile.secret_id
      : null;

  return (
    <Drawer
      open={open}
      onClose={onClose}
      title={profile ? '编辑连接档案' : '新建连接档案'}
      description="每个档案绑定一个服务商、模型与密钥"
      variant="side"
      onSave={saving ? undefined : () => submit(false)}
      footer={
        saving ? undefined : (
          <Button variant="secondary" className="w-full" onClick={() => submit(true)}>
            保存并启用
          </Button>
        )
      }
    >
      <div className="space-y-4 px-2 pb-4">
        <div className="flex items-start gap-2 rounded-xl border border-line bg-surface p-3 text-xs text-fg-muted">
          <KeyRound size={16} className="mt-0.5 shrink-0 text-accent-hover" aria-hidden="true" />
          <p>
            API 密钥只保存在后端 secrets（如 <code className="font-mono">api_key_custom</code>），
            不会写入设置 JSON 或返回浏览器；输入新密钥后会安全存入后端，留空则保持原密钥。
          </p>
        </div>

        {saving ? (
          <p role="status" className="text-xs text-fg-muted">
            正在保存连接…
          </p>
        ) : null}
        {formError ? (
          <p role="alert" className="rounded-xl border border-danger/30 bg-danger-soft px-3 py-2 text-xs text-danger">
            {formError}
          </p>
        ) : null}

        <div>
          <label htmlFor="connection-name" className={LABEL}>
            档案名
          </label>
          <input
            id="connection-name"
            type="text"
            value={draft.name}
            onChange={(event) => patchDraft({ name: event.target.value })}
            className={FIELD}
            placeholder="例如：Claude 主力"
            autoComplete="off"
          />
        </div>

        <div>
          <label htmlFor="connection-format" className={LABEL}>
            接口格式
          </label>
          <select
            id="connection-format"
            value={draft.format}
            onChange={(event) => patchDraft({ format: parseApiFormat(event.target.value) })}
            className={FIELD}
          >
            {API_FORMATS.map((format) => (
              <option key={format} value={format}>
                {FORMAT_META[format].label} · {FORMAT_META[format].suffix}
              </option>
            ))}
          </select>
        </div>

        <div>
          <label htmlFor="connection-url" className={LABEL}>
            API URL
          </label>
          <input
            id="connection-url"
            type="text"
            inputMode="url"
            value={draft.url}
            onChange={(event) => patchDraft({ url: event.target.value })}
            className={FIELD}
            placeholder="https://api.example.com/v1"
            autoComplete="off"
            spellCheck={false}
          />
          <p className="mt-1 text-xs text-fg-muted">
            最终端点：<code className="font-mono break-all text-fg">{preview}</code>
          </p>
          {hint ? <p className="mt-1 text-xs text-warning">{hint}</p> : null}
        </div>

        <div>
          <label htmlFor="connection-proxy" className={LABEL}>
            Reverse Proxy（可选）
          </label>
          <input
            id="connection-proxy"
            type="text"
            inputMode="url"
            value={draft.reverse_proxy}
            onChange={(event) => patchDraft({ reverse_proxy: event.target.value })}
            className={FIELD}
            placeholder="https://proxy.example.com/v1"
            autoComplete="off"
            spellCheck={false}
          />
        </div>

        <div>
          <label htmlFor="connection-model" className={LABEL}>
            模型名
          </label>
          <input
            id="connection-model"
            type="text"
            value={draft.model}
            onChange={(event) => patchDraft({ model: event.target.value })}
            className={FIELD}
            placeholder="例如 model-name"
            autoComplete="off"
            spellCheck={false}
          />
        </div>

        <ConnectionModelsField
          draft={draft}
          profileId={profileId}
          onModelsFetched={(models) => patchDraft({ models_cache: models })}
          onSelectModel={(model) => patchDraft({ model })}
        />

        <ConnectionSecretFields
          draft={draft}
          secrets={secrets}
          unknownSecretId={unknownSecretId}
          onChange={patchDraft}
        />

        <div>
          <label htmlFor="connection-reasoning" className={LABEL}>
            思考强度
          </label>
          <select
            id="connection-reasoning"
            value={draft.reasoning_effort}
            onChange={(event) => patchDraft({ reasoning_effort: parseReasoningEffort(event.target.value) })}
            className={FIELD}
          >
            {REASONING_EFFORTS.map((effort) => (
              <option key={effort} value={effort}>
                {REASONING_LABELS[effort]}（{effort}）
              </option>
            ))}
          </select>
        </div>

        <GlassCard className="overflow-hidden">
          <ToggleRow
            title="显示思考过程"
            description="在消息中展示模型返回的推理内容（show_thoughts）。"
            checked={draft.show_thoughts}
            onCheckedChange={(checked) => patchDraft({ show_thoughts: checked })}
          />
        </GlassCard>
      </div>
    </Drawer>
  );
}
