import { useEffect, useRef, useState } from 'react';
import { Cpu } from 'lucide-react';
import type { QuickSwitchRequest } from '@/generated';
import { useConnectionsOverview, useQuickSwitchConnection } from '@/features/connections';
import { usePresetList } from '@/features/presets';
import { QuickSwitchPopover } from './QuickSwitchPopover';
import { useChatShellSettings } from './useChatShellSettings';

/** Top-bar pill: active model/preset; opens the quick-switch popover. */
export function ModelPresetPill() {
  const { model, preset } = useChatShellSettings();
  const overviewQuery = useConnectionsOverview();
  const presetList = usePresetList('chat_completion');
  const quickSwitch = useQuickSwitchConnection();
  const [open, setOpen] = useState(false);
  const containerRef = useRef<HTMLDivElement>(null);
  const pillRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!open) return;
    function onPointerDown(event: PointerEvent) {
      if (containerRef.current && !containerRef.current.contains(event.target as Node)) {
        setOpen(false);
      }
    }
    function onKeyDown(event: KeyboardEvent) {
      if (event.key !== 'Escape') return;
      setOpen(false);
      pillRef.current?.focus();
    }
    document.addEventListener('pointerdown', onPointerDown);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [open]);

  const modelLabel = model || '未配置模型';
  const presetLabel = preset || '默认预设';
  const label = `${modelLabel} · ${presetLabel}`;

  function handleSwitch(request: QuickSwitchRequest, close = true) {
    if (quickSwitch.isPending) return;
    if (close) setOpen(false);
    quickSwitch.mutate(request);
  }

  return (
    <div ref={containerRef} className="relative shrink-0">
      <button
        ref={pillRef}
        type="button"
        aria-label={`模型与预设：${label}`}
        aria-haspopup="dialog"
        aria-expanded={open}
        title={`模型与预设：${label}（点击快速切换）`}
        onClick={() => setOpen((value) => !value)}
        className="glass inline-flex max-w-[44vw] shrink-0 items-center gap-1.5 whitespace-nowrap rounded-full border border-line px-2.5 py-1 text-[0.6875rem] font-medium text-fg-muted transition-colors hover:text-fg sm:max-w-[16rem]"
      >
        <Cpu size={12} aria-hidden="true" className="shrink-0" />
        <span className="truncate text-fg">{modelLabel}</span>
        <span aria-hidden="true" className="text-fg-faint">
          ·
        </span>
        <span className="truncate">{presetLabel}</span>
      </button>
      {open ? (
        <QuickSwitchPopover
          overview={overviewQuery.data ?? null}
          overviewError={overviewQuery.isError}
          presets={presetList.data ?? []}
          model={model}
          preset={preset}
          switching={quickSwitch.isPending}
          onSwitch={handleSwitch}
          onClose={() => setOpen(false)}
        />
      ) : null}
    </div>
  );
}
