import { useMemo, useState, type FormEvent, type ReactNode } from 'react';
import { X } from 'lucide-react';
import type { ConnectionsOverviewResponse, QuickSwitchRequest } from '@/generated';
import {
  REASONING_EFFORTS,
  REASONING_LABELS,
  parseReasoningEffort,
} from '@/features/connections';
import { Button, ToggleRow } from '@/shared/ui';
import { cn } from '@/shared/lib/cn';

const FIELD =
  'w-full rounded-xl border border-line bg-surface px-2.5 py-1.5 text-xs text-fg placeholder:text-fg-faint focus:border-accent focus:outline-none';

export interface QuickSwitchPopoverProps {
  overview: ConnectionsOverviewResponse | null;
  overviewError: boolean;
  presets: readonly string[];
  model: string;
  preset: string;
  switching: boolean;
  onSwitch: (request: QuickSwitchRequest, close?: boolean) => void;
  onClose: () => void;
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="space-y-1.5">
      <h3 className="text-[0.6875rem] font-semibold tracking-wide text-fg-faint">{title}</h3>
      {children}
    </section>
  );
}

/** Top-bar quick switch: profile, model, preset, reasoning effort and thought display in one click. */
export function QuickSwitchPopover({
  overview,
  overviewError,
  presets,
  model,
  preset,
  switching,
  onSwitch,
  onClose,
}: QuickSwitchPopoverProps) {
  const [customModel, setCustomModel] = useState('');
  const active = overview?.active;
  const activeProfileId = overview?.active_profile_id ?? null;
  const profiles = overview?.profiles ?? [];
  const activeProfile = profiles.find((profile) => profile.id === activeProfileId) ?? null;
  const cachedModels = activeProfile?.models_cache ?? [];
  const currentModel = active?.model.trim() || model;
  const currentPreset = active?.preset?.trim() || preset;
  const effort = parseReasoningEffort(active?.reasoning_effort);
  const showThoughts = active?.show_thoughts ?? true;

  const presetOptions = useMemo(() => {
    const list = [...presets];
    if (currentPreset && !list.includes(currentPreset)) list.unshift(currentPreset);
    return list;
  }, [presets, currentPreset]);

  function applyCustomModel(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const trimmed = customModel.trim();
    if (!trimmed || switching) return;
    setCustomModel('');
    onSwitch({ model: trimmed }, true);
  }

  return (
    <div
      role="dialog"
      aria-label="快速切换连接"
      className="absolute top-[calc(100%+0.5rem)] right-0 z-50 max-h-[min(72dvh,30rem)] w-[min(22rem,calc(100vw-1.5rem))] space-y-3 overflow-y-auto overscroll-contain rounded-2xl border border-line glass-strong p-3 shadow-float"
    >
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-sm font-semibold text-fg">快速切换</h2>
        <button
          type="button"
          onClick={onClose}
          aria-label="关闭快速切换"
          className="grid size-7 place-items-center rounded-full text-fg-muted transition-colors hover:bg-surface-hover hover:text-fg"
        >
          <X size={14} aria-hidden="true" />
        </button>
      </div>

      {!overview ? (
        <p className="text-xs text-fg-muted">
          {overviewError ? '读取连接信息失败，请稍后重试。' : '正在读取连接信息…'}
        </p>
      ) : (
        <>
          <Section title="连接档案">
            {profiles.length === 0 ? (
              <p className="text-[0.6875rem] text-fg-faint">还没有连接档案。</p>
            ) : (
              <ul className="space-y-1">
                {profiles.map((profile) => {
                  const isActive = profile.id === activeProfileId;
                  return (
                    <li key={profile.id}>
                      <button
                        type="button"
                        disabled={switching}
                        aria-pressed={isActive}
                        aria-label={`切换到连接档案 ${profile.name}`}
                        onClick={() => onSwitch({ profile_id: profile.id }, true)}
                        className={cn(
                          'flex w-full items-center justify-between gap-2 rounded-xl border px-2.5 py-2 text-left transition-colors',
                          isActive
                            ? 'border-accent/60 bg-accent-soft text-fg'
                            : 'border-line bg-surface text-fg-muted hover:bg-surface-hover hover:text-fg',
                        )}
                      >
                        <span className="min-w-0">
                          <span className="block truncate text-sm font-medium">{profile.name}</span>
                          <span className="block truncate font-mono text-[0.6875rem] text-fg-faint">
                            {profile.model || '未指定模型'}
                          </span>
                        </span>
                        {isActive ? (
                          <span className="shrink-0 text-[0.6875rem] text-accent-hover">当前</span>
                        ) : null}
                      </button>
                    </li>
                  );
                })}
              </ul>
            )}
          </Section>

          <Section title="模型">
            {cachedModels.length > 0 ? (
              <div className="flex max-h-28 flex-wrap gap-1.5 overflow-y-auto" aria-label="缓存模型">
                {cachedModels.map((item) => (
                  <button
                    key={item}
                    type="button"
                    disabled={switching}
                    aria-pressed={currentModel === item}
                    onClick={() => onSwitch({ model: item }, true)}
                    className={cn(
                      'max-w-full truncate rounded-full border px-2.5 py-1 font-mono text-xs transition-colors',
                      currentModel === item
                        ? 'border-accent bg-accent-soft text-accent-hover'
                        : 'border-line bg-surface text-fg-muted hover:text-fg',
                    )}
                  >
                    {item}
                  </button>
                ))}
              </div>
            ) : (
              <p className="text-[0.6875rem] text-fg-faint">
                该连接档案暂无模型缓存；在连接管理中测试并拉取模型后会出现在这里。
              </p>
            )}
            <form className="flex gap-1.5" onSubmit={applyCustomModel}>
              <input
                type="text"
                aria-label="自定义模型 ID"
                placeholder="输入自定义模型 ID"
                value={customModel}
                onChange={(event) => setCustomModel(event.target.value)}
                autoComplete="off"
                spellCheck={false}
                className={cn(FIELD, 'min-w-0 flex-1')}
              />
              <Button type="submit" size="sm" disabled={switching || !customModel.trim()}>
                应用
              </Button>
            </form>
          </Section>

          <Section title="对话预设">
            <select
              aria-label="对话预设"
              value={currentPreset}
              disabled={switching}
              onChange={(event) => {
                const value = event.target.value;
                if (value) onSwitch({ preset: value }, true);
              }}
              className={FIELD}
            >
              {presetOptions.length === 0 ? (
                <option value="">默认预设</option>
              ) : (
                presetOptions.map((name) => (
                  <option key={name} value={name}>
                    {name}
                  </option>
                ))
              )}
            </select>
          </Section>

          <Section title="思考强度">
            <div className="grid grid-cols-4 gap-1" role="group" aria-label="思考强度">
              {REASONING_EFFORTS.map((option) => (
                <button
                  key={option}
                  type="button"
                  disabled={switching}
                  aria-pressed={effort === option}
                  aria-label={`思考强度 ${option}`}
                  onClick={() => onSwitch({ reasoning_effort: option }, false)}
                  className={cn(
                    'rounded-lg border px-2 py-1.5 text-xs transition-colors',
                    effort === option
                      ? 'border-accent bg-accent-soft text-accent-hover'
                      : 'border-line bg-surface text-fg-muted hover:text-fg',
                  )}
                >
                  {REASONING_LABELS[option]}
                </button>
              ))}
            </div>
          </Section>

          <div className="overflow-hidden rounded-xl border border-line bg-surface">
            <ToggleRow
              title="显示推理过程"
              description="在消息中展示模型返回的推理内容"
              checked={showThoughts}
              onCheckedChange={(checked) => onSwitch({ show_thoughts: checked }, false)}
            />
          </div>
        </>
      )}

      <a
        href="#/connections"
        onClick={onClose}
        className="block rounded-xl bg-accent-soft px-3 py-2 text-center text-xs font-medium text-accent-hover transition-colors hover:bg-accent/20"
      >
        打开连接与密钥管理 →
      </a>
    </div>
  );
}
