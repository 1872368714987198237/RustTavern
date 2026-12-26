import { z } from 'zod';
import type { PresetData } from '../types';

const importedSchema = z.record(z.string(), z.unknown());

/** `null` when the text is not a JSON object: importing never guesses a fallback shape. */
export function parseImportedPreset(text: string): PresetData | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    return null;
  }
  const result = importedSchema.safeParse(parsed);
  return result.success ? result.data : null;
}

/** Name of an imported preset: its own `name` field when present, else the file name. */
export function importedPresetName(data: PresetData, fileName: string): string {
  if (typeof data.name === 'string' && data.name.trim() !== '') return data.name.trim();
  return fileName.replace(/\.json$/i, '') || '导入的预设';
}

/** Triggers a browser download of the preset document as pretty-printed JSON. */
export function exportPresetJson(name: string, data: PresetData): void {
  const blob = new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement('a');
  anchor.href = url;
  anchor.download = `${name}.json`;
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  URL.revokeObjectURL(url);
}

