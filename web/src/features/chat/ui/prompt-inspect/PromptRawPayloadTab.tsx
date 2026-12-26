import { Check, Copy } from 'lucide-react';
import { useState } from 'react';
import { Button } from '@/shared/ui/Button';
import { EmptyState } from '@/shared/ui/EmptyState';
import { copyText } from '../../lib/copyText';

export interface PromptRawPayloadTabProps {
  /** The sanitized body sent to OpenAI / Claude / Gemini. */
  payload: unknown;
  /** `wire_payload_preview` is absent (older backend). */
  absent: boolean;
}

/** Formatted JSON of the exact wire payload, with one-click full copy. */
export function PromptRawPayloadTab({ payload, absent }: PromptRawPayloadTabProps) {
  const [copied, setCopied] = useState(false);
  if (absent) {
    return <EmptyState title="后端尚未提供 Payload 预览" description="升级服务端后，这里会显示发往模型 API 的完整请求体。" />;
  }
  const json = JSON.stringify(payload, null, 2);

  return (
    <div className="flex flex-col gap-2" role="tabpanel" aria-label="原始 API Payload">
      <div className="flex items-center justify-end">
        <Button
          size="sm"
          variant="secondary"
          onClick={() => {
            copyText(json);
            setCopied(true);
          }}
        >
          {copied ? <Check size={14} aria-hidden="true" /> : <Copy size={14} aria-hidden="true" />}
          {copied ? '已复制' : '复制完整 JSON'}
        </Button>
      </div>
      <pre className="max-h-[60vh] overflow-auto rounded-2xl bg-black/25 p-3 font-mono text-xs leading-relaxed text-fg">{json}</pre>
    </div>
  );
}
