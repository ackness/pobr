import { useEffect, useState } from "react";

export function useAnalysis<T>(run: ((signal: AbortSignal) => Promise<T>) | null) {
  const [result, setResult] = useState<{ run: typeof run; data?: T; error?: string }>();
  useEffect(() => {
    if (!run) return;
    const ctrl = new AbortController();
    void run(ctrl.signal).then(
      (data) => {
        if (!ctrl.signal.aborted) setResult({ run, data });
      },
      (err) => {
        if (!ctrl.signal.aborted)
          setResult({ run, error: err instanceof Error ? err.message : String(err) });
      },
    );
    return () => ctrl.abort();
  }, [run]);
  // Never display an earlier build's numbers during the next request.
  return result?.run === run
    ? { ...result, pending: false }
    : { data: undefined, error: undefined, pending: !!run };
}
