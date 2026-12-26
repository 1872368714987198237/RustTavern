import { useEffect, useState } from 'react';
import { ExternalLink, RefreshCw, Server } from 'lucide-react';
import { Button, GlassCard, ListRow, Pill } from '@/shared/ui';
import { getHealth } from '../api';

export function ServiceStatusSection() {
  const [health, setHealth] = useState<'checking' | 'online' | 'offline'>('checking');
  const [healthKey, setHealthKey] = useState(0);

  useEffect(() => {
    const controller = new AbortController();
    setHealth('checking');
    getHealth(controller.signal)
      .then((ok) => {
        if (!controller.signal.aborted) setHealth(ok ? 'online' : 'offline');
      })
      .catch(() => {
        if (!controller.signal.aborted) setHealth('offline');
      });
    return () => controller.abort();
  }, [healthKey]);

  return (
    <section aria-labelledby="settings-about-heading" className="space-y-2">
      <h2 id="settings-about-heading" className="text-sm font-semibold text-fg">
        服务与兼容
      </h2>
      <GlassCard className="divide-y divide-line overflow-hidden">
        <ListRow
          leading={
            <span className="grid size-9 shrink-0 place-items-center rounded-xl bg-white/6 text-fg-muted">
              <Server size={18} aria-hidden="true" />
            </span>
          }
          title="后端服务"
          description={<span className="font-mono">GET /api/v1/health</span>}
          trailing={
            <div className="flex shrink-0 items-center gap-2">
              {health === 'checking' ? (
                <Pill tone="neutral" size="sm">
                  检查中…
                </Pill>
              ) : health === 'online' ? (
                <Pill tone="success" size="sm" dot>
                  服务在线
                </Pill>
              ) : (
                <Pill tone="danger" size="sm" dot>
                  无法连接后端
                </Pill>
              )}
              <Button variant="ghost" size="sm" onClick={() => setHealthKey((value) => value + 1)}>
                <RefreshCw size={14} aria-hidden="true" />
                刷新
              </Button>
            </div>
          }
        />
        <ListRow
          href="/legacy"
          leading={
            <span className="grid size-9 shrink-0 place-items-center rounded-xl bg-white/6 text-fg-muted">
              <ExternalLink size={18} aria-hidden="true" />
            </span>
          }
          title="旧版界面"
          description="过渡期保留的旧前端；尚未迁移的旧设置可在这里修改。"
          trailing={<ExternalLink size={16} aria-hidden="true" className="shrink-0 text-fg-faint" />}
        />
      </GlassCard>
    </section>
  );
}
