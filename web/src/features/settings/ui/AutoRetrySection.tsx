import { useEffect, useState } from 'react';
import { RefreshCw } from 'lucide-react';
import { toast } from '@/shared/model/uiStore';
import { Button, GlassCard, Spinner, ToggleRow } from '@/shared/ui';
import { getSettings, patchSettings } from '../api';
import {
  AUTO_RETRY_SETTINGS_KEY,
  DEFAULT_AUTO_RETRY_SETTINGS,
  parseAutoRetrySettings,
  TOKEN_PRESETS,
  type AutoRetrySettings,
} from '../model/autoRetry';
import { errorMessage } from '../types';

const FIELD =
  'w-full rounded-xl border border-line bg-surface px-3 py-2 text-sm text-fg placeholder:text-fg-faint focus:border-accent focus:outline-none';

interface NumberFieldProps {
  id: string;
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  onChange: (value: number) => void;
}

function NumberField({ id, label, value, min, max, step, onChange }: NumberFieldProps) {
  return (
    <label htmlFor={id} className="flex flex-col gap-1">
      <span className="text-xs font-medium text-fg-muted">{label}</span>
      <input
        id={id}
        type="number"
        inputMode="decimal"
        value={value}
        min={min}
        max={max}
        step={step}
        className={FIELD}
        onChange={(event) => {
          const next = Number(event.target.value);
          if (!Number.isFinite(next)) return;
          onChange(Math.min(max, Math.max(min, next)));
        }}
      />
    </label>
  );
}

/** Auto-retry controls persisted to `sillytavern.rusttavern_auto_retry`. */
export function AutoRetrySection() {
  const [draft, setDraft] = useState<AutoRetrySettings>(DEFAULT_AUTO_RETRY_SETTINGS);
  const [saved, setSaved] = useState<AutoRetrySettings>(DEFAULT_AUTO_RETRY_SETTINGS);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    setLoadError(null);
    getSettings({ signal: controller.signal })
      .then((response) => {
        if (controller.signal.aborted) return;
        const parsed = parseAutoRetrySettings(response.sillytavern);
        setDraft(parsed);
        setSaved(parsed);
      })
      .catch((cause) => {
        if (!controller.signal.aborted) setLoadError(errorMessage(cause));
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    return () => controller.abort();
  }, [reloadKey]);

  const dirty = JSON.stringify(draft) !== JSON.stringify(saved);

  function update<K extends keyof AutoRetrySettings>(key: K, value: AutoRetrySettings[K]) {
    setDraft((current) => ({ ...current, [key]: value }));
  }

  async function handleSave() {
    if (saving || !dirty) return;
    setSaving(true);
    try {
      const response = await patchSettings({ [AUTO_RETRY_SETTINGS_KEY]: draft });
      const parsed = parseAutoRetrySettings(response.sillytavern);
      setDraft(parsed);
      setSaved(parsed);
      toast.success('自动重试设置已保存');
    } catch (cause) {
      toast.error('保存自动重试设置失败', { description: errorMessage(cause) });
    } finally {
      setSaving(false);
    }
  }

  return (
    <section aria-labelledby="settings-auto-retry-heading" className="space-y-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id="settings-auto-retry-heading" className="text-sm font-semibold text-fg">
          自动重试
        </h2>
        <Button
          variant="ghost"
          size="sm"
          onClick={() => setReloadKey((value) => value + 1)}
          disabled={loading || saving}
        >
          <RefreshCw size={14} aria-hidden="true" />
          重新读取
        </Button>
      </div>
      <GlassCard className="overflow-hidden">
        {loading ? (
          <div className="flex items-center gap-2 p-4 text-sm text-fg-muted">
            <Spinner />
            正在读取自动重试设置…
          </div>
        ) : loadError ? (
          <div className="flex flex-wrap items-center justify-between gap-3 p-4">
            <p role="alert" className="text-sm text-danger">
              读取自动重试设置失败：{loadError}
            </p>
            <Button size="sm" variant="secondary" onClick={() => setReloadKey((value) => value + 1)}>
              重试
            </Button>
          </div>
        ) : (
          <>
            <div className="divide-y divide-line">
              <ToggleRow
                title="启用自动重试"
                description="生成输出不足或被中断时自动重新请求。"
                checked={draft.enabled}
                onCheckedChange={(checked) => update('enabled', checked)}
              />
              <ToggleRow
                title="API 报错自动重试"
                description="上游返回错误时自动重试。"
                checked={draft.retry_on_error}
                onCheckedChange={(checked) => update('retry_on_error', checked)}
              />
              <ToggleRow
                title="空输出自动重试"
                description="模型返回空内容时自动重试。"
                checked={draft.retry_on_empty}
                onCheckedChange={(checked) => update('retry_on_empty', checked)}
              />
            </div>
            <div className="grid gap-3 border-t border-line p-4 sm:grid-cols-2">
              <NumberField
                id="auto-retry-max-retries"
                label="最大重试次数（0–10）"
                value={draft.max_retries}
                min={0}
                max={10}
                step={1}
                onChange={(value) => update('max_retries', Math.round(value))}
              />
              <NumberField
                id="auto-retry-delay-ms"
                label="重试间隔（毫秒，500–30000）"
                value={draft.retry_delay_ms}
                min={500}
                max={30_000}
                step={100}
                onChange={(value) => update('retry_delay_ms', Math.round(value))}
              />
              <div className="flex flex-col gap-1.5 sm:col-span-2">
                <NumberField
                  id="auto-retry-min-tokens"
                  label="最低输出 Token 阈值（0 = 不限制）"
                  value={draft.min_tokens}
                  min={0}
                  max={100_000}
                  step={10}
                  onChange={(value) => update('min_tokens', Math.round(value))}
                />
                <div role="group" aria-label="最低输出 Token 快捷值" className="flex flex-wrap gap-1.5">
                  {TOKEN_PRESETS.map((preset) => (
                    <button
                      key={preset}
                      type="button"
                      className="stage-chip h-8 px-3 text-xs aria-pressed:border-accent aria-pressed:text-accent-hover"
                      aria-pressed={draft.min_tokens === preset}
                      onClick={() => update('min_tokens', preset)}
                    >
                      {preset === 0 ? '不限制' : preset}
                    </button>
                  ))}
                </div>
              </div>
              <NumberField
                id="auto-retry-backoff"
                label="退避倍率（1.0–3.0）"
                value={draft.backoff_multiplier}
                min={1}
                max={3}
                step={0.1}
                onChange={(value) => update('backoff_multiplier', Math.round(value * 100) / 100)}
              />
              <div className="flex items-end justify-end">
                <Button size="sm" onClick={() => void handleSave()} pending={saving} disabled={!dirty || saving}>
                  保存自动重试设置
                </Button>
              </div>
            </div>
          </>
        )}
      </GlassCard>
    </section>
  );
}
