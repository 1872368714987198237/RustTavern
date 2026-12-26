import { useMemo, useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { DatabaseBackup, RefreshCw, ShieldCheck } from 'lucide-react';
import { toast } from '@/shared/model/uiStore';
import { Button, Drawer, Spinner } from '@/shared/ui';
import { errorMessage } from '../api';
import {
  backupKeys,
  createBackup,
  listBackups,
  restoreBackup,
  type BackupItem,
} from '../backupsApi';
import { BackupRow } from './BackupRow';

function belongsToChat(item: BackupItem, character: string, fileName: string): boolean {
  if (item.scope !== 'chat' || item.character !== character) return false;
  if (item.chat_file) return item.chat_file === fileName;
  return item.target === `${character}/${fileName}`;
}

export interface BackupsDrawerProps {
  open: boolean;
  onClose: () => void;
  character: string | null;
  fileName: string | null;
}

/** Cold backup snapshots for the active chat with preview and one-click rollback. */
export function BackupsDrawer({ open, onClose, character, fileName }: BackupsDrawerProps) {
  const queryClient = useQueryClient();
  const [expandedId, setExpandedId] = useState<string | null>(null);
  const canQuery = Boolean(open && character && fileName);
  const listQuery = useQuery({
    queryKey: backupKeys.list(character, fileName),
    queryFn: ({ signal }) => listBackups({ scope: 'chat' }, signal),
    enabled: canQuery,
    staleTime: 15_000,
  });

  const backups = useMemo(() => {
    if (!character || !fileName) return [];
    const items = (listQuery.data?.backups ?? []).filter((item) =>
      belongsToChat(item, character, fileName),
    );
    return [...items].sort((left, right) => {
      const delta = Date.parse(right.created_at) - Date.parse(left.created_at);
      return Number.isFinite(delta) && delta !== 0 ? delta : right.id.localeCompare(left.id);
    });
  }, [character, fileName, listQuery.data]);

  const createMutation = useMutation({
    mutationFn: () => {
      if (!character || !fileName) throw new Error('尚未选择聊天');
      return createBackup({
        scope: 'chat',
        character,
        chat_file: fileName,
        target: `${character}/${fileName}`,
        reason: 'manual',
      });
    },
    onSuccess: (item) => {
      toast.success('已创建冷备份', { description: item.id });
      void queryClient.invalidateQueries({ queryKey: backupKeys.all });
    },
    onError: (error) => toast.error('创建备份失败', { description: errorMessage(error) }),
  });

  const restoreMutation = useMutation({
    mutationFn: (backupId: string) => restoreBackup({ backup_id: backupId, safety_backup: true }),
    onSuccess: (result) => {
      toast.success('已回滚到所选版本', {
        description: result.safety_backup_id
          ? `回滚前的聊天已自动保存为安全备份：${result.safety_backup_id}`
          : '回滚前的聊天已自动保存为安全备份',
      });
      setExpandedId(null);
      void queryClient.invalidateQueries({ queryKey: ['chat'] });
      void queryClient.invalidateQueries({ queryKey: backupKeys.all });
    },
    onError: (error) => toast.error('回滚失败', { description: errorMessage(error) }),
  });

  const busy = createMutation.isPending || restoreMutation.isPending;

  return (
    <Drawer
      open={open}
      onClose={onClose}
      title="冷备份"
      description={character && fileName ? `${character} · ${fileName}` : '选择聊天后查看备份'}
      variant="side"
      footer={
        <div className="flex items-center gap-2">
          <Button
            variant="secondary"
            size="sm"
            onClick={() => void listQuery.refetch()}
            disabled={!canQuery || busy}
          >
            <RefreshCw size={14} aria-hidden="true" />
            刷新
          </Button>
          <Button
            size="sm"
            className="flex-1"
            pending={createMutation.isPending}
            disabled={!character || !fileName || busy}
            onClick={() => createMutation.mutate()}
          >
            <DatabaseBackup size={15} aria-hidden="true" />
            立即备份
          </Button>
        </div>
      }
    >
      <div className="flex flex-col gap-3 py-2">
        <p className="flex items-start gap-2 rounded-2xl border border-warning/25 bg-warning-soft px-3 py-2 text-xs text-fg">
          <ShieldCheck size={15} aria-hidden="true" className="mt-0.5 shrink-0 text-warning" />
          <span>回滚前会自动把当前聊天保存为安全备份，不会丢失现有内容。</span>
        </p>

        {!character || !fileName ? (
          <p className="px-2 py-6 text-center text-sm text-fg-muted">请先选择一个聊天。</p>
        ) : listQuery.isPending ? (
          <div className="flex items-center justify-center gap-2 py-8 text-sm text-fg-muted">
            <Spinner />
            正在读取冷备份…
          </div>
        ) : listQuery.isError ? (
          <div className="flex flex-col items-center gap-2 py-6 text-sm">
            <p role="alert" className="text-danger">
              读取冷备份失败：{errorMessage(listQuery.error)}
            </p>
            <Button size="sm" variant="secondary" onClick={() => void listQuery.refetch()}>
              重试
            </Button>
          </div>
        ) : backups.length === 0 ? (
          <p className="px-2 py-8 text-center text-sm text-fg-muted">还没有此聊天的冷备份。</p>
        ) : (
          <ul className="flex flex-col gap-2">
            {backups.map((item) => (
              <BackupRow
                key={item.id}
                item={item}
                expanded={expandedId === item.id}
                restoring={restoreMutation.isPending && restoreMutation.variables === item.id}
                disabled={busy}
                onTogglePreview={() => setExpandedId(expandedId === item.id ? null : item.id)}
                onRestore={() => restoreMutation.mutate(item.id)}
              />
            ))}
          </ul>
        )}
      </div>
    </Drawer>
  );
}
