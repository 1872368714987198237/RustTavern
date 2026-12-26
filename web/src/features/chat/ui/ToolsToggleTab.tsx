import { ExternalLink } from 'lucide-react';
import { GlassCard, Pill, ToggleRow } from '@/shared/ui';
import {
  BUILTIN_TOOL_NAMES,
  type BuiltinToolName,
  type ExtensionToolSummary,
  type ToolToggleSettings,
} from '../lib/interactiveTypes';

export interface ToolsToggleTabProps {
  settings: ToolToggleSettings;
  extensions?: readonly ExtensionToolSummary[];
  onChange: (next: ToolToggleSettings) => void;
}

const BUILTIN_META: Record<BuiltinToolName, { title: string; description: string }> = {
  roll_dice: { title: '掷骰 roll_dice', description: 'TRPG / D&D 骰子公式、DC 与 COC 检定。' },
  get_state: { title: '读取状态 get_state', description: '读取当前聊天的结构化互动状态。' },
  update_state: { title: '更新状态 update_state', description: '以 JSON 合并补丁更新互动状态。' },
  recall_chat: { title: '回忆历史 recall_chat', description: '在较早的消息中检索相关片段。' },
  calc: { title: '计算器 calc', description: '安全计算数学表达式。' },
};

/** ⚡ Pi 工具开关 tab: master switch, built-in micro-tools and active JS extension tools. */
export function ToolsToggleTab({ settings, extensions, onChange }: ToolsToggleTabProps) {
  const activeExtensions = (extensions ?? []).filter((ext) => ext.enabled !== false && ext.tools.length > 0);

  function toggleBuiltin(name: BuiltinToolName, checked: boolean) {
    onChange({ ...settings, builtin: { ...settings.builtin, [name]: checked } });
  }

  return (
    <div className="space-y-4">
      <GlassCard className="overflow-hidden p-0">
        <ToggleRow
          title="启用对话工具环"
          description="允许 AI 在生成回复时调用内置工具与 Pi 扩展工具；关闭后不再发起工具调用。"
          label="启用对话工具环"
          checked={settings.enabled}
          onCheckedChange={(checked) => onChange({ ...settings, enabled: checked })}
        />
      </GlassCard>

      <section aria-label="内置工具" className="space-y-2">
        <div className="flex items-center gap-1.5 px-1">
          <h3 className="text-xs font-semibold text-fg">内置微工具</h3>
          <Pill size="xs">
            {BUILTIN_TOOL_NAMES.filter((name) => settings.builtin[name]).length}/
            {BUILTIN_TOOL_NAMES.length} 启用
          </Pill>
        </div>
        <GlassCard className="overflow-hidden p-0">
          <fieldset disabled={!settings.enabled} className="m-0 min-w-0 border-0 p-0">
            {BUILTIN_TOOL_NAMES.map((name) => (
              <div key={name} className="border-b border-line last:border-b-0">
                <ToggleRow
                  title={BUILTIN_META[name].title}
                  description={BUILTIN_META[name].description}
                  checked={settings.builtin[name] === true}
                  onCheckedChange={(checked) => toggleBuiltin(name, checked)}
                />
              </div>
            ))}
          </fieldset>
        </GlassCard>
      </section>

      <section aria-label="单文件扩展工具" className="space-y-2">
        <div className="flex items-center justify-between gap-2 px-1">
          <div className="flex items-center gap-1.5">
            <h3 className="text-xs font-semibold text-fg">单文件扩展工具</h3>
            <Pill size="xs" tone={activeExtensions.length > 0 ? 'accent' : 'neutral'}>
              {activeExtensions.length} 个
            </Pill>
          </div>
          <a
            href="#/studio"
            className="inline-flex min-h-9 items-center gap-1 rounded-full px-2 text-xs font-medium text-accent-hover hover:text-accent"
          >
            扩展工坊
            <ExternalLink size={12} aria-hidden="true" />
          </a>
        </div>
        {activeExtensions.length === 0 ? (
          <p className="rounded-xl border border-dashed border-line px-3 py-5 text-center text-xs text-fg-faint">
            没有启用的单文件扩展工具。去扩展工坊创建或启用 Pi JS 扩展。
          </p>
        ) : (
          <ul className="space-y-1.5">
            {activeExtensions.map((ext) => (
              <li key={ext.id} className="rounded-xl border border-line bg-white/4 px-3 py-2">
                <div className="flex items-center gap-2">
                  <span className="truncate text-xs font-medium text-fg">{ext.name}</span>
                  <span className="ml-auto truncate font-mono text-[0.6875rem] text-fg-faint">{ext.id}</span>
                </div>
                <div className="mt-1.5 flex flex-wrap gap-1">
                  {ext.tools.map((tool) => (
                    <Pill key={tool} size="xs" tone="accent">
                      {tool}
                    </Pill>
                  ))}
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
