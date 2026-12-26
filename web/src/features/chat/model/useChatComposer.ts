/**
 * Composer state for the chat stage: draft/caret (for slash autocomplete),
 * pending attachments, file-paste/drop intake and send handoff.
 */
import { useCallback, useEffect, useRef, useState, type RefObject } from 'react';
import type { ChatAttachment } from '@/generated';
import { toast } from '@/shared/model/uiStore';
import { filesToAttachments, MAX_ATTACHMENTS } from '../lib/attachments';
import type { SlashCompletion } from './useSlashAutocomplete';

export interface UseChatComposerOptions {
  onSend: (text: string, attachments: ChatAttachment[]) => void | Promise<void>;
}

export interface ChatComposerState {
  draft: string;
  cursor: number;
  attachments: ChatAttachment[];
  textareaRef: RefObject<HTMLTextAreaElement | null>;
  setValue: (value: string, nextCursor?: number) => void;
  addFiles: (files: File[]) => Promise<void>;
  removeAttachment: (id: string) => void;
  insertSlash: (completion: SlashCompletion) => void;
  send: (text: string) => void;
}

export function useChatComposer({ onSend }: UseChatComposerOptions): ChatComposerState {
  const [draft, setDraft] = useState('');
  const [cursor, setCursor] = useState(0);
  const [attachments, setAttachments] = useState<ChatAttachment[]>([]);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const pendingCursorRef = useRef<number | null>(null);

  useEffect(() => {
    const position = pendingCursorRef.current;
    if (position === null) return;
    pendingCursorRef.current = null;
    const input = textareaRef.current;
    if (!input) return;
    input.focus();
    input.setSelectionRange(position, position);
  }, [draft]);

  const setValue = useCallback((value: string, nextCursor?: number) => {
    setDraft(value);
    setCursor(nextCursor ?? value.length);
  }, []);

  const addFiles = useCallback(
    async (files: File[]) => {
      if (files.length === 0) return;
      const result = await filesToAttachments(files, attachments.length);
      if (result.errors.length > 0) {
        toast.warning('部分附件未添加', { description: result.errors.join('；') });
      }
      if (result.attachments.length > 0) {
        setAttachments((current) => [...current, ...result.attachments].slice(0, MAX_ATTACHMENTS));
      }
    },
    [attachments.length],
  );

  const removeAttachment = useCallback((id: string) => {
    setAttachments((current) => current.filter((attachment) => attachment.id !== id));
  }, []);

  const insertSlash = useCallback((completion: SlashCompletion) => {
    pendingCursorRef.current = completion.cursor;
    setDraft(completion.value);
    setCursor(completion.cursor);
  }, []);

  const send = useCallback(
    (text: string) => {
      const trimmed = text.trim();
      const pending = attachments;
      if (!trimmed && pending.length === 0) return;
      if (trimmed.startsWith('/') && pending.length > 0) {
        toast.warning('斜杠命令不支持附件', { description: '请先移除附件再执行命令。' });
        return;
      }
      // Clear any pending caret restore from slash insertion; the textarea is
      // never unmounted, so it keeps its IME session across sends.
      pendingCursorRef.current = null;
      setDraft('');
      setCursor(0);
      setAttachments([]);
      void onSend(trimmed, pending);
    },
    [attachments, onSend],
  );

  return { draft, cursor, attachments, textareaRef, setValue, addFiles, removeAttachment, insertSlash, send };
}
