import { RefreshCw } from 'lucide-react';
import { useState } from 'react';
import { cn } from '@/shared/lib/cn';
import { Button, Spinner } from '@/shared/ui/Button';
import { EmptyState } from '@/shared/ui/EmptyState';
import { positiveInput } from '../../model/contextBudget';
import { usePresetStudio } from '../../model/usePresetStudio';
import { visibleEntries } from '../../model/presetStudio';
import { EntryEditorPane } from './EntryEditorPane';
import { PromptOrderPane } from './PromptOrderPane';
import { PresetStudioTopBar } from './PresetStudioTopBar';
import { SamplingParametersTab } from './SamplingParametersTab';
import { WorldInfoPreviewTab } from './WorldInfoPreviewTab';

export interface PresetStudioProps {
  name: string;
  presets: readonly string[];
  /** Called after any pending save was flushed. */
  onSelect: (name: string) => void;
  onClose: () => void;
  onNew: () => void;
  onCopy: () => void;
  onExport: () => void;
  onImport: () => void;
  onDelete: () => void;
}

type Mode = 'prompts' | 'sampling' | 'worldinfo';

const TABS: readonly { id: Mode; label: string }[] = [
  { id: 'prompts', label: '提示词编排（Prompt Order）' },
  { id: 'sampling', label: '采样与上下文参数' },
  { id: 'worldinfo', label: '世界书激活预览' },
];

const TAB = (active: boolean) =>
  cn('min-h-9 rounded-full px-4 text-sm font-medium transition-colors', active ? 'bg-accent-soft text-fg' : 'text-fg-muted hover:text-fg');
const PANE_TAB = (active: boolean) =>
  cn('min-h-11 flex-1 rounded-full text-sm font-medium', active ? 'bg-accent text-white' : 'text-fg-muted hover:text-fg');

/** The auto-save authoring studio for one chat-completion preset. */
export function PresetStudio({
  name,
  presets,
  onSelect,
  onClose,
  onNew,
  onCopy,
  onExport,
  onImport,
  onDelete,
}: PresetStudioProps) {
  const [mode, setMode] = useState<Mode>('prompts');
  const studio = usePresetStudio(name);
  const { state, documentQuery, autoSave } = studio;

  if (documentQuery.isError) {
    return (
      <EmptyState
        title="加载预设失败"
        description={documentQuery.error instanceof Error ? documentQuery.error.message : '请求失败'}
        action={<Button size="sm" variant="secondary" onClick={() => void documentQuery.refetch()}>重试</Button>}
      />
    );
  }
  if (documentQuery.isPending || documentQuery.data === undefined) {
    return (
      <div className="grid place-items-center py-16" role="status" aria-label="正在加载预设">
        <Spinner className="size-6 text-fg-muted" />
      </div>
    );
  }

  const save = () => void autoSave.flush();
  const selected = state.draft.prompts.find((entry) => entry.identifier === state.selectedId) ?? state.draft.prompts[0] ?? null;
  const editorVisible = state.pane === 'editor' || selected === null;

  return (
    <section aria-label="预设工作台" className="flex flex-col gap-3">
      <PresetStudioTopBar
        name={name}
        presets={presets}
        onSelect={(next) => {
          void autoSave.flush();
          onSelect(next);
        }}
        onBack={() => {
          void autoSave.flush();
          onClose();
        }}
        onNew={onNew}
        onCopy={onCopy}
        onExport={onExport}
        onImport={onImport}
        onDelete={onDelete}
        save={{ ...autoSave, onRetry: save, onSave: save }}
      />
      {studio.remoteStale ? (
        <div role="status" className="flex flex-wrap items-center gap-2 rounded-2xl border border-accent/30 bg-accent-soft/40 px-4 py-2.5 text-sm text-fg">
          <RefreshCw size={15} className="text-accent-hover" aria-hidden="true" />
          另一台设备更新了此预设
          <button type="button" className="font-medium text-accent-hover underline underline-offset-2" onClick={studio.reloadLatest}>
            加载最新
          </button>
        </div>
      ) : null}

      <div role="tablist" aria-label="预设模式" className="flex flex-wrap items-center gap-1">
        {TABS.map((tab) => (
          <button key={tab.id} type="button" role="tab" aria-selected={mode === tab.id} onClick={() => setMode(tab.id)} className={TAB(mode === tab.id)}>
            {tab.label}
          </button>
        ))}
      </div>

      {mode === 'sampling' ? (
        <SamplingParametersTab state={state} edit={studio.edit} />
      ) : mode === 'worldinfo' ? (
        <WorldInfoPreviewTab maxContext={positiveInput(state.sampling.openai_max_context)} />
      ) : (
        <>
          <div className="flex gap-1 md:hidden" role="group" aria-label="手机面板">
            <button type="button" className={PANE_TAB(state.pane === 'list')} onClick={() => studio.view({ type: 'pane', value: 'list' })}>
              条目列表
            </button>
            <button type="button" className={PANE_TAB(state.pane === 'editor')} onClick={() => studio.view({ type: 'pane', value: 'editor' })}>
              条目编辑
            </button>
          </div>
          <div className="min-h-0 md:grid md:grid-cols-[minmax(15rem,20rem)_1fr] md:items-stretch md:gap-3">
            <PromptOrderPane
              prompts={state.draft.prompts}
              visible={visibleEntries(state.draft.prompts, state.query, state.filter)}
              selectedId={selected?.identifier ?? null}
              query={state.query}
              filter={state.filter}
              shown={state.pane === 'list'}
              sampling={state.sampling}
              view={studio.view}
              edit={studio.edit}
            />
            <EntryEditorPane entry={selected} shown={editorVisible} edit={studio.edit} />
          </div>
        </>
      )}
    </section>
  );
}
