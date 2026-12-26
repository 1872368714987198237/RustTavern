import { useState } from 'react';
import { MessageCircle, Pencil } from 'lucide-react';
import {
  characterAvatarUrl,
  characterHue,
  characterMonogram,
  characterSubtitle,
  type CharacterSummary,
} from '@/entities/character';
import { cn } from '@/shared/lib/cn';
import { Button, GlassCard, IconButton, Pill, PortraitArt } from '@/shared/ui';

export interface CharacterArtProps {
  character: Pick<CharacterSummary, 'name' | 'avatar'>;
  className?: string;
  monogramClassName?: string;
}

/** Portrait image with graceful fallback to the gradient monogram artwork. */
export function CharacterArt({ character, className, monogramClassName }: CharacterArtProps) {
  const [failedSrc, setFailedSrc] = useState<string | null>(null);
  const src = characterAvatarUrl(character.avatar);
  const showImage = src !== null && failedSrc !== src;
  return (
    <span className={cn('relative block overflow-hidden', className)}>
      <PortraitArt hue={characterHue(character.name)} className="absolute inset-0" />
      {showImage ? (
        <img
          src={src}
          alt=""
          loading="lazy"
          decoding="async"
          className="absolute inset-0 size-full object-cover"
          onError={() => setFailedSrc(src)}
        />
      ) : (
        <span
          aria-hidden="true"
          className={cn(
            'absolute inset-0 grid place-items-center font-bold text-white/85 drop-shadow-[0_2px_12px_rgb(0_0_0/45%)]',
            monogramClassName ?? 'text-5xl',
          )}
        >
          {characterMonogram(character.name)}
        </span>
      )}
    </span>
  );
}

export interface CharacterCardProps {
  character: CharacterSummary;
  onOpen: (character: CharacterSummary) => void;
  onStartChat: (character: CharacterSummary) => void;
}

/** Tavo-style large portrait card: artwork, name, tags and chat/edit actions. */
export function CharacterCard({ character, onOpen, onStartChat }: CharacterCardProps) {
  const visibleTags = character.tags.slice(0, 3);
  const extraTags = character.tags.length - visibleTags.length;
  return (
    <GlassCard className="group flex h-full flex-col overflow-hidden transition-transform duration-300 ease-out-soft hover:-translate-y-1">
      <button
        type="button"
        onClick={() => onOpen(character)}
        aria-label={`查看 ${character.name}`}
        className="relative block aspect-[3/4] w-full overflow-hidden text-left"
      >
        <CharacterArt
          character={character}
          className="absolute inset-0 transition-transform duration-500 ease-out-soft group-hover:scale-[1.05]"
        />
        <span className="absolute inset-x-0 bottom-0 block bg-linear-to-t from-[rgb(11_12_16/94%)] via-[rgb(11_12_16/55%)] to-transparent px-3 pt-12 pb-3">
          <span className="block truncate text-base font-semibold text-fg">{character.name}</span>
          <span className="mt-0.5 line-clamp-2 block text-xs text-fg-muted">
            {characterSubtitle(character)}
          </span>
          {character.tags.length > 0 ? (
            <span className="mt-2 flex flex-wrap gap-1">
              {visibleTags.map((tag) => (
                <Pill key={tag} size="xs">
                  {tag}
                </Pill>
              ))}
              {extraTags > 0 ? <Pill size="xs">+{extraTags}</Pill> : null}
            </span>
          ) : null}
        </span>
      </button>
      <div className="mt-auto flex items-center gap-1.5 p-2.5">
        <Button size="sm" className="min-w-0 flex-1" onClick={() => onStartChat(character)}>
          <MessageCircle size={15} aria-hidden="true" />
          开始聊天
        </Button>
        <IconButton label={`编辑 ${character.name}`} size="sm" onClick={() => onOpen(character)}>
          <Pencil size={16} aria-hidden="true" />
        </IconButton>
      </div>
    </GlassCard>
  );
}
