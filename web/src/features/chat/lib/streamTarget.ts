import type { GenerationOperation } from '../api';

/** Where the streamed text belongs: a new trailing row or the last reply. */
export function streamTargetFor(
  operation: GenerationOperation,
  messages: readonly { is_user: boolean; is_system: boolean }[],
  hasUserText: boolean,
): { targetIndex: number; replaceExisting: boolean } {
  if (operation === 'normal') {
    return { targetIndex: messages.length + (hasUserText ? 1 : 0), replaceExisting: false };
  }
  if (operation === 'impersonate') {
    return { targetIndex: messages.length, replaceExisting: false };
  }
  for (let index = messages.length - 1; index >= 0; index -= 1) {
    const message = messages[index];
    if (message && !message.is_user && !message.is_system) {
      return { targetIndex: index, replaceExisting: true };
    }
  }
  return { targetIndex: messages.length, replaceExisting: false };
}
