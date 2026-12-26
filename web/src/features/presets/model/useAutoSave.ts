import { useCallback, useEffect, useRef, useState } from 'react';
import { useLatest } from '@/shared/lib/useLatest';
import { savePreset, savePresetKeepalive } from '../api';
import type { PresetData } from '../types';

export type SaveStatus = 'idle' | 'saving' | 'saved' | 'error' | 'invalid';

export const AUTO_SAVE_DELAY_MS = 600;

export interface AutoSaveOptions {
  name: string | null;
  /** Bumped on every edit; reset to 0 when a document is loaded. */
  version: number;
  /** `null` = the document is not serializable (invalid sampling value), so nothing is written. */
  getData: () => PresetData | null;
  onSaved?: (name: string) => void;
  delayMs?: number;
}

export interface AutoSave {
  status: SaveStatus;
  /** Edits exist that are not saved yet (debounce pending or a save in flight). */
  pending: boolean;
  dirty: boolean;
  savedAt: Date | null;
  error: string;
  /** Writes the latest document now; resolves when that write settled. */
  flush: () => Promise<void>;
}

/**
 * Debounced whole-document save. `flush` is safe to call right before the preset name changes:
 * it reads name and data synchronously, before its first `await`.
 */
export function useAutoSave({ name, version, getData, onSaved, delayMs = AUTO_SAVE_DELAY_MS }: AutoSaveOptions): AutoSave {
  const [status, setStatus] = useState<SaveStatus>('idle');
  const [savedAt, setSavedAt] = useState<Date | null>(null);
  const [error, setError] = useState('');
  const [savedVersion, setSavedVersion] = useState(0);
  const inflight = useRef(false);
  const rerun = useRef(false);
  const latest = useLatest({ name, version, getData, onSaved });

  const flush = useCallback(async (): Promise<void> => {
    // A write is running: let it finish, then write again with the newer document.
    if (inflight.current) {
      rerun.current = true;
      return;
    }
    const { name: currentName, getData: read, onSaved: done } = latest.current;
    if (currentName === null) return;
    const data = read();
    if (data === null) {
      setStatus('invalid');
      return;
    }
    // The version that is written; edits made during the request stay dirty.
    const written = latest.current.version;
    inflight.current = true;
    setStatus('saving');
    try {
      await savePreset('chat_completion', currentName, data);
      setSavedVersion(written);
      setSavedAt(new Date());
      setError('');
      setStatus('saved');
      done?.(currentName);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : '请求失败');
      setStatus('error');
    } finally {
      inflight.current = false;
      if (rerun.current) {
        rerun.current = false;
        void flush();
      }
    }
  }, []);

  useEffect(() => {
    if (version === 0 || version === savedVersion) return;
    const timer = setTimeout(() => void flush(), delayMs);
    return () => clearTimeout(timer);
  }, [version, savedVersion, delayMs, flush]);

  // A hidden or closing page throttles the debounce timer and may drop a plain request with the
  // page, so edits pending at that moment go out as a `keepalive` write the browser finishes.
  // Tab close fires `visibilitychange` and then `pagehide`: each version is written once.
  const hideWrite = useRef(0);
  useEffect(() => {
    const write = () => {
      const { name: currentName, getData: read, version: pending } = latest.current;
      if (currentName === null || pending === savedVersion || pending === hideWrite.current) return;
      const data = read();
      if (data === null) return;
      hideWrite.current = pending;
      inflight.current = true;
      setStatus('saving');
      void savePresetKeepalive('chat_completion', currentName, data)
        .then(() => {
          setSavedVersion(pending);
          setSavedAt(new Date());
          setError('');
          setStatus('saved');
        })
        .catch((cause: unknown) => {
          // The edit is still unsaved: a later hide tries again, and so does the retry pill.
          hideWrite.current = 0;
          setError(cause instanceof Error ? cause.message : '请求失败');
          setStatus('error');
        })
        .finally(() => {
          inflight.current = false;
          if (rerun.current) {
            rerun.current = false;
            void flush();
          }
        });
    };
    const onVisibilityChange = () => {
      if (document.visibilityState === 'hidden') write();
    };
    window.addEventListener('pagehide', write);
    document.addEventListener('visibilitychange', onVisibilityChange);
    return () => {
      window.removeEventListener('pagehide', write);
      document.removeEventListener('visibilitychange', onVisibilityChange);
    };
  }, [latest, savedVersion, flush]);

  // Edits made in the last moment before unmount must not be lost.
  const pendingOnUnmount = useRef(false);
  pendingOnUnmount.current = version !== savedVersion;
  useEffect(
    () => () => {
      const { name: currentName, getData: read } = latest.current;
      const data = currentName === null ? null : read();
      if (pendingOnUnmount.current && currentName !== null && data !== null) {
        void savePreset('chat_completion', currentName, data).catch(() => undefined);
      }
    },
    [latest],
  );

  return {
    status,
    pending: version !== savedVersion && status !== 'error' && status !== 'invalid',
    dirty: version !== savedVersion,
    savedAt,
    error,
    flush,
  };
}
