/**
 * Single-file Pi extension source loading without a bundler:
 * `export default function (pi) { ... }` becomes an AsyncFunction body that
 * returns the default export, then invokes it with the `pi` API object.
 */

import { PiExtensionSourceError, piErrorMessage } from './piErrors';
import type { PiApi } from './piTypes';

type AsyncFunctionConstructor = new (...args: string[]) => (...args: unknown[]) => Promise<unknown>;

const AsyncFunction = Object.getPrototypeOf(async function () {})
  .constructor as AsyncFunctionConstructor;

const UNSUPPORTED_MODULE_SYNTAX = /\b(?:import|export)\b/;

/** Replaces strings and comments with spaces while preserving offsets/newlines. */
function maskLiteralsAndComments(source: string): string {
  let output = '';
  let index = 0;
  while (index < source.length) {
    const char = source[index]!;
    const next = source[index + 1];
    if (char === '/' && next === '/') {
      output += '  ';
      index += 2;
      while (index < source.length && source[index] !== '\n') {
        output += ' ';
        index += 1;
      }
      continue;
    }
    if (char === '/' && next === '*') {
      output += '  ';
      index += 2;
      while (index < source.length && !(source[index] === '*' && source[index + 1] === '/')) {
        output += source[index] === '\n' ? '\n' : ' ';
        index += 1;
      }
      if (index < source.length) {
        output += '  ';
        index += 2;
      }
      continue;
    }
    if (char === "'" || char === '"' || char === '`') {
      const quote = char;
      output += char;
      index += 1;
      while (index < source.length) {
        const current = source[index]!;
        if (current === '\\' && index + 1 < source.length) {
          const escaped = source[index + 1]!;
          output += escaped === '\n' ? ' \n' : '  ';
          index += 2;
          continue;
        }
        output += current === '\n' ? '\n' : ' ';
        index += 1;
        if (current === quote) break;
      }
      continue;
    }
    output += char;
    index += 1;
  }
  return output;
}

/** Rewrites the single `export default` into `return`, rejecting other module syntax. */
export function transformPiExtensionSource(source: string): string {
  if (typeof source !== 'string' || source.trim().length === 0) {
    throw new PiExtensionSourceError('扩展源码不能为空');
  }
  const masked = maskLiteralsAndComments(source);
  const match = /\bexport\s+default\b/.exec(masked);
  if (!match) {
    throw new PiExtensionSourceError('扩展源码必须包含 export default function (pi) { ... }');
  }
  const before = masked.slice(0, match.index);
  const after = masked.slice(match.index + match[0].length);
  if (UNSUPPORTED_MODULE_SYNTAX.test(before) || UNSUPPORTED_MODULE_SYNTAX.test(after)) {
    throw new PiExtensionSourceError('单文件 Pi 扩展只支持一个 export default，且不支持 import / 其他 export');
  }
  const head = source.slice(0, match.index);
  const tail = source.slice(match.index + match[0].length);
  return `${head}return ${tail}`;
}

export function compilePiExtension(source: string): (pi: PiApi) => Promise<unknown> {
  const transformed = transformPiExtensionSource(source);
  let factory: (...args: unknown[]) => Promise<unknown>;
  try {
    factory = new AsyncFunction(`"use strict";\n${transformed}`);
  } catch (error) {
    throw new PiExtensionSourceError(`扩展语法错误：${piErrorMessage(error)}`);
  }
  return async (pi: PiApi): Promise<unknown> => {
    const exported: unknown = await factory();
    if (typeof exported !== 'function') {
      throw new PiExtensionSourceError('export default 必须导出一个函数，例如 export default function (pi) { ... }');
    }
    return await (exported as (api: PiApi) => unknown)(pi);
  };
}

export interface PiSourceValidation {
  ok: boolean;
  error?: string;
}

/** Live syntax check used by the editor modal (compiles without executing). */
export function validatePiExtensionSource(source: string): PiSourceValidation {
  try {
    compilePiExtension(source);
    return { ok: true };
  } catch (error) {
    return { ok: false, error: piErrorMessage(error) };
  }
}

export async function evaluatePiExtension(source: string, pi: PiApi): Promise<void> {
  const run = compilePiExtension(source);
  await run(pi);
}
