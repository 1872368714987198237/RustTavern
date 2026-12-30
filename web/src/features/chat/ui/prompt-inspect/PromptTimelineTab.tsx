import { useState } from 'react';
import type { AssembledPromptMessage } from '@/entities/chat';
import { estimatePromptTokens } from '../../lib/estimatePromptTokens';
import { matchesInspectorQuery } from '../../model/promptInspect';
import { InspectorCard, MONO, RoleBadge } from './InspectorBits';
import { InspectorPanel } from './InspectorTabs';

interface PromptTimelineTabProps {
  messages: readonly AssembledPromptMessage[];
  query: string;
}

/** The exact ordered messages sent to the model. */
export function PromptTimelineTab({ messages, query }: PromptTimelineTabProps) {
  const [collapsed, setCollapsed] = useState<ReadonlySet<number>>(() => new Set());
  const visible = messages
    .map((message, index) => ({ message, index }))
    .filter(({ message }) => matchesInspectorQuery(query, message.role, message.content, message.name ?? '', message.source ?? ''));
  const allOpen = visible.every(({ index }) => !collapsed.has(index));
  const allIndexes = new Set(messages.map((_, index) => index));

  return (
    <InspectorPanel>
      <div className="flex items-center gap-2 text-xs text-fg-muted">
        <span>{visible.length} / {messages.length} 条消息</span>
        {visible.length > 0 ? (
          <button
            type="button"
            className="ml-auto min-h-9 text-accent-hover hover:underline"
            onClick={() => setCollapsed(allOpen ? allIndexes : new Set())}
          >
            {allOpen ? '折叠全部' : '显示全部'}
          </button>
        ) : null}
      </div>
      {visible.length === 0 ? <p className="px-2 py-8 text-center text-xs text-fg-muted">没有匹配的消息。</p> : null}
      <ol className="flex flex-col gap-2" aria-label="提示词消息">
        {visible.map(({ message, index }) => (
          <InspectorCard
            key={`${index}-${message.role}`}
            title={<span className="font-mono text-fg-faint">#{index + 1}</span>}
            badges={
              <>
                <RoleBadge role={message.role} />
                {message.name ? <span className="truncate text-xs text-fg-muted">{message.name}</span> : null}
                {message.source ? (
                  <span className="rounded-full bg-surface-active px-2 py-0.5 text-[0.6875rem] text-fg-muted">{message.source}</span>
                ) : null}
              </>
            }
            meta={<span className="text-[0.6875rem] tabular-nums text-fg-faint">~{estimatePromptTokens(message.content)} tok</span>}
            expanded={!collapsed.has(index)}
            onToggle={() =>
              setCollapsed((previous) => {
                const next = new Set(previous);
                if (next.has(index)) next.delete(index);
                else next.add(index);
                return next;
              })
            }
          >
            <pre className={`${MONO} max-h-96`}>{message.content === '' ? '（空）' : message.content}</pre>
          </InspectorCard>
        ))}
      </ol>
    </InspectorPanel>
  );
}
