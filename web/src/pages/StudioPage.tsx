import { useState } from 'react';
import { Plus, Sparkles } from 'lucide-react';
import { PageFrame } from './PageFrame';
import { Button } from '@/shared/ui/Button';
import { Drawer } from '@/shared/ui/Drawer';
import { EmptyState } from '@/shared/ui/EmptyState';
import { GlassCard } from '@/shared/ui/GlassCard';
import { ListRow } from '@/shared/ui/ListRow';
import { SegmentedNav, type SegmentedItem } from '@/shared/ui/SegmentedNav';
import { ToggleRow } from '@/shared/ui/ToggleRow';
import type { PageProps } from '@/app/router';
import { DEMO_PRESET_NAMES, DEMO_PRESET_ROWS, demoNotice } from './demoData';

type StudioSection = 'worldinfo' | 'presets' | 'regex' | 'quickreplies';

const SECTIONS: readonly { id: StudioSection; label: string; href: string }[] = [
  { id: 'worldinfo', label: '世界书', href: '#/studio/worldinfo' },
  { id: 'presets', label: '预设', href: '#/studio/presets' },
  { id: 'regex', label: '正则', href: '#/studio/regex' },
  { id: 'quickreplies', label: '快捷回复', href: '#/studio/quickreplies' },
];

const EMPTY: Record<Exclude<StudioSection, 'presets'>, string> = {
  worldinfo: '还没有世界书',
  regex: '还没有正则规则',
  quickreplies: '还没有快捷回复',
};

function isStudioSection(raw: string | undefined): raw is StudioSection {
  return (SECTIONS as readonly { id: string }[]).some((item) => item.id === raw);
}

function PresetEditor() {
  const [rows, setRows] = useState(DEMO_PRESET_ROWS);
  return (
    <GlassCard className="divide-y divide-line overflow-hidden">
      {rows.map((row) => (
        <ToggleRow
          key={row.id}
          title={row.label}
          checked={row.on}
          onCheckedChange={(on) => setRows((previous) => previous.map((item) => (item.id === row.id ? { ...item, on } : item)))}
        />
      ))}
    </GlassCard>
  );
}

/** Page slot: 世界书 · 预设 · 正则 · 快捷回复, with the Tavo-style editor drawer. */
export default function StudioPage({ route }: PageProps) {
  const [editing, setEditing] = useState<string | null>(null);
  const [raw] = route.segments;
  const section: StudioSection = isStudioSection(raw) ? raw : 'presets';
  const items: SegmentedItem[] = SECTIONS.map((item) => ({ ...item, active: item.id === section }));

  return (
    <PageFrame
      title="创作"
      description="世界书、预设、正则与快捷回复都在服务端运行"
      bar={<SegmentedNav items={items} label="创作分区" />}
    >
      {section === 'presets' ? (
        <GlassCard className="divide-y divide-line overflow-hidden">
          {DEMO_PRESET_NAMES.map((name) => (
            <ListRow key={name} title={name} description="chat_completion" onClick={() => setEditing(name)} />
          ))}
        </GlassCard>
      ) : (
        <EmptyState
          icon={<Sparkles size={22} aria-hidden="true" />}
          title={EMPTY[section]}
          description="接入功能后在这里创建和编辑。"
          action={
            <Button size="sm" onClick={() => demoNotice('新建')}>
              <Plus size={16} aria-hidden="true" />
              新建
            </Button>
          }
        />
      )}

      <Drawer
        open={editing !== null}
        onClose={() => setEditing(null)}
        onSave={() => {
          demoNotice('保存预设');
          setEditing(null);
        }}
        title={editing ? `编辑预设 · ${editing}` : '编辑预设'}
        footer={
          <Button
            variant="secondary"
            size="sm"
            onClick={() => demoNotice('新建预设')}
          >
            <Plus size={16} aria-hidden="true" />
            新建预设
          </Button>
        }
      >
        <PresetEditor />
      </Drawer>
    </PageFrame>
  );
}
