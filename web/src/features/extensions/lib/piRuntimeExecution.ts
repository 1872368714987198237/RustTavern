/** Tool/command execution and hook dispatch with per-extension error isolation. */

import { PiRuntimeError, piErrorMessage } from './piErrors';
import type { PiRegistry } from './piRuntimeRegistry';
import type { ExtensionEntry } from './piRuntimeSupport';
import type { PiExecutionContext, PiHookEvent, PiHookOutcome } from './piTypes';

export function parseToolArguments(raw: unknown): Record<string, unknown> {
  if (raw && typeof raw === 'object' && !Array.isArray(raw)) return raw as Record<string, unknown>;
  if (typeof raw === 'string') {
    if (raw.trim() === '') return {};
    try {
      const parsed: unknown = JSON.parse(raw);
      return parsed && typeof parsed === 'object' && !Array.isArray(parsed)
        ? (parsed as Record<string, unknown>)
        : {};
    } catch {
      throw new PiRuntimeError('工具调用参数不是合法 JSON');
    }
  }
  return {};
}

export function dispatchHookOn(
  registry: PiRegistry,
  event: PiHookEvent,
  payload: unknown,
  callerCtx: Record<string, unknown> = {},
): Promise<PiHookOutcome[]> {
  const outcomes: PiHookOutcome[] = [];
  const pending: Promise<void>[] = [];
  for (const entry of registry.entries.values()) {
    if (!entry.enabled || entry.status !== 'active') continue;
    const handlers = entry.hooks.get(event);
    if (!handlers || handlers.length === 0) continue;
    const ctx: PiExecutionContext = {
      ...callerCtx,
      extensionId: entry.id,
      extensionName: entry.name,
    };
    for (const handler of [...handlers]) {
      try {
        const value = handler(payload, ctx);
        if (value && typeof (value as PromiseLike<unknown>).then === 'function') {
          pending.push(
            Promise.resolve(value).then(
              (result) => {
                outcomes.push({ extensionId: entry.id, ok: true, result });
              },
              (error: unknown) => {
                const message = registry.recordRuntimeError(entry, error, `钩子 ${event}`);
                outcomes.push({ extensionId: entry.id, ok: false, error: message });
              },
            ),
          );
        } else {
          outcomes.push({ extensionId: entry.id, ok: true, result: value });
        }
      } catch (error) {
        const message = registry.recordRuntimeError(entry, error, `钩子 ${event}`);
        outcomes.push({ extensionId: entry.id, ok: false, error: message });
      }
    }
  }
  return pending.length > 0 ? Promise.all(pending).then(() => outcomes) : Promise.resolve(outcomes);
}

export async function runTool(
  registry: PiRegistry,
  name: string,
  args: Record<string, unknown>,
  callerCtx: Record<string, unknown>,
): Promise<unknown> {
  const registered = registry.tools.get(name);
  if (!registered) throw new PiRuntimeError(`未找到扩展工具：${name}`);
  const entry = registry.activeEntry(registered.info.extensionId);
  const ctx: PiExecutionContext = {
    ...callerCtx,
    extensionId: entry.id,
    extensionName: entry.name,
  };
  try {
    const result = await registered.execute(args, ctx);
    await dispatchHookOn(registry, 'tool_result', { tool: name, args, ok: true, result }, ctx);
    return result;
  } catch (error) {
    const message = registry.recordRuntimeError(entry, error, `工具 ${name}`);
    await dispatchHookOn(registry, 'tool_result', { tool: name, args, ok: false, error: message }, ctx);
    throw error instanceof PiRuntimeError
      ? error
      : new PiRuntimeError(`扩展工具 ${name} 执行失败：${piErrorMessage(error)}`);
  }
}

export async function runCommand(
  registry: PiRegistry,
  rawName: string,
  args: string,
  callerCtx: Record<string, unknown>,
): Promise<unknown> {
  const name = rawName.trim().replace(/^\//, '');
  const registered = registry.commands.get(name);
  if (!registered) throw new PiRuntimeError(`未找到扩展命令：/${name}`);
  const entry: ExtensionEntry = registry.activeEntry(registered.info.extensionId);
  const ctx: PiExecutionContext = {
    ...callerCtx,
    extensionId: entry.id,
    extensionName: entry.name,
  };
  try {
    return await registered.execute(args, ctx);
  } catch (error) {
    registry.recordRuntimeError(entry, error, `命令 /${name}`);
    throw error instanceof PiRuntimeError
      ? error
      : new PiRuntimeError(`扩展命令 /${name} 执行失败：${piErrorMessage(error)}`);
  }
}
