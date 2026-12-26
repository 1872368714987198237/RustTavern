import { useEffect, useState, type CSSProperties, type RefObject } from 'react';
import { useLatest } from '@/shared/lib/useLatest';

/** Must match the exit animations in `overlay.css` (they read `--overlay-duration`). */
const OVERLAY_DURATION_MS = 260;
const FOCUSABLE =
  'a[href],button:not([disabled]),input:not([disabled]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex="-1")]';

export type OverlayState = 'enter' | 'exit';

export const overlayStyle = { '--overlay-duration': `${OVERLAY_DURATION_MS}ms` } as CSSProperties;

/** Shared behaviour + rendering state for `Drawer` and `Modal`. */
export function useOverlay(
  open: boolean,
  onClose: () => void,
  panelRef: RefObject<HTMLElement | null>,
): { mounted: boolean; state: OverlayState } {
  const onCloseRef = useLatest(onClose);
  const [mounted, setMounted] = useState(open);

  useEffect(() => {
    if (open) {
      setMounted(true);
      return;
    }
    // Keep mounted while the exit animation plays.
    const timer = setTimeout(() => setMounted(false), OVERLAY_DURATION_MS);
    return () => clearTimeout(timer);
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const panel = panelRef.current;
    panel?.focus();

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.stopPropagation();
        onCloseRef.current();
        return;
      }
      if (event.key !== 'Tab' || !panel) return;
      const focusable = Array.from(panel.querySelectorAll<HTMLElement>(FOCUSABLE));
      const first = focusable[0];
      const last = focusable.at(-1);
      if (!first || !last) {
        event.preventDefault();
        return;
      }
      const active = document.activeElement;
      if (event.shiftKey && (active === first || active === panel)) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && active === last) {
        event.preventDefault();
        first.focus();
      }
    };
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('keydown', onKeyDown);
      if (opener?.isConnected) opener.focus();
    };
  }, [open, panelRef, onCloseRef]);

  return { mounted, state: open ? 'enter' : 'exit' };
}
