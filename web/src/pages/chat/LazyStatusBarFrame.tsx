import { Suspense, lazy, type ComponentType } from 'react';
import type { HtmlBlockRenderProps } from '@/features/chat';
import type { StatusBarFrameProps } from '@/features/statusbar';
import { createStatusBarIframeName } from '@/features/statusbar/lib/iframeNames';

let hostGlobalsInstalled = false;

const StatusBarFrameLoader = lazy(async () => {
  // Dynamic import is required so the heavy statusbar runtime stays out of the initial chunk.
  const mod = await import('@/features/statusbar');
  if (!hostGlobalsInstalled) {
    hostGlobalsInstalled = true;
    mod.installHostGlobals();
  }
  const Frame: ComponentType<StatusBarFrameProps> = mod.StatusBarFrame;
  return { default: Frame };
});

function FrameFallback() {
  return (
    <div
      className="my-2 h-24 animate-pulse rounded-2xl border border-line bg-card/70"
      aria-label="正在加载状态栏"
    />
  );
}

/**
 * Defers the whole statusbar runtime chunk (Tavern-Helper host globals plus
 * `lodash-es` / `zod` / `yaml` / `showdown` / `ejs`) until a message actually
 * contains an HTML status-bar block. Host globals install before the iframe
 * mounts, so scripts see `window.parent.TavernHelper` immediately.
 */
export function LazyStatusBarFrame({ html, messageId, blockIndex }: HtmlBlockRenderProps) {
  return (
    <Suspense fallback={<FrameFallback />}>
      <StatusBarFrameLoader
        source={html}
        messageId={messageId}
        iframeName={createStatusBarIframeName(messageId, blockIndex)}
      />
    </Suspense>
  );
}
