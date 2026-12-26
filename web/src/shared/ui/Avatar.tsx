import { cn } from '@/shared/lib/cn';

export type AvatarSize = 'sm' | 'md' | 'lg';

const SIZE: Record<AvatarSize, { box: string; px: number }> = {
  sm: { box: 'size-7 text-xs', px: 28 },
  md: { box: 'size-9 text-sm', px: 36 },
  lg: { box: 'size-12 text-base', px: 48 },
};

export interface AvatarProps {
  name: string;
  /** Image URL; omitted or failed → initials on the brand gradient. */
  src?: string;
  size?: AvatarSize;
  className?: string;
}

/** Circular avatar; `alt=""` because the name always sits next to it. */
export function Avatar({ name, src, size = 'md', className }: AvatarProps) {
  const { box, px } = SIZE[size];
  return (
    <span className={cn('relative grid shrink-0 place-items-center overflow-hidden rounded-full bg-gradient-brand font-semibold text-white', box, className)}>
      <span aria-hidden="true">{Array.from(name)[0] ?? '?'}</span>
      {src ? (
        <img
          src={src}
          alt=""
          width={px}
          height={px}
          className="absolute inset-0 size-full object-cover"
          loading="lazy"
          decoding="async"
        />
      ) : null}
    </span>
  );
}
