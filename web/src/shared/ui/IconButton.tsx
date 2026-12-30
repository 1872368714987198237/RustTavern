import type { ComponentProps, ReactNode } from 'react';
import { cn } from '@/shared/lib/cn';

export type IconButtonSize = 'sm' | 'md';
export type IconButtonTone = 'glass' | 'ghost' | 'accent';

const SIZE: Record<IconButtonSize, string> = {
  sm: 'size-10 sm:size-9',
  md: 'size-11',
};

const TONE: Record<IconButtonTone, string> = {
  glass: 'glass text-fg hover:bg-surface-hover active:bg-surface-active',
  ghost: 'text-fg-muted hover:bg-surface-hover active:bg-surface-active hover:text-fg',
  accent: 'bg-accent-soft text-accent-hover hover:bg-accent/25 active:bg-accent/32',
};

export interface IconButtonProps extends Omit<ComponentProps<'button'>, 'children'> {
  /** Required: accessible name of an icon-only control. */
  label: string;
  children: ReactNode;
  size?: IconButtonSize;
  tone?: IconButtonTone;
}

export function IconButton({
  label,
  children,
  size = 'md',
  tone = 'ghost',
  className,
  type = 'button',
  ...rest
}: IconButtonProps) {
  return (
    <button
      type={type}
      aria-label={label}
      title={label}
      className={cn(
        'grid shrink-0 place-items-center rounded-full transition-[background-color,color,transform] duration-150',
        'ease-out hover:active:scale-95 disabled:pointer-events-none disabled:opacity-40',
        SIZE[size],
        TONE[tone],
        className,
      )}
      {...rest}
    >
      {children}
    </button>
  );
}
