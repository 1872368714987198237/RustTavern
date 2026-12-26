import { useState } from 'react';
import type { ConnectionModelsResponse } from '@/generated';
import { Button, Pill } from '@/shared/ui';
import { cn } from '@/shared/lib/cn';
import { errorMessage } from '../types';
import { buildModelsRequest, formatLatency, type ConnectionProfileDraft } from '../lib/profileModel';
import { useFetchConnectionModels } from '../model/useConnectionsQueries';

export interface ConnectionModelsFieldProps {
  draft: ConnectionProfileDraft;
  profileId: string | null;
  onModelsFetched: (models: string[]) => void;
  onSelectModel: (model: string) => void;
}

/** “测试连接并拉取模型”: latency badge, clickable model pills and a clear error banner. */
export function ConnectionModelsField({
  draft,
  profileId,
  onModelsFetched,
  onSelectModel,
}: ConnectionModelsFieldProps) {
  const fetchModels = useFetchConnectionModels();
  const [result, setResult] = useState<ConnectionModelsResponse | null>(null);
  const [error, setError] = useState<string | null>(null);
  const canTest = draft.url.trim().length > 0 || draft.reverse_proxy.trim().length > 0;

  async function handleTest() {
    setError(null);
    setResult(null);
    try {
      const response = await fetchModels.mutateAsync(buildModelsRequest(draft, profileId));
      if (response.ok) {
        setResult(response);
        onModelsFetched(response.models);
      } else {
        setError(response.error ?? '连接测试失败');
      }
    } catch (cause) {
      setError(errorMessage(cause));
    }
  }

  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-center gap-2">
        <Button
          size="sm"
          variant="secondary"
          pending={fetchModels.isPending}
          disabled={!canTest}
          onClick={() => void handleTest()}
        >
          测试连接并拉取模型
        </Button>
        {result?.ok ? (
          <Pill tone="success" size="xs" dot>
            {formatLatency(result.latency_ms)}
          </Pill>
        ) : null}
      </div>

      {error ? (
        <p role="alert" className="rounded-xl border border-danger/30 bg-danger-soft px-3 py-2 text-xs text-danger">
          {error}
        </p>
      ) : null}

      {result?.ok ? (
        result.models.length > 0 ? (
          <div className="max-h-32 flex flex-wrap gap-1.5 overflow-y-auto" aria-label="可用模型">
            {result.models.map((model) => (
              <button
                key={model}
                type="button"
                aria-pressed={draft.model === model}
                onClick={() => onSelectModel(model)}
                className={cn(
                  'max-w-full truncate rounded-full border px-2.5 py-1 font-mono text-xs transition-colors',
                  draft.model === model
                    ? 'border-accent bg-accent-soft text-accent-hover'
                    : 'border-line bg-white/5 text-fg-muted hover:text-fg',
                )}
              >
                {model}
              </button>
            ))}
          </div>
        ) : (
          <p className="text-xs text-fg-muted">连接成功，但接口未返回模型列表。</p>
        )
      ) : null}
    </div>
  );
}
