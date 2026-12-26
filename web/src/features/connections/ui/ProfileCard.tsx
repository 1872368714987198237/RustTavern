import { KeyRound } from 'lucide-react';
import type { ConnectionProfile, SecretSummary } from '@/generated';
import { Button, GlassCard, Pill } from '@/shared/ui';
import { cn } from '@/shared/lib/cn';
import { endpointPreview, FORMAT_META, parseApiFormat } from '../types';

export interface ProfileCardProps {
  profile: ConnectionProfile;
  active: boolean;
  secret: SecretSummary | null;
  busy: boolean;
  onActivate: (profile: ConnectionProfile) => void;
  onEdit: (profile: ConnectionProfile) => void;
  onDelete: (profile: ConnectionProfile) => void;
}

function keyLabel(profile: ConnectionProfile, secret: SecretSummary | null): string {
  if (secret) return `${secret.label} · ${secret.masked_value}`;
  if (profile.secret_id) return '已绑定密钥（详情不可用）';
  return '未绑定密钥';
}

/** Tavo-style card for one multi-provider connection profile. */
export function ProfileCard({
  profile,
  active,
  secret,
  busy,
  onActivate,
  onEdit,
  onDelete,
}: ProfileCardProps) {
  const format = parseApiFormat(profile.format);
  const meta = FORMAT_META[format];
  const endpoint = endpointPreview(profile.url.trim() || profile.reverse_proxy?.trim() || '', format);
  const key = keyLabel(profile, secret);

  return (
    <GlassCard
      className={cn('space-y-3 p-4', active && 'border-accent/60 bg-accent-soft/30')}
      aria-label={`连接档案 ${profile.name}`}
    >
      <div className="flex items-start gap-3">
        <span
          aria-hidden="true"
          className="grid size-10 shrink-0 place-items-center rounded-xl text-xs font-semibold text-white"
          style={{ backgroundColor: meta.accent }}
        >
          {meta.short}
        </span>
        <div className="min-w-0 flex-1 space-y-1">
          <div className="flex flex-wrap items-center gap-2">
            <h3 className="truncate text-sm font-semibold text-fg">{profile.name}</h3>
            <Pill tone="neutral" size="xs">
              {meta.label}
            </Pill>
            {active ? (
              <Pill tone="accent" size="xs" dot>
                当前使用
              </Pill>
            ) : null}
          </div>
          <p className="truncate font-mono text-xs text-fg-muted">{endpoint}</p>
          <p className="truncate text-xs text-fg-muted">模型：{profile.model || '未指定模型'}</p>
          <p className="flex items-center gap-1 truncate text-xs text-fg-muted">
            <KeyRound size={12} aria-hidden="true" className="shrink-0 text-fg-faint" />
            <span className="truncate">{key}</span>
          </p>
        </div>
      </div>
      <div className="flex flex-wrap items-center justify-end gap-1.5">
        <Button
          size="sm"
          variant={active ? 'ghost' : 'secondary'}
          disabled={active || busy}
          aria-label={`启用连接档案 ${profile.name}`}
          onClick={() => onActivate(profile)}
        >
          启用
        </Button>
        <Button
          size="sm"
          variant="secondary"
          disabled={busy}
          aria-label={`编辑连接档案 ${profile.name}`}
          onClick={() => onEdit(profile)}
        >
          编辑
        </Button>
        <Button
          size="sm"
          variant="danger"
          disabled={busy}
          aria-label={`删除连接档案 ${profile.name}`}
          onClick={() => onDelete(profile)}
        >
          删除
        </Button>
      </div>
    </GlassCard>
  );
}
