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
