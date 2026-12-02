/**
 * Worker synchronization: the baseline recalculation lane. Requests derive from
 * immutable editor snapshots; a monotonic sequence token applies only the latest
 * response so out-of-order replies never overwrite newer state.
 */

import { useCallback, useEffect, useRef, useState } from 'react';
import type { CalculateBuildResponse } from '../../api/types';
import { getBackend } from '../../api/backend';
import { formatApiError } from '../../api/error';
import { buildEditorRequest } from './serialization';
import type { BuildState } from './types';

export function useWorkerSync(configContextActive: boolean, versionRef: { current: number }, stateRef: { current: BuildState | null }) {
  const configContextActiveRef = useRef(configContextActive);
  configContextActiveRef.current = configContextActive;
  const [calculated, setCalculated] = useState<{ version: number; result: CalculateBuildResponse; ms: number } | null>(null);
  const [calculating, setCalculating] = useState(false);
  const [calcError, setCalcError] = useState<string | null>(null);
  // Recalculation sequence token: applies only the latest response (prevents out-of-order overwrite on rapid clicks).
  const seqRef = useRef(0);

  const recalc = useCallback((next: BuildState) => {
    const seq = ++seqRef.current;
    const version = versionRef.current;
    const request = buildEditorRequest(next, configContextActiveRef.current);
    setCalculating(true);
    setCalcError(null);
    const started = performance.now();
    getBackend()
      .then(backend => (backend.calculateEditor ?? backend.calculateBuild).call(backend, request))
      .then((result) => {
        if (seqRef.current === seq) setCalculated({ version, result, ms: performance.now() - started });
      })
      .catch((err) => {
        if (seqRef.current === seq) setCalcError(formatApiError(err));
      })
      .finally(() => {
        if (seqRef.current === seq) setCalculating(false);
      });
  }, [versionRef]);

  // Opening Config refreshes context for the current inputs. The flag belongs to
  // the view, never the saved build or planner/export requests.
  useEffect(() => {
    if (configContextActive && stateRef.current) recalc(stateRef.current);
  }, [configContextActive, recalc, stateRef]);

  return { calculated, setCalculated, calculating, calcError, recalc };
}
