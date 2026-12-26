import type { CSSProperties } from 'react';
import { cn } from '@/shared/lib/cn';
import './portrait-art.css';

export interface PortraitArtProps {
  /** Base hue of the gradient artwork, 0–360. */
  hue: number;
  className?: string;
}

/** Decorative stand-in for missing character artwork (gradient + bust silhouette). */
export function PortraitArt({ hue, className }: PortraitArtProps) {
  return (
    <span aria-hidden="true" className={cn('portrait-art', className)} style={{ '--hue': hue } as CSSProperties}>
      <span />
    </span>
  );
}
