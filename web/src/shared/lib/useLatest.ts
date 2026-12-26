import { useEffect, useRef } from 'react';

/** Always-current ref for a callback, so effects can call it without re-subscribing. */
export function useLatest<T>(value: T) {
  const ref = useRef(value);
  useEffect(() => {
    ref.current = value;
  }, [value]);
  return ref;
}
