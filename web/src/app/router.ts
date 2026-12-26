import { useUiStore } from '@/shared/model/uiStore';

export type Section = 'chat' | 'characters' | 'studio' | 'connections' | 'settings';

const SECTIONS: readonly string[] = ['chat', 'characters', 'studio', 'connections', 'settings'];

export const DEFAULT_ROUTE = '/chat';

export interface Route {
  path: string;
  section: Section;
  /** Path segments after the section, still percent-encoded. */
  segments: string[];
}

const DEFAULT_ROUTE_MATCH: Route = { path: DEFAULT_ROUTE, section: 'chat', segments: [] };

function isSection(value: string): value is Section {
  return SECTIONS.includes(value);
}

/** `null` when the path does not belong to any section. */
export function matchRoute(path: string): Route | null {
  const [head, ...rest] = path.split('/').filter(Boolean);
  if (head === undefined || !isSection(head)) return null;
  return { path, section: head, segments: rest };
}

export const sectionHref = (section: Section): string => `#/${section}`;

export function useRoute(): Route {
  const path = useUiStore((state) => state.route);
  return matchRoute(path) ?? DEFAULT_ROUTE_MATCH;
}

export function useSection(): Section {
  return useRoute().section;
}

export interface PageProps {
  route: Route;
}
