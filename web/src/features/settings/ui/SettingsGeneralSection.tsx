import { useState, type FormEvent } from 'react';
import { RefreshCw } from 'lucide-react';
import { Button, GlassCard, Spinner, ToggleRow } from '@/shared/ui';
import { toast, usePrefsStore } from '@/shared/model/uiStore';
import { patchSettings } from '../api';
import {
  errorMessage,
  parseServerSettings,
  patchContinueNudgePrompt,
  patchMessageTokenCount,
  patchShowThoughts,
  patchUserName,
  type ServerSettingsSnapshot,
} from '../types';

const FIELD =
  'w-full rounded-xl border border-line bg-input px-3 py-2 text-sm text-fg placeholder:text-fg-faint focus:border-accent focus:outline-none';

type PendingKey = 'showThoughts' | 'tokenCount' | 'nudge' | 'userName';

export interface SettingsGeneralSectionProps {
  showAppearance: boolean;
  showServer: boolean;
  snapshot: ServerSettingsSnapshot | null;
  loading: boolean;
  loadError: string | null;
  nudge: string;
  userName: string;
  onNudgeChange: (value: string) => void;
  onUserNameChange: (value: string) => void;
  onSnapshotUpdated: (next: ServerSettingsSnapshot) => void;
  onReload: () => void;
}

/** Device appearance/runtime toggles and human-friendly generation/display preferences. */
export function SettingsGeneralSection(props: SettingsGeneralSectionProps) {
  const { showAppearance, showServer, snapshot, loading, loadError, nudge, userName } = props;
  const { onNudgeChange, onUserNameChange, onSnapshotUpdated, onReload } = props;
  const allowScripts = usePrefsStore((s) => s.allowStatusBarScripts);
  const setAllowScripts = usePrefsStore((s) => s.setAllowStatusBarScripts);
  const theme = usePrefsStore((s) => s.theme);
  const setTheme = usePrefsStore((s) => s.setTheme);
  const [pending, setPending] = useState<PendingKey | null>(null);

  async function runSave(key: PendingKey, patch: Record<string, unknown>, okMsg: string, optimistic?: (p: ServerSettingsSnapshot) => ServerSettingsSnapshot) {
    if (!snapshot || pending) return;
    const prev = snapshot;
    if (optimistic) onSnapshotUpdated(optimistic(prev));
    setPending(key);
    try {
      const parsed = parseServerSettings((await patchSettings(patch)).sillytavern);
      onSnapshotUpdated(parsed);
      if (key === 'nudge') onNudgeChange(parsed.continueNudgePrompt);
      if (key === 'userName') onUserNameChange(parsed.userName);
      toast.success(okMsg);
    } catch (cause) {
      if (optimistic) onSnapshotUpdated(prev);
      toast.error('保存设置失败', { description: errorMessage(cause) });
    } finally {
      setPending(null);
    }
  }

  function submitNudge(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    if (snapshot && nudge !== snapshot.continueNudgePrompt) void runSave('nudge', patchContinueNudgePrompt(nudge), '续写提示词已保存');
  }

  function submitUserName(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const next = userName.trim();
    if (snapshot && next && next !== snapshot.userName) void runSave('userName', patchUserName(next), '用户名已保存');
  }

  return (
    <>
      {showAppearance ? (
        <section aria-labelledby="settings-runtime-heading" className="space-y-2">
          <h2 id="settings-runtime-heading" className="text-sm font-semibold text-fg">状态栏运行时与外观</h2>
          <GlassCard className="divide-y divide-line overflow-hidden">
            <ToggleRow checked={theme === 'light'} onCheckedChange={(v) => setTheme(v ? 'light' : 'dark')} title="浅色外观模式" description="切换暖白纸感浅色界面或深曜石护眼深色界面，即时生效。" />
            <ToggleRow checked={allowScripts} onCheckedChange={setAllowScripts} title="允许状态栏脚本" description="完整运行消息中 HTML 状态栏的交互脚本（兼容酒馆助手接口）。关闭后仅显示源码。" />
          </GlassCard>
          <p className="px-1 text-xs text-fg-faint">外观与脚本开关仅保存在当前设备浏览器；API 密钥与聊天设置始终安全保存在本地服务端。</p>
        </section>
      ) : null}

      {showServer ? (
        <section aria-labelledby="settings-server-heading" className="space-y-2">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h2 id="settings-server-heading" className="text-sm font-semibold text-fg">生成与显示</h2>
            <Button variant="ghost" size="sm" onClick={onReload}><RefreshCw size={14} aria-hidden="true" />重新读取</Button>
          </div>
          {loading && !snapshot ? (
            <GlassCard className="flex items-center gap-2 p-4 text-sm text-fg-muted"><Spinner />正在读取设置…</GlassCard>
          ) : loadError ? (
            <GlassCard className="flex flex-wrap items-center justify-between gap-3 p-4">
              <p role="alert" className="text-sm text-danger">读取设置失败：{loadError}</p>
              <Button size="sm" variant="secondary" onClick={onReload}>重试</Button>
            </GlassCard>
          ) : snapshot ? (
            <GlassCard className="divide-y divide-line overflow-hidden">
              <ToggleRow title="显示思考过程" description="在回复气泡上方折叠展示推理模型的思考链内容。" checked={snapshot.showThoughts} onCheckedChange={(c) => void runSave('showThoughts', patchShowThoughts(c), '设置已保存', (p) => ({ ...p, showThoughts: c }))} />
              <ToggleRow title="消息 Token 计数" description="在每条消息下方显示对应的 Token 用量标签。" checked={snapshot.messageTokenCountEnabled} onCheckedChange={(c) => void runSave('tokenCount', patchMessageTokenCount(c), '设置已保存', (p) => ({ ...p, messageTokenCountEnabled: c }))} />
              <form onSubmit={submitNudge} className="space-y-2 px-4 py-3">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <label htmlFor="continue-nudge-prompt" className="text-sm font-medium text-fg">续写引导提示词</label>
                  <Button type="submit" size="sm" pending={pending === 'nudge'} disabled={pending !== null || nudge === snapshot.continueNudgePrompt}>保存</Button>
                </div>
                <textarea id="continue-nudge-prompt" rows={2} value={nudge} onChange={(e) => onNudgeChange(e.target.value)} className={FIELD} />
              </form>
              <form onSubmit={submitUserName} className="space-y-2 px-4 py-3">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <label htmlFor="settings-user-name" className="text-sm font-medium text-fg">我的称呼</label>
                  <Button type="submit" size="sm" pending={pending === 'userName'} disabled={pending !== null || !userName.trim() || userName.trim() === snapshot.userName}>保存</Button>
                </div>
                <input id="settings-user-name" type="text" value={userName} onChange={(e) => onUserNameChange(e.target.value)} className={FIELD} placeholder="在对话中显示的用户名" autoComplete="off" spellCheck={false} />
                <p className="text-xs text-fg-muted">当前生效：<span className="font-medium text-fg">{snapshot.userName || 'User'}</span>（保存后将同步应用于新消息与角色称呼）。</p>
              </form>
            </GlassCard>
          ) : null}
        </section>
      ) : null}
    </>
  );
}
