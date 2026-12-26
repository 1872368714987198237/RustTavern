import { beforeEach, describe, expect, it, vi } from 'vitest';
import { useToastStore } from '@/shared/model/uiStore';
import { PiRuntime, PI_WIDGET_EVENT } from './piRuntime';
import { validatePiExtensionSource } from './piSource';
import { PiRuntimeError } from './piErrors';

const MATH_SOURCE = `
export default function (pi) {
  pi.registerTool({
    name: 'roll_sum',
    description: '把两个数字相加',
    parameters: {
      type: 'object',
      properties: { a: { type: 'number' }, b: { type: 'number' } },
      required: ['a', 'b'],
    },
    execute(args, ctx) {
      pi.patchState({ lastCtx: ctx.callId });
      return { sum: args.a + args.b, reason: ctx.callId };
    },
  });
  pi.on('tool_result', (payload) => {
    pi.patchState({ lastTool: payload.tool, ok: payload.ok });
  });
}
`;

const COMMANDS_SOURCE = `
export default function (pi) {
  let seenReason = null;
  let widgetEvent = null;
  pi.on('state_changed', (payload) => { seenReason = payload.reason; });
  pi.on('widget_event', (payload) => {
    widgetEvent = payload.event;
    pi.patchState({ widget: payload.event });
  });
  pi.registerCommand({
    name: '/hello',
    description: 'greet',
    usage: '/hello [name]',
    execute(args) {
      const next = pi.patchState({ count: (pi.getState().count || 0) + 1 }, 'cmd');
      return { message: 'hi ' + args, count: next.count, seenReason };
    },
  });
  pi.registerCommand({
    name: 'report',
    description: 'report an event',
    execute() {
      return pi.reportEvent({ source: 'test', event: 'ping', summary: 'pong' });
    },
  });
  pi.registerCommand({
    name: 'toast',
    description: 'toast',
    execute() {
      pi.toast('hi there', 'info');
      return 'toasted';
    },
  });
  pi.registerCommand({
    name: 'dice',
    description: 'roll',
    execute() {
      return pi.rollDice('2d6+3', { rng: () => 0.5 });
    },
  });
  pi.registerCommand({
    name: 'seen',
    description: 'read widget event',
    execute() {
      return widgetEvent;
    },
  });
}
`;

const BAD_SOURCE = `
export default function (pi) {
  pi.registerTool({
    name: 'bad_tool',
    description: 'throws',
    execute() { throw new Error('boom'); },
  });
  pi.registerTool({
    name: 'ok_a',
    description: 'ok',
    execute() { return 'a'; },
  });
  pi.registerCommand({
    name: 'bad_cmd',
    description: 'throws',
    execute() { throw new Error('cmd boom'); },
  });
  pi.on('widget_event', () => { throw new Error('hook boom'); });
}
`;

const GOOD_SOURCE = `
export default function (pi) {
  pi.registerTool({
    name: 'ok_b',
    description: 'ok',
    execute() { return 'b'; },
  });
  pi.on('widget_event', () => 'b-ok');
}
`;

let runtime: PiRuntime;

beforeEach(() => {
  runtime = new PiRuntime();
  useToastStore.setState({ toasts: [] });
});

describe('PiRuntime loading and registration', () => {
  it('loads export default function(pi), registers OpenAI tools and executes with hooks', async () => {
    await runtime.loadExtension({ id: 'math', name: '数学扩展', enabled: true, source: MATH_SOURCE });
    const extension = runtime.getExtensions()[0];
    expect(extension).toMatchObject({ id: 'math', status: 'active', lastError: null });
    expect(extension?.tools).toEqual(['roll_sum']);
    expect(runtime.getTools()).toEqual([
      {
        name: 'roll_sum',
        description: '把两个数字相加',
        parameters: {
          type: 'object',
          properties: { a: { type: 'number' }, b: { type: 'number' } },
          required: ['a', 'b'],
        },
        extensionId: 'math',
        extensionName: '数学扩展',
      },
    ]);
    expect(runtime.getDelegatedTools()).toEqual([
      {
        type: 'function',
        function: {
          name: 'roll_sum',
          description: '把两个数字相加',
          parameters: {
            type: 'object',
            properties: { a: { type: 'number' }, b: { type: 'number' } },
            required: ['a', 'b'],
          },
        },
      },
    ]);

    const result = await runtime.executeTool('roll_sum', { a: 2, b: 3 }, { callId: 'call-7' });
    expect(result).toEqual({ sum: 5, reason: 'call-7' });
    expect(runtime.getExtensions()[0]?.state).toMatchObject({ lastCtx: 'call-7', lastTool: 'roll_sum', ok: true });
  });

  it('registers slash commands, state hooks, toast, dice and reportEvent', async () => {
    const domListener = vi.fn();
    window.addEventListener(PI_WIDGET_EVENT, domListener);
    try {
      await runtime.loadExtension({ id: 'cmds', name: '命令扩展', enabled: true, source: COMMANDS_SOURCE });
      expect(runtime.getCommands()).toEqual([
        { name: 'hello', description: 'greet', usage: '/hello [name]', extensionId: 'cmds', extensionName: '命令扩展' },
        { name: 'report', description: 'report an event', extensionId: 'cmds', extensionName: '命令扩展' },
        { name: 'toast', description: 'toast', extensionId: 'cmds', extensionName: '命令扩展' },
        { name: 'dice', description: 'roll', extensionId: 'cmds', extensionName: '命令扩展' },
        { name: 'seen', description: 'read widget event', extensionId: 'cmds', extensionName: '命令扩展' },
      ]);

      const hello = await runtime.executeCommand('/hello', 'bob');
      expect(hello).toEqual({ message: 'hi bob', count: 1, seenReason: 'cmd' });
      const second = await runtime.executeCommand('hello', 'ann');
      expect(second).toEqual({ message: 'hi ann', count: 2, seenReason: 'cmd' });

      const outcomes = await runtime.executeCommand('report', '');
      expect(outcomes).toEqual([{ extensionId: 'cmds', ok: true, result: undefined }]);
      expect(domListener).toHaveBeenCalledTimes(1);
      expect(runtime.getExtensions()[0]?.state.widget).toBe('ping');
      expect(await runtime.executeCommand('seen', '')).toBe('ping');

      expect(await runtime.executeCommand('toast', '')).toBe('toasted');
      expect(useToastStore.getState().toasts.some((item) => item.kind === 'info' && item.title === 'hi there')).toBe(true);

      expect(await runtime.executeCommand('dice', '')).toEqual({ formula: '2d6+3', rolls: [4, 4], modifier: 3, total: 11 });
    } finally {
      window.removeEventListener(PI_WIDGET_EVENT, domListener);
    }
  });

  it('handles delegated tool call requests and rejects malformed arguments', async () => {
    await runtime.loadExtension({
      id: 'echo-ext',
      name: 'Echo',
      enabled: true,
      source: `export default function (pi) {
        pi.registerTool({ name: 'echo', description: 'echo', execute(args, ctx) { return { args, callId: ctx.callId }; } });
      }`,
    });
    expect(await runtime.handleToolCallRequest({ delegated: false, name: 'echo' })).toBeNull();
    expect(
      await runtime.handleToolCallRequest({
        delegated: true,
        name: 'echo',
        arguments: '{"word":"hi"}',
        id: 'call-9',
      }),
    ).toEqual({ args: { word: 'hi' }, callId: 'call-9' });
    await expect(
      runtime.handleToolCallRequest({ delegated: true, name: 'echo', arguments: '{bad' }),
    ).rejects.toBeInstanceOf(PiRuntimeError);
  });
});

describe('PiRuntime isolation, hot reload and errors', () => {
  it('isolates throwing extensions and keeps other extensions running', async () => {
    await runtime.loadExtension({ id: 'bad', name: '坏扩展', enabled: true, source: BAD_SOURCE });
    await runtime.loadExtension({ id: 'good', name: '好扩展', enabled: true, source: GOOD_SOURCE });

    await expect(runtime.executeTool('bad_tool', {})).rejects.toThrow(/boom/);
    expect(runtime.getExtensions().find((item) => item.id === 'bad')?.lastError).toContain('工具 bad_tool');
    expect(runtime.getExtensions().find((item) => item.id === 'bad')?.status).toBe('active');
    expect(await runtime.executeTool('ok_a', {})).toBe('a');
    expect(await runtime.executeTool('ok_b', {})).toBe('b');

    await expect(runtime.executeCommand('bad_cmd', '')).rejects.toThrow(/cmd boom/);
    const outcomes = await runtime.dispatchHook('widget_event', { event: 'ping' });
    expect(outcomes).toEqual([
      { extensionId: 'bad', ok: false, error: '钩子 widget_event：hook boom' },
      { extensionId: 'good', ok: true, result: 'b-ok' },
    ]);
    expect(runtime.getExtensions().find((item) => item.id === 'good')?.lastError).toBeNull();
  });

  it('turns syntax errors, runtime throws and duplicate names into per-extension errors', async () => {
    const invalid = validatePiExtensionSource('export default function (pi) { const = ; }');
    expect(invalid.ok).toBe(false);
    expect(invalid.error).toMatch(/扩展语法错误/);
    expect(validatePiExtensionSource('const value = 1;').error).toMatch(/export default/);
    expect(validatePiExtensionSource('import x from "y"; export default function(pi) {}').error).toMatch(/import/);

    await runtime.loadExtension({ id: 'syntax', name: '语法坏', enabled: true, source: 'export default function (pi) {' });
    expect(runtime.getExtensions().find((item) => item.id === 'syntax')).toMatchObject({
      status: 'error',
      tools: [],
      commands: [],
    });
    expect(runtime.getExtensions().find((item) => item.id === 'syntax')?.lastError).toMatch(/扩展语法错误/);

    await runtime.loadExtension({
      id: 'throws',
      name: '启动抛错',
      enabled: true,
      source: `export default function (pi) { pi.registerTool({ name: 'half', description: 'x', execute() {} }); throw new Error('startup'); }`,
    });
    const throws = runtime.getExtensions().find((item) => item.id === 'throws');
    expect(throws).toMatchObject({ status: 'error', lastError: 'startup', tools: [] });
    expect(runtime.getTools()).toEqual([]);

    await runtime.loadExtension({ id: 'first', name: '一', enabled: true, source: GOOD_SOURCE });
    await runtime.loadExtension({ id: 'second', name: '二', enabled: true, source: GOOD_SOURCE });
    expect(runtime.getExtensions().find((item) => item.id === 'second')?.status).toBe('error');
    expect(runtime.getExtensions().find((item) => item.id === 'second')?.lastError).toContain('工具名已被注册：ok_b');
    expect(runtime.getExtensions().find((item) => item.id === 'first')?.status).toBe('active');
  });

  it('hot reloads source, disposes stale hooks, and preserves source across summary syncs', async () => {
    const v1 = `export default function (pi) {
      pi.registerTool({ name: 'tool_v1', description: 'v1', execute() { return 1; } });
      pi.registerCommand({ name: 'cmd_v1', description: 'v1', execute() { return 1; } });
      pi.on('widget_event', () => pi.toast('v1'));
    }`;
    const v2 = `export default function (pi) {
      pi.registerTool({ name: 'tool_v2', description: 'v2', execute() { return 2; } });
      pi.registerCommand({ name: 'cmd_v2', description: 'v2', execute() { return 2; } });
      pi.on('widget_event', () => pi.toast('v2'));
    }`;
    await runtime.loadExtension({ id: 'hot', name: '热重载', enabled: true, source: v1 });
    await runtime.dispatchHook('widget_event', {});
    expect(useToastStore.getState().toasts.map((item) => item.title)).toEqual(['v1']);

    await runtime.loadExtension({ id: 'hot', name: '热重载', enabled: true, source: v2 });
    expect(runtime.getTools().map((tool) => tool.name)).toEqual(['tool_v2']);
    expect(runtime.getCommands().map((command) => command.name)).toEqual(['cmd_v2']);
    await expect(runtime.executeTool('tool_v1', {})).rejects.toMatchObject({ name: 'PiRuntimeError' });
    await runtime.dispatchHook('widget_event', {});
    expect(useToastStore.getState().toasts.map((item) => item.title)).toEqual(['v1', 'v2']);

    await runtime.syncFromServer([{ id: 'hot', name: '热重载', enabled: false }]);
    expect(runtime.getExtensions()[0]).toMatchObject({ status: 'disabled', tools: [], commands: [] });
    expect(runtime.getTools()).toEqual([]);
    expect(await runtime.dispatchHook('widget_event', {})).toEqual([]);

    // Enabling from a summary without source reuses the cached source.
    await runtime.syncFromServer([{ id: 'hot', name: '热重载', enabled: true }]);
    expect(runtime.getExtensions()[0]).toMatchObject({ status: 'active', tools: ['tool_v2'] });

    runtime.removeExtension('hot');
    expect(runtime.getExtensions()).toEqual([]);
    expect(runtime.getSnapshot().tools).toEqual([]);
  });

  it('bridges DOM widget events and acknowledges iframe reports', async () => {
    await runtime.loadExtension({
      id: 'bridge',
      name: '桥',
      enabled: true,
      source: `export default function (pi) {
        pi.on('widget_event', (payload) => pi.patchState({ summary: payload.summary }));
      }`,
    });
    const detach = runtime.attachDomBridge(window);
    const acknowledge = vi.fn();
    window.dispatchEvent(
      new CustomEvent(PI_WIDGET_EVENT, {
        detail: { source: 'blackjack', event: 'round_settled', summary: '一局结束', acknowledge },
      }),
    );
    await Promise.resolve();
    expect(acknowledge).toHaveBeenCalledWith({ recorded: true });
    expect(runtime.getExtensions()[0]?.state.summary).toBe('一局结束');
    detach();
  });
});
