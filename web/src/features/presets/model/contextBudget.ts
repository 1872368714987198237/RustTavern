import { DEFAULT_SAMPLING } from './presetDefaults';
import { entryTokenEstimate } from './presetEntry';
import type { PromptDraft } from './presetDraft';

/** Used when `openai_max_context` is blank or not a positive number. */
export const FALLBACK_MAX_CONTEXT = 8192;

export type BudgetTone = 'ok' | 'warn' | 'danger';

export interface ContextBudget {
  /** Tokens of the enabled, non-marker preset entries. */
  prompts: number;
  /** `openai_max_tokens`: reserved for the reply, not available to the history. */
  reply: number;
  maxContext: number;
  /** Room left for the chat history; `0` when the preset and the reply fill the context. */
  history: number;
  /** Share of the context taken by prompts + reply; above `1` when it does not fit. */
  used: number;
  /** Tokens by which prompts + reply exceed the context. */
  overflow: number;
  tone: BudgetTone;
}

/** A positive number the user typed, or `null` when the field is blank or invalid. */
export function positiveInput(text: string): number | null {
  const trimmed = text.trim();
  if (trimmed === '') return null;
  const value = Number(trimmed);
  return Number.isFinite(value) && value > 0 ? value : null;
}

export function budgetTone(used: number): BudgetTone {
  if (used > 0.9) return 'danger';
  return used >= 0.7 ? 'warn' : 'ok';
}

/** Estimate of what the preset costs against `openai_max_context`; blank limits fall back to their defaults. */
export function contextBudget(
  prompts: readonly PromptDraft[],
  maxContext: number | null,
  maxTokens: number | null,
): ContextBudget {
  const limit = maxContext !== null && maxContext > 0 ? maxContext : FALLBACK_MAX_CONTEXT;
  const reply = maxTokens !== null && maxTokens > 0 ? maxTokens : DEFAULT_SAMPLING.openai_max_tokens;
  const entries = prompts.reduce((sum, entry) => sum + (entry.enabled ? entryTokenEstimate(entry) : 0), 0);
  const taken = entries + reply;
  const used = taken / limit;
  return {
    prompts: entries,
    reply,
    maxContext: limit,
    history: Math.max(0, limit - taken),
    used,
    overflow: Math.max(0, taken - limit),
    tone: budgetTone(used),
  };
}
