import type { LucideIcon } from 'lucide-react';

export type PaletteGroup = 'navigation' | 'characters' | 'actions';

export interface PaletteItem {
  id: string;
  group: PaletteGroup;
  label: string;
  hint?: string;
  keywords?: string;
  Icon: LucideIcon;
  run: () => void | Promise<void>;
}

export const GROUP_LABEL: Record<PaletteGroup, string> = {
  navigation: '导航',
  characters: '角色',
  actions: '快捷操作',
};

/** Case-insensitive substring match over label, hint, keywords and group label. */
export function filterPaletteItems(
  items: readonly PaletteItem[],
  query: string,
): PaletteItem[] {
  const needle = query.trim().toLocaleLowerCase();
  if (!needle) return [...items];
  return items.filter((item) =>
    [item.label, item.hint ?? '', item.keywords ?? '', GROUP_LABEL[item.group]]
      .join('\n')
      .toLocaleLowerCase()
      .includes(needle),
  );
}
