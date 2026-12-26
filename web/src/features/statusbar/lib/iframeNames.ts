/** Stable same-origin iframe names shared by the statusbar runtime and host page. */

export function createStatusBarIframeName(messageId?: number | null, index = 0): string {
  return `TH-message--${messageId ?? 0}--${index}`;
}

export function createScriptIframeName(scriptName: string, scriptId: string): string {
  return `TH-script--${scriptName}--${scriptId}`;
}
