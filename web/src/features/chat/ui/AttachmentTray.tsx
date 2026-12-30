import { useRef } from 'react';
import { FileText, Paperclip, X } from 'lucide-react';
import type { ChatAttachment } from '@/generated';
import { MAX_ATTACHMENTS, TEXT_EXTENSIONS } from '../lib/attachments';

export interface AttachmentTrayProps {
  attachments: readonly ChatAttachment[];
  onRemove: (id: string) => void;
  onAddFiles: (files: File[]) => void | Promise<void>;
  disabled?: boolean;
}

const ACCEPT = ['image/*', ...TEXT_EXTENSIONS].join(',');

/** Pending attachment thumbnails/badges with remove buttons and a file picker. */
export function AttachmentTray({
  attachments,
  onRemove,
  onAddFiles,
  disabled = false,
}: AttachmentTrayProps) {
  const inputRef = useRef<HTMLInputElement>(null);
  const canAddMore = !disabled && attachments.length < MAX_ATTACHMENTS;

  return (
    <div role="group" aria-label="待发送附件" className="flex flex-wrap items-center gap-2">
      <button
        type="button"
        aria-label="添加附件"
        title={`添加图片或文本附件（最多 ${MAX_ATTACHMENTS} 个）`}
        disabled={!canAddMore}
        onClick={() => inputRef.current?.click()}
        className="glass flex h-8 items-center gap-1 rounded-full border border-line px-2.5 text-xs font-medium text-fg-muted transition-colors hover:bg-surface-hover hover:text-fg disabled:pointer-events-none disabled:opacity-40"
      >
        <Paperclip size={14} aria-hidden="true" />
        附件
      </button>
      <input
        ref={inputRef}
        type="file"
        multiple
        accept={ACCEPT}
        aria-label="选择附件文件"
        disabled={!canAddMore}
        className="sr-only"
        onChange={(event) => {
          const files = Array.from(event.target.files ?? []);
          event.target.value = '';
          if (files.length > 0) void onAddFiles(files);
        }}
      />
      {attachments.map((attachment) => (
        <span
          key={attachment.id}
          className="glass flex items-center gap-1.5 rounded-xl border border-line p-1 pr-2 text-xs text-fg"
        >
          {attachment.kind === 'image' && attachment.data_url ? (
            <img
              src={attachment.data_url}
              alt={attachment.name}
              className="size-8 shrink-0 rounded-lg object-cover"
            />
          ) : (
            <span className="grid size-8 shrink-0 place-items-center rounded-lg bg-surface text-fg-muted">
              <FileText size={15} aria-hidden="true" />
            </span>
          )}
          <span className="max-w-28 truncate">{attachment.name}</span>
          <button
            type="button"
            aria-label={`移除附件 ${attachment.name}`}
            onClick={() => onRemove(attachment.id)}
            className="grid size-5 shrink-0 place-items-center rounded-full text-fg-faint transition-colors hover:bg-surface-hover hover:text-fg"
          >
            <X size={12} aria-hidden="true" />
          </button>
        </span>
      ))}
    </div>
  );
}
