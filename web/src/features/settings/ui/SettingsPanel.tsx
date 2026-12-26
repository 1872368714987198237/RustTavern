import { useEffect, useState, type FormEvent } from 'react';
import { RefreshCw } from 'lucide-react';
import { Button, GlassCard, Spinner, ToggleRow } from '@/shared/ui';
import { PREFS_STORAGE_KEY, toast, usePrefsStore } from '@/shared/model/uiStore';
import { getSettings, patchSettings } from '../api';
import {
  errorMessage,
  parseServerSettings,
  patchContinueNudgePrompt,
  patchMessageTokenCount,
  patchShowThoughts,
  patchUserName,
  type ServerSettingsSnapshot,
} from '../types';
import { AutoRetrySection } from './AutoRetrySection';
import { CherryImportSection } from './CherryImportSection';
import { ServiceStatusSection } from './ServiceStatusSection';
import { VariablesEditor } from './VariablesEditor';

const FIELD =
  'w-full rounded-xl border border-line bg-white/5 px-3 py-2 text-sm text-fg placeholder:text-fg-faint focus:border-accent focus:outline-none';

type PendingKey = 'showThoughts' | 'tokenCount' | 'nudge' | 'userName';

export function SettingsPanel() {
  const allowStatusBarScripts = usePrefsStore((state) => state.allowStatusBarScripts);
  const setAllowStatusBarScripts = usePrefsStore((state) => state.setAllowStatusBarScripts);
  const [snapshot, setSnapshot] = useState<ServerSettingsSnapshot | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);
  const [pending, setPending] = useState<PendingKey | null>(null);
  const [nudge, setNudge] = useState('');
  const [userName, setUserName] = useState('');

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    setLoadError(null);
    getSettings({ signal: controller.signal })
      .then((response) => {
        if (controller.signal.aborted) return;
        const parsed = parseServerSettings(response.sillytavern);
        setSnapshot(parsed);
        setNudge(parsed.continueNudgePrompt);
        setUserName(parsed.userName);
      })
      .catch((cause) => {
        if (!controller.signal.aborted) setLoadError(errorMessage(cause));
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    return () => controller.abort();
  }, [reloadKey]);

  async function savePatch(
    key: PendingKey,
    patch: Record<string, unknown>,
    optimistic: (previous: ServerSettingsSnapshot) => ServerSettingsSnapshot,
  ) {
    if (!snapshot || pending) return;
    const previous = snapshot;
    setSnapshot(optimistic(previous));
    setPending(key);
    try {
      const updated = await patchSettings(patch);
      setSnapshot(parseServerSettings(updated.sillytavern));
      toast.success('设置已保存');
    } catch (cause) {
      setSnapshot(previous);
      toast.error('保存设置失败', { description: errorMessage(cause) });
    } finally {
      setPending(null);
    }
  }

  async function handleNudgeSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!snapshot || pending || nudge === snapshot.continueNudgePrompt) return;
    setPending('nudge');
    try {
      const updated = await patchSettings(patchContinueNudgePrompt(nudge));
      const parsed = parseServerSettings(updated.sillytavern);
      setSnapshot(parsed);
      setNudge(parsed.continueNudgePrompt);
      toast.success('续写提示词已保存');
    } catch (cause) {
      toast.error('保存续写提示词失败', { description: errorMessage(cause) });
    } finally {
      setPending(null);
    }
  }

  async function handleUserNameSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!snapshot || pending) return;
    const next = userName.trim();
    if (!next || next === snapshot.userName) return;
    setPending('userName');
    try {
      const updated = await patchSettings(patchUserName(next));
      const parsed = parseServerSettings(updated.sillytavern);
      setSnapshot(parsed);
      setUserName(parsed.userName);
      toast.success('用户名已保存');
    } catch (cause) {
      toast.error('保存用户名失败', { description: errorMessage(cause) });
    } finally {
      setPending(null);
    }
  }

  return (
    <div className="space-y-4">
      <section aria-labelledby="settings-runtime-heading" className="space-y-2">
        <h2 id="settings-runtime-heading" className="text-sm font-semibold text-fg">
          状态栏运行时
        </h2>
        <GlassCard className="divide-y divide-line overflow-hidden">
          <ToggleRow
            checked={allowStatusBarScripts}
            onCheckedChange={setAllowStatusBarScripts}
            title="允许状态栏脚本"
            description="完整运行 HTML 代码块里的脚本，兼容酒馆助手 API；默认开启。关闭后只显示源码。"
          />
        </GlassCard>
        <p className="px-1 text-xs text-fg-faint">
          此偏好保存在当前设备的浏览器（<code className="font-mono">{PREFS_STORAGE_KEY}</code>）；API 密钥始终只在后端。
        </p>
      </section>

      <section aria-labelledby="settings-server-heading" className="space-y-2">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 id="settings-server-heading" className="text-sm font-semibold text-fg">
            生成与显示
          </h2>
          <Button variant="ghost" size="sm" onClick={() => setReloadKey((value) => value + 1)}>
            <RefreshCw size={14} aria-hidden="true" />
            重新读取
          </Button>
        </div>
        {loading && !snapshot ? (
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
        ) : snapshot ? (
          <GlassCard className="divide-y divide-line overflow-hidden">
            <ToggleRow
              title="显示思考过程"
              description="在消息中展示模型返回的推理内容（oai_settings.show_thoughts）。"
              checked={snapshot.showThoughts}
              onCheckedChange={(checked) =>
                void savePatch('showThoughts', patchShowThoughts(checked), (previous) => ({
                  ...previous,
                  showThoughts: checked,
                }))
              }
            />
            <ToggleRow
              title="消息 Token 计数"
              description="在消息上显示 token 数量（power_user.message_token_count_enabled）。"
              checked={snapshot.messageTokenCountEnabled}
              onCheckedChange={(checked) =>
                void savePatch('tokenCount', patchMessageTokenCount(checked), (previous) => ({
                  ...previous,
                  messageTokenCountEnabled: checked,
                }))
              }
            />
            <form onSubmit={(event) => void handleNudgeSubmit(event)} className="space-y-2 px-4 py-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <label htmlFor="continue-nudge-prompt" className="text-sm font-medium text-fg">
                  续写提示词（continue_nudge_prompt）
                </label>
                <Button
                  type="submit"
                  size="sm"
                  pending={pending === 'nudge'}
                  disabled={pending !== null || nudge === snapshot.continueNudgePrompt}
                >
                  保存
                </Button>
              </div>
              <textarea
                id="continue-nudge-prompt"
                rows={2}
                value={nudge}
                onChange={(event) => setNudge(event.target.value)}
                className={FIELD}
              />
            </form>
            <form onSubmit={(event) => void handleUserNameSubmit(event)} className="space-y-2 px-4 py-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <label htmlFor="settings-user-name" className="text-sm font-medium text-fg">
                  用户名（name1）
                </label>
                <Button
                  type="submit"
                  size="sm"
                  pending={pending === 'userName'}
                  disabled={pending !== null || userName.trim() === '' || userName.trim() === snapshot.userName}
                >
                  保存
                </Button>
              </div>
              <input
                id="settings-user-name"
                type="text"
                value={userName}
                onChange={(event) => setUserName(event.target.value)}
                className={FIELD}
                placeholder="用户显示名"
                autoComplete="off"
                spellCheck={false}
              />
              <p className="text-xs text-fg-muted">
                当前生效：<span className="font-medium text-fg">{snapshot.userName || 'User'}</span>
                （同时写入 name1 与旧版 username）。
              </p>
            </form>
          </GlassCard>
        ) : null}
      </section>

      <AutoRetrySection />

      <CherryImportSection />

      <VariablesEditor />

      <ServiceStatusSection />
    </div>
  );
}

export default SettingsPanel;
