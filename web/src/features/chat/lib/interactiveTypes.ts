/**
 * Local wire types for Wave B Pi interactive DTOs (dice cards, tool runs,
 * widget events, versioned chat state). Replace with `@/generated` imports
 * once ts-rs exports the Rust structs.
 */

export type ReactionMode = 'queue' | 'auto' | 'silent';

export interface DiceTermView {
  kind: string;
  expression: string;
  negative: boolean;
  rolls: number[];
  kept_indices: number[];
  subtotal: number;
}

export interface DiceRollView {
  formula: string;
  normalized: string;
  label?: string | null;
  secret: boolean;
  total: number;
  terms: DiceTermView[];
  is_critical_success: boolean;
  is_critical_failure: boolean;
  dc?: number | null;
  target_under?: number | null;
  success?: boolean | null;
  tier?: string | null;
  summary: string;
}

export interface ToolRunView {
  call_id: string;
  name: string;
  arguments: string;
  ok: boolean;
  content: string;
  data: unknown;
  card_kind?: string | null;
  pending?: boolean;
  delegated?: boolean;
}

export interface WidgetEventView {
  id: string;
  source: string;
  event: string;
  summary: string;
  state_patch?: unknown;
  reaction?: ReactionMode | null;
  created_at: string;
  consumed: boolean;
}

export interface StateSnapshotView {
  version: number;
  reason: string;
  source: string;
  timestamp: string;
  state: Record<string, unknown>;
}

export interface InteractiveStateView {
  state: Record<string, unknown>;
  version: number;
  reaction_mode: ReactionMode;
  history: StateSnapshotView[];
  widget_events: WidgetEventView[];
}

export const BUILTIN_TOOL_NAMES = [
  'roll_dice',
  'get_state',
  'update_state',
  'recall_chat',
  'calc',
] as const;

export type BuiltinToolName = (typeof BUILTIN_TOOL_NAMES)[number];

export interface ToolToggleSettings {
  enabled: boolean;
  builtin: Record<string, boolean>;
}

export interface ExtensionToolSummary {
  id: string;
  name: string;
  enabled?: boolean;
  tools: readonly string[];
}

export interface DiceRollRequest {
  formula: string;
  label?: string | null;
  dc?: number | null;
  target_under?: number | null;
  record_event?: boolean;
}

export type InteractiveTab = 'dice' | 'state' | 'tools';

/** Canonical JSON object guard for `serde_json::Value` payloads in this feature. */
export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}
