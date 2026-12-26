/**
 * Singleton runtime for single-file Pi JS extensions.
 * Extensions load into an AsyncFunction module wrapper, register tools /
 * commands / hooks with per-extension ownership, and every failure is isolated
 * into that extension's `lastError` instead of crashing the host.
 */

import { PiExtensionSourceError } from './piErrors';
import { evaluatePiExtension } from './piSource';
import { createPiApi, type PiApiHost } from './piRuntimeApi';
import {
  dispatchHookOn,
  parseToolArguments,
  runCommand,
  runTool,
} from './piRuntimeExecution';
import { PiRegistry } from './piRuntimeRegistry';
import { widgetPayload, type ExtensionEntry } from './piRuntimeSupport';
import type {
  PiCommandInfo,
  PiDelegatedTool,
  PiExtensionSnapshot,
  PiExtensionView,
  PiHookEvent,
  PiHookOutcome,
  PiRuntimeExtensionInput,
  PiToolInfo,
} from './piTypes';

export const PI_WIDGET_EVENT = 'rusttavern:widget-event';

/** Internal events already dispatched to hooks by `reportEvent`. */
const internalWidgetEvents = new WeakSet<Event>();

/** True when the DOM event originated from `PiRuntime.reportEvent` (hooks already ran). */
export function isInternalWidgetEvent(event: Event): boolean {
  return internalWidgetEvents.has(event);
}

export interface SyncOptions {
  /** Drop local entries missing from the server list (default true). */
  removeMissing?: boolean;
}

export class PiRuntime implements PiApiHost {
  private readonly registry = new PiRegistry();
  private domBridge: (() => void) | null = null;

  subscribe = (listener: () => void): (() => void) => this.registry.subscribe(listener);

  getSnapshot = (): PiExtensionSnapshot => this.registry.getSnapshot();

  private async loadEntry(entry: ExtensionEntry, source: string | null): Promise<void> {
    this.registry.clearSession(entry);
    entry.generation += 1;
    const generation = entry.generation;
    if (!entry.enabled) {
      entry.status = 'disabled';
      return;
    }
    if (!source || source.trim() === '') {
      entry.status = 'error';
      entry.lastError = entry.lastError ?? '缺少扩展源码';
      return;
    }
    entry.status = 'loading';
    entry.lastError = null;
    try {
      await evaluatePiExtension(source, createPiApi(this.registry, this, entry, generation));
      if (entry.generation !== generation) return;
      entry.status = 'active';
      entry.loadedSource = source;
      entry.lastError = null;
    } catch (error) {
      if (entry.generation !== generation) return;
      this.registry.clearSession(entry);
      entry.status = 'error';
      entry.lastError =
        error instanceof PiExtensionSourceError || error instanceof Error
          ? error.message
          : String(error);
    }
  }

  async syncFromServer(
    inputs: readonly PiRuntimeExtensionInput[],
    options: SyncOptions = {},
  ): Promise<void> {
    const removeMissing = options.removeMissing ?? true;
    if (removeMissing) {
      this.registry.clearExcept(new Set(inputs.map((input) => input.id)));
    }
    for (const input of inputs) {
      const previous = this.registry.entries.get(input.id);
      const { entry, source, previousName, previousEnabled } = this.registry.upsertInput(input);
      if (!input.enabled) {
        if (previous && (previousEnabled || entry.status !== 'disabled')) {
          this.registry.clearSession(entry);
        }
        entry.status = 'disabled';
        entry.lastError = input.last_error ?? null;
        continue;
      }
      const reusable =
        entry.status === 'active' &&
        entry.loadedSource === source &&
        entry.source === source &&
        previousName === input.name;
      if (input.last_error !== undefined) entry.lastError = input.last_error ?? null;
      if (!reusable) await this.loadEntry(entry, source);
    }
    this.registry.emit();
  }

  async loadExtension(input: PiRuntimeExtensionInput): Promise<void> {
    await this.syncFromServer([input], { removeMissing: false });
  }

  removeExtension(id: string): void {
    const entry = this.registry.entries.get(id);
    if (!entry) return;
    this.registry.clearSession(entry);
    this.registry.entries.delete(id);
    this.registry.emit();
  }

  reset(): void {
    this.registry.reset();
  }

  executeTool(
    name: string,
    args: Record<string, unknown> = {},
    callerCtx: Record<string, unknown> = {},
  ): Promise<unknown> {
    return runTool(this.registry, name, args, callerCtx);
  }

  executeCommand(
    name: string,
    args = '',
    callerCtx: Record<string, unknown> = {},
  ): Promise<unknown> {
    return runCommand(this.registry, name, args, callerCtx);
  }

  /** Executes a delegated tool request emitted by the generation SSE stream. */
  async handleToolCallRequest(request: {
    delegated?: boolean;
    name?: string;
    arguments?: unknown;
    id?: string;
  }): Promise<unknown> {
    if (!request.delegated) return null;
    if (!request.name) throw new Error('委派工具调用缺少 name');
    const args = parseToolArguments(request.arguments);
    return this.executeTool(request.name, args, request.id ? { callId: request.id } : {});
  }

  dispatchHook(
    event: PiHookEvent,
    payload: unknown,
    callerCtx: Record<string, unknown> = {},
  ): Promise<PiHookOutcome[]> {
    return dispatchHookOn(this.registry, event, payload, callerCtx);
  }

  reportEvent(payload: Record<string, unknown>): Promise<PiHookOutcome[]> {
    const hooks = this.dispatchHook('widget_event', payload);
    if (typeof window !== 'undefined' && typeof CustomEvent === 'function') {
      try {
        const event = new CustomEvent(PI_WIDGET_EVENT, { detail: payload });
        internalWidgetEvents.add(event);
        window.dispatchEvent(event);
      } catch {
        /* DOM event forwarding is optional in non-browser hosts. */
      }
    }
    return hooks;
  }

  /** Listens to bridge CustomEvents from statusbar iframes. */
  attachDomBridge(target: Window = window): () => void {
    const handler = (event: Event): void => {
      if (internalWidgetEvents.has(event)) return;
      const detail = (event as CustomEvent<unknown>).detail;
      if (detail && typeof detail === 'object') {
        const acknowledge = (detail as Record<string, unknown>).acknowledge;
        if (typeof acknowledge === 'function') {
          try {
            (acknowledge as (ack: { recorded: boolean }) => void)({ recorded: true });
          } catch {
            /* Listener already settled. */
          }
        }
      }
      void this.dispatchHook('widget_event', widgetPayload(detail));
    };
    target.addEventListener(PI_WIDGET_EVENT, handler);
    const unsubscribe = (): void => target.removeEventListener(PI_WIDGET_EVENT, handler);
    this.domBridge = unsubscribe;
    return unsubscribe;
  }

  detachDomBridge(): void {
    this.domBridge?.();
    this.domBridge = null;
  }

  getTools(): PiToolInfo[] {
    return [...this.registry.tools.values()].map((tool) => ({ ...tool.info }));
  }

  getCommands(): PiCommandInfo[] {
    return [...this.registry.commands.values()].map((command) => ({ ...command.info }));
  }

  getExtensions(): PiExtensionView[] {
    return this.registry.getExtensions();
  }

  getDelegatedTools(): PiDelegatedTool[] {
    return this.registry.getDelegatedTools();
  }
}

export const piRuntime = new PiRuntime();

if (typeof window !== 'undefined') {
  piRuntime.attachDomBridge(window);
}
