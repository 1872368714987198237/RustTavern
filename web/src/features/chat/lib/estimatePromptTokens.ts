/** Rough per-message token estimate; the server total is the exact figure. */
export function estimatePromptTokens(text: string): number {
  if (text === '') return 0;
  let narrow = 0;
  let wide = 0;
  for (const char of text) {
    if (char.charCodeAt(0) > 0x2e7f) wide += 1;
    else narrow += 1;
  }
  return Math.max(1, Math.ceil(narrow / 4 + wide * 0.7));
}
