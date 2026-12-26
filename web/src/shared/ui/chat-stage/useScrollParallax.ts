import { useEffect, type RefObject } from 'react';

/** Backdrop follows the message scroll at a fraction of its speed (rAF-throttled). */
export function useScrollParallax(
  scrollerRef: RefObject<HTMLElement | null>,
  targetRef: RefObject<HTMLElement | null>,
) {
  useEffect(() => {
    const scroller = scrollerRef.current;
    const target = targetRef.current;
    if (!scroller || !target) return;
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return;

    let frame = 0;
    const apply = () => {
      frame = 0;
      target.style.setProperty('--stage-shift', `${(-scroller.scrollTop * 0.12).toFixed(1)}px`);
    };
    const onScroll = () => {
      if (!frame) frame = requestAnimationFrame(apply);
    };
    scroller.addEventListener('scroll', onScroll, { passive: true });
    return () => {
      scroller.removeEventListener('scroll', onScroll);
      cancelAnimationFrame(frame);
    };
  }, [scrollerRef, targetRef]);
}
