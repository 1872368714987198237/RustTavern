import type { CharacterSummary } from '@/entities/character';
import { CharacterCard } from './CharacterCard';

export interface CharacterGridProps {
  characters: readonly CharacterSummary[];
  onOpen: (character: CharacterSummary) => void;
  onStartChat: (character: CharacterSummary) => void;
}

/** Responsive portrait grid: 2 columns on phones, up to 5 on wide desktops. */
export function CharacterGrid({ characters, onOpen, onStartChat }: CharacterGridProps) {
  return (
    <ul
      aria-label="角色列表"
      className="grid grid-cols-2 gap-3 sm:grid-cols-3 xl:grid-cols-4 2xl:grid-cols-5"
    >
      {characters.map((character) => (
        <li key={character.name} className="min-w-0">
          <CharacterCard character={character} onOpen={onOpen} onStartChat={onStartChat} />
        </li>
      ))}
    </ul>
  );
}
