import { useId, useState } from 'react';
import { BookOpen, FlaskConical, Plus, Trash2 } from 'lucide-react';
import { useMediaQuery } from '@/shared/lib/useMediaQuery';
import { toast } from '@/shared/model/uiStore';
import { Button, Spinner } from '@/shared/ui/Button';
import { EmptyState } from '@/shared/ui/EmptyState';
import { GlassCard } from '@/shared/ui/GlassCard';
import { IconButton } from '@/shared/ui/IconButton';
import { ListRow } from '@/shared/ui/ListRow';
import { MasterDetailLayout } from '@/shared/ui/MasterDetailLayout';
import { Modal } from '@/shared/ui/Modal';
import { useDeleteWorldInfo, useWorldInfoList } from '../model/useWorldInfoQueries';
import { WorldInfoActivateModal } from './WorldInfoActivateModal';
import { WorldInfoEditorDrawer } from './WorldInfoEditorDrawer';

interface EditorTarget {
  name: string;
  isNew: boolean;
}

const FIELD =
  'w-full rounded-xl border border-line bg-input px-3 py-2 text-sm text-fg placeholder:text-fg-faint outline-none transition-colors focus:border-accent/60';

export function WorldInfoPanel() {
  const createInputId = useId();
  const booksQuery = useWorldInfoList();
  const deleteMutation = useDeleteWorldInfo();
  const isDesktop = useMediaQuery('(min-width: 1024px)');

  const [editor, setEditor] = useState<EditorTarget | null>(null);
  const [activateOpen, setActivateOpen] = useState(false);
  const [createOpen, setCreateOpen] = useState(false);
  const [newName, setNewName] = useState('');
  const [createError, setCreateError] = useState('');
  const [deleteTarget, setDeleteTarget] = useState<string | null>(null);

  const books = booksQuery.data ?? [];
  const loadError = booksQuery.error instanceof Error ? booksQuery.error.message : '请求失败';

  const openCreate = () => {
    setNewName('');
    setCreateError('');
    setCreateOpen(true);
  };

  const closeCreate = () => {
    setCreateOpen(false);
    setCreateError('');
  };

  const handleCreate = () => {
    const name = newName.trim();
    if (name === '') {
      setCreateError('请输入世界书名称');
      return;
    }
    if (books.some((book) => book.name === name)) {
      setCreateError('已存在同名世界书');
      return;
    }
    setCreateOpen(false);
    setNewName('');
    setCreateError('');
    setEditor({ name, isNew: true });
  };

  const handleDelete = async () => {
    if (deleteTarget === null) return;
    const target = deleteTarget;
    try {
      await deleteMutation.mutateAsync(target);
      toast.success('世界书已删除', { description: target });
      setDeleteTarget(null);
    } catch (error) {
      toast.error('删除世界书失败', { description: error instanceof Error ? error.message : '请求失败' });
    }
  };

  return (
    <section aria-label="世界书">
      <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
        <div className="min-w-0">
          <h2 className="text-sm font-semibold text-fg">世界书</h2>
          <p className="text-xs text-fg-muted">
            {booksQuery.data ? `共 ${books.length} 本 · 关键词触发设定` : '正在加载世界书…'}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button variant="secondary" size="sm" onClick={() => setActivateOpen(true)}>
            <FlaskConical size={15} aria-hidden="true" />
            激活测试 (Dry Run)
          </Button>
          <Button size="sm" onClick={openCreate}>
            <Plus size={15} aria-hidden="true" />
            新建世界书
          </Button>
        </div>
      </div>

      {booksQuery.isPending ? (
        <GlassCard className="grid place-items-center py-14">
          <Spinner className="size-6 text-fg-muted" />
        </GlassCard>
      ) : booksQuery.isError ? (
        <GlassCard className="flex flex-col items-center gap-3 px-6 py-12 text-center" role="alert">
          <p className="text-sm text-danger">加载世界书失败：{loadError}</p>
          <Button size="sm" variant="secondary" onClick={() => void booksQuery.refetch()}>
            重试
          </Button>
        </GlassCard>
      ) : books.length === 0 ? (
        <EmptyState
          icon={<BookOpen size={22} aria-hidden="true" />}
          title="还没有世界书"
          description="创建一本世界书，用关键词为角色与场景补充设定。"
        />
      ) : (
        <MasterDetailLayout
          hasSelection={editor !== null}
          list={
            <GlassCard className="divide-y divide-line overflow-hidden">
              {books.map((book) => {
                const selected = editor?.name === book.name;
                return (
                  <div key={book.name} className={selected ? 'flex items-center gap-1 bg-accent-soft/60 pr-2' : 'flex items-center gap-1 pr-2'}>
                    <ListRow
                      className="flex-1"
                      onClick={() => setEditor({ name: book.name, isNew: false })}
                      leading={<BookOpen size={18} className="shrink-0 text-accent-hover" aria-hidden="true" />}
                      title={book.name}
                      description={book.entryCount !== undefined ? `${book.entryCount} 个条目` : '点击查看与编辑条目'}
                      trailing={<span className="text-xs text-fg-faint">{selected ? '编辑中' : '编辑'}</span>}
                    />
                    <IconButton
                      label={`删除 ${book.name}`}
                      size="sm"
                      tone="ghost"
                      onClick={() => setDeleteTarget(book.name)}
                    >
                      <Trash2 size={16} aria-hidden="true" />
                    </IconButton>
                  </div>
                );
              })}
            </GlassCard>
          }
          detail={
            isDesktop ? (
              <WorldInfoEditorDrawer
                inline
                open={editor !== null}
                name={editor?.name ?? null}
                isNew={editor?.isNew ?? false}
                onClose={() => setEditor(null)}
              />
            ) : null
          }
          emptyDetail={
            <GlassCard className="p-8">
              <EmptyState
                icon={<BookOpen size={22} aria-hidden="true" />}
                title="选择一本世界书"
                description="在左侧点击任意世界书，即可在右侧实时查看与编辑关键词条目。"
              />
            </GlassCard>
          }
        />
      )}

      <Modal
        open={createOpen}
        onClose={closeCreate}
        title="新建世界书"
        description="先为世界书起名，再在编辑器中添加条目并保存。"
        footer={
          <>
            <Button variant="secondary" size="sm" onClick={closeCreate}>
              取消
            </Button>
            <Button size="sm" onClick={handleCreate}>
              创建
            </Button>
          </>
        }
      >
        <div className="space-y-2">
          <label htmlFor={createInputId} className="block text-xs font-medium text-fg-muted">
            世界书名称
          </label>
          <input
            id={createInputId}
            value={newName}
            onChange={(event) => {
              setNewName(event.target.value);
              if (createError) setCreateError('');
            }}
            onKeyDown={(event) => {
              if (event.key === 'Enter') {
                // CJK IME confirms candidates with Enter; keyCode 229 covers Safari/WebKit engines.
                if (event.nativeEvent.isComposing || event.keyCode === 229) return;
                event.preventDefault();
                handleCreate();
              }
            }}
            className={FIELD}
            placeholder="例如：旧巷传说"
            autoFocus
          />
          {createError ? (
            <p role="alert" className="text-xs text-danger">
              {createError}
            </p>
          ) : null}
        </div>
      </Modal>

      <Modal
        open={deleteTarget !== null}
        onClose={() => setDeleteTarget(null)}
        title="删除世界书"
        description={deleteTarget !== null ? `确定删除「${deleteTarget}」吗？此操作不可撤销。` : undefined}
        footer={
          <>
            <Button variant="secondary" size="sm" onClick={() => setDeleteTarget(null)}>
              取消
            </Button>
            <Button variant="danger" size="sm" pending={deleteMutation.isPending} onClick={() => void handleDelete()}>
              删除
            </Button>
          </>
        }
      >
        <p>删除后文件会从服务器移除，使用它的聊天将不再激活这本书。</p>
      </Modal>

      {!isDesktop ? (
        <WorldInfoEditorDrawer
          open={editor !== null}
          name={editor?.name ?? null}
          isNew={editor?.isNew ?? false}
          onClose={() => setEditor(null)}
        />
      ) : null}
      <WorldInfoActivateModal open={activateOpen} onClose={() => setActivateOpen(false)} />
    </section>
  );
}

export default WorldInfoPanel;
