import { useEffect, useMemo, useState } from 'react';
import { Code, Pencil, Plus, RefreshCw, Trash2 } from 'lucide-react';
import { toast } from '@/shared/model/uiStore';
import { Button, EmptyState, GlassCard, IconButton, Pill, Spinner, SwitchKnob } from '@/shared/ui';
import { PI_EXTENSION_TEMPLATE } from '../lib/piTemplate';
import { useExtensionsStore } from '../model/extensionsStore';
import { extensionErrorMessage, type PiExtensionEditorValue, type PiExtensionSummary } from '../model/types';
import { usePiRuntimeSnapshot } from '../model/usePiRuntime';
import { ExtensionEditorModal } from './ExtensionEditorModal';

/** Studio manager for single-file Pi JS extensions. */
export function ExtensionsPanel() {
  const items = useExtensionsStore((state) => state.items);
  const loading = useExtensionsStore((state) => state.loading);
  const loaded = useExtensionsStore((state) => state.loaded);
  const loadError = useExtensionsStore((state) => state.loadError);
  const busyId = useExtensionsStore((state) => state.busyId);
  const refresh = useExtensionsStore((state) => state.refresh);
  const toggle = useExtensionsStore((state) => state.toggle);
  const remove = useExtensionsStore((state) => state.remove);
  const create = useExtensionsStore((state) => state.create);
  const update = useExtensionsStore((state) => state.update);
  const openDetail = useExtensionsStore((state) => state.openDetail);
  const runtime = usePiRuntimeSnapshot();
  const [editor, setEditor] = useState<PiExtensionEditorValue | null>(null);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const runtimeById = useMemo(
    () => new Map(runtime.extensions.map((extension) => [extension.id, extension])),
    [runtime.extensions],
  );

  function openCreate() {
    setEditor({ id: null, name: '', description: '', source: PI_EXTENSION_TEMPLATE });
  }

  async function handleToggle(item: PiExtensionSummary) {
    try {
      await toggle(item.id, !item.enabled);
      toast.success(item.enabled ? '扩展已停用' : '扩展已启用', { description: item.name });
    } catch (cause) {
      toast.error('切换扩展失败', { description: extensionErrorMessage(cause) });
    }
  }

  async function handleEdit(item: PiExtensionSummary) {
    try {
      const detail = await openDetail(item.id);
      setEditor({
        id: detail.id,
        name: detail.name,
        description: detail.description,
        source: detail.source,
      });
    } catch (cause) {
      toast.error('读取扩展失败', { description: extensionErrorMessage(cause) });
    }
  }

  async function handleDelete(item: PiExtensionSummary) {
    try {
      await remove(item.id);
      toast.success('扩展已删除', { description: item.name });
    } catch (cause) {
      toast.error('删除扩展失败', { description: extensionErrorMessage(cause) });
    }
  }

  async function handleEditorSubmit(value: PiExtensionEditorValue) {
    if (value.id) {
      await update(value.id, {
        name: value.name,
        description: value.description,
        source: value.source,
      });
      toast.success('扩展已保存并热重载', { description: value.name });
    } else {
      await create({ name: value.name, description: value.description, source: value.source });
      toast.success('扩展已创建', { description: value.name });
    }
    setEditor(null);
  }

  return (
    <section aria-label="单文件扩展" className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="text-sm font-semibold text-fg">Pi 单文件扩展</h2>
            <Pill size="xs">{items.length} 个</Pill>
          </div>
          <p className="mt-0.5 text-xs text-fg-muted">
            在浏览器沙箱里运行 export default function(pi) 扩展，工具、命令与钩子随启用状态热加载。
          </p>
        </div>
        <div className="flex items-center gap-1.5">
          <Button variant="ghost" size="sm" onClick={() => void refresh()} disabled={loading}>
            <RefreshCw size={14} aria-hidden="true" />
            刷新
          </Button>
          <Button size="sm" onClick={openCreate}>
            <Plus size={15} aria-hidden="true" />
            新建单文件扩展
          </Button>
        </div>
      </div>

      {loading && items.length === 0 ? (
        <GlassCard className="flex items-center gap-2 p-4 text-sm text-fg-muted">
          <Spinner />
          正在读取扩展…
        </GlassCard>
      ) : loadError ? (
        <GlassCard className="flex flex-wrap items-center justify-between gap-3 p-4">
          <p role="alert" className="text-sm text-danger">
            读取扩展失败：{loadError}
          </p>
          <Button size="sm" variant="secondary" onClick={() => void refresh()}>
            重试
          </Button>
        </GlassCard>
      ) : loaded && items.length === 0 ? (
        <EmptyState
          icon={<Code size={22} aria-hidden="true" />}
          title="还没有扩展"
          description="新建一个单文件 JS 扩展，注册工具、斜杠命令或监听牌局事件。"
          action={
            <Button size="sm" onClick={openCreate}>
              <Plus size={15} aria-hidden="true" />
              新建单文件扩展
            </Button>
          }
        />
      ) : (
        <div className="space-y-2">
          {items.map((item) => {
            const live = runtimeById.get(item.id);
            const toolCount = live ? live.tools.length : (item.tool_count ?? 0);
            const commandCount = live ? live.commands.length : (item.command_count ?? 0);
            const error = live?.lastError ?? item.last_error ?? null;
            const busy = busyId === item.id;
            return (
              <GlassCard key={item.id} className="p-3">
                <div className="flex items-start gap-3">
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="truncate text-sm font-medium text-fg">{item.name}</span>
                      {item.builtin ? (
                        <Pill tone="accent" size="xs">
                          内置
                        </Pill>
                      ) : null}
                      <Pill size="xs">{toolCount} 工具</Pill>
                      <Pill size="xs">{commandCount} 命令</Pill>
                      {error ? (
                        <Pill tone="danger" size="xs">
                          出错
                        </Pill>
                      ) : null}
                    </div>
                    <p className="mt-0.5 truncate text-xs text-fg-muted">
                      {item.description || item.id}
                    </p>
                    {error ? (
                      <p role="alert" className="mt-1 text-xs text-danger">
                        {error}
                      </p>
                    ) : null}
                  </div>
                  <div className="flex shrink-0 items-center gap-0.5">
                    <button
                      type="button"
                      role="switch"
                      aria-checked={item.enabled}
                      aria-label={`启用 ${item.name}`}
                      disabled={busy}
                      onClick={() => void handleToggle(item)}
                      className="grid size-9 place-items-center rounded-full disabled:opacity-40"
                    >
                      <SwitchKnob checked={item.enabled} />
                    </button>
                    <IconButton
                      label={`编辑 ${item.name}`}
                      size="sm"
                      disabled={busy}
                      onClick={() => void handleEdit(item)}
                    >
                      <Pencil className="size-4" aria-hidden="true" />
                    </IconButton>
                    {!item.builtin ? (
                      <IconButton
                        label={`删除 ${item.name}`}
                        size="sm"
                        disabled={busy}
                        onClick={() => void handleDelete(item)}
                      >
                        <Trash2 className="size-4" aria-hidden="true" />
                      </IconButton>
                    ) : null}
                  </div>
                </div>
              </GlassCard>
            );
          })}
        </div>
      )}

      {editor ? (
        <ExtensionEditorModal
          key={editor.id ?? 'new-extension'}
          initial={editor}
          onClose={() => setEditor(null)}
          onSubmit={handleEditorSubmit}
        />
      ) : null}
    </section>
  );
}

export default ExtensionsPanel;
