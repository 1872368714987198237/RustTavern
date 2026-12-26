import { ChevronRight } from 'lucide-react';
import { PageFrame } from './PageFrame';
import { GlassCard } from '@/shared/ui/GlassCard';
import { ListRow } from '@/shared/ui/ListRow';
import { ToggleRow } from '@/shared/ui/ToggleRow';
import { PREFS_STORAGE_KEY, usePrefsStore } from '@/shared/model/uiStore';
import type { PageProps } from '@/app/router';

/** Page slot: settings rows. The statusbar-script switch is the first real one. */
export default function SettingsPage(_props: PageProps) {
  const allowStatusBarScripts = usePrefsStore((state) => state.allowStatusBarScripts);
  const setAllowStatusBarScripts = usePrefsStore((state) => state.setAllowStatusBarScripts);
  return (
    <PageFrame title="设置" description="偏好会保存在这台设备的浏览器里">
      <GlassCard className="divide-y divide-line overflow-hidden">
        <ToggleRow
          checked={allowStatusBarScripts}
          onCheckedChange={setAllowStatusBarScripts}
          title="允许状态栏脚本"
          description="完整运行 HTML 代码块里的脚本，兼容酒馆助手 API。密钥只在后端，浏览器拿不到。"
        />
        <ListRow
          href="#/connections"
          title="API 连接"
          description="模型服务商、连接与状态"
          trailing={<ChevronRight size={18} aria-hidden="true" className="shrink-0 text-fg-faint" />}
        />
      </GlassCard>
      <p className="mt-4 px-1 text-xs text-fg-faint">存储键：<code className="font-mono">{PREFS_STORAGE_KEY}</code></p>
    </PageFrame>
  );
}
