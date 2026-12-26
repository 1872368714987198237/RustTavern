import { useState } from 'react';
import { FileUp } from 'lucide-react';
import { Button, GlassCard } from '@/shared/ui';
import { CherryImportModal } from './CherryImportModal';

/** Settings entry point for Cherry Studio chat migration. */
export function CherryImportSection() {
  const [open, setOpen] = useState(false);
  return (
    <section aria-labelledby="settings-import-heading" className="space-y-2">
      <h2 id="settings-import-heading" className="text-sm font-semibold text-fg">
        数据导入
      </h2>
      <GlassCard className="flex flex-wrap items-center justify-between gap-3 p-4">
        <div className="min-w-0">
          <p className="text-sm font-medium text-fg">从 Cherry Studio 迁移</p>
          <p className="mt-0.5 text-xs text-fg-muted">导入备份中的助手与话题聊天记录，先预览再确认。</p>
        </div>
        <Button size="sm" variant="secondary" onClick={() => setOpen(true)}>
          <FileUp size={15} aria-hidden="true" />
          导入 Cherry Studio 聊天记录
        </Button>
      </GlassCard>
      {open ? <CherryImportModal open onClose={() => setOpen(false)} /> : null}
    </section>
  );
}
