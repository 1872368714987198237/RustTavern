import type { SlashEffect } from '@/entities/chat';
import { toast } from '@/shared/model/uiStore';

/** Shows the `toast` effects produced by `POST /api/v1/slash/execute`. */
export function applySlashEffects(effects: readonly SlashEffect[]): void {
  for (const effect of effects) {
    if (effect.kind !== 'toast') continue;
    const title = effect.title?.trim() || effect.text?.trim() || '命令';
    const description = effect.title && effect.text ? effect.text : undefined;
    const severity =
      effect.severity === 'success' ||
      effect.severity === 'warning' ||
      effect.severity === 'error'
        ? effect.severity
        : 'info';
    toast[severity](title, description ? { description } : undefined);
  }
}
