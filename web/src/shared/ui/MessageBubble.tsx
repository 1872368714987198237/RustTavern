import type { ReactNode } from 'react';
import { cn } from '@/shared/lib/cn';
import { Avatar } from './Avatar';
import { Pill } from './Pill';
import './portrait-art.css';

export type MessageSide = 'left' | 'right';

export interface MessageBubbleProps {
  /** `left` = character, `right` = user. */
  side: MessageSide;
  name?: string;
  avatar?: string;
  tag?: string;
  /** Message content; server-rendered HTML goes inside `.mes_text`. */
  children: ReactNode;
  className?: string;
}

/** Refined Maoxiang-style frosted bubble with crisp contrast in both dark and light themes. */
export function MessageBubble({ side, name, avatar, tag, children, className }: MessageBubbleProps) {
  const mine = side === 'right';
  return (
    <div className={cn('flex w-full items-end gap-2.5', mine ? 'flex-row-reverse' : 'flex-row', className)}>
      {!mine ? <Avatar src={avatar} name={name ?? '?'} size="sm" className="mb-0.5 ring-1 ring-line-strong" /> : null}
      <div className={cn('flex min-w-0 max-w-[88%] flex-col sm:max-w-[74%]', mine ? 'items-end' : 'items-start')}>
        {!mine && name ? (
          <div className="mb-1 flex items-center gap-1.5 px-1">
            <span className="text-xs font-medium text-fg/85 [text-shadow:var(--shadow-text)]">{name}</span>
            {tag ? <Pill size="xs" tone="rose">{tag}</Pill> : null}
          </div>
        ) : null}
        <div
          className={cn(
            'rounded-2xl border px-4 py-3 text-[0.9375rem] leading-relaxed text-fg backdrop-blur-xl',
            'shadow-[0_2px_12px_rgb(0_0_0/14%)]',
            mine
              ? 'rounded-tr-md border-bubble-user-border bg-bubble-user'
              : 'rounded-tl-md border-line bg-glass-bubble',
          )}
        >
          <div className="mes_text">{children}</div>
        </div>
      </div>
    </div>
  );
}
