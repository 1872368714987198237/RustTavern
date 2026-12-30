import type { ComponentProps } from 'react';
import { cn } from '@/shared/lib/cn';

/** For elements that must be a `button` or `a` rather than a `div`. */
export const glassCardClassName = (className?: string): string =>
  cn('rounded-2xl border border-line bg-card/90 shadow-card backdrop-blur-md', className);

export type GlassCardProps = ComponentProps<'div'>;

/** Frosted surface with a 1px hairline: the base of every card, list and panel. */
export function GlassCard({ className, ...rest }: GlassCardProps) {
  return <div className={glassCardClassName(className)} {...rest} />;
}
