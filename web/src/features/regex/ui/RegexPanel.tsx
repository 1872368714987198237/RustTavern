import { useEffect, useMemo, useState } from 'react';
import { RefreshCw } from 'lucide-react';
import { Button, GlassCard, Pill, Spinner } from '@/shared/ui';
import { toast } from '@/shared/model/uiStore';
import { getSettings, patchSettings } from '../api';
import {
  errorMessage,
  summarizeGlobalRules,
  toggleGlobalRule,
  type SettingsResponse,
} from '../types';
import { RegexRuleList } from './RegexRuleList';
import { RegexTestBench } from './RegexTestBench';

export function RegexPanel() {
  const [settings, setSettings] = useState<SettingsResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);
  const [pendingIndex, setPendingIndex] = useState<number | null>(null);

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

  const rules = useMemo(() => summarizeGlobalRules(settings?.sillytavern), [settings]);
  const malformedCount = useMemo(() => rules.filter((rule) => !rule.readable).length, [rules]);

  async function handleToggle(index: number, nextDisabled: boolean) {
    if (!settings || pendingIndex !== null) return;
    const nextRules = toggleGlobalRule(settings.sillytavern, index, nextDisabled);
    setPendingIndex(index);
    try {
      const updated = await patchSettings({ extension_settings: { regex: nextRules } });
      setSettings(updated);
      toast.success(nextDisabled ? '规则已停用' : '规则已启用');
    } catch (cause) {
      toast.error('更新规则失败', { description: errorMessage(cause) });
    } finally {
      setPendingIndex(null);
    }
  }

  return (
    <div className="space-y-4">
      <section aria-labelledby="regex-rules-heading" className="space-y-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-2">
            <h2 id="regex-rules-heading" className="text-sm font-semibold text-fg">
              全局正则规则
            </h2>
            {settings ? <Pill size="xs">{rules.length} 条</Pill> : null}
            {malformedCount > 0 ? (
              <Pill tone="warning" size="xs">
                {malformedCount} 条损坏
              </Pill>
            ) : null}
          </div>
          <Button variant="ghost" size="sm" onClick={() => setReloadKey((value) => value + 1)}>
            <RefreshCw size={14} aria-hidden="true" />
            刷新
          </Button>
        </div>
        <p className="text-xs text-fg-muted">
          读取自 <code className="font-mono">settings.json → extension_settings.regex</code>；只展示规则元数据，规则内容仅在服务端。
          启用状态通过 <code className="font-mono">PATCH /api/v1/settings</code> 保存。
        </p>
        {loading && !settings ? (
          <GlassCard className="flex items-center gap-2 p-4 text-sm text-fg-muted">
            <Spinner />
            正在读取设置…
          </GlassCard>
        ) : loadError ? (
          <GlassCard className="flex flex-wrap items-center justify-between gap-3 p-4">
            <p role="alert" className="text-sm text-danger">
              读取设置失败：{loadError}
            </p>
            <Button size="sm" variant="secondary" onClick={() => setReloadKey((value) => value + 1)}>
              重试
            </Button>
          </GlassCard>
        ) : (
          <RegexRuleList rules={rules} pendingIndex={pendingIndex} onToggle={(index, next) => void handleToggle(index, next)} />
        )}
      </section>

      <section aria-labelledby="regex-bench-heading">
        <RegexTestBench />
      </section>
    </div>
  );
}

export default RegexPanel;
