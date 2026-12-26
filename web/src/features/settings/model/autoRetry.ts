/**
 * Client model for `sillytavern.rusttavern_auto_retry`: defaults, tolerant
 * parsing and the persistence key used by `PATCH /api/v1/settings`.
 */

export const AUTO_RETRY_SETTINGS_KEY = 'rusttavern_auto_retry';

export interface AutoRetrySettings {
  enabled: boolean;
  max_retries: number;
  min_tokens: number;
  retry_on_error: boolean;
  retry_on_empty: boolean;
  retry_delay_ms: number;
  backoff_multiplier: number;
}

/** Mirrors the backend `AutoRetryConfig::default()` (retry off by default). */
export const DEFAULT_AUTO_RETRY_SETTINGS: AutoRetrySettings = {
  enabled: false,
  max_retries: 3,
  min_tokens: 0,
  retry_on_error: true,
  retry_on_empty: true,
  retry_delay_ms: 1500,
  backoff_multiplier: 1.5,
};

export const TOKEN_PRESETS = [0, 50, 150, 300] as const;

function asRecord(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === 'object' && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function readBool(value: unknown, fallback: boolean): boolean {
  if (typeof value === 'boolean') return value;
  if (typeof value === 'number') return value !== 0;
  return fallback;
}

function clampNumber(value: unknown, fallback: number, min: number, max: number): number {
  if (typeof value !== 'number' || !Number.isFinite(value)) return fallback;
  return Math.min(max, Math.max(min, value));
}

export function parseAutoRetrySettings(sillytavern: unknown): AutoRetrySettings {
  const document = asRecord(sillytavern);
  const raw = asRecord(document?.[AUTO_RETRY_SETTINGS_KEY]);
  if (!raw) return { ...DEFAULT_AUTO_RETRY_SETTINGS };
  const defaults = DEFAULT_AUTO_RETRY_SETTINGS;
  return {
    enabled: readBool(raw.enabled, defaults.enabled),
    max_retries: Math.round(clampNumber(raw.max_retries, defaults.max_retries, 0, 10)),
    min_tokens: Math.round(clampNumber(raw.min_tokens, defaults.min_tokens, 0, 100_000)),
    retry_on_error: readBool(raw.retry_on_error, defaults.retry_on_error),
    retry_on_empty: readBool(raw.retry_on_empty, defaults.retry_on_empty),
    retry_delay_ms: Math.round(
      clampNumber(raw.retry_delay_ms, defaults.retry_delay_ms, 500, 30_000),
    ),
    backoff_multiplier: clampNumber(raw.backoff_multiplier, defaults.backoff_multiplier, 1, 3),
  };
}
