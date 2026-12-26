import type { Group, GroupCreateRequest, GroupUpdateRequest } from '@/generated';

/** Backend `Group` plus the optional description stored in payload-first additional fields. */
export type GroupWithDescription = Group & { description?: string };

/** Narrows the payload-first `description` field to its string representation. */
export function toGroupWithDescription(group: Group): GroupWithDescription {
  const description = group.description;
  return typeof description === 'string' ? { ...group, description } : { ...group };
}

export interface GroupCharacterOption {
  /** Character avatar filename stored in `group.members`. */
  avatar: string;
  name: string;
}

export type ActivationStrategy = 0 | 1 | 2 | 3;

export interface ActivationStrategyOption {
  value: ActivationStrategy;
  label: string;
  hint: string;
}

export const ACTIVATION_STRATEGIES: readonly ActivationStrategyOption[] = [
  { value: 0, label: '自然轮流', hint: '按自然节奏挑选下一位发言角色' },
  { value: 1, label: '手动点名', hint: '由你点击选择下一位发言角色' },
  { value: 2, label: '池化随机', hint: '从成员池中随机挑选角色' },
  { value: 3, label: '按顺序', hint: '按照成员顺序依次发言' },
];

const STRATEGY_LABELS: Record<ActivationStrategy, string> = {
  0: '自然轮流',
  1: '手动点名',
  2: '池化随机',
  3: '按顺序',
};

export function normalizeActivationStrategy(value: number): ActivationStrategy {
  return value === 1 || value === 2 || value === 3 ? value : 0;
}

export function activationStrategyLabel(value: number): string {
  return STRATEGY_LABELS[normalizeActivationStrategy(value)];
}

export interface GroupEditorValue {
  name: string;
  description: string;
  members: string[];
  activation_strategy: ActivationStrategy;
  allow_self_responses: boolean;
}

export type GroupUpsertBody = GroupCreateRequest & {
  name: string;
  members: string[];
  activation_strategy: ActivationStrategy;
  allow_self_responses: boolean;
};

/** PUT sends only the editable fields; the backend preserves chat bookkeeping. */
export type GroupUpdateBody = GroupUpdateRequest;

export function groupEditorValueFrom(group: GroupWithDescription): GroupEditorValue {
  return {
    name: group.name,
    description: group.description ?? '',
    members: [...new Set(group.members)],
    activation_strategy: normalizeActivationStrategy(group.activation_strategy),
    allow_self_responses: group.allow_self_responses,
  };
}

export function groupUpsertBody(value: GroupEditorValue): GroupUpsertBody {
  const description = value.description.trim();
  return {
    name: value.name.trim(),
    ...(description ? { description } : {}),
    members: [...new Set(value.members)],
    activation_strategy: value.activation_strategy,
    allow_self_responses: value.allow_self_responses,
  };
}

export function emptyGroupValue(): GroupEditorValue {
  return {
    name: '',
    description: '',
    members: [],
    activation_strategy: 0,
    allow_self_responses: false,
  };
}

export function groupErrorMessage(error: unknown): string {
  return error instanceof Error ? error.message : '未知错误';
}
