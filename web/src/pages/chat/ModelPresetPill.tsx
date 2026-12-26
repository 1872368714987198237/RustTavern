import { Cpu } from 'lucide-react';
import { useChatShellSettings } from './useChatShellSettings';

/** Top-bar pill: active Custom model and chat-completion preset; links to Connections. */
export function ModelPresetPill() {
  const { model, preset } = useChatShellSettings();
  const modelLabel = model || '未配置模型';
  const presetLabel = preset || '默认预设';
  const label = `${modelLabel} · ${presetLabel}`;
  return (
    <a
      href="#/connections"
      aria-label={`模型与预设：${label}`}
      title={`模型与预设：${label}（点击打开 API 连接）`}
      className="glass inline-flex max-w-[44vw] items-center gap-1.5 rounded-full border border-line px-2.5 py-1 text-[0.6875rem] font-medium text-fg-muted transition-colors hover:text-fg sm:max-w-[16rem]"
    >
      <Cpu size={12} aria-hidden="true" className="shrink-0" />
      <span className="truncate text-fg">{modelLabel}</span>
      <span aria-hidden="true" className="text-fg-faint">
        ·
      </span>
      <span className="truncate">{presetLabel}</span>
    </a>
  );
}
