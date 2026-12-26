/** Error classes and a small formatter shared by the extension runtime. */

export class PiRuntimeError extends Error {
  override name = 'PiRuntimeError';
}

export class PiExtensionSourceError extends Error {
  override name = 'PiExtensionSourceError';
}

export function piErrorMessage(error: unknown): string {
  if (error instanceof Error) return error.message || error.name;
  if (typeof error === 'string') return error;
  try {
    return JSON.stringify(error);
  } catch {
    return String(error);
  }
}
