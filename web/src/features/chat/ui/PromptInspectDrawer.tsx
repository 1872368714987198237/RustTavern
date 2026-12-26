import { RefreshCw } from 'lucide-react';
import { useState } from 'react';
import { cn } from '@/shared/lib/cn';
import type { PromptAssembleResult, PromptGenerationType } from '@/entities/chat';
import { Button, Drawer, EmptyState, Spinner } from '@/shared/ui';
import { errorMessage } from '../api';
import { maxContextOf, progressOf, readInspectorData, type InspectorData } from '../model/promptInspect';
import { usePromptAssemble } from '../model/useChatQueries';
import { InspectorHeader } from './prompt-inspect/InspectorHeader';
import { InspectorTabs, type InspectTab } from './prompt-inspect/InspectorTabs';
import { PromptEffectsTab } from './prompt-inspect/PromptEffectsTab';
import { PromptPresetEntriesTab } from './prompt-inspect/PromptPresetEntriesTab';
import { PromptRawPayloadTab } from './prompt-inspect/PromptRawPayloadTab';
import { PromptTimelineTab } from './prompt-inspect/PromptTimelineTab';
import { PromptWorldInfoTab } from './prompt-inspect/PromptWorldInfoTab';

export interface PromptInspectDrawerProps {
  open: boolean;
  onClose: () => void;
  character: string | null;
  chat: string | null;
  userName?: string | null;
  preset?: string | null;
  generationType?: PromptGenerationType;
}

const WIDE = 'md:w-[min(64rem,94vw)]';

/** Wide developer drawer over `POST /api/v1/prompt/assemble`: timeline, entries, world info, effects, payload. */
export function PromptInspectDrawer({
  open,
  onClose,
  character,
  chat,
  userName,
  preset,
  generationType = 'normal',
}: PromptInspectDrawerProps) {
  const [tab, setTab] = useState<InspectTab>('timeline');
  const [query, setQuery] = useState('');
  const assemble = usePromptAssemble({ character, chat, userName, preset, generationType, enabled: open });
  const data = assemble.data;

  return (
    <Drawer
      open={open}
      onClose={onClose}
      title="提示词检查"
      description={`${generationType}${preset ? ` · ${preset}` : ''}`}
      variant="side"
      className={WIDE}
      onSave={assemble.isError || !character ? undefined : () => void assemble.refetch()}
      saveLabel="刷新"
    >
      {!character ? (
        <EmptyState title="尚未选择角色" description="打开一个聊天后才能查看组装的提示词。" />
      ) : assemble.isPending ? (
        <div className="flex items-center justify-center gap-2 py-12 text-sm text-fg-muted">
          <Spinner />
          正在组装提示词…
        </div>
      ) : assemble.isError ? (
        <EmptyState
          title="提示词组装失败"
          description={errorMessage(assemble.error)}
          action={
            <Button size="sm" variant="secondary" onClick={() => void assemble.refetch()}>
              <RefreshCw size={14} aria-hidden="true" />
              重试
            </Button>
          }
        />
      ) : data ? (
        <div className="flex h-full min-h-0 flex-col gap-3">
          <InspectorHeader
            totalTokens={data.total_tokens}
            budgetLeft={data.budget_left}
            maxContext={maxContextOf(data)}
            progress={progressOf(data)}
            counting={data.counting}
            // Older backends omit `calibration`; the badge then reports an uncalibrated count.
            calibration={data.calibration ?? { ratio: 1, samples: 0 }}
            query={query}
            onQuery={setQuery}
          />
          <p className={cn('text-xs text-fg-muted', query.trim() !== '' && 'hidden')}>
            历史消息：发送 {data.history_sent ?? 0} 条{data.history_dropped ? ` · 丢弃 ${data.history_dropped} 条` : ''}
            {data.examples_sent ? ` · 示例对话 ${data.examples_sent} 条` : ''}
          </p>
          <InspectorTabs tab={tab} onChange={setTab} />
          <div className="min-h-0 flex-1 overflow-y-auto pb-4">
            <InspectorTabContent tab={tab} data={data} inspector={readInspectorData(data)} query={query} />
          </div>
        </div>
      ) : null}
    </Drawer>
  );
}

interface InspectorTabContentProps {
  tab: InspectTab;
  data: PromptAssembleResult;
  inspector: InspectorData;
  query: string;
}

function InspectorTabContent({ tab, data, inspector, query }: InspectorTabContentProps) {
  switch (tab) {
    case 'preset':
      return <PromptPresetEntriesTab entries={inspector.preset_entries} query={query} />;
    case 'world':
      return <PromptWorldInfoTab entries={inspector.world_info_entries} query={query} />;
    case 'effects':
      return <PromptEffectsTab macros={inspector.macro_effects} regexes={inspector.regex_effects} query={query} />;
    case 'payload':
      return <PromptRawPayloadTab payload={inspector.wire_payload_preview} absent={!inspector.hasPayload} />;
    default:
      return <PromptTimelineTab messages={data.messages} query={query} />;
  }
}
