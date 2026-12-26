import type { EntryPosition } from '@/generated/EntryPosition';

export const PRESET_TYPES = ['chat_completion', 'sysprompt', 'reasoning', 'instruct', 'context'] as const;

export type PresetType = (typeof PRESET_TYPES)[number];

export const PRESET_TYPE_LABELS: Record<PresetType, string> = {
  chat_completion: '聊天补全',
  sysprompt: '系统提示词',
  reasoning: '推理模板',
  instruct: '指令模板',
  context: '上下文模板',
};

export type PresetData = Record<string, unknown>;

export interface PresetDocument {
  name: string;
  presetType: PresetType;
  data: PresetData;
}

export interface PresetSaveResponse {
  saved: boolean;
  name: string;
}

export interface PresetDeleteResponse {
  deleted: boolean;
}

/** One world-info entry in scope of a preview scan (backend `EntryReport`). */
export interface WorldInfoEntryReport {
  world: string;
  uid: number;
  /** Entry title; empty for untitled entries. */
  comment: string;
  keys: string[];
  /** Fires on every request, without a key match. */
  constant: boolean;
  activated: boolean;
  /** Why the scan passed the entry over; `null` when it fired. */
  skipReason: string | null;
  matchedKeys: string[];
  /** Backend `EntryPosition` code: `before`, `after`, `at_depth`, … */
  position: EntryPosition;
  depth: number;
  content: string;
  /** Estimate of the entry text as it would be sent. */
  tokens: number;
}

export interface WorldInfoPreview {
  /** Entries in every book in scope; `0` means no worldbook is configured. */
  entriesInScope: number;
  budgetOverflowed: boolean;
  /** Estimate of all activated entries together. */
  activatedTokens: number;
  reports: WorldInfoEntryReport[];
}
