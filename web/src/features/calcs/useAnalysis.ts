import { useEffect } from "react";
import { useManualAnalysis } from "../../engine/useEvaluation";

export function useAnalysis<T>(request: ((signal: AbortSignal) => Promise<T>) | null) {
  const result = useManualAnalysis(request);
  const { run } = result;
  useEffect(() => { void run(); }, [run]);
  return result;
}
