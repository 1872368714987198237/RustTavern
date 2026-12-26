/**
 * Typed fetch wrapper for `/api/v1` (`docs/api/v1.md`).
 *
 * - every failure is an `ApiError` carrying the server's stable `code`;
 * - the CSRF header `x-tt-invoke: 1` is added to writes and, on request, to GET
 *   streams, matching `is_csrf_protected` in `crates/rusttavern/src/server/security.rs`.
 *
 * Feature code calls these through its own `api.ts`; components never `fetch`.
 */

import { object, safeParse, string } from 'zod/mini';

export const API_BASE = '/api/v1';
export const INVOKE_HEADER = 'x-tt-invoke';
export const INVOKE_VALUE = '1';
export const CLIENT_ID_HEADER = 'X-RT-Client-Id';
const CLIENT_ID_STORAGE_KEY = 'rusttavern.clientId';

let cachedClientId: string | null = null;

function createClientId(): string {
  const cryptoApi = globalThis.crypto;
  if (cryptoApi && typeof cryptoApi.randomUUID === 'function') {
    return cryptoApi.randomUUID();
  }
  return `client-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

/**
 * Stable per-tab identifier echoed in mutating request headers; the backend
 * stamps it on `resource_changed` SSE frames so this tab can ignore its own
 * writes while other devices/tabs refresh live.
 */
export function getClientId(): string {
  if (cachedClientId) return cachedClientId;
  try {
    const stored = globalThis.sessionStorage?.getItem(CLIENT_ID_STORAGE_KEY);
    if (stored) {
      cachedClientId = stored;
      return stored;
    }
  } catch {
    // sessionStorage can be unavailable (privacy mode / non-browser tests).
  }
  const created = createClientId();
  cachedClientId = created;
  try {
    globalThis.sessionStorage?.setItem(CLIENT_ID_STORAGE_KEY, created);
  } catch {
    // Keep the in-memory id when storage is unavailable.
  }
  return created;
}

export type HttpMethod = 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE';
export type QueryValue = string | number | boolean | null | undefined;

export interface RequestOptions {
  signal?: AbortSignal;
  headers?: HeadersInit;
  query?: Record<string, QueryValue>;
  /** Also send the CSRF header on a GET — required by `GET /api/v1/stream/{id}`. */
  invoke?: boolean;
}

export class ApiError extends Error {
  /** HTTP status; `0` when the server could not be reached. */
  readonly status: number;
  /** Stable machine code (`not_found`, `backend_unavailable`, `network_error`, …). */
  readonly code: string;
  /** Optional structured payload from `error.details` (e.g. 409 conflict state). */
  readonly details: unknown;

  constructor(status: number, code: string, message: string, details: unknown = undefined) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
    this.code = code;
    this.details = details;
  }
}

export function isApiError(error: unknown): error is ApiError {
  return error instanceof ApiError;
}

/** Percent-encode one path segment (`/characters/{name}`). */
export const pathSegment = encodeURIComponent;

export function buildUrl(path: string, query?: RequestOptions['query']): string {
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(query ?? {})) {
    if (value !== undefined && value !== null) params.set(key, String(value));
  }
  const search = params.toString();
  return `${API_BASE}${path}${search ? `?${search}` : ''}`;
}

/** The unified error envelope of `/api/v1`; anything else is not the server's. */
const errorEnvelopeSchema = object({
  error: object({ code: string(), message: string() }),
});

function parseJson(text: string): unknown {
  try {
    return JSON.parse(text);
  } catch {
    return null;
  }
}

export async function toApiError(response: Response): Promise<ApiError> {
  const text = await response.text().catch(() => '');
  const parsed = parseJson(text);
  const envelope = safeParse(errorEnvelopeSchema, parsed);
  if (envelope.success) {
    const raw = parsed as { error?: { details?: unknown } } | null;
    return new ApiError(
      response.status,
      envelope.data.error.code,
      envelope.data.error.message,
      raw?.error?.details,
    );
  }
  return new ApiError(response.status, 'http_error', text.slice(0, 200) || `请求失败（HTTP ${response.status}）`);
}

async function request<T>(
  method: HttpMethod,
  path: string,
  options: RequestOptions & { body?: unknown } = {},
): Promise<T> {
  const { signal, headers, query, invoke = false, body } = options;
  const finalHeaders = new Headers(headers);
  if (invoke || method !== 'GET') finalHeaders.set(INVOKE_HEADER, INVOKE_VALUE);
  if (method !== 'GET') finalHeaders.set(CLIENT_ID_HEADER, getClientId());
  if (body !== undefined) finalHeaders.set('Content-Type', 'application/json');
  const init: RequestInit = {
    method,
    signal,
    headers: finalHeaders,
    ...(body !== undefined ? { body: JSON.stringify(body) } : {}),
  };

  let response: Response;
  try {
    response = await fetch(buildUrl(path, query), init);
  } catch (error) {
    if (signal?.aborted) throw error;
    throw new ApiError(0, 'network_error', '无法连接到服务器：网络错误或服务器未启动');
  }

  if (!response.ok) throw await toApiError(response);
  if (response.status === 204) return undefined as T;
  return (await response.json()) as T;
}

export const get = <T>(path: string, options?: RequestOptions): Promise<T> =>
  request<T>('GET', path, options);
export const post = <T>(path: string, body?: unknown, options?: RequestOptions): Promise<T> =>
  request<T>('POST', path, { ...options, body });
export const put = <T>(path: string, body?: unknown, options?: RequestOptions): Promise<T> =>
  request<T>('PUT', path, { ...options, body });
export const patch = <T>(path: string, body?: unknown, options?: RequestOptions): Promise<T> =>
  request<T>('PATCH', path, { ...options, body });
export const del = <T>(path: string, options?: RequestOptions): Promise<T> =>
  request<T>('DELETE', path, options);
