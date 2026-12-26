import { describe, expect, it } from 'vitest';
import { parseGenerationFrame } from './streamFrames';

describe('parseGenerationFrame', () => {
  it('parses every generation stream frame type', () => {
    expect(parseGenerationFrame('{"type":"started","generation_id":"g1","operation":"normal"}')).toMatchObject({
      type: 'started',
      generation_id: 'g1',
      operation: 'normal',
    });
    expect(
      parseGenerationFrame('{"type":"delta","delta":"He","text":"Hello","reasoning":"hm"}'),
    ).toMatchObject({ type: 'delta', delta: 'He', text: 'Hello', reasoning: 'hm' });
    expect(
      parseGenerationFrame('{"type":"html","html":"<p>x</p>","text":"x","is_final":true}'),
    ).toEqual({ type: 'html', html: '<p>x</p>', text: 'x', is_final: true });
    expect(
      parseGenerationFrame('{"type":"tool_call","index":1,"id":"call-1","name":"search","arguments":"{}"}'),
    ).toMatchObject({ type: 'tool_call', index: 1, id: 'call-1', name: 'search', arguments: '{}' });
    expect(parseGenerationFrame('{"type":"usage","prompt_tokens":10,"completion_tokens":3}')).toMatchObject({
      type: 'usage',
      prompt_tokens: 10,
      completion_tokens: 3,
    });
    expect(
      parseGenerationFrame(
        '{"type":"done","status":"finished","text":"hi","message_index":2,"swipe_id":0,"persisted":true}',
      ),
    ).toMatchObject({
      type: 'done',
      status: 'finished',
      text: 'hi',
      message_index: 2,
      swipe_id: 0,
      persisted: true,
    });
    expect(
      parseGenerationFrame('{"type":"error","code":"upstream_failure","message":"boom"}'),
    ).toEqual({ type: 'error', code: 'upstream_failure', message: 'boom' });
    expect(
      parseGenerationFrame(
        '{"type":"retry_scheduled","attempt":1,"max_retries":3,"reason":"输出不足 100 tokens","delay_ms":1500}',
      ),
    ).toEqual({
      type: 'retry_scheduled',
      attempt: 1,
      max_retries: 3,
      reason: '输出不足 100 tokens',
      delay_ms: 1500,
    });
  });

  it('fills defaults and ignores unknown or malformed frames', () => {
    expect(parseGenerationFrame('{"type":"done"}')).toMatchObject({
      type: 'done',
      status: 'finished',
      text: '',
      reasoning: '',
      persisted: false,
    });
    expect(parseGenerationFrame('{"type":"error"}')).toMatchObject({ message: '生成失败' });
    expect(parseGenerationFrame('{"type":"retry_scheduled"}')).toEqual({
      type: 'retry_scheduled',
      attempt: 1,
      max_retries: 0,
      reason: '',
      delay_ms: 0,
    });
    expect(parseGenerationFrame('{"type":"mystery"}')).toBeNull();
    expect(parseGenerationFrame('not json')).toBeNull();
    expect(parseGenerationFrame('[]')).toBeNull();
  });
});
