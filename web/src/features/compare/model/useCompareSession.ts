/**
 * Starts 2–4 comparison streams and keeps their live column state; stopping
 * aborts every local stream and asks the server to abort active generations.
 */

import { useCallback, useEffect, useRef, useState } from 'react';
import { toast } from '@/shared/model/uiStore';
import { abortGeneration, startCompare } from '../api';
import type { CompareColumnState } from '../lib/compareStream';
import { runCompareStream } from './runCompareStream';

export interface StartCompareInput {
  character: string;
  chat: string;
  text: string;
  profileIds: string[];
}

export interface CompareSession {
  columns: CompareColumnState[];
  starting: boolean;
  startError: string | null;
  hasStreaming: boolean;
  start: (input: StartCompareInput) => Promise<void>;
  stopAll: () => void;
  reset: () => void;
}

function describeError(error: unknown): string {
  return error instanceof Error ? error.message : '未知错误';
}

export function useCompareSession(): CompareSession {
  const [columns, setColumns] = useState<CompareColumnState[]>([]);
  const [starting, setStarting] = useState(false);
  const [startError, setStartError] = useState<string | null>(null);
  const runRef = useRef(0);
  const controllersRef = useRef(new Map<string, AbortController>());
  const activeGenerationsRef = useRef(new Map<string, string>());

  const updateColumn = useCallback(
    (profileId: string, update: (column: CompareColumnState) => CompareColumnState) => {
      setColumns((prev) =>
        prev.map((column) => (column.profileId === profileId ? update(column) : column)),
      );
    },
    [],
  );

  const abortActive = useCallback(() => {
    controllersRef.current.forEach((controller) => controller.abort());
    controllersRef.current.clear();
    const generations = Array.from(activeGenerationsRef.current.keys());
    activeGenerationsRef.current.clear();
    for (const generationId of generations) {
      void abortGeneration(generationId).catch((error: unknown) => {
        toast.error('服务器中止请求失败', { description: describeError(error) });
      });
    }
  }, []);

  const start = useCallback(
    async (input: StartCompareInput) => {
      const token = ++runRef.current;
      abortActive();
      setStarting(true);
      setStartError(null);
      setColumns([]);
      const trimmedText = input.text.trim();
      try {
        const result = await startCompare({
          character: input.character,
          chat: input.chat,
          ...(trimmedText ? { text: trimmedText } : {}),
          profile_ids: input.profileIds,
        });
        if (token !== runRef.current) return;
        const items = result.items;
        if (!Array.isArray(items) || items.length < 2 || items.length > 4) {
          throw new Error('对比接口返回了无效的模型数量（需要 2–4 个）');
        }
        setColumns(
          items.map((item) => ({
            profileId: item.profile_id,
            profileName: item.profile_name,
            model: item.model,
            status: 'streaming' as const,
            text: '',
            reasoning: '',
            error: null,
            ttftMs: null,
            tokens: 0,
            speed: null,
          })),
        );
        for (const item of items) {
          activeGenerationsRef.current.set(item.generation_id, item.profile_id);
          const controller = new AbortController();
          controllersRef.current.set(item.profile_id, controller);
          void runCompareStream({
            streamId: item.stream_id,
            profileId: item.profile_id,
            generationId: item.generation_id,
            controller,
            isCurrent: () => token === runRef.current,
            update: updateColumn,
            onSettled: (generationId) => activeGenerationsRef.current.delete(generationId),
          }).finally(() => controllersRef.current.delete(item.profile_id));
        }
      } catch (error) {
        if (token !== runRef.current) return;
        setStartError(describeError(error));
      } finally {
        if (token === runRef.current) setStarting(false);
      }
    },
    [abortActive, updateColumn],
  );

  const stopAll = useCallback(() => {
    runRef.current += 1;
    abortActive();
    setColumns((prev) =>
      prev.some((column) => column.status === 'streaming')
        ? prev.map((column) =>
            column.status === 'streaming' ? { ...column, status: 'stopped' } : column,
          )
        : prev,
    );
  }, [abortActive]);

  const reset = useCallback(() => {
    runRef.current += 1;
    abortActive();
    setColumns((prev) => (prev.length > 0 ? [] : prev));
    setStarting(false);
    setStartError(null);
  }, [abortActive]);

  useEffect(
    () => () => {
      runRef.current += 1;
      controllersRef.current.forEach((controller) => controller.abort());
      controllersRef.current.clear();
      activeGenerationsRef.current.clear();
    },
    [],
  );

  return {
    columns,
    starting,
    startError,
    hasStreaming: columns.some((column) => column.status === 'streaming'),
    start,
    stopAll,
    reset,
  };
}
