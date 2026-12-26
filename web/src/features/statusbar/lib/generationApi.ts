/** Generation, prompt injection and slash-command bridge functions of Tavern-Helper. */

import {
  executeSlash,
  generateApi,
  generateRawApi,
  getModelListApi,
  stopGenerationApi,
  type RequestOptions,
} from '../api';
import { getHostState } from '../model/hostContext';
import { scopeQuery } from './scope';
import { eventEmit } from './eventBus';
import { iframe_events } from './eventTables';
import { notifyError } from './notify';
import type {
  GenerateConfig,
  GenerateDetailedResult,
  GenerateRawConfig,
  InjectionPrompt,
  InjectPromptsOptions,
  JsonObject,
} from './types';

interface RegisteredInjection {
  prompt: InjectionPrompt;
  once: boolean;
}

interface ActiveGeneration {
  controller: AbortController;
  kind: 'generate' | 'generateRaw';
}

const injections = new Map<string, RegisteredInjection>();
const activeGenerations = new Map<string, ActiveGeneration>();
let generationCounter = 0;

async function shouldKeep(prompt: InjectionPrompt): Promise<boolean> {
  if (!prompt.filter) return true;
  return Boolean(await prompt.filter());
}

async function collectInjects(config: GenerateConfig): Promise<JsonObject[]> {
  const injects: InjectionPrompt[] = [...injections.values()].map((entry) => entry.prompt);
  const collected: JsonObject[] = [];
  for (const prompt of injects) {
    if (!(await shouldKeep(prompt))) continue;
    collected.push({
      id: prompt.id,
      position: prompt.position,
      depth: prompt.depth,
      role: prompt.role,
      content: prompt.content,
      should_scan: prompt.should_scan,
    });
  }
  for (const item of config.injects ?? []) {
    collected.push(item as unknown as JsonObject);
  }
  for (const [id, entry] of [...injections.entries()]) {
    if (entry.once) injections.delete(id);
  }
  return collected;
}

async function runGeneration(
  kind: 'generate' | 'generateRaw',
  config: GenerateConfig,
  request: (payload: JsonObject, options?: RequestOptions) => Promise<{ content: string; reasoning?: string; reasoning_signature?: string; tool_calls?: unknown[] } | string>,
): Promise<string | GenerateDetailedResult> {
  const generationId = config.generation_id ?? `th-gen-${Date.now()}-${generationCounter++}`;
  const active: ActiveGeneration = { controller: new AbortController(), kind };
  activeGenerations.set(generationId, active);
  const payload: JsonObject = {
    ...(config as unknown as JsonObject),
    generation_id: generationId,
    injects: await collectInjects(config),
    character: getHostState().currentCharacter ?? undefined,
    chat: getHostState().chatFileName ?? undefined,
  };
  eventEmit(iframe_events.GENERATION_REQUESTED, generationId, kind, config).catch((error: unknown) =>
    notifyError('生成事件处理失败', error),
  );
  await eventEmit(iframe_events.GENERATION_STARTED, generationId);
  try {
    const response = await request(payload, { signal: active.controller.signal });
    const text = typeof response === 'string' ? response : response.content;
    await eventEmit(iframe_events.STREAM_TOKEN_RECEIVED_FULLY, text, generationId);
    await eventEmit(iframe_events.GENERATION_ENDED, text, generationId);
    const wantsDetailed = Boolean(config.should_return_reasoning) || Boolean(config.tools && config.tools.length > 0);
    if (!wantsDetailed) return text;
    if (typeof response === 'string') return { content: response };
    return {
      content: response.content,
      ...(response.reasoning !== undefined ? { reasoning: response.reasoning } : {}),
      ...(response.reasoning_signature !== undefined ? { reasoning_signature: response.reasoning_signature } : {}),
      ...(response.tool_calls !== undefined ? { tool_calls: response.tool_calls as GenerateDetailedResult['tool_calls'] } : {}),
    };
  } catch (error) {
    await eventEmit(iframe_events.GENERATION_ENDED, '', generationId);
    throw error;
  } finally {
    activeGenerations.delete(generationId);
  }
}

export function generate(config: GenerateConfig & { should_return_reasoning: true }): Promise<GenerateDetailedResult>;
export function generate(
  config: GenerateConfig & { should_return_reasoning?: false; tools?: [] | undefined },
): Promise<string>;
export function generate(config: GenerateConfig): Promise<string | GenerateDetailedResult>;
export function generate(config: GenerateConfig): Promise<string | GenerateDetailedResult> {
  return runGeneration('generate', config, generateApi);
}

export function generateRaw(config: GenerateRawConfig & { should_return_reasoning: true }): Promise<GenerateDetailedResult>;
export function generateRaw(
  config: GenerateRawConfig & { should_return_reasoning?: false; tools?: [] | undefined },
): Promise<string>;
export function generateRaw(config: GenerateRawConfig): Promise<string | GenerateDetailedResult>;
export function generateRaw(config: GenerateRawConfig): Promise<string | GenerateDetailedResult> {
  return runGeneration('generateRaw', config, generateRawApi);
}

export function stopGenerationById(generation_id: string): boolean {
  const active = activeGenerations.get(generation_id);
  if (!active) return false;
  active.controller.abort();
  activeGenerations.delete(generation_id);
  void stopGenerationApi(generation_id).catch((error: unknown) => notifyError('停止生成失败', error));
  return true;
}

export function stopAllGeneration(): boolean {
  const stopped = activeGenerations.size > 0;
  for (const active of activeGenerations.values()) active.controller.abort();
  activeGenerations.clear();
  void stopGenerationApi().catch((error: unknown) => notifyError('停止全部生成失败', error));
  return stopped;
}

export function isGenerating(): boolean {
  return activeGenerations.size > 0;
}

export function getModelList(custom_api: { apiurl: string; key?: string }): Promise<string[]> {
  if (!custom_api || typeof custom_api.apiurl !== 'string') {
    throw new TypeError('getModelList: 需要 { apiurl, key? }');
  }
  return getModelListApi(custom_api);
}

export function getProxyPresetNames(): string[] {
  return getHostState().proxyPresetNames.slice();
}

export function injectPrompts(
  prompts: InjectionPrompt[],
  options: InjectPromptsOptions = {},
): { uninject: () => void } {
  const ids: string[] = [];
  for (const prompt of prompts) {
    if (!prompt.id) throw new TypeError('injectPrompts: 每个提示词都需要 id');
    injections.set(prompt.id, { prompt: { ...prompt }, once: Boolean(options.once) });
    ids.push(prompt.id);
  }
  return { uninject: () => uninjectPrompts(ids) };
}

export function uninjectPrompts(ids: string[]): void {
  for (const id of ids) injections.delete(id);
}

export async function triggerSlash(command: string): Promise<string> {
  if (typeof command !== 'string') throw new TypeError('triggerSlash: command 必须是字符串');
  return executeSlash({ ...scopeQuery(), command });
}

export function resetGenerationForTests(): void {
  activeGenerations.clear();
  injections.clear();
  generationCounter = 0;
}
