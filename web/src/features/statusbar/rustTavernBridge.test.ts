import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import vm from 'node:vm';
import {
  buildPreludeScript,
  createRustTavernGlobal,
  installHostGlobals,
  publishRustTavernState,
  resetEventBusForTests,
  resetHostContext,
  resetRustTavernForTests,
  RUSTTAVERN_REACTION_MODE_EVENT,
  RUSTTAVERN_STATE_EVENT,
  RUSTTAVERN_WIDGET_EVENT,
} from './index';

beforeEach(() => {
  resetEventBusForTests();
  resetHostContext();
  resetRustTavernForTests(window);
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('RustTavern statusbar bridge', () => {
  it('installs window.RustTavern, dispatches widget events and resolves graceful no-ops', async () => {
    installHostGlobals(window);
    const bridge = window.RustTavern;
    expect(bridge).toBeDefined();
    if (!bridge) throw new Error('RustTavern missing');
    expect('Mvu' in window).toBe(false);
    expect(Reflect.get(window, 'Mvu')).toBeUndefined();

    // No listener: resolves null without throwing.
    await expect(
      bridge.reportEvent({ source: 'blackjack', event: 'round_settled', summary: 'no listener' }),
    ).resolves.toBeNull();

    const received: Array<{ source: string; event: string; summary: string; id: string }> = [];
    const listener = (event: Event) => {
      const detail = (event as CustomEvent<{ source: string; event: string; summary: string; id: string; acknowledge: (ack?: { recorded: boolean }) => void }>).detail;
      received.push(detail);
      detail.acknowledge({ recorded: true });
    };
    window.addEventListener(RUSTTAVERN_WIDGET_EVENT, listener);
    try {
      const ack = await bridge.reportEvent({
        source: 'blackjack',
        event: 'round_settled',
        summary: '一局结束',
        statePatch: { blackjack: { chips: 1100 } },
        reaction: 'queue',
      });
      expect(ack).toMatchObject({ recorded: true });
      expect(received).toHaveLength(1);
      expect(received[0]).toMatchObject({
        source: 'blackjack',
        event: 'round_settled',
        summary: '一局结束',
      });
      expect(received[0]?.id).toMatch(/^rt-widget-/);
    } finally {
      window.removeEventListener(RUSTTAVERN_WIDGET_EVENT, listener);
    }
  });

  it('validation fails fast for malformed payloads and reaction modes', () => {
    const bridge = createRustTavernGlobal(window);
    expect(() =>
      bridge.reportEvent({ source: '', event: 'x', summary: 'y' }),
    ).toThrow(/source/);
    expect(() =>
      bridge.reportEvent({ source: 'x', event: 'y', summary: 'z', reaction: 'loud' as never }),
    ).toThrow(/回应模式/);
    expect(() => bridge.setReactionMode('bogus' as never)).toThrow(/回应模式/);

    const modes: string[] = [];
    const listener = (event: Event) => modes.push((event as CustomEvent<{ mode: string }>).detail.mode);
    window.addEventListener(RUSTTAVERN_REACTION_MODE_EVENT, listener);
    try {
      bridge.setReactionMode('auto');
      bridge.setReactionMode('silent');
    } finally {
      window.removeEventListener(RUSTTAVERN_REACTION_MODE_EVENT, listener);
    }
    expect(modes).toEqual(['auto', 'silent']);
  });

  it('reads cached state, publishes state changes and cleans up subscriptions', () => {
    const bridge = createRustTavernGlobal(window);
    expect(bridge.getState()).toEqual({});
    const seen: Array<Record<string, unknown>> = [];
    const domSeen: unknown[] = [];
    const stop = bridge.onStateChange((state) => seen.push(state));
    const domListener = (event: Event) => domSeen.push((event as CustomEvent).detail);
    window.addEventListener(RUSTTAVERN_STATE_EVENT, domListener);
    try {
      publishRustTavernState({ blackjack: { chips: 900, rounds: 1 } });
      expect(bridge.getState()).toEqual({ blackjack: { chips: 900, rounds: 1 } });
      expect(seen).toHaveLength(1);
      expect(domSeen).toHaveLength(1);
      stop();
      publishRustTavernState({ blackjack: { chips: 1000, rounds: 2 } });
      expect(seen).toHaveLength(1);
      expect(domSeen).toHaveLength(2);
    } finally {
      stop();
      window.removeEventListener(RUSTTAVERN_STATE_EVENT, domListener);
    }
  });

  it('aliases RustTavern inside the prelude iframe and unsubscribes on iframe cleanup', async () => {
    installHostGlobals(window);
    const iframeWindow: Record<string, unknown> = {
      parent: window,
      location: { reload: vi.fn() },
      postMessage: vi.fn(),
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      requestAnimationFrame: (fn: () => void) => {
        fn();
        return 1;
      },
      setTimeout: () => 0,
      clearTimeout: () => {},
      console,
      document: { documentElement: { scrollHeight: 10 }, body: { scrollHeight: 10 } },
    };
    iframeWindow.window = iframeWindow;
    const context = vm.createContext(iframeWindow);
    vm.runInContext(buildPreludeScript({ iframeName: 'TH-message--3--0', messageId: 3 }), context);
    expect(vm.runInContext('typeof RustTavern', context)).toBe('object');
    expect(vm.runInContext('typeof RustTavern.reportEvent', context)).toBe('function');
    expect(vm.runInContext('typeof Mvu', context)).toBe('undefined');

    publishRustTavernState({ blackjack: { chips: 1200 } });
    expect(vm.runInContext('RustTavern.getState().blackjack.chips', context)).toBe(1200);

    const received: Array<Record<string, unknown>> = [];
    vm.runInContext(
      'window.__stateStop = RustTavern.onStateChange(function (state) { window.__seen = state; });',
      context,
    );
    publishRustTavernState({ blackjack: { chips: 1300 } });
    expect(iframeWindow.__seen).toEqual({ blackjack: { chips: 1300 } });

    // Manually fire the iframe prelude handlers to run cleanup.
    for (const handler of (iframeWindow.addEventListener as unknown as { mock?: { calls: Array<[string, () => void]> } }).mock?.calls ?? []) {
      if (handler[0] === 'pagehide') handler[1]();
    }
    publishRustTavernState({ blackjack: { chips: 1400 } });
    expect(iframeWindow.__seen).toEqual({ blackjack: { chips: 1300 } });
    expect(received).toEqual([]);
  });
});
