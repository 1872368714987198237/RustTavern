import { useEffect, useState } from 'react';
import { Braces, RefreshCw } from 'lucide-react';
import { Button, GlassCard, Pill, Spinner } from '@/shared/ui';
import { toast } from '@/shared/model/uiStore';
import { getVariables, putGlobalVariables } from '../api';
import { errorMessage, parseVariablesJson } from '../types';

const FIELD =
  'w-full rounded-xl border border-line bg-white/5 px-3 py-2 text-sm text-fg placeholder:text-fg-faint focus:border-accent focus:outline-none';

export function VariablesEditor() {
  const [text, setText] = useState('{}');
  const [savedText, setSavedText] = useState('{}');
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [reloadKey, setReloadKey] = useState(0);

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    setLoadError(null);
    getVariables({ signal: controller.signal })
      .then((response) => {
        if (controller.signal.aborted) return;
        const formatted = JSON.stringify(response.global ?? {}, null, 2);
        setText(formatted);
        setSavedText(formatted);
      })
      .catch((cause) => {
        if (!controller.signal.aborted) setLoadError(errorMessage(cause));
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    return () => controller.abort();
  }, [reloadKey]);

  const parsed = parseVariablesJson(text);
  const dirty = text !== savedText;

  async function handleSave() {
    if (!parsed.ok || saving) return;
    const value = parsed.value;
    setSaving(true);
    try {
      const updated = await putGlobalVariables(value);
      const formatted = JSON.stringify(updated.global ?? {}, null, 2);
      setText(formatted);
      setSavedText(formatted);
      toast.success('全局变量已保存');
    } catch (cause) {
      toast.error('保存全局变量失败', { description: errorMessage(cause) });
    } finally {
      setSaving(false);
    }
  }

  return (
    <GlassCard className="space-y-3 p-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <div className="flex items-center gap-2">
            <Braces size={16} className="text-accent-hover" aria-hidden="true" />
            <h2 className="text-sm font-semibold text-fg">全局变量</h2>
            <Pill size="xs">{parsed.ok ? `${Object.keys(parsed.value).length} 个变量` : 'JSON'}</Pill>
          </div>
          <p className="mt-0.5 text-xs text-fg-muted">
            读取与保存 <code className="font-mono">extension_settings.variables.global</code>（
            <code className="font-mono">GET/PUT /api/v1/variables</code>）。
          </p>
        </div>
        <div className="flex items-center gap-1.5">
          <Button variant="ghost" size="sm" onClick={() => setReloadKey((value) => value + 1)}>
            <RefreshCw size={14} aria-hidden="true" />
            重新读取
          </Button>
          <Button
            size="sm"
            pending={saving}
            disabled={!dirty || !parsed.ok || loading || Boolean(loadError)}
            onClick={() => void handleSave()}
          >
            保存全局变量
          </Button>
        </div>
      </div>

      {loading ? (
        <p className="flex items-center gap-2 text-xs text-fg-muted">
          <Spinner />
          正在读取变量…
        </p>
      ) : loadError ? (
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-danger/30 bg-danger-soft px-3 py-2 text-xs text-danger">
          <span role="alert">读取变量失败：{loadError}</span>
          <Button size="sm" variant="secondary" onClick={() => setReloadKey((value) => value + 1)}>
            重试
          </Button>
        </div>
      ) : (
        <>
          <textarea
            aria-label="全局变量 JSON"
            value={text}
            onChange={(event) => setText(event.target.value)}
            rows={10}
            spellCheck={false}
            className={`${FIELD} font-mono text-xs leading-relaxed`}
          />
          {!parsed.ok ? (
            <p role="alert" className="text-xs text-danger">
              {parsed.error}
            </p>
          ) : null}
        </>
      )}
    </GlassCard>
  );
}
