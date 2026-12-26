import { describe, expect, it } from 'vitest';
import { defaultPresetData } from './presetDefaults';
import { parsePresetDraft, parseSamplingInputs, samplingInputs, serializePresetDraft } from './presetDraft';

describe('preset draft', () => {
  it('reads the 100001 prompt order and serializes edits without dropping other groups or fields', () => {
    const data: Record<string, unknown> = {
      custom_field: 'keep',
      temperature: 0.7,
      top_p: 0.9,
      prompts: [
        { identifier: 'main', name: 'Main', content: 'Hello', role: 'system', extra: 1 },
        { identifier: 'chatHistory', name: 'Chat History', marker: true },
      ],
      prompt_order: [
        { character_id: 100000, order: [{ identifier: 'main', enabled: true }] },
        {
          character_id: 100001,
          order: [
            { identifier: 'main', enabled: true },
            { identifier: 'chatHistory', enabled: false },
          ],
        },
      ],
    };

    const draft = parsePresetDraft(data);
    expect(draft.prompts.map((prompt) => [prompt.identifier, prompt.enabled])).toEqual([
      ['main', true],
      ['chatHistory', false],
    ]);
    expect(draft.sampling.temperature).toBe(0.7);
    expect(draft.sampling.openai_max_tokens).toBe(300);

    const main = draft.prompts[0];
    const history = draft.prompts[1];
    expect(main).toBeDefined();
    expect(history).toBeDefined();
    if (!main || !history) return;

    const saved = serializePresetDraft(
      {
        ...draft,
        prompts: [
          { ...history, enabled: true },
          { ...main, enabled: false, content: 'Updated main' },
        ],
      },
      { ...draft.sampling, temperature: 0.65 },
    );

    expect(saved.custom_field).toBe('keep');
    expect(saved.temperature).toBe(0.65);
    expect(saved.prompts).toEqual([
      { identifier: 'main', name: 'Main', content: 'Updated main', role: 'system', extra: 1 },
      { identifier: 'chatHistory', name: 'Chat History', marker: true },
    ]);
    expect(saved.prompt_order).toEqual([
      { character_id: 100000, order: [{ identifier: 'main', enabled: true }] },
      {
        character_id: 100001,
        order: [
          { identifier: 'chatHistory', enabled: true },
          { identifier: 'main', enabled: false },
        ],
      },
    ]);
  });

  it('derives prompt rows from definitions when no prompt_order exists and creates the 100001 group on save', () => {
    const draft = parsePresetDraft({
      prompts: [
        { identifier: 'main', name: 'Main', content: 'Hi' },
        { identifier: 'chatHistory', name: 'History', marker: true },
      ],
    });

    expect(draft.prompts.map((prompt) => prompt.identifier)).toEqual(['main', 'chatHistory']);
    const saved = serializePresetDraft(draft, draft.sampling);
    expect(saved.prompt_order).toEqual([
      {
        character_id: 100001,
        order: [
          { identifier: 'main', enabled: true },
          { identifier: 'chatHistory', enabled: true },
        ],
      },
    ]);
  });

  it('round-trips sampling inputs and rejects invalid numbers', () => {
    const draft = parsePresetDraft({ temperature: '0.8', openai_max_tokens: '512' });
    const inputs = samplingInputs(draft.sampling);
    expect(inputs.temperature).toBe('0.8');
    expect(inputs.openai_max_tokens).toBe('512');

    expect(parseSamplingInputs({ ...inputs, top_p: '0.95' })).toMatchObject({
      temperature: 0.8,
      openai_max_tokens: 512,
      top_p: 0.95,
    });
    expect(parseSamplingInputs({ ...inputs, temperature: '' })).toBeNull();
    expect(parseSamplingInputs({ ...inputs, presence_penalty: 'abc' })).toBeNull();
  });

  it('builds sensible defaults for each preset kind', () => {
    const chat = defaultPresetData('chat_completion', 'New');
    expect(chat.prompts).toHaveLength(2);
    expect(chat.prompt_order).toEqual([
      expect.objectContaining({ character_id: 100001 }),
    ]);
    expect(defaultPresetData('sysprompt', 'Simple')).toEqual({ name: 'Simple', content: '' });
    expect(defaultPresetData('reasoning', 'Think')).toMatchObject({ name: 'Think', separator: '\n' });
  });
});
