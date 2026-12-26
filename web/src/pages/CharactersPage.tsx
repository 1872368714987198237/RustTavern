import { Plus } from 'lucide-react';
import { PageFrame } from './PageFrame';
import { Pill } from '@/shared/ui/Pill';
import { PortraitArt } from '@/shared/ui/PortraitArt';
import { Button } from '@/shared/ui/Button';
import { DEMO_CHARACTERS, demoNotice, type DemoCharacter } from './demoData';
import type { PageProps } from '@/app/router';

function CharacterCard({ character }: { character: DemoCharacter }) {
  return (
    <a
      href="#/chat"
      aria-label={`打开 ${character.name}`}
      className="group relative block aspect-[3/4] overflow-hidden rounded-2xl border border-line bg-card transition-transform duration-300 ease-out-soft hover:-translate-y-1"
    >
      <PortraitArt
        hue={character.hue}
        className="absolute inset-0 transition-transform duration-500 ease-out-soft group-hover:scale-[1.05]"
      />
      <div className="absolute inset-x-0 bottom-0 bg-linear-to-t from-[rgb(11_12_16/94%)] via-[rgb(11_12_16/55%)] to-transparent px-3 pt-12 pb-3">
        <h2 className="text-base font-semibold text-fg">{character.name}</h2>
        <p className="mt-0.5 line-clamp-2 text-xs text-fg-muted">{character.tagline}</p>
        <div className="mt-2 flex flex-wrap gap-1">
          {character.tags.map((tag) => (
            <Pill key={tag} size="xs">
              {tag}
            </Pill>
          ))}
        </div>
      </div>
    </a>
  );
}

/** Page slot: Tavo-style large portrait cards with name and tags. */
export default function CharactersPage(_props: PageProps) {
  return (
    <PageFrame
      title="角色"
      description="选择一位角色开始聊天"
      actions={
        <Button size="sm" onClick={() => demoNotice('导入角色')}>
          <Plus size={16} aria-hidden="true" />
          导入角色
        </Button>
      }
    >
      <ul className="grid grid-cols-2 gap-3 sm:grid-cols-3 xl:grid-cols-4 2xl:grid-cols-5">
        {DEMO_CHARACTERS.map((character) => (
          <li key={character.name}>
            <CharacterCard character={character} />
          </li>
        ))}
      </ul>
    </PageFrame>
  );
}
