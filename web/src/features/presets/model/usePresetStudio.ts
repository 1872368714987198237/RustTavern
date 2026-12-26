import { useCallback, useEffect, useReducer, useState } from 'react';
import type { UseQueryResult } from '@tanstack/react-query';
import { parsePresetDraft } from './presetDraft';
import { defaultPresetData } from './presetDefaults';
import { isRemotePresetChange, REMOTE_RESOURCE_EVENT } from './remoteResource';
import { initialStudioState, serializeStudio, studioReducer, type StudioEdit, type StudioState, type StudioView } from './presetStudio';
import { useAutoSave, type AutoSave } from './useAutoSave';
import { usePresetDocument } from './usePresetQueries';
import type { PresetData, PresetDocument } from '../types';

export interface PresetStudioModel {
  state: StudioState;
  documentQuery: UseQueryResult<PresetDocument, Error>;
  autoSave: AutoSave;
  /** Document edit: schedules the auto-save. */
  edit: (action: StudioEdit) => void;
  /** View-only change: selects, filters, phone pane. */
  view: (action: StudioView) => void;
  /** Another device changed this preset while the local copy has no unsaved edits. */
  remoteStale: boolean;
  reloadLatest: () => void;
}

/** Draft + auto-save for one chat-completion preset. */
export function usePresetStudio(name: string): PresetStudioModel {
  const documentQuery = usePresetDocument('chat_completion', name);
  const [state, dispatch] = useReducer(
    studioReducer,
    parsePresetDraft(defaultPresetData('chat_completion', name)),
    initialStudioState,
  );
  const [version, setVersion] = useState(0);
  const [remoteStale, setRemoteStale] = useState(false);
  // The query cache hands back the same object until a real refetch replaces it.
  const [loadedFrom, setLoadedFrom] = useState<PresetData | null>(null);
  const data = documentQuery.data?.data;
  useEffect(() => {
    if (!data || data === loadedFrom) return;
    setLoadedFrom(data);
    setVersion(0);
    dispatch({ type: 'load', draft: parsePresetDraft(data) });
  }, [data, loadedFrom]);

  const edit = useCallback((action: StudioEdit) => {
    dispatch(action);
    setVersion((current) => current + 1);
  }, []);

  const getData = useCallback(() => serializeStudio(state), [state]);
  const autoSave = useAutoSave({ name, version, getData });

  const dirty = autoSave.dirty;
  useEffect(() => {
    const handler = (event: Event) => {
      // Unsaved local edits win over the remote copy: the banner waits until they are flushed.
      if (isRemotePresetChange(event, name) && !dirty) setRemoteStale(true);
    };
    window.addEventListener(REMOTE_RESOURCE_EVENT, handler);
    return () => window.removeEventListener(REMOTE_RESOURCE_EVENT, handler);
  }, [name, dirty]);

  const reloadLatest = () => {
    setRemoteStale(false);
    void documentQuery.refetch();
  };

  return { state, documentQuery, autoSave, edit, view: dispatch, remoteStale, reloadLatest };
}
