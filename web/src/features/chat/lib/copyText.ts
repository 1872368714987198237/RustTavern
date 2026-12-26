function copyFallback(text: string): void {
  if (typeof document === 'undefined') return;
  const area = document.createElement('textarea');
  area.value = text;
  area.setAttribute('readonly', '');
  area.style.position = 'fixed';
  area.style.opacity = '0';
  document.body.appendChild(area);
  area.select();
  try {
    if (typeof document.execCommand === 'function') document.execCommand('copy');
  } finally {
    area.remove();
  }
}

/** Copies text using the async clipboard API with a textarea fallback. */
export function copyText(text: string): void {
  const clipboard = typeof navigator !== 'undefined' ? navigator.clipboard : undefined;
  if (clipboard?.writeText) {
    void clipboard.writeText(text).catch(() => copyFallback(text));
    return;
  }
  copyFallback(text);
}

/** Flashes a transient "已复制" label on a copy button. */
export function markCopied(button: HTMLElement, idleLabel = '复制'): void {
  button.textContent = '已复制';
  window.setTimeout(() => {
    if (button.isConnected) button.textContent = idleLabel;
  }, 1500);
}
