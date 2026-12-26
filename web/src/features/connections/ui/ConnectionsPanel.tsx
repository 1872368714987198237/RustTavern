import { useEffect, useMemo, useState } from 'react';
import { AlertTriangle, RefreshCw } from 'lucide-react';
import { Button, GlassCard, Pill, Spinner } from '@/shared/ui';
import { toast } from '@/shared/model/uiStore';
import { getSettings, patchSettings } from '../api';
import {
  API_FORMATS,
  buildConnectionPatch,
  errorMessage,
  parseCalibrations,
  parseConnectionSnapshot,
  type ApiFormat,
  type ConnectionDraft,
  type SettingsResponse,
} from '../types';
import { CalibrationCard } from './CalibrationCard';
import { ConnectionEditDrawer } from './ConnectionEditDrawer';
import { ConnectionFormatCard } from './ConnectionFormatCard';

export function ConnectionsPanel() {
  const [settings, setSettings] = useState<SettingsResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);
  const [editing, setEditing] = useState<ApiFormat | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    setLoadError(null);
    getSettings({ signal: controller.signal })
      .then((response) => {
        if (!controller.signal.aborted) setSettings(response);
      })
      .catch((cause) => {
        if (!controller.signal.aborted) setLoadError(errorMessage(cause));
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    return () => controller.abort();
  }, [reloadKey]);

  const snapshot = useMemo(
    () => (settings ? parseConnectionSnapshot(settings.sillytavern) : null),
    [settings],
  );
  const calibrations = useMemo(
    () => (settings && snapshot ? parseCalibrations(settings.sillytavern, snapshot) : []),
    [settings, snapshot],
  );

  async function handleSave(draft: ConnectionDraft) {
    if (saving) return;
    setSaving(true);
    try {
      const updated = await patchSettings(buildConnectionPatch(draft));
      setSettings(updated);
      setEditing(null);
      toast.success('连接已保存');
    } catch (cause) {
      toast.error('保存连接失败', { description: errorMessage(cause) });
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 className="text-sm font-semibold text-fg">Custom 连接（4 种锁定格式）</h2>
          <p className="mt-0.5 text-xs text-fg-muted">
            所有请求统一走 Custom；API 密钥只保存在后端 secrets，不会写入设置或发送到浏览器。
          </p>
        </div>
        <div className="flex items-center gap-1.5">
          <Button variant="ghost" size="sm" onClick={() => setReloadKey((value) => value + 1)}>
            <RefreshCw size={14} aria-hidden="true" />
            刷新
          </Button>
          <Button
            size="sm"
            disabled={!snapshot || saving}
            onClick={() => setEditing(snapshot?.format ?? 'openai_compat')}
          >
            编辑当前连接
          </Button>
        </div>
      </div>

      {loading && !settings ? (
        <GlassCard className="flex items-center gap-2 p-4 text-sm text-fg-muted">
          <Spinner />
          正在读取连接设置…
        </GlassCard>
      ) : loadError ? (
        <GlassCard className="flex flex-wrap items-center justify-between gap-3 p-4">
          <p role="alert" className="text-sm text-danger">
            读取连接设置失败：{loadError}
          </p>
          <Button size="sm" variant="secondary" onClick={() => setReloadKey((value) => value + 1)}>
            重试
          </Button>
        </GlassCard>
      ) : snapshot ? (
        <>
          {snapshot.source !== 'custom' ? (
            <GlassCard className="flex items-start gap-2 border-warning/30 bg-warning-soft p-3 text-xs text-warning">
              <AlertTriangle size={16} className="mt-0.5 shrink-0" aria-hidden="true" />
              <p>
                当前 API 源为 <code className="font-mono">{snapshot.source || '未设置'}</code>；保存任意 Custom
                连接后会切换为 <code className="font-mono">custom</code>。
              </p>
            </GlassCard>
          ) : null}

          <ul className="grid gap-3 xl:grid-cols-2" aria-label="自定义 API 格式连接">
            {API_FORMATS.map((format) => (
              <li key={format}>
                <ConnectionFormatCard format={format} snapshot={snapshot} onEdit={setEditing} />
              </li>
            ))}
          </ul>

          <CalibrationCard entries={calibrations} snapshot={snapshot} />

          <ConnectionEditDrawer
            open={editing !== null}
            initialFormat={editing ?? snapshot.format}
            snapshot={snapshot}
            saving={saving}
            onClose={() => {
              if (!saving) setEditing(null);
            }}
            onSave={(draft) => void handleSave(draft)}
          />
        </>
      ) : (
        <GlassCard className="p-4 text-sm text-fg-muted">
          <Pill size="sm">连接设置不可用</Pill>
        </GlassCard>
      )}
    </div>
  );
}

export default ConnectionsPanel;
