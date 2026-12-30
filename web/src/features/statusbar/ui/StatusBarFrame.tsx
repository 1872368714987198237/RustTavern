import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Check, Code, Copy, Eye, RotateCw } from 'lucide-react';
import { cn } from '@/shared/lib/cn';
import { toast, usePrefsStore } from '@/shared/model/uiStore';
import { IconButton } from '@/shared/ui';
import { disposeIframeListeners, eventEmitAndWait } from '../lib/eventBus';
import { iframe_events } from '../lib/eventTables';
import { disposeIframeState } from '../lib/iframeApi';
import { createStatusBarIframeName } from '../lib/iframeNames';
import {
  buildSrcdoc,
  STATUS_BAR_RELOAD_MESSAGE,
  STATUS_BAR_RESIZE_MESSAGE,
} from '../lib/prelude';

let frameCounter = 0;

export interface StatusBarFrameProps {
  /** HTML source of the statusbar code block. */
  source: string;
  /** Stable iframe identity; derived from `messageId` when omitted. */
  iframeName?: string;
  messageId?: number | null;
  scriptId?: string | null;
  title?: string;
  className?: string;
  defaultView?: 'preview' | 'source';
  minHeight?: number;
  maxHeight?: number;
}

function copyWithTextarea(text: string): boolean {
  if (typeof document === 'undefined') return false;
  const area = document.createElement('textarea');
  area.value = text;
  area.setAttribute('readonly', '');
  area.style.position = 'fixed';
  area.style.opacity = '0';
  document.body.appendChild(area);
  area.select();
  let copied = false;
  try {
    copied = document.execCommand('copy');
  } catch {
    copied = false;
  }
  area.remove();
  return copied;
}

function readMessageData(event: MessageEvent): Record<string, unknown> | null {
  const data: unknown = event.data;
  return data && typeof data === 'object' ? (data as Record<string, unknown>) : null;
}

export function StatusBarFrame({
  source,
  iframeName,
  messageId = null,
  scriptId = null,
  title = '状态栏',
  className,
  defaultView = 'preview',
  minHeight = 140,
  maxHeight = 4000,
}: StatusBarFrameProps) {
  const allowScripts = usePrefsStore((state) => state.allowStatusBarScripts);
  const [instanceId] = useState(() => {
    frameCounter += 1;
    return frameCounter;
  });
  const frameName = iframeName ?? createStatusBarIframeName(messageId, instanceId);
  const [view, setView] = useState<'preview' | 'source'>(defaultView);
  const [reloadToken, setReloadToken] = useState(0);
  const [height, setHeight] = useState(minHeight);
  const [copied, setCopied] = useState(false);
  const iframeRef = useRef<HTMLIFrameElement>(null);
  const copyTimer = useRef<number | undefined>(undefined);

  const effectiveView = allowScripts ? view : 'source';
  const srcdoc = useMemo(
    () => buildSrcdoc(source, { iframeName: frameName, messageId, scriptId }),
    [source, frameName, messageId, scriptId],
  );

  useEffect(() => {
    if (!allowScripts || effectiveView !== 'preview') return;
    eventEmitAndWait(iframe_events.MESSAGE_IFRAME_RENDER_STARTED, frameName);
    return () => {
      disposeIframeListeners(frameName);
      disposeIframeState(frameName);
      eventEmitAndWait(iframe_events.MESSAGE_IFRAME_RENDER_ENDED, frameName);
    };
  }, [allowScripts, effectiveView, frameName, reloadToken]);

  useEffect(() => {
    if (!allowScripts || effectiveView !== 'preview') return;
    function handleMessage(event: MessageEvent): void {
      if (event.source !== iframeRef.current?.contentWindow) return;
      const data = readMessageData(event);
      if (!data || data.iframeName !== frameName) return;
      if (data.type === STATUS_BAR_RESIZE_MESSAGE && typeof data.height === 'number' && Number.isFinite(data.height)) {
        setHeight(Math.min(maxHeight, Math.max(minHeight, Math.ceil(data.height))));
      } else if (data.type === STATUS_BAR_RELOAD_MESSAGE) {
        setReloadToken((token) => token + 1);
      }
    }
    window.addEventListener('message', handleMessage);
    return () => window.removeEventListener('message', handleMessage);
  }, [allowScripts, effectiveView, frameName, minHeight, maxHeight]);

  useEffect(
    () => () => {
      disposeIframeListeners(frameName);
      disposeIframeState(frameName);
      window.clearTimeout(copyTimer.current);
    },
    [frameName],
  );

  const handleReload = useCallback(() => {
    disposeIframeState(frameName);
    setHeight(minHeight);
    setReloadToken((token) => token + 1);
  }, [frameName, minHeight]);

  const handleCopy = useCallback(() => {
    const markCopied = (): void => {
      setCopied(true);
      window.clearTimeout(copyTimer.current);
      copyTimer.current = window.setTimeout(() => setCopied(false), 1600);
    };
    const clipboard = typeof navigator !== 'undefined' ? navigator.clipboard : undefined;
    if (clipboard?.writeText) {
      void clipboard.writeText(source).then(markCopied, () => {
        if (copyWithTextarea(source)) markCopied();
        else toast.warning('复制失败', { description: '请切换到源码视图手动选择复制' });
      });
    } else if (copyWithTextarea(source)) {
      markCopied();
    } else {
      toast.warning('复制失败', { description: '请切换到源码视图手动选择复制' });
    }
  }, [source]);

  const previewActive = effectiveView === 'preview';
  const segmentedBase = 'inline-flex h-7 items-center gap-1 rounded-full px-2.5 text-xs transition-colors disabled:opacity-40';
  return (
    <section
      className={cn('overflow-hidden rounded-2xl border border-line bg-card/70', className)}
      data-statusbar-frame={frameName}
    >
      <header className="flex items-center justify-between gap-2 border-b border-line bg-surface px-3 py-2">
        <div className="flex min-w-0 items-center gap-2 text-xs text-fg-muted">
          <span className="truncate font-medium text-fg">{title}</span>
          <span className="hidden shrink-0 text-fg-faint sm:inline">{previewActive ? '交互预览' : 'HTML 源码'}</span>
        </div>
        <div className="flex shrink-0 items-center gap-1">
          <div role="group" aria-label="状态栏显示方式" className="flex items-center gap-0.5 rounded-full bg-surface p-0.5">
            <button
              type="button"
              className={cn(segmentedBase, previewActive ? 'bg-accent text-white' : 'text-fg-muted hover:text-fg')}
              aria-pressed={previewActive}
              disabled={!allowScripts}
              onClick={() => setView('preview')}
            >
              <Eye className="size-3.5" aria-hidden="true" />
              预览
            </button>
            <button
              type="button"
              className={cn(segmentedBase, !previewActive ? 'bg-surface-active text-fg' : 'text-fg-muted hover:text-fg')}
              aria-pressed={!previewActive}
              onClick={() => setView('source')}
            >
              <Code className="size-3.5" aria-hidden="true" />
              源码
            </button>
          </div>
          <IconButton label="复制源码" size="sm" tone="ghost" onClick={handleCopy}>
            {copied ? <Check className="size-4 text-success" aria-hidden="true" /> : <Copy className="size-4" aria-hidden="true" />}
          </IconButton>
          <IconButton
            label="重新加载"
            size="sm"
            tone="ghost"
            onClick={handleReload}
            disabled={!allowScripts || !previewActive}
          >
            <RotateCw className="size-4" aria-hidden="true" />
          </IconButton>
        </div>
      </header>
      {!allowScripts ? (
        <p role="status" className="border-b border-line bg-warning-soft px-3 py-2 text-xs text-warning">
          状态栏脚本已在设置中关闭，当前只显示源码。可在「设置 → 允许状态栏脚本」中重新开启。
        </p>
      ) : null}
      {previewActive ? (
        <iframe
          key={`${frameName}-${reloadToken}`}
          ref={iframeRef}
          title={title}
          srcDoc={srcdoc}
          className="block w-full border-0 bg-transparent"
          style={{ height: `${height}px` }}
        />
      ) : (
        <pre className="max-h-[70vh] overflow-auto bg-canvas/60 p-3 font-mono text-xs leading-relaxed text-fg-muted">
          <code>{source}</code>
        </pre>
      )}
    </section>
  );
}
