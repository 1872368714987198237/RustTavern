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

/** 猫箱-style frosted bubble with one flattened corner on the speaker's side. */
export function MessageBubble({ side, name, avatar, tag, children, className }: MessageBubbleProps) {
  const mine = side === 'right';
  return (
    <div className={cn('flex w-full items-end gap-2', mine ? 'flex-row-reverse' : 'flex-row', className)}>
      {!mine ? <Avatar src={avatar} name={name ?? '?'} size="sm" className="mb-0.5 ring-1 ring-white/15" /> : null}
      <div className={cn('flex min-w-0 max-w-[84%] flex-col sm:max-w-[72%]', mine ? 'items-end' : 'items-start')}>
        {!mine && name ? (
          <div className="mb-1 flex items-center gap-1.5 px-1">
            <span className="text-xs font-medium text-white/80 [text-shadow:var(--shadow-text)]">{name}</span>
            {tag ? <Pill size="xs" tone="rose">{tag}</Pill> : null}
          </div>
        ) : null}
        <div
          className={cn(
            'rounded-2xl border border-line px-3.5 py-2.5 text-[0.9375rem] text-fg backdrop-blur-xl',
            'shadow-[0_4px_16px_rgb(0_0_0/18%)]',
            mine ? 'rounded-tr-lg bg-[rgb(78_66_150/55%)]' : 'rounded-tl-lg bg-glass-bubble',
          )}
        >
          <div className="mes_text">{children}</div>
        </div>
      </div>
    </div>
  );
}
