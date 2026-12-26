import { useState } from 'react';
import { FileText } from 'lucide-react';
import type { ChatAttachment } from '@/generated';
import { extractMessageAttachments } from '../lib/attachments';
import { ImageLightbox, type LightboxImage } from './ImageLightbox';

export interface MessageAttachmentsProps {
  extra: unknown;
}

/** Stored message attachments: clickable image thumbnails and collapsible text previews. */
export function MessageAttachments({ extra }: MessageAttachmentsProps) {
  const attachments = extractMessageAttachments(extra);
  const [preview, setPreview] = useState<LightboxImage | null>(null);
  if (attachments.length === 0) return null;

  const images = attachments.filter(
    (attachment): attachment is ChatAttachment & { data_url: string } =>
      attachment.kind === 'image' && typeof attachment.data_url === 'string',
  );
  const texts = attachments.filter(
    (attachment): attachment is ChatAttachment & { text_content: string } =>
      attachment.kind === 'text' && typeof attachment.text_content === 'string',
  );

  return (
    <div className="mb-2 flex flex-col gap-2">
      {images.length > 0 ? (
        <div className="flex flex-wrap gap-2">
          {images.map((image) => (
            <button
              key={image.id}
              type="button"
              aria-label={`查看图片 ${image.name}`}
              onClick={() => setPreview({ src: image.data_url, alt: image.name })}
              className="overflow-hidden rounded-xl border border-line transition-transform hover:scale-[1.02]"
            >
              <img
                src={image.data_url}
                alt={image.name}
                loading="lazy"
                className="size-24 object-cover"
              />
            </button>
          ))}
        </div>
      ) : null}
      {texts.map((file) => (
        <details
          key={file.id}
          className="rounded-xl border border-line bg-black/25 px-2.5 py-1.5 text-xs"
        >
          <summary className="flex cursor-pointer list-none items-center gap-1.5 text-fg-muted">
            <FileText size={14} aria-hidden="true" className="shrink-0" />
            <span className="truncate font-medium text-fg">{file.name}</span>
            <span className="ml-auto shrink-0 text-[0.6875rem] text-fg-faint">文本附件</span>
          </summary>
          <pre className="mt-1.5 max-h-48 overflow-auto rounded-lg bg-black/30 p-2 font-mono text-[0.6875rem] whitespace-pre-wrap text-fg-muted">
            {file.text_content}
          </pre>
        </details>
      ))}
      <ImageLightbox image={preview} onClose={() => setPreview(null)} />
    </div>
  );
}
