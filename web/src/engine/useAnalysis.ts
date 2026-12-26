import { useCallback, useEffect, useRef, useState } from "react";

// The memoized request identifies the inputs, even before effect cleanup runs.
export function useManualAnalysis<T>(request: ((signal: AbortSignal) => Promise<T>) | null) {
  const controller = useRef<AbortController | null>(null);
  const [result, setResult] = useState<{
    request: typeof request;
    pending: boolean;
    data?: T;
    error?: string;
  }>();
  useEffect(() => () => controller.current?.abort(), [request]);

  const run = useCallback(async () => {
    if (!request) return;
    controller.current?.abort();
    const ctrl = new AbortController();
    controller.current = ctrl;
    setResult({ request, pending: true });
    try {
      const data = await request(ctrl.signal);
      if (!ctrl.signal.aborted) {
        setResult({ request, pending: false, data });
        return data;
      }
    } catch (err) {
      if (!ctrl.signal.aborted) {
        const error = err instanceof Error ? err.message : String(err);
        setResult({ request, pending: false, error });
      }
    }
  }, [request]);

  const clear = useCallback(() => {
    controller.current?.abort();
    setResult(undefined);
  }, []);
  const current = result?.request === request ? result : null;
  return {
    run,
    clear,
    pending: !!current?.pending,
    data: current?.data ?? null,
    error: current?.error ?? null,
  };
}

export function useAnalysis<T>(request: ((signal: AbortSignal) => Promise<T>) | null) {
  const result = useManualAnalysis(request);
  const { run } = result;
  useEffect(() => { void run(); }, [run]);
  return result;
}
