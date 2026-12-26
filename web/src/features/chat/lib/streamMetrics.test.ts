import { describe, expect, it } from 'vitest';
import { computeStreamMetrics } from './streamMetrics';

describe('computeStreamMetrics', () => {
  it('computes ttft from request start and speed from completion usage', () => {
    expect(
      computeStreamMetrics({
        startedAt: 1000,
        firstTokenAt: 1250,
        finishedAt: 2250,
        usage: { prompt_tokens: 10, completion_tokens: 20 },
        text: 'ignored when usage exists',
      }),
    ).toEqual({ ttftMs: 250, tokensPerSec: 20 });
  });

  it('falls back to a char estimate and reports null when no tokens arrived', () => {
    expect(
      computeStreamMetrics({
        startedAt: 0,
        firstTokenAt: 100,
        finishedAt: 600,
        usage: null,
        text: '12345678',
        reasoning: '1234',
      }),
    ).toEqual({ ttftMs: 100, tokensPerSec: 6 });

    expect(
      computeStreamMetrics({
        startedAt: 0,
        firstTokenAt: null,
        finishedAt: 500,
        usage: { prompt_tokens: 5, completion_tokens: 0 },
        text: '',
      }),
    ).toEqual({ ttftMs: null, tokensPerSec: null });
  });
});
