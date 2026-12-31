import { useCallback, useEffect, useRef, useState } from "react";

/** Boolean flag that auto-resets after `durationMs`, cancelling prior timers on re-trigger and unmount. */
export function useTransientFlag(durationMs = 1800): readonly [boolean, () => void, () => void] {
  const [active, setActive] = useState(false);
  const timerRef = useRef<number | null>(null);

  const clear = useCallback(() => {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    setActive(false);
  }, []);

  const trigger = useCallback(() => {
    if (timerRef.current !== null) window.clearTimeout(timerRef.current);
    setActive(true);
    timerRef.current = window.setTimeout(() => {
      timerRef.current = null;
      setActive(false);
    }, durationMs);
  }, [durationMs]);

  useEffect(() => () => {
    if (timerRef.current !== null) window.clearTimeout(timerRef.current);
  }, []);

  return [active, trigger, clear] as const;
}
