import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { usePrefsStore } from '@/shared/model/uiStore';
import { StatusBarFrame } from './ui/StatusBarFrame';
import {
  eventOnForOwner,
  listenerCount,
  resetEventBusForTests,
  resetHostContext,
  STATUS_BAR_RESIZE_MESSAGE,
} from './index';

const SOURCE = '<!doctype html><html><head><title>状态栏</title></head><body><h1>黑杰克</h1><script>console.log("hi")</script></body></html>';

const writeText = vi.fn(async (_text: string) => {});

beforeEach(() => {
  resetEventBusForTests();
  resetHostContext();
  usePrefsStore.setState({ allowStatusBarScripts: true });
  writeText.mockClear();
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
});

afterEach(() => {
  Reflect.deleteProperty(navigator, 'clipboard');
});

describe('StatusBarFrame', () => {
  it('renders a non-sandboxed same-origin iframe with the prelude injected', () => {
    render(<StatusBarFrame source={SOURCE} messageId={5} title="测试状态栏" iframeName="TH-message--5--0" />);
    const iframe = screen.getByTitle('测试状态栏');
    expect(iframe.tagName).toBe('IFRAME');
    expect(iframe).not.toHaveAttribute('sandbox');
    const srcdoc = iframe.getAttribute('srcdoc') ?? '';
    expect(srcdoc).toContain('__RUSTTAVERN_STATUS_BAR__');
    expect(srcdoc).toContain('"TH-message--5--0"');
    expect(srcdoc).toContain('rusttavern_statusbar_resize');
    expect(srcdoc).toContain('console.log("hi")');
    expect(srcdoc.indexOf('<script>')).toBeLessThan(srcdoc.indexOf('<h1>'));
    expect(screen.getByRole('button', { name: '预览' })).toHaveAttribute('aria-pressed', 'true');
  });

  it('switches between preview and source without losing the source', () => {
    const { container } = render(<StatusBarFrame source={SOURCE} messageId={5} title="测试状态栏" iframeName="TH-message--5--0" />);
    fireEvent.click(screen.getByRole('button', { name: '源码' }));

    expect(screen.queryByTitle('测试状态栏')).not.toBeInTheDocument();
    expect(container.querySelector('pre code')?.textContent).toBe(SOURCE);
    expect(screen.getByRole('button', { name: '源码' })).toHaveAttribute('aria-pressed', 'true');

    fireEvent.click(screen.getByRole('button', { name: '预览' }));
    expect(screen.getByTitle('测试状态栏').tagName).toBe('IFRAME');
  });

  it('copies the source and reloads the iframe on demand', async () => {
    render(<StatusBarFrame source={SOURCE} messageId={5} title="测试状态栏" iframeName="TH-message--5--0" />);
    fireEvent.click(screen.getByRole('button', { name: '复制源码' }));
    await waitFor(() => expect(writeText).toHaveBeenCalledWith(SOURCE));

    const first = screen.getByTitle('测试状态栏');
    fireEvent.click(screen.getByRole('button', { name: '重新加载' }));
    const second = screen.getByTitle('测试状态栏');
    expect(second).not.toBe(first);
  });

  it('shows source plus a setting hint instead of running scripts when disabled', () => {
    usePrefsStore.setState({ allowStatusBarScripts: false });
    const { container } = render(<StatusBarFrame source={SOURCE} messageId={5} title="测试状态栏" iframeName="TH-message--5--0" />);

    expect(screen.queryByTitle('测试状态栏')).not.toBeInTheDocument();
    expect(container.querySelector('pre code')?.textContent).toBe(SOURCE);
    expect(screen.getByRole('status')).toHaveTextContent('状态栏脚本已在设置中关闭');
    expect(screen.getByRole('button', { name: '预览' })).toBeDisabled();
    expect(screen.getByRole('button', { name: '重新加载' })).toBeDisabled();
  });

  it('applies resize messages from its own iframe only', () => {
    const { container } = render(
      <StatusBarFrame source={SOURCE} messageId={5} title="测试状态栏" iframeName="TH-message--5--0" />,
    );
    const iframe = screen.getByTitle('测试状态栏') as HTMLIFrameElement;
    const frame = container.querySelector('[data-statusbar-frame="TH-message--5--0"]');
    expect(frame).not.toBeNull();
    const source = iframe.contentWindow ?? window;
    if (iframe.contentWindow === null) {
      Object.defineProperty(iframe, 'contentWindow', { configurable: true, value: window });
    }
    act(() => {
      window.dispatchEvent(
        new MessageEvent('message', {
          data: { type: STATUS_BAR_RESIZE_MESSAGE, iframeName: 'TH-message--5--0', height: 480 },
          source,
        }),
      );
    });
    expect(iframe.style.height).toBe('480px');

    act(() => {
      window.dispatchEvent(
        new MessageEvent('message', {
          data: { type: STATUS_BAR_RESIZE_MESSAGE, iframeName: 'TH-message--other--0', height: 200 },
          source,
        }),
      );
    });
    expect(iframe.style.height).toBe('480px');
  });

  it('disposes per-iframe listeners on unmount', () => {
    const listener = (): void => {};
    eventOnForOwner('TH-message--9--0', 'test_event', listener);
    expect(listenerCount('test_event')).toBe(1);

    const { unmount } = render(
      <StatusBarFrame source={SOURCE} messageId={9} title="卸载测试" iframeName="TH-message--9--0" />,
    );
    unmount();
    expect(listenerCount('test_event')).toBe(0);
  });
});
