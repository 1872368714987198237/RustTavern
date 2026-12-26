/** Local wire types for `/api/v1/extensions/*` until Rust ts-rs bindings merge. */

export interface PiExtensionSummary {
  id: string;
  name: string;
  description: string;
  version: string;
  builtin: boolean;
  enabled: boolean;
  tool_count?: number;
  command_count?: number;
  last_error?: string | null;
}

export interface PiExtensionDetail extends PiExtensionSummary {
  source: string;
}

export interface PiExtensionCreateInput {
  name: string;
  description?: string;
  source: string;
}

export interface PiExtensionUpdateInput {
  name?: string;
  description?: string;
  source?: string;
  enabled?: boolean;
}

export interface PiExtensionDeleteResult {
  deleted: boolean;
}

export interface PiExtensionEditorValue {
  id: string | null;
  name: string;
  description: string;
  source: string;
}

export function extensionErrorMessage(error: unknown): string {
  return error instanceof Error ? error.message : '未知错误';
}
