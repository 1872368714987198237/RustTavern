import { useEffect, useState } from 'react';
import { cn } from '@/shared/lib/cn';
import { getSettings } from '../api';
import { errorMessage, parseServerSettings, type ServerSettingsSnapshot } from '../types';
import { AutoRetrySection } from './AutoRetrySection';
import { CherryImportSection } from './CherryImportSection';
import { ServiceStatusSection } from './ServiceStatusSection';
import { SettingsGeneralSection } from './SettingsGeneralSection';
import { VariablesEditor } from './VariablesEditor';

type SettingsTab = 'all' | 'general' | 'generation' | 'data' | 'status';

const SETTINGS_TABS: readonly { id: SettingsTab; label: string }[] = [
  { id: 'all', label: '全部' },
  { id: 'general', label: '外观与显示' },
  { id: 'generation', label: '对话与重试' },
  { id: 'data', label: '导入与变量' },
  { id: 'status', label: '服务状态' },
];

export function SettingsPanel() {
  const [tab, setTab] = useState<SettingsTab>('all');
  const [snapshot, setSnapshot] = useState<ServerSettingsSnapshot | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);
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

  const show = (section: Exclude<SettingsTab, 'all'>) => tab === 'all' || tab === section;

  return (
    <div className="space-y-5">
      <div
        role="tablist"
        aria-label="设置分组"
        className="inline-flex max-w-full gap-1 overflow-x-auto rounded-full border border-line bg-surface p-1 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
      >
        {SETTINGS_TABS.map((item) => (
          <button
            key={item.id}
            type="button"
            role="tab"
            aria-selected={tab === item.id}
            onClick={() => setTab(item.id)}
            className={cn(
              'inline-flex min-h-9 items-center rounded-full px-3.5 text-xs font-medium whitespace-nowrap transition-colors',
              tab === item.id ? 'bg-card text-fg shadow-card ring-1 ring-line' : 'text-fg-muted hover:text-fg',
            )}
          >
            {item.label}
          </button>
        ))}
      </div>

      <SettingsGeneralSection
        showAppearance={show('general')}
        showServer={show('general') || show('generation')}
        snapshot={snapshot}
        loading={loading}
        loadError={loadError}
        nudge={nudge}
        userName={userName}
        onNudgeChange={setNudge}
        onUserNameChange={setUserName}
        onSnapshotUpdated={setSnapshot}
        onReload={() => setReloadKey((value) => value + 1)}
      />

      {show('generation') ? <AutoRetrySection /> : null}
      {show('data') ? <CherryImportSection /> : null}
      {show('data') ? <VariablesEditor /> : null}
      {show('status') ? <ServiceStatusSection /> : null}
    </div>
  );
}

export default SettingsPanel;
