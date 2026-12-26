import { lazy, Suspense, useEffect, type ComponentType, type ReactNode } from 'react';
import { Spinner } from '@/shared/ui/Button';
import { useUiStore } from '@/shared/model/uiStore';
import { AppProviders } from '@/app/providers/AppProviders';
import { DEFAULT_ROUTE, matchRoute, useRoute, type Section } from '@/app/router';
import { AppShell, type ShellList } from '@/app/layout/AppShell';
import { CommandPalette } from '@/app/layout/CommandPalette';
import { RemoteChangeBanner } from '@/app/providers/RemoteChangeBanner';
import { useGlobalSyncEvents } from '@/app/providers/useGlobalSyncEvents';
import { ChatListPanel } from '@/pages/chat/ChatListPanel';
import { ChatPage } from '@/pages/chat/ChatPage';

const CharactersPage = lazy(() => import('@/pages/CharactersPage'));
const StudioPage = lazy(() => import('@/pages/StudioPage'));
const ConnectionsPage = lazy(() => import('@/pages/ConnectionsPage'));
const SettingsPage = lazy(() => import('@/pages/SettingsPage'));

/** Route-level pages. Only Chat is eager; it is the landing screen. */
const PAGES: Record<Section, ComponentType> = {
  chat: ChatPage,
  characters: CharactersPage,
  studio: StudioPage,
  connections: ConnectionsPage,
  settings: SettingsPage,
};

/** The middle column of each section; `undefined` gives the page the full width. */
function sectionList(section: Section, list: ReactNode): ShellList | undefined {
  return section === 'chat' ? { title: '聊天', content: list } : undefined;
}

function PageFallback() {
  return (
    <div className="grid h-full place-items-center text-fg-muted">
      <Spinner className="size-6" />
    </div>
  );
}

function Root() {
  const path = useUiStore((state) => state.route);
  const replaceRoute = useUiStore((state) => state.replaceRoute);
  const route = useRoute();
  const known = matchRoute(path) !== null;
  useGlobalSyncEvents();

  // Unknown or missing hash → land on the default route without adding a history entry.
  useEffect(() => {
    if (!known) replaceRoute(DEFAULT_ROUTE);
  }, [known, replaceRoute]);

  const Page = PAGES[route.section];
  return (
    <AppShell list={sectionList(route.section, <ChatListPanel />)}>
      <Suspense fallback={<PageFallback />}>
        <Page />
      </Suspense>
    </AppShell>
  );
}

export function App() {
  return (
    <AppProviders>
      <Root />
      <CommandPalette />
      <RemoteChangeBanner />
    </AppProviders>
  );
}
