import type { PresetType } from '../types';

export const SAMPLING_KEYS = [
  'temperature',
  'openai_max_context',
  'openai_max_tokens',
  'top_p',
  'frequency_penalty',
  'presence_penalty',
] as const;

export type SamplingKey = (typeof SAMPLING_KEYS)[number];
export type SamplingValues = Record<SamplingKey, number>;
export type SamplingInputs = Record<SamplingKey, string>;

export const DEFAULT_SAMPLING: SamplingValues = {
  temperature: 1,
  openai_max_context: 4095,
  openai_max_tokens: 300,
  top_p: 1,
  frequency_penalty: 0,
  presence_penalty: 0,
};

export function defaultPresetData(presetType: PresetType, name: string): Record<string, unknown> {
  switch (presetType) {
    case 'chat_completion':
      return {
        temperature: DEFAULT_SAMPLING.temperature,
        frequency_penalty: DEFAULT_SAMPLING.frequency_penalty,
        presence_penalty: DEFAULT_SAMPLING.presence_penalty,
        top_p: DEFAULT_SAMPLING.top_p,
        openai_max_context: DEFAULT_SAMPLING.openai_max_context,
        openai_max_tokens: DEFAULT_SAMPLING.openai_max_tokens,
        prompts: [
          {
            identifier: 'main',
            name: 'Main Prompt',
            system_prompt: true,
            role: 'system',
            content: "Write {{char}}'s next reply in a fictional chat between {{char}} and {{user}}.",
          },
          { identifier: 'chatHistory', name: 'Chat History', system_prompt: true, marker: true },
        ],
        prompt_order: [
          {
            character_id: 100001,
            order: [
              { identifier: 'main', enabled: true },
              { identifier: 'chatHistory', enabled: true },
            ],
          },
        ],
      };
    case 'sysprompt':
      return { name, content: '' };
    case 'reasoning':
      return { name, prefix: '', suffix: '', separator: '\n' };
    case 'instruct':
      return { name, input_sequence: '', output_sequence: '', system_sequence: '', stop_sequence: '' };
    case 'context':
      return { name, story_string: '', example_separator: '***', chat_start: '***' };
    default:
      return { name };
  }
}
