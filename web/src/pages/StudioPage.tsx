import { ExtensionsPanel } from '@/features/extensions';
import { PersonasPanel } from '@/features/personas';
import { PresetsPanel } from '@/features/presets';
import { RegexPanel } from '@/features/regex';
import { WorldInfoPanel } from '@/features/worldinfo';
import { PageFrame, SegmentedNav, type SegmentedItem } from '@/shared/ui';
import { useUiStore } from '@/shared/model/uiStore';

type StudioSection = 'worldinfo' | 'presets' | 'regex' | 'personas' | 'extensions';

const SECTIONS: readonly { id: StudioSection; label: string; href: string }[] = [
  { id: 'worldinfo', label: '世界书', href: '#/studio/worldinfo' },
  { id: 'presets', label: '预设', href: '#/studio/presets' },
  { id: 'regex', label: '正则', href: '#/studio/regex' },
  { id: 'personas', label: '人设', href: '#/studio/personas' },
  { id: 'extensions', label: '扩展', href: '#/studio/extensions' },
];

function sectionFromRoute(route: string): StudioSection {
  const raw = route.split('/').filter(Boolean)[1];
  return SECTIONS.find((item) => item.id === raw)?.id ?? 'presets';
}

/** Studio: world info, chat-completion presets, regex, personas and extensions. */
export default function StudioPage() {
  const route = useUiStore((state) => state.route);
  const section = sectionFromRoute(route);
  const items: SegmentedItem[] = SECTIONS.map((item) => ({
    ...item,
    active: item.id === section,
  }));

  return (
    <PageFrame
      title="创作"
      description="世界书、预设、正则与人设都在服务端运行"
      bar={<SegmentedNav items={items} label="创作分区" />}
    >
      {section === 'worldinfo' ? <WorldInfoPanel /> : null}
      {section === 'presets' ? <PresetsPanel /> : null}
      {section === 'regex' ? <RegexPanel /> : null}
      {section === 'personas' ? <PersonasPanel /> : null}
      {section === 'extensions' ? <ExtensionsPanel /> : null}
    </PageFrame>
  );
}
