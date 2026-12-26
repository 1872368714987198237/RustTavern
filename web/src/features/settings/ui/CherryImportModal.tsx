import { useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { AlertTriangle } from 'lucide-react';
import { toast } from '@/shared/model/uiStore';
import { Button, Modal } from '@/shared/ui';
import { importCherryStudio, type CherryImportResponse } from '../api';
import {
  CHERRY_ASSISTANT_NAME,
  cherryAssistantCount,
  parseCherryBackupText,
  type CherryBusyState,
  type CherryTargetMode,
} from '../model/cherryImport';
import { errorMessage } from '../types';
import { CherryImportPreview } from './CherryImportPreview';
import { CherryImportSource } from './CherryImportSource';

export interface CherryImportModalProps {
  open: boolean;
  onClose: () => void;
}

/**
 * Cherry Studio backup migration: pick/drop a `.json` file or paste JSON,
 * preview counts via `dry_run: true`, then import with a summary toast.
 */
export function CherryImportModal({ open, onClose }: CherryImportModalProps) {
  const queryClient = useQueryClient();
  const [jsonText, setJsonText] = useState('');
  const [parsedData, setParsedData] = useState<Record<string, unknown> | null>(null);
  const [preview, setPreview] = useState<CherryImportResponse | null>(null);
  const [mode, setMode] = useState<CherryTargetMode>('auto');
  const [busy, setBusy] = useState<CherryBusyState>(null);
  const [error, setError] = useState<string | null>(null);
  const targetCharacter = mode === 'assistant' ? CHERRY_ASSISTANT_NAME : undefined;

  function resetForm() {
    setJsonText('');
    setParsedData(null);
    setPreview(null);
    setMode('auto');
    setError(null);
  }

  function handleClose() {
    if (busy) return;
    resetForm();
    onClose();
  }

  async function runPreview(data: Record<string, unknown>, target = targetCharacter) {
    if (busy) return;
    setBusy('preview');
    setError(null);
    try {
      const result = await importCherryStudio({
        data,
        dry_run: true,
        ...(target ? { target_character: target } : {}),
      });
      setParsedData(data);
      setPreview(result);
    } catch (cause) {
      setPreview(null);
      setError(errorMessage(cause));
    } finally {
      setBusy(null);
    }
  }

  async function handleFile(file: File) {
    if (busy) return;
    setError(null);
    setPreview(null);
    setParsedData(null);
    try {
      const data = parseCherryBackupText(await file.text());
      await runPreview(data);
    } catch (cause) {
      setError(errorMessage(cause));
    }
  }

  function handlePastePreview() {
    if (busy || !jsonText.trim()) return;
    try {
      void runPreview(parseCherryBackupText(jsonText));
    } catch (cause) {
      setError(errorMessage(cause));
    }
  }

  async function handleImport() {
    if (busy || !parsedData || !preview) return;
    setBusy('import');
    setError(null);
    try {
      const result = await importCherryStudio({
        data: parsedData,
        dry_run: false,
        ...(targetCharacter ? { target_character: targetCharacter } : {}),
      });
      void queryClient.invalidateQueries({ queryKey: ['characters'] });
      void queryClient.invalidateQueries({ queryKey: ['chat'] });
      toast.success(`已导入 ${result.chats_imported} 个话题、${result.messages_imported} 条消息`, {
        description: result.assistants_imported > 0 ? `共 ${result.assistants_imported} 个助手` : undefined,
      });
      resetForm();
      onClose();
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setBusy(null);
    }
  }

  return (
    <Modal
      open={open}
      onClose={handleClose}
      title="导入 Cherry Studio 聊天记录"
      description="支持 Cherry Studio 备份 .json 或粘贴 JSON，导入前先预览"
      className="max-w-lg"
      footer={
        preview ? (
          <>
            <Button variant="secondary" size="sm" onClick={handleClose} disabled={busy !== null}>
              取消
            </Button>
            <Button
              size="sm"
              pending={busy === 'import'}
              disabled={busy !== null || preview.items.length === 0}
              onClick={() => void handleImport()}
            >
              确认导入
            </Button>
          </>
        ) : (
          <Button variant="secondary" size="sm" onClick={handleClose} disabled={busy !== null}>
            关闭
          </Button>
        )
      }
    >
      <div className="flex flex-col gap-4">
        {error ? (
          <p role="alert" className="flex items-start gap-1.5 text-xs text-danger">
            <AlertTriangle size={14} aria-hidden="true" className="mt-0.5 shrink-0" />
            <span>{error}</span>
          </p>
        ) : null}
        {preview ? (
          <CherryImportPreview
            preview={preview}
            mode={mode}
            assistantCount={cherryAssistantCount(preview, mode)}
            onModeChange={setMode}
          />
        ) : (
          <CherryImportSource
            jsonText={jsonText}
            onJsonTextChange={(text) => {
              setJsonText(text);
              setPreview(null);
              setParsedData(null);
              setError(null);
            }}
            onFile={(file) => void handleFile(file)}
            onPastePreview={handlePastePreview}
            busy={busy}
            error={error}
          />
        )}
      </div>
    </Modal>
  );
}
