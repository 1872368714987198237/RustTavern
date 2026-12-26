import type { WorldInfoSummary as GeneratedWorldInfoSummary } from '@/generated';

/** World info summary as returned by `GET /api/v1/worldinfo`. */
export type WorldInfoSummary = GeneratedWorldInfoSummary & {
  entryCount?: number;
};

/** Editable fields of one lorebook entry; unknown stored fields live in `raw`. */
export interface WorldInfoEntry {
  uid: number;
  comment: string;
  key: string[];
  content: string;
  constant: boolean;
  disable: boolean;
  order: number;
  position: number;
  depth: number;
  raw: Record<string, unknown>;
}

export interface WorldInfoBook {
  name: string;
  entries: WorldInfoEntry[];
}

export interface WorldInfoSaveResponse {
  saved: boolean;
  name: string;
}

export interface WorldInfoDeleteResponse {
  deleted: boolean;
}

export const WORLD_INFO_POSITIONS = [
  { value: 0, label: '角色定义前 (before)' },
  { value: 1, label: '角色定义后 (after)' },
  { value: 2, label: '作者注上方 (author note top)' },
  { value: 3, label: '作者注下方 (author note bottom)' },
  { value: 4, label: '对话深度 (at depth)' },
  { value: 5, label: '示例对话前 (examples top)' },
  { value: 6, label: '示例对话后 (examples bottom)' },
  { value: 7, label: '命名出口 (outlet)' },
] as const;

/** Position names used by activation results. */
export const WORLD_INFO_POSITION_LABELS: Record<string, string> = {
  before: '角色定义前',
  after: '角色定义后',
  author_note_top: '作者注上方',
  author_note_bottom: '作者注下方',
  at_depth: '对话深度',
  example_messages_top: '示例对话前',
  example_messages_bottom: '示例对话后',
  outlet: '命名出口',
};

export interface WorldInfoActivationEntry {
  world: string;
  uid: number;
  comment: string;
  content: string;
  order: number;
  position: string;
}

export interface WorldInfoDepthEntries {
  depth: number;
  role: string;
  entries: string[];
}

export interface WorldInfoActivationSettings {
  depth: number;
  budget_percent: number;
  recursive: boolean;
}

export interface WorldInfoActivation {
  before: string[];
  after: string[];
  examples: [boolean, string][];
  depth_entries: WorldInfoDepthEntries[];
  author_note_before: string[];
  author_note_after: string[];
  outlets: Record<string, string[]>;
  activated: WorldInfoActivationEntry[];
  loops: number;
  budget_overflowed: boolean;
  entries_in_scope: number;
  settings: WorldInfoActivationSettings;
}

/** `POST /api/v1/worldinfo/activate` — all scope fields are optional. */
export interface WorldInfoActivateRequest {
  messages: string[];
  dry_run?: boolean;
  trigger?: string;
  max_context?: number;
  character?: string;
  chat?: string;
  user_name?: string;
  preset?: string;
}
