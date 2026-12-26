import { useEffect, type RefObject } from 'react';
import type { ChatStreamControls, GenerationStreamControls } from './generationStreamTypes';

/** Exposes imperative generation controls to the page-level interactive bridge. */
export function useStreamControlsBridge(
  ref: RefObject<ChatStreamControls | null> | undefined,
  stream: Pick<GenerationStreamControls, 'start' | 'abort' | 'isStreaming'>,
): void {
  const { start, abort, isStreaming } = stream;
  useEffect(() => {
    if (!ref) return;
    ref.current = { start, abort, isStreaming };
    return () => {
      ref.current = null;
    };
  }, [ref, start, abort, isStreaming]);
}
