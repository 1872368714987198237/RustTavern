/**
 * Fine-grained UI stores: one small Zustand store per concern, never one
 * global tree (a streaming delta must not re-render unrelated screens).
 */
import { create } from 'zustand';
import { createJSONStorage, persist } from 'zustand/middleware';

const DEFAULT_ROUTE = '/chat';

/** The hash is the navigation source of truth: `#/chat`, `#/studio/presets`, … */
export function readRouteFromLocation(): string {
  const raw = window.location.hash.replace(/^#/, '');
  return raw.startsWith('/') ? raw : DEFAULT_ROUTE;
}

interface UiState {
  route: string;
  mobileDrawerOpen: boolean;
  /** Pushes a history entry (`window.location.hash = …`). */
  setRoute: (route: string) => void;
  /** Replaces the current entry, for normalising an unknown route. */
  replaceRoute: (route: string) => void;
  openMobileDrawer: () => void;
  closeMobileDrawer: () => void;
}

export const useUiStore = create<UiState>((set) => ({
  route: readRouteFromLocation(),
  mobileDrawerOpen: false,
  setRoute: (route) => {
    if (window.location.hash !== `#${route}`) window.location.hash = route;
  },
  replaceRoute: (route) => {
    window.history.replaceState(null, '', `#${route}`);
    set({ route });
  },
  openMobileDrawer: () => set({ mobileDrawerOpen: true }),
  closeMobileDrawer: () => set({ mobileDrawerOpen: false }),
}));

// Tab click, link, back/forward: everything lands here, and any navigation closes the drawer.
window.addEventListener('hashchange', () =>
  useUiStore.setState({ route: readRouteFromLocation(), mobileDrawerOpen: false }),
);

/* ── Toasts ──────────────────────────────────────────────────────────────── */

export type ToastKind = 'info' | 'success' | 'warning' | 'error';

export interface Toast {
  id: number;
  kind: ToastKind;
  title: string;
  description?: string;
}

const TOAST_DURATION_MS: Record<ToastKind, number> = {
  info: 4000,
  success: 3000,
  warning: 5000,
  error: 7000,
};
const MAX_VISIBLE_TOASTS = 4;

export interface ToastOptions {
  description?: string;
  /** `0` keeps the toast until dismissed. */
  duration?: number;
}

interface ToastState {
  toasts: Toast[];
  push: (toast: Omit<Toast, 'id'> & ToastOptions) => number;
  dismiss: (id: number) => void;
}

let nextToastId = 1;
const timers = new Map<number, ReturnType<typeof setTimeout>>();

export const useToastStore = create<ToastState>((set, get) => ({
  toasts: [],
  push: (toast) => {
    const id = nextToastId++;
    set({ toasts: [...get().toasts, { ...toast, id }].slice(-MAX_VISIBLE_TOASTS) });
    const duration = toast.duration ?? TOAST_DURATION_MS[toast.kind];
    if (duration > 0) timers.set(id, setTimeout(() => get().dismiss(id), duration));
    return id;
  },
  dismiss: (id) => {
    const timer = timers.get(id);
    if (timer) {
      clearTimeout(timer);
      timers.delete(id);
    }
    set({ toasts: get().toasts.filter((toast) => toast.id !== id) });
  },
}));

const pushToast =
  (kind: ToastKind) =>
  (title: string, options?: ToastOptions): number =>
    useToastStore.getState().push({ kind, title, ...options });

export const toast = {
  info: pushToast('info'),
  success: pushToast('success'),
  warning: pushToast('warning'),
  error: pushToast('error'),
  dismiss: (id: number) => useToastStore.getState().dismiss(id),
};

/* ── Persisted preferences ───────────────────────────────────────────────── */

export const PREFS_STORAGE_KEY = 'rusttavern.prefs';

export type Theme = 'dark' | 'light';

const THEME_BG: Record<Theme, string> = { dark: '#0b0c10', light: '#f5f6fa' };

/** Applies theme tokens (`data-theme`) and browser chrome colors to `<html>`. */
export function applyTheme(theme: Theme): void {
  const root = document.documentElement;
  root.dataset.theme = theme;
  root.style.colorScheme = theme;
  root.style.background = THEME_BG[theme];
  const scheme = document.querySelector<HTMLMetaElement>('meta[name="color-scheme"]');
  if (scheme) scheme.content = theme;
  const themeColor = document.querySelector<HTMLMetaElement>('meta[name="theme-color"]');
  if (themeColor) themeColor.content = THEME_BG[theme];
}

interface Prefs {
  /** Run scripts inside HTML code blocks (statusbar runtime). Default on. */
  allowStatusBarScripts: boolean;
  setAllowStatusBarScripts: (value: boolean) => void;
  theme: Theme;
  setTheme: (theme: Theme) => void;
  toggleTheme: () => void;
}

export const usePrefsStore = create<Prefs>()(
  persist(
    (set, get) => ({
      allowStatusBarScripts: true,
      setAllowStatusBarScripts: (value) => set({ allowStatusBarScripts: value }),
      theme: 'dark',
      setTheme: (theme) => set({ theme }),
      toggleTheme: () => set({ theme: get().theme === 'dark' ? 'light' : 'dark' }),
    }),
    {
      name: PREFS_STORAGE_KEY,
      version: 1,
      storage: createJSONStorage(() => localStorage),
      partialize: (state) => ({
        allowStatusBarScripts: state.allowStatusBarScripts,
        theme: state.theme,
      }),
    },
  ),
);
