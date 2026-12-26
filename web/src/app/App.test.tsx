import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { App } from '@/app/App';
import { PREFS_STORAGE_KEY, readRouteFromLocation, usePrefsStore, useUiStore } from '@/shared/model/uiStore';

beforeEach(() => {
  window.history.replaceState(null, '', '/');
  useUiStore.setState({ route: readRouteFromLocation(), mobileDrawerOpen: false });
  localStorage.clear();
  usePrefsStore.setState({ allowStatusBarScripts: true });
});

afterEach(() => window.history.replaceState(null, '', '/'));

describe('App routing', () => {
  it('lands on the chat stage', () => {
    render(<App />);
    expect(screen.getByRole('textbox', { name: '输入消息' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '发送' })).toBeDisabled();
  });

  it('switches pages from the bottom tab bar and reflects it in the hash', async () => {
    render(<App />);
    // The same link exists in the desktop rail (hidden) and the phone tab bar.
    fireEvent.click(screen.getAllByRole('link', { name: '角色' })[0]!);

    expect(await screen.findByRole('heading', { level: 1, name: '角色' })).toBeInTheDocument();
    expect(window.location.hash).toBe('#/characters');
    expect(useUiStore.getState().route).toBe('/characters');
  });

  it('falls back to the default route for an unknown hash', async () => {
    window.history.replaceState(null, '', '#/nope');
    useUiStore.setState({ route: '/nope' });
    render(<App />);

    expect(await screen.findByRole('textbox', { name: '输入消息' })).toBeInTheDocument();
    expect(window.location.hash).toBe('#/chat');
  });

  it('keeps studio sub-sections in the URL', async () => {
    window.history.replaceState(null, '', '#/studio/regex');
    useUiStore.setState({ route: '/studio/regex' });
    render(<App />);

    expect(await screen.findByText('还没有正则规则')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: '正则' })).toHaveAttribute('aria-current', 'page');
  });
});

describe('settings', () => {
  it('persists the statusbar-script switch (default on)', async () => {
    window.history.replaceState(null, '', '#/settings');
    useUiStore.setState({ route: '/settings' });
    render(<App />);

    const toggle = await screen.findByRole('switch', { name: /允许状态栏脚本/ });
    expect(toggle).toHaveAttribute('aria-checked', 'true');

    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-checked', 'false');
    await waitFor(() => {
      expect(JSON.parse(localStorage.getItem(PREFS_STORAGE_KEY) ?? '{}')).toMatchObject({
        state: { allowStatusBarScripts: false },
      });
    });

    fireEvent.click(toggle);
    expect(usePrefsStore.getState().allowStatusBarScripts).toBe(true);
  });
});
