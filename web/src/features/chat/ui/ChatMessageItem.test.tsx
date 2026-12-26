import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ChatMessage } from '@/entities/chat';
import { ChatMessageItem, type ChatMessageItemProps } from './ChatMessageItem';

const fetchMock = vi.fn<typeof fetch>();
const jsonResponse = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

const renderResult = (html: string) => ({
  html,
  text: 'text',
  changed: false,
  runs: [],
  sources: { global: 0, preset: 0, character: 0 },
  malformed: 0,
  rules_applied: true,
});

const assistantMessage: ChatMessage = {
  name: 'Alice',
  is_user: false,
  is_system: false,
  send_date: 'today',
  mes: 'The **rendered** text',
};

function renderItem(overrides: Partial<ChatMessageItemProps> = {}) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const props: ChatMessageItemProps = {
    character: 'Alice',
    chatFileName: 'Story.jsonl',
    index: 0,
    message: assistantMessage,
    isFirst: true,
    ...overrides,
  };
  return render(
    <QueryClientProvider client={client}>
      <ChatMessageItem {...props} />
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  fetchMock.mockReset();
  fetchMock.mockImplementation(async () =>
    jsonResponse(renderResult('<p>The <strong>rendered</strong> text</p>')),
  );
  vi.stubGlobal('fetch', fetchMock);
});

afterEach(() => vi.unstubAllGlobals());

describe('ChatMessageItem', () => {
  it('renders backend HTML and delegates statusbar blocks to renderHtmlBlock', async () => {
    fetchMock.mockImplementation(async () =>
      jsonResponse(
        renderResult(
          '<p>The <strong>rendered</strong> text</p><pre data-render="html"><code>&lt;div id="bar"&gt;HP 10&lt;/div&gt;</code></pre>',
        ),
      ),
    );
    const renderHtmlBlock = vi.fn(({ html, messageId, blockIndex }) => (
      <div data-testid="statusbar-slot" data-message={messageId} data-block={blockIndex}>
        {html}
      </div>
    ));

    renderItem({ index: 2, renderHtmlBlock });

    expect(await screen.findByText('rendered')).toBeInTheDocument();
    await waitFor(() =>
      expect(renderHtmlBlock).toHaveBeenCalledWith({
        html: '<div id="bar">HP 10</div>',
        messageId: 2,
        blockIndex: 0,
      }),
    );
    const slot = screen.getByTestId('statusbar-slot');
    expect(slot).toHaveTextContent('<div id="bar">HP 10</div>');
    expect(slot).toHaveAttribute('data-message', '2');
    expect(slot).toHaveAttribute('data-block', '0');
  });

  it('falls back to a formatted pre preview when no renderHtmlBlock is provided', async () => {
    fetchMock.mockImplementation(async () =>
      jsonResponse(
        renderResult(
          '<p>body</p><pre data-render="html"><code>&lt;section&gt;bar&lt;/section&gt;</code></pre>',
        ),
      ),
    );

    const { container } = renderItem();

    expect(await screen.findByText('body')).toBeInTheDocument();
    expect(screen.getByText('HTML 代码块')).toBeInTheDocument();
    expect(container.querySelector('pre code')).toHaveTextContent('<section>bar</section>');
  });

  it('shows the raw message and a warning when rendering fails', async () => {
    fetchMock.mockImplementation(async () =>
      jsonResponse({ error: { code: 'internal', message: 'render exploded' } }, 500),
    );

    renderItem();

    expect(await screen.findByRole('status')).toHaveTextContent('渲染失败，已显示原文');
    expect(screen.getByText('The **rendered** text')).toBeInTheDocument();
  });

  it('swipes between existing swipes and generates a new swipe at the end', async () => {
    const onSelectSwipe = vi.fn();
    const onGenerateSwipe = vi.fn();
    const swiped: ChatMessage = {
      ...assistantMessage,
      mes: 'first',
      swipe_id: 0,
      swipes: ['first', 'second'],
    };

    const { rerender } = renderItem({
      message: swiped,
      isLastAssistant: true,
      actions: { onSelectSwipe, onGenerateSwipe },
    });

    expect(screen.getByRole('button', { name: '上一滑条' })).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: '下一滑条' }));
    expect(onSelectSwipe).toHaveBeenCalledWith(0, 1);

    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    rerender(
      <QueryClientProvider client={client}>
        <ChatMessageItem
          character="Alice"
          chatFileName="Story.jsonl"
          index={0}
          message={{ ...swiped, mes: 'second', swipe_id: 1, extra: { swipe_id: 1, swipes: ['first', 'second'] } }}
          isFirst
          isLastAssistant
          actions={{ onSelectSwipe, onGenerateSwipe }}
        />
      </QueryClientProvider>,
    );
    fireEvent.click(screen.getByRole('button', { name: '生成新滑条' }));
    expect(onGenerateSwipe).toHaveBeenCalledTimes(1);
  });

  it('offers edit, hide, branch and delete through the actions menu', async () => {
    const onSaveMessage = vi.fn();
    const onDeleteMessage = vi.fn();
    const onToggleHidden = vi.fn();
    const onBranch = vi.fn();
    renderItem({ actions: { onSaveMessage, onDeleteMessage, onToggleHidden, onBranch } });

    fireEvent.click(screen.getByRole('button', { name: '消息操作' }));
    const menu = screen.getByRole('menu', { name: '消息操作' });
    fireEvent.click(within(menu).getByRole('menuitem', { name: '隐藏' }));
    expect(onToggleHidden).toHaveBeenCalledWith(0, expect.objectContaining({ is_system: true }));

    fireEvent.click(screen.getByRole('button', { name: '消息操作' }));
    fireEvent.click(within(screen.getByRole('menu')).getByRole('menuitem', { name: '分支到此' }));
    expect(onBranch).toHaveBeenCalledWith(0);

    fireEvent.click(screen.getByRole('button', { name: '消息操作' }));
    fireEvent.click(within(screen.getByRole('menu')).getByRole('menuitem', { name: '删除' }));
    expect(onDeleteMessage).toHaveBeenCalledWith(0);

    fireEvent.click(screen.getByRole('button', { name: '消息操作' }));
    fireEvent.click(within(screen.getByRole('menu')).getByRole('menuitem', { name: '编辑' }));
    const editor = screen.getByRole('textbox', { name: '编辑消息' });
    fireEvent.change(editor, { target: { value: 'edited text' } });
    fireEvent.click(screen.getByRole('button', { name: '保存' }));
    expect(onSaveMessage).toHaveBeenCalledWith(0, expect.objectContaining({ mes: 'edited text' }));
  });

  it('renders stored image and text attachments with a lightbox preview', async () => {
    const message: ChatMessage = {
      ...assistantMessage,
      extra: {
        attachments: [
          {
            id: 'img-1',
            kind: 'image',
            name: 'shot.png',
            mime_type: 'image/png',
            data_url: 'data:image/png;base64,AAAA',
          },
          {
            id: 'txt-1',
            kind: 'text',
            name: 'notes.md',
            mime_type: 'text/markdown',
            text_content: 'my attached note',
          },
        ],
      },
    };
    renderItem({ message });

    expect(await screen.findByText('notes.md')).toBeInTheDocument();
    expect(screen.getByText('my attached note')).toBeInTheDocument();
    const thumb = screen.getByRole('button', { name: '查看图片 shot.png' });
    fireEvent.click(thumb);
    const dialog = screen.getByRole('dialog', { name: '图片预览' });
    expect(dialog).toBeInTheDocument();
    expect(within(dialog).getByAltText('shot.png')).toBeInTheDocument();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByRole('dialog', { name: '图片预览' })).not.toBeInTheDocument();
  });

  it('shows 取消隐藏 for hidden messages', async () => {
    const onToggleHidden = vi.fn();
    renderItem({
      message: { ...assistantMessage, is_system: true },
      actions: { onToggleHidden },
    });

    expect(screen.getByText('已隐藏')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '消息操作' }));
    fireEvent.click(within(screen.getByRole('menu')).getByRole('menuitem', { name: '取消隐藏' }));
    expect(onToggleHidden).toHaveBeenCalledWith(0, expect.objectContaining({ is_system: false }));
  });
});
