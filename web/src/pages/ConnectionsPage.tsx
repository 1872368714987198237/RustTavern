import { Plus } from 'lucide-react';
import { PageFrame } from './PageFrame';
import { Button } from '@/shared/ui/Button';
import { GlassCard } from '@/shared/ui/GlassCard';
import { ListRow } from '@/shared/ui/ListRow';
import { Pill } from '@/shared/ui/Pill';
import { DEMO_CONNECTIONS, demoNotice } from './demoData';
import type { PageProps } from '@/app/router';

function ProviderBadge({ name, color }: { name: string; color: string }) {
  return (
    <span
      aria-hidden="true"
      className="grid size-10 shrink-0 place-items-center rounded-xl text-sm font-semibold text-white"
      style={{ background: color }}
    >
      {Array.from(name)[0]}
    </span>
  );
}

/** Page slot: Tavo-style connection cards — provider badge, name, model, status pill. */
export default function ConnectionsPage(_props: PageProps) {
  return (
    <PageFrame
      title="API 连接"
      description="模型服务商、连接与状态"
      actions={
        <Button size="sm" onClick={() => demoNotice('添加连接')}>
          <Plus size={16} aria-hidden="true" />
          添加连接
        </Button>
      }
    >
      <GlassCard className="divide-y divide-line overflow-hidden">
        {DEMO_CONNECTIONS.map((connection) => (
          <ListRow
            key={connection.id}
            leading={<ProviderBadge name={connection.name} color={connection.color} />}
            title={connection.name}
            description={connection.model}
            trailing={
              connection.status === 'ready' ? (
                <Pill tone="success" dot>
                  已连接
                </Pill>
              ) : (
                <Pill tone="warning" dot>
                  待检查
                </Pill>
              )
            }
          />
        ))}
      </GlassCard>
    </PageFrame>
  );
}
