import { useEffect, useState } from 'react';
import { KeyRound } from 'lucide-react';
import { Drawer, GlassCard, ToggleRow } from '@/shared/ui';
import {
  API_FORMATS,
  draftFromSnapshot,
  endpointHint,
  endpointPreview,
  FORMAT_META,
  parseApiFormat,
  type ApiFormat,
  type ConnectionDraft,
  type ConnectionSnapshot,
} from '../types';

const FIELD =
  'w-full rounded-xl border border-line bg-white/5 px-3 py-2 text-sm text-fg placeholder:text-fg-faint focus:border-accent focus:outline-none';
const LABEL = 'mb-1 block text-xs font-medium text-fg-muted';

export interface ConnectionEditDrawerProps {
  open: boolean;
  initialFormat: ApiFormat;
  snapshot: ConnectionSnapshot;
  saving: boolean;
  onClose: () => void;
  onSave: (draft: ConnectionDraft) => void;
}

/** Slide-over editor for the single RustTavern Custom connection (four locked wire formats). */
export function ConnectionEditDrawer({
  open,
  initialFormat,
  snapshot,
  saving,
  onClose,
  onSave,
}: ConnectionEditDrawerProps) {
  const [draft, setDraft] = useState<ConnectionDraft>(() => draftFromSnapshot(snapshot, initialFormat));

  useEffect(() => {
    if (open) setDraft(draftFromSnapshot(snapshot, initialFormat));
  }, [open, initialFormat, snapshot]);

  const hint = endpointHint(draft.custom_url, draft.custom_api_format);
  const preview = endpointPreview(draft.custom_url, draft.custom_api_format);

  return (
    <Drawer
      open={open}
      onClose={onClose}
      title="编辑 Custom 连接"
      description="RustTavern 锁定使用 Custom 的 4 种格式"
      variant="side"
      onSave={
        saving
          ? undefined
          : () =>
              onSave({
                ...draft,
                custom_url: draft.custom_url.trim(),
                custom_model: draft.custom_model.trim(),
              })
      }
    >
      <div className="space-y-4 px-2 pb-4">
        <div className="flex items-start gap-2 rounded-xl border border-line bg-white/4 p-3 text-xs text-fg-muted">
          <KeyRound size={16} className="mt-0.5 shrink-0 text-accent-hover" aria-hidden="true" />
          <p>
            API 密钥只保存在后端 secrets（如 <code className="font-mono">api_key_custom</code>），不会写入设置 JSON，也不会暴露给浏览器。
          </p>
        </div>

        {saving ? (
          <p role="status" className="text-xs text-fg-muted">
            正在保存连接…
          </p>
        ) : null}

        <div>
          <label htmlFor="connection-format" className={LABEL}>
            API 格式（custom_api_format）
          </label>
          <select
            id="connection-format"
            value={draft.custom_api_format}
            onChange={(event) =>
              setDraft((current) => ({ ...current, custom_api_format: parseApiFormat(event.target.value) }))
            }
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
            端点 URL（custom_url）
          </label>
          <input
            id="connection-url"
            type="text"
            inputMode="url"
            value={draft.custom_url}
            onChange={(event) => setDraft((current) => ({ ...current, custom_url: event.target.value }))}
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
          <label htmlFor="connection-model" className={LABEL}>
            模型名（custom_model）
          </label>
          <input
            id="connection-model"
            type="text"
            value={draft.custom_model}
            onChange={(event) => setDraft((current) => ({ ...current, custom_model: event.target.value }))}
            className={FIELD}
            placeholder="例如 model-name"
            autoComplete="off"
            spellCheck={false}
          />
        </div>

        <GlassCard className="divide-y divide-line overflow-hidden">
          <ToggleRow
            title="显示思考过程"
            description="在消息中展示模型返回的推理内容（oai_settings.show_thoughts）。"
            checked={draft.show_thoughts}
            onCheckedChange={(checked) => setDraft((current) => ({ ...current, show_thoughts: checked }))}
          />
          <ToggleRow
            title="Claude Prompt 缓存"
            description="仅 claude_messages 格式生效；其他格式保存时会自动关闭（custom_claude_prompt_caching）。"
            checked={draft.custom_claude_prompt_caching}
            onCheckedChange={(checked) =>
              setDraft((current) => ({ ...current, custom_claude_prompt_caching: checked }))
            }
          />
        </GlassCard>

        <p className="text-xs text-fg-faint">
          保存会把 <code className="font-mono">chat_completion_source</code> 设为 <code className="font-mono">custom</code>{' '}
          并立即生效。
        </p>
      </div>
    </Drawer>
  );
}
