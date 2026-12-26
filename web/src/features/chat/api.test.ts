import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  abortGeneration,
  assemblePrompt,
  branchChat,
  checkpointChat,
  createChat,
  deleteChat,
  ensureAssistant,
  executeSlash,
  getChat,
  listChats,
  listSlashCommands,
  patchAssistantTopic,
  renderMessage,
  saveChat,
  startGeneration,
  streamUrl,
} from './api';
import { parseChatConflict } from './lib/chatConflict';

const fetchMock = vi.fn<typeof fetch>();
const jsonResponse = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

function bodyOf(callIndex = 0): unknown {
  const init = fetchMock.mock.calls[callIndex]?.[1];
  return init?.body ? JSON.parse(String(init.body)) : undefined;
}

afterEach(() => {
  fetchMock.mockReset();
  vi.unstubAllGlobals();
});

describe('chat endpoints', () => {
  it('lists, reads, creates, saves and deletes chats under /api/v1', async () => {
    fetchMock.mockImplementation(async () => jsonResponse({ saved: true }));
    vi.stubGlobal('fetch', fetchMock);

    await listChats('Alice');
    await getChat('Alice', 'folder/Story 1.jsonl');
    await createChat('Alice', { user_name: 'Bob', greeting: 'hi' });
    await saveChat('Alice', 'Story.jsonl', { messages: [], chat_metadata: {} });
    await deleteChat('Alice', 'Story.jsonl');

    expect(fetchMock.mock.calls[0]?.[0]).toBe('/api/v1/chats?character=Alice');
    expect(fetchMock.mock.calls[1]?.[0]).toBe('/api/v1/chats/Alice/folder%2FStory%201.jsonl');
    expect(fetchMock.mock.calls[2]?.[0]).toBe('/api/v1/chats/Alice');
    expect(fetchMock.mock.calls[3]?.[0]).toBe('/api/v1/chats/Alice/Story.jsonl');
    expect(fetchMock.mock.calls[4]?.[0]).toBe('/api/v1/chats/Alice/Story.jsonl');
    expect(fetchMock.mock.calls.map(([, init]) => init?.method)).toEqual([
      'GET',
      'GET',
      'POST',
      'PUT',
      'DELETE',
    ]);
    expect(bodyOf(2)).toEqual({ user_name: 'Bob', greeting: 'hi' });
    expect(bodyOf(3)).toEqual({ messages: [], chat_metadata: {} });
  });

  it('posts /render and /prompt/assemble with the exact body', async () => {
    fetchMock.mockImplementation(async () => jsonResponse({ html: '<p>x</p>' }));
    vi.stubGlobal('fetch', fetchMock);

    await renderMessage({ text: 'hello', placement: 'ai_output', character: 'Alice', is_first: true });
    await assemblePrompt({ character: 'Alice', chat: 'Story.jsonl', generation_type: 'normal' });

    expect(fetchMock.mock.calls[0]?.[0]).toBe('/api/v1/render');
    expect(bodyOf(0)).toEqual({
      text: 'hello',
      placement: 'ai_output',
      character: 'Alice',
      is_first: true,
    });
    expect(fetchMock.mock.calls[1]?.[0]).toBe('/api/v1/prompt/assemble');
    expect(bodyOf(1)).toEqual({
      character: 'Alice',
      chat: 'Story.jsonl',
      generation_type: 'normal',
    });
  });

  it('starts, aborts and branches generation and builds stream URLs', async () => {
    fetchMock.mockImplementation(async () => jsonResponse({ ok: true }));
    vi.stubGlobal('fetch', fetchMock);

    await startGeneration({
      character: 'Alice',
      chat: 'Story.jsonl',
      operation: 'swipe',
      delegated_tools: [],
    });
    await abortGeneration();
    await abortGeneration('gen-1');
    await branchChat({ character: 'Alice', chat: 'Story.jsonl', upto: 2, swipe_id: 1 });

    expect(fetchMock.mock.calls[0]?.[0]).toBe('/api/v1/generation/start');
    expect(bodyOf(0)).toEqual({
      character: 'Alice',
      chat: 'Story.jsonl',
      operation: 'swipe',
      delegated_tools: [],
    });
    expect(fetchMock.mock.calls[1]?.[0]).toBe('/api/v1/generation/abort');
    expect(bodyOf(1)).toEqual({});
    expect(bodyOf(2)).toEqual({ generation_id: 'gen-1' });
    expect(fetchMock.mock.calls[3]?.[0]).toBe('/api/v1/generation/branch');
    expect(bodyOf(3)).toEqual({ character: 'Alice', chat: 'Story.jsonl', upto: 2, swipe_id: 1 });
    expect(streamUrl('gen 1/2')).toBe('/api/v1/stream/gen%201%2F2');
  });

  it('ensures the assistant topic and patches topic settings', async () => {
    fetchMock.mockImplementation(async () => jsonResponse({ ok: true }));
    vi.stubGlobal('fetch', fetchMock);

    await ensureAssistant({ create_chat: true, title: 'Rust' });
    await patchAssistantTopic({
      character: '助手',
      chat: 'Topic.jsonl',
      title: '新标题',
      system_prompt: '你是导师',
    });

    expect(fetchMock.mock.calls[0]?.[0]).toBe('/api/v1/assistant/ensure');
    expect(fetchMock.mock.calls[0]?.[1]?.method).toBe('POST');
    expect(bodyOf(0)).toEqual({ create_chat: true, title: 'Rust' });
    expect(fetchMock.mock.calls[1]?.[0]).toBe('/api/v1/assistant/topic');
    expect(fetchMock.mock.calls[1]?.[1]?.method).toBe('PATCH');
    expect(bodyOf(1)).toEqual({
      character: '助手',
      chat: 'Topic.jsonl',
      title: '新标题',
      system_prompt: '你是导师',
    });
  });

  it('executes slash commands and lists the catalog', async () => {
    fetchMock
      .mockImplementationOnce(async () =>
        jsonResponse({ result: { pipe: 'ok', is_error: false, error_message: null, effects: [] } }),
      )
      .mockImplementationOnce(async () => jsonResponse({ commands: [] }));
    vi.stubGlobal('fetch', fetchMock);

    await executeSlash({ character: 'Alice', chat: 'Story.jsonl', command: '/echo hi' });
    await expect(listSlashCommands()).resolves.toEqual({ commands: [] });

    expect(fetchMock.mock.calls[0]?.[0]).toBe('/api/v1/slash/execute');
    expect(fetchMock.mock.calls[0]?.[1]?.method).toBe('POST');
    expect(bodyOf(0)).toEqual({ character: 'Alice', chat: 'Story.jsonl', command: '/echo hi' });
    expect(fetchMock.mock.calls[1]?.[0]).toBe('/api/v1/slash/commands');
    expect(fetchMock.mock.calls[1]?.[1]?.method).toBe('GET');
  });

  it('supports pagination params and checkpoint rollback', async () => {
    fetchMock.mockImplementation(async () => jsonResponse({ ok: true }));
    vi.stubGlobal('fetch', fetchMock);

    await getChat('Alice', 'Story.jsonl', { tail: 20, before: 40 });
    await checkpointChat({
      character: 'Alice',
      chat_file: 'Story.jsonl',
      keep_until_index: 2,
      save_branch: true,
    });

    expect(fetchMock.mock.calls[0]?.[0]).toBe('/api/v1/chats/Alice/Story.jsonl?tail=20&before=40');
    expect(fetchMock.mock.calls[1]?.[0]).toBe('/api/v1/chats/checkpoint');
    expect(fetchMock.mock.calls[1]?.[1]?.method).toBe('POST');
    expect(bodyOf(1)).toEqual({
      character: 'Alice',
      chat_file: 'Story.jsonl',
      keep_until_index: 2,
      save_branch: true,
    });
  });

  it('surfaces 409 conflict details from saveChat', async () => {
    fetchMock.mockResolvedValueOnce(
      jsonResponse(
        {
          error: {
            code: 'conflict',
            message: 'chat changed',
            details: {
              current_hash: 'hash-2',
              latest_metadata: { title: 'remote' },
              latest_messages: [
                { name: 'Alice', is_user: false, is_system: false, send_date: 't', mes: 'remote' },
              ],
            },
          },
        },
        409,
      ),
    );
    vi.stubGlobal('fetch', fetchMock);

    const error = await saveChat('Alice', 'Story.jsonl', {
      messages: [],
      chat_metadata: {},
    }).catch((cause: unknown) => cause);

    expect(error).toMatchObject({ name: 'ApiError', status: 409, code: 'conflict' });
    expect(parseChatConflict(error)).toEqual({
      currentHash: 'hash-2',
      latestMetadata: { title: 'remote' },
      latestMessages: [expect.objectContaining({ mes: 'remote' })],
    });
  });
});
