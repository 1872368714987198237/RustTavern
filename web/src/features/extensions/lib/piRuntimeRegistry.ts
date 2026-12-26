/** Owns the live extension registry, tool/command maps and React snapshot. */

import { PiRuntimeError } from './piErrors';
import {
  applyExtensionMeta,
  createEntry,
  toExtensionView,
  type ExtensionEntry,
  type RegisteredCommand,
  type RegisteredTool,
} from './piRuntimeSupport';
import type {
  PiCommandDefinition,
  PiDelegatedTool,
  PiExtensionSnapshot,
  PiExtensionView,
  PiJsonSchema,
  PiRuntimeExtensionInput,
  PiToolDefinition,
} from './piTypes';

export class PiRegistry {
  readonly entries = new Map<string, ExtensionEntry>();
  readonly tools = new Map<string, RegisteredTool>();
  readonly commands = new Map<string, RegisteredCommand>();
  private readonly listeners = new Set<() => void>();
  private revision = 0;
  private snapshot: PiExtensionSnapshot = { revision: 0, extensions: [], tools: [], commands: [] };

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  getSnapshot = (): PiExtensionSnapshot => this.snapshot;

  emit(): void {
    this.revision += 1;
    this.snapshot = {
      revision: this.revision,
      extensions: [...this.entries.values()].map(toExtensionView),
      tools: [...this.tools.values()].map((tool) => ({ ...tool.info })),
      commands: [...this.commands.values()].map((command) => ({ ...command.info })),
    };
    for (const listener of [...this.listeners]) listener();
  }

  clearSession(entry: ExtensionEntry): void {
    entry.generation += 1;
    for (const name of entry.tools) {
      if (this.tools.get(name)?.info.extensionId === entry.id) this.tools.delete(name);
    }
    for (const name of entry.commands) {
      if (this.commands.get(name)?.info.extensionId === entry.id) this.commands.delete(name);
    }
    entry.tools.clear();
    entry.commands.clear();
    entry.hooks.clear();
    entry.loadedSource = null;
  }

  clearExcept(keep: ReadonlySet<string>): void {
    for (const [id, entry] of [...this.entries]) {
      if (keep.has(id)) continue;
      this.clearSession(entry);
      this.entries.delete(id);
    }
  }

  upsertInput(input: PiRuntimeExtensionInput): {
    entry: ExtensionEntry;
    source: string | null;
    previousName: string;
    previousEnabled: boolean;
  } {
    const existing = this.entries.get(input.id);
    if (!existing) {
      const entry = createEntry();
      const source = input.source ?? null;
      applyExtensionMeta(entry, input, source);
      this.entries.set(entry.id, entry);
      return { entry, source, previousName: '', previousEnabled: false };
    }
    const previousName = existing.name;
    const previousEnabled = existing.enabled;
    const source = input.source ?? existing.source ?? null;
    applyExtensionMeta(existing, input, source);
    return { entry: existing, source, previousName, previousEnabled };
  }

  registerTool(entry: ExtensionEntry, generation: number, definition: PiToolDefinition): void {
    this.assertCurrent(entry, generation);
    if (!definition || typeof definition !== 'object') {
      throw new PiRuntimeError('registerTool 需要工具定义对象');
    }
    const name = typeof definition.name === 'string' ? definition.name.trim() : '';
    if (name === '') throw new PiRuntimeError('registerTool 需要非空 name');
    if (typeof definition.execute !== 'function') throw new PiRuntimeError(`工具 ${name} 需要 execute 函数`);
    if (this.tools.has(name)) throw new PiRuntimeError(`工具名已被注册：${name}`);
    const parameters: PiJsonSchema =
      definition.parameters && typeof definition.parameters === 'object'
        ? definition.parameters
        : { type: 'object', properties: {} };
    this.tools.set(name, {
      info: {
        name,
        description: typeof definition.description === 'string' ? definition.description : '',
        parameters,
        extensionId: entry.id,
        extensionName: entry.name,
      },
      execute: definition.execute,
    });
    entry.tools.add(name);
  }

  registerCommand(entry: ExtensionEntry, generation: number, definition: PiCommandDefinition): void {
    this.assertCurrent(entry, generation);
    if (!definition || typeof definition !== 'object') {
      throw new PiRuntimeError('registerCommand 需要命令定义对象');
    }
    const raw = typeof definition.name === 'string' ? definition.name.trim() : '';
    const name = raw.startsWith('/') ? raw.slice(1) : raw;
    if (name === '') throw new PiRuntimeError('registerCommand 需要非空 name');
    if (typeof definition.execute !== 'function') throw new PiRuntimeError(`命令 ${name} 需要 execute 函数`);
    if (this.commands.has(name)) throw new PiRuntimeError(`命令名已被注册：/${name}`);
    this.commands.set(name, {
      info: {
        name,
        description: typeof definition.description === 'string' ? definition.description : '',
        ...(typeof definition.usage === 'string' ? { usage: definition.usage } : {}),
        extensionId: entry.id,
        extensionName: entry.name,
      },
      execute: definition.execute,
    });
    entry.commands.add(name);
  }

  assertCurrent(entry: ExtensionEntry, generation: number): void {
    if (entry.generation !== generation || !entry.enabled) {
      throw new PiRuntimeError(`扩展已停用或重新加载：${entry.id}`);
    }
  }

  activeEntry(extensionId: string): ExtensionEntry {
    const entry = this.entries.get(extensionId);
    if (!entry || !entry.enabled || (entry.status !== 'active' && entry.status !== 'loading')) {
      throw new PiRuntimeError(`扩展未启用：${extensionId}`);
    }
    return entry;
  }

  recordRuntimeError(entry: ExtensionEntry, error: unknown, label: string): string {
    const message = `${label}：${error instanceof Error ? error.message || error.name : String(error)}`;
    entry.lastError = message;
    this.emit();
    return message;
  }

  reset(): void {
    for (const entry of this.entries.values()) this.clearSession(entry);
    this.entries.clear();
    this.tools.clear();
    this.commands.clear();
    this.emit();
  }

  getExtensions(): PiExtensionView[] {
    return [...this.entries.values()].map(toExtensionView);
  }

  getDelegatedTools(): PiDelegatedTool[] {
    return [...this.tools.values()].map((tool) => ({
      type: 'function',
      function: {
        name: tool.info.name,
        description: tool.info.description,
        parameters: tool.info.parameters,
      },
    }));
  }
}
