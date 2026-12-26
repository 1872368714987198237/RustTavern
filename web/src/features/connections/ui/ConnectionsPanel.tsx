import { useMemo, useState } from 'react';
import { AlertTriangle, Plus, RefreshCw } from 'lucide-react';
import type { ConnectionProfile, ConnectionProfileUpsertRequest, SecretCreateRequest } from '@/generated';
import { Button, GlassCard, Spinner } from '@/shared/ui';
import { toast } from '@/shared/model/uiStore';
import { errorMessage, parseCalibrations } from '../types';
import { snapshotFromActive } from '../lib/profileModel';
import {
  useActivateConnectionProfile,
  useConnectionCalibrationSettings,
  useConnectionsOverview,
  useCreateSecret,
  useDeleteConnectionProfile,
  useDeleteSecret,
  useSaveConnectionProfile,
} from '../model/useConnectionsQueries';
import { CalibrationCard } from './CalibrationCard';
import { ConnectionEditDrawer } from './ConnectionEditDrawer';
import { ProfileCard } from './ProfileCard';
import { SecretManagerCard } from './SecretManagerCard';

/** API connections page panel: multi-provider profiles, secret vault, calibration. */
export function ConnectionsPanel() {
  const overviewQuery = useConnectionsOverview();
  const calibrationSettings = useConnectionCalibrationSettings();
  const saveProfile = useSaveConnectionProfile();
  const activateProfile = useActivateConnectionProfile();
  const deleteProfile = useDeleteConnectionProfile();
  const createSecret = useCreateSecret();
  const deleteSecret = useDeleteSecret();

  const [drawerOpen, setDrawerOpen] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);

  const overview = overviewQuery.data;
  const profiles = overview?.profiles ?? [];
  const secrets = overview?.secrets ?? [];
  const editingProfile = editingId ? (profiles.find((profile) => profile.id === editingId) ?? null) : null;

  const snapshot = useMemo(
    () => (overview ? snapshotFromActive(overview.active) : null),
    [overview],
  );
  const calibrations = useMemo(
    () =>
      snapshot
        ? parseCalibrations(calibrationSettings.data?.sillytavern, snapshot)
        : [],
    [calibrationSettings.data, snapshot],
  );

  const profileBusy = saveProfile.isPending || activateProfile.isPending || deleteProfile.isPending;
  const secretBusy = createSecret.isPending || deleteSecret.isPending;

  function openCreate() {
    setEditingId(null);
    setDrawerOpen(true);
  }

  function openEdit(profile: ConnectionProfile) {
    setEditingId(profile.id);
    setDrawerOpen(true);
  }

  async function handleSave(request: ConnectionProfileUpsertRequest, activate: boolean) {
    try {
      await saveProfile.mutateAsync({ id: editingId, request });
      setDrawerOpen(false);
      toast.success(activate ? '连接档案已保存并启用' : '连接档案已保存');
    } catch (cause) {
      toast.error('保存连接档案失败', { description: errorMessage(cause) });
    }
  }

  async function handleActivate(profile: ConnectionProfile) {
    try {
      await activateProfile.mutateAsync(profile.id);
      toast.success('已启用连接档案', { description: profile.name });
    } catch (cause) {
      toast.error('启用连接档案失败', { description: errorMessage(cause) });
    }
  }

  async function handleDelete(profile: ConnectionProfile) {
    try {
      await deleteProfile.mutateAsync(profile.id);
      toast.success('已删除连接档案', { description: profile.name });
    } catch (cause) {
      toast.error('删除连接档案失败', { description: errorMessage(cause) });
    }
  }

  async function handleCreateSecret(request: SecretCreateRequest): Promise<boolean> {
    try {
      await createSecret.mutateAsync(request);
      toast.success('已保存 API 密钥');
      return true;
    } catch (cause) {
      toast.error('保存 API 密钥失败', { description: errorMessage(cause) });
      return false;
    }
  }

  async function handleDeleteSecret(id: string) {
    try {
      await deleteSecret.mutateAsync(id);
      toast.success('已删除 API 密钥');
    } catch (cause) {
      toast.error('删除 API 密钥失败', { description: errorMessage(cause) });
    }
  }

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 className="text-sm font-semibold text-fg">连接档案</h2>
          <p className="mt-0.5 text-xs text-fg-muted">
            管理多个服务商连接档案；API 密钥只保存在后端 secrets，不会发送到浏览器。
          </p>
        </div>
        <div className="flex items-center gap-1.5">
          <Button variant="ghost" size="sm" onClick={() => void overviewQuery.refetch()}>
            <RefreshCw size={14} aria-hidden="true" />
            刷新
          </Button>
          <Button size="sm" onClick={openCreate}>
            <Plus size={14} aria-hidden="true" />+ 新建连接档案
          </Button>
        </div>
      </div>

      {overviewQuery.isPending ? (
        <GlassCard className="flex items-center gap-2 p-4 text-sm text-fg-muted">
          <Spinner />
          正在读取连接档案…
        </GlassCard>
      ) : overviewQuery.isError ? (
        <GlassCard className="flex flex-wrap items-center justify-between gap-3 p-4">
          <p role="alert" className="text-sm text-danger">
            读取连接档案失败：{errorMessage(overviewQuery.error)}
          </p>
          <Button size="sm" variant="secondary" onClick={() => void overviewQuery.refetch()}>
            重试
          </Button>
        </GlassCard>
      ) : overview && snapshot ? (
        <>
          {overview.active.source !== 'custom' ? (
            <GlassCard className="flex items-start gap-2 border-warning/30 bg-warning-soft p-3 text-xs text-warning">
              <AlertTriangle size={16} className="mt-0.5 shrink-0" aria-hidden="true" />
              <p>
                当前 API 源为 <code className="font-mono">{overview.active.source || '未设置'}</code>；
                启用任意连接档案后会切换为 <code className="font-mono">custom</code>。
              </p>
            </GlassCard>
          ) : null}

          {profiles.length === 0 ? (
            <GlassCard className="p-4 text-sm text-fg-muted">
              <p>还没有连接档案。点击“+ 新建连接档案”添加第一个服务商连接。</p>
            </GlassCard>
          ) : (
            <ul className="grid gap-3 xl:grid-cols-2" aria-label="连接档案列表">
              {profiles.map((profile) => (
                <li key={profile.id}>
                  <ProfileCard
                    profile={profile}
                    active={profile.id === overview.active_profile_id}
                    secret={secrets.find((secret) => secret.id === profile.secret_id) ?? null}
                    busy={profileBusy}
                    onActivate={(next) => void handleActivate(next)}
                    onEdit={openEdit}
                    onDelete={(next) => void handleDelete(next)}
                  />
                </li>
              ))}
            </ul>
          )}

          <CalibrationCard entries={calibrations} snapshot={snapshot} />

          <SecretManagerCard
            secrets={secrets}
            pending={secretBusy}
            onCreate={handleCreateSecret}
            onDelete={handleDeleteSecret}
          />

          <ConnectionEditDrawer
            open={drawerOpen}
            profile={editingProfile}
            secrets={secrets}
            saving={saveProfile.isPending}
            onClose={() => {
              if (!saveProfile.isPending) setDrawerOpen(false);
            }}
            onSave={(request, activate) => void handleSave(request, activate)}
          />
        </>
      ) : null}
    </div>
  );
}

export default ConnectionsPanel;
