import { useState } from 'react';
import { cn } from '@/shared/lib/cn';
import { Drawer } from '@/shared/ui';
import type {
  DiceRollRequest,
  DiceRollView,
  ExtensionToolSummary,
  InteractiveStateView,
  InteractiveTab,
  ToolToggleSettings,
} from '../lib/interactiveTypes';
import { DiceQuickTray } from './DiceQuickTray';
import { StateInspectorTab } from './StateInspectorTab';
import { ToolsToggleTab } from './ToolsToggleTab';

export interface InteractiveSidePanelProps {
  open: boolean;
  onClose: () => void;
  state: InteractiveStateView;
  tools: ToolToggleSettings;
  extensions?: readonly ExtensionToolSummary[];
  onRollDice: (request: DiceRollRequest) => Promise<DiceRollView>;
  onApplyStatePatch: (patch: Record<string, unknown>) => Promise<void> | void;
  onRollback: (version: number) => Promise<void> | void;
  onToggleTools: (next: ToolToggleSettings) => void;
  initialTab?: InteractiveTab;
}

const TABS: readonly { value: InteractiveTab; label: string }[] = [
  { value: 'dice', label: '🎲 骰子盘' },
  { value: 'state', label: '📊 实时状态' },
  { value: 'tools', label: '⚡ Pi 工具开关' },
];

/** Slide-over interactive drawer: dice tray, live state inspector and Pi tool switches. */
export function InteractiveSidePanel({
  open,
  onClose,
  state,
  tools,
  extensions,
  onRollDice,
  onApplyStatePatch,
  onRollback,
  onToggleTools,
  initialTab = 'dice',
}: InteractiveSidePanelProps) {
  const [tab, setTab] = useState<InteractiveTab>(initialTab);

  return (
    <Drawer
      open={open}
      onClose={onClose}
      title="互动面板"
      description={`状态 v${state.version}`}
      variant="side"
    >
      <div className="flex flex-col gap-3 px-2 pb-4">
        <div
          role="tablist"
          aria-label="互动面板标签页"
          className="glass inline-flex w-full gap-1 rounded-2xl p-1"
        >
          {TABS.map((item) => (
            <button
              key={item.value}
              type="button"
              role="tab"
              id={`interactive-tab-${item.value}`}
              aria-selected={tab === item.value}
              aria-controls={`interactive-panel-${item.value}`}
              onClick={() => setTab(item.value)}
              className={cn(
                'min-h-9 flex-1 rounded-xl px-2 text-xs font-medium whitespace-nowrap transition-colors duration-150',
                tab === item.value
                  ? 'bg-accent-soft text-fg shadow-[inset_0_0_0_1px_rgba(124,92,255,0.45)]'
                  : 'text-fg-muted hover:text-fg',
              )}
            >
              {item.label}
            </button>
          ))}
        </div>

        <div
          role="tabpanel"
          id={`interactive-panel-${tab}`}
          aria-labelledby={`interactive-tab-${tab}`}
          className="min-w-0"
        >
          {tab === 'dice' ? <DiceQuickTray onRoll={onRollDice} /> : null}
          {tab === 'state' ? (
            <StateInspectorTab state={state} onApplyPatch={onApplyStatePatch} onRollback={onRollback} />
          ) : null}
          {tab === 'tools' ? (
            <ToolsToggleTab settings={tools} extensions={extensions} onChange={onToggleTools} />
          ) : null}
        </div>
      </div>
    </Drawer>
  );
}
