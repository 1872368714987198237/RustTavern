import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen } from '@testing-library/react';
import { useRef, useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { CommandSpec } from '@/generated';
import { SlashAutocomplete } from './SlashAutocomplete';

const COMMANDS: CommandSpec[] = [
  {
    name: 'echo',
    purpose: 'flow',
    help: 'Prints text back to the chat.',
    named: [],
    unnamed: { name: 'text', help: 'text to print', type: 'string', required: true },
    embedded: false,
    own: true,
  },
  {
    name: 'setvar',
    purpose: 'variables',
    help: 'Sets a local chat variable.',
    named: [{ name: 'name', help: 'variable name', type: 'string', required: true }],
    unnamed: { name: 'value', help: 'new value', type: 'string', required: false },
    embedded: false,
    own: false,
  },
  {
    name: 'hide',
    purpose: 'visibility',
    help: 'Hides a message from the prompt.',
    named: [],
    unnamed: { name: 'id', help: 'message index', type: 'range', required: false },
    embedded: true,
    own: false,
  },
  {
    name: 'sys',
    aliases: ['nar'],
    purpose: 'sending',
    help: 'Sends a narrator message.',
    named: [],
    embedded: false,
    own: false,
  },
];

const fetchMock = vi.fn<typeof fetch>();
const jsonResponse = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

function ComposerHarness({ onSubmit }: { onSubmit?: (text: string) => void }) {
  const [draft, setDraft] = useState('');
  const [cursor, setCursor] = useState(0);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  return (
    <div className="relative">
      <textarea
        ref={textareaRef}
        aria-label="输入消息"
        value={draft}
        onChange={(event) => {
          setDraft(event.target.value);
          setCursor(event.target.value.length);
        }}
        onKeyDown={(event) => {
          if (event.key === 'Enter' && !event.shiftKey) onSubmit?.(draft);
        }}
      />
      <SlashAutocomplete
        value={draft}
        cursor={cursor}
        textareaRef={textareaRef}
        onInsert={({ value, cursor: nextCursor }) => {
          setDraft(value);
          setCursor(nextCursor);
        }}
      />
    </div>
  );
}

function renderComposer(onSubmit?: (text: string) => void): HTMLTextAreaElement {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  render(
    <QueryClientProvider client={client}>
      <ComposerHarness onSubmit={onSubmit} />
    </QueryClientProvider>,
  );
  return screen.getByRole('textbox', { name: '输入消息' }) as HTMLTextAreaElement;
}

beforeEach(() => {
  fetchMock.mockReset();
  fetchMock.mockImplementation(async () => jsonResponse({ commands: COMMANDS }));
  vi.stubGlobal('fetch', fetchMock);
});

afterEach(() => vi.unstubAllGlobals());

describe('SlashAutocomplete', () => {
  it('fetches the catalog lazily and filters by name, alias and description', async () => {
    const input = renderComposer();
    expect(fetchMock).not.toHaveBeenCalled();
    expect(screen.queryByRole('listbox')).not.toBeInTheDocument();

    fireEvent.change(input, { target: { value: '/' } });
    expect(await screen.findByRole('option', { name: /\/echo/ })).toBeInTheDocument();
    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(fetchMock.mock.calls[0]?.[0]).toBe('/api/v1/slash/commands');
    expect(fetchMock.mock.calls[0]?.[1]?.method).toBe('GET');
    expect(screen.getAllByRole('option')).toHaveLength(4);
    expect(screen.getByRole('option', { name: /\/echo/ })).toHaveTextContent('<text>');
    expect(screen.getByRole('option', { name: /\/echo/ })).toHaveTextContent('Prints text back');
    expect(screen.getByRole('option', { name: /\/sys/ })).toHaveTextContent('别名 /nar');

    fireEvent.change(input, { target: { value: '/var' } });
    expect(screen.getAllByRole('option')[0]).toHaveTextContent('/setvar');

    fireEvent.change(input, { target: { value: '/nar' } });
    expect(screen.getAllByRole('option').map((option) => option.textContent)).toEqual([
      expect.stringContaining('/sys'),
    ]);

    fireEvent.change(input, { target: { value: '/prompt' } });
    expect(screen.getAllByRole('option')[0]).toHaveTextContent('/hide');

    fireEvent.change(input, { target: { value: '/zzz' } });
    expect(screen.queryByRole('option')).not.toBeInTheDocument();
    expect(screen.getByText('没有匹配的命令')).toBeInTheDocument();
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });

  it('navigates with arrows and inserts the active command on Enter without submitting', async () => {
    const onSubmit = vi.fn();
    const input = renderComposer(onSubmit);
    fireEvent.change(input, { target: { value: '/' } });
    await screen.findByRole('option', { name: /\/echo/ });
    const options = () => screen.getAllByRole('option');

    expect(options()[0]).toHaveAttribute('aria-selected', 'true');
    fireEvent.keyDown(input, { key: 'ArrowDown' });
    expect(options()[1]).toHaveAttribute('aria-selected', 'true');
    fireEvent.keyDown(input, { key: 'ArrowUp' });
    expect(options()[0]).toHaveAttribute('aria-selected', 'true');
    fireEvent.keyDown(input, { key: 'ArrowUp' });
    expect(options().at(-1)).toHaveAttribute('aria-selected', 'true');
    fireEvent.keyDown(input, { key: 'ArrowDown' });
    expect(options()[0]).toHaveAttribute('aria-selected', 'true');
    fireEvent.keyDown(input, { key: 'ArrowDown' });
    fireEvent.keyDown(input, { key: 'Enter' });

    expect(input.value).toBe('/setvar ');
    expect(screen.queryByRole('listbox')).not.toBeInTheDocument();
    expect(onSubmit).not.toHaveBeenCalled();

    fireEvent.keyDown(input, { key: 'Enter' });
    expect(onSubmit).toHaveBeenCalledWith('/setvar ');
  });

  it('inserts with Tab, dismisses with Escape, and reopens after the draft changes', async () => {
    const input = renderComposer();
    fireEvent.change(input, { target: { value: '/ec' } });
    await screen.findByRole('option', { name: /\/echo/ });
    fireEvent.keyDown(input, { key: 'Tab' });
    expect(input.value).toBe('/echo ');
    expect(screen.queryByRole('listbox')).not.toBeInTheDocument();

    fireEvent.change(input, { target: { value: '/hi' } });
    await screen.findByRole('option', { name: /\/hide/ });
    fireEvent.keyDown(input, { key: 'Escape' });
    expect(screen.queryByRole('listbox')).not.toBeInTheDocument();

    fireEvent.change(input, { target: { value: '/hid' } });
    expect(await screen.findByRole('option', { name: /\/hide/ })).toBeInTheDocument();
  });

  it('inserts the clicked option and ignores drafts outside the first command token', async () => {
    const input = renderComposer();
    fireEvent.change(input, { target: { value: 'hello /ec' } });
    expect(screen.queryByRole('listbox')).not.toBeInTheDocument();
    expect(fetchMock).not.toHaveBeenCalled();

    fireEvent.change(input, { target: { value: '/echo\nline' } });
    expect(screen.queryByRole('listbox')).not.toBeInTheDocument();
    expect(fetchMock).not.toHaveBeenCalled();

    fireEvent.change(input, { target: { value: '/ec' } });
    const option = await screen.findByRole('option', { name: /\/echo/ });
    fireEvent.click(option);
    expect(input.value).toBe('/echo ');
    expect(screen.queryByRole('listbox')).not.toBeInTheDocument();

    fireEvent.change(input, { target: { value: '/echo arg' } });
    expect(screen.queryByRole('listbox')).not.toBeInTheDocument();
  });
});
