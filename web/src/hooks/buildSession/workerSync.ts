/**
 * Worker synchronization: the baseline recalculation lane. Requests derive from
 * immutable editor snapshots; a monotonic sequence token applies only the latest
 * response so out-of-order replies never overwrite newer state.
 *
 * Keeps a bounded request-keyed response cache and precomputes inactive unlocked
 * weapon sets in the background so switching sets 1/2/3 is instant.
 */

import { useCallback, useEffect, useRef, useState } from 'react';
import type { CalculateBuildResponse } from '../../api/types';
import { getBackend, type PobrBackend } from '../../api/backend';
import { formatApiError } from '../../api/error';
import {
  applyWeaponSetSelection,
  hasThirdWeaponSetUnlocked,
  hasWeaponSetVariations,
  selectWeaponSetPreservingBindings,
  type WeaponSetNumber,
} from '../../lib/weaponSets';
import { buildEditorRequest } from './serialization';
import type { BuildState } from './types';

const MAX_CALC_CACHE_ENTRIES = 24;

function calcCacheKey(dataVersion: string | undefined, requestJson: string): string {
  return `${dataVersion ?? ''}\0${requestJson}`;
}

export function useWorkerSync(
  configContextActive: boolean,
  versionRef: { current: number },
  stateRef: { current: BuildState | null },
  dataVersionRef?: { current: string | undefined },
) {
  const configContextActiveRef = useRef(configContextActive);
  configContextActiveRef.current = configContextActive;
  const [calculated, setCalculated] = useState<{ version: number; result: CalculateBuildResponse; ms: number } | null>(null);
  const [calculating, setCalculating] = useState(false);
  const [calcError, setCalcError] = useState<string | null>(null);
  // Recalculation sequence token: applies only the latest response (prevents out-of-order overwrite on rapid clicks).
  const seqRef = useRef(0);
  const cacheRef = useRef<Map<string, CalculateBuildResponse>>(new Map());
  const inflightRef = useRef<Map<string, Promise<CalculateBuildResponse>>>(new Map());
  const cacheBackendRef = useRef<{ backend: PobrBackend | null; dataVersion: string | undefined }>({
    backend: null,
    dataVersion: undefined,
  });

  const rememberResult = useCallback((key: string, result: CalculateBuildResponse) => {
    const cache = cacheRef.current;
    if (cache.has(key)) cache.delete(key);
    cache.set(key, result);
    while (cache.size > MAX_CALC_CACHE_ENTRIES) {
      const oldest = cache.keys().next().value;
      if (oldest === undefined) break;
      cache.delete(oldest);
    }
  }, []);

  const syncCacheBackend = useCallback((backend: PobrBackend) => {
    const nextVersion = backend.dataVersion ?? dataVersionRef?.current;
    if (cacheBackendRef.current.backend !== backend || cacheBackendRef.current.dataVersion !== nextVersion) {
      cacheRef.current.clear();
      inflightRef.current.clear();
      cacheBackendRef.current = { backend, dataVersion: nextVersion };
    }
  }, [dataVersionRef]);

  const prewarmWeaponSets = useCallback((base: BuildState, seq: number, configContext: boolean, backend: PobrBackend) => {
    if (seqRef.current !== seq || !hasWeaponSetVariations(base)) return;
    // Wait until automatic main-skill selection settles before warming sibling sets.
    if (base.params.main_socket_group === undefined && base.socketGroups.some(group => group.enabled)) return;
    const active = base.weaponSwap?.active ?? 1;
    const sets: WeaponSetNumber[] = hasThirdWeaponSetUnlocked(base) ? [1, 2, 3] : [1, 2];
    const dataVersion = backend.dataVersion ?? dataVersionRef?.current;
    for (const set of sets) {
      if (set === active) continue;
      const targetState = selectWeaponSetPreservingBindings(base, set) ?? applyWeaponSetSelection(base, set);
      const targetRequest = buildEditorRequest(targetState, configContext);
      const targetKey = calcCacheKey(dataVersion, JSON.stringify(targetRequest));
      if (cacheRef.current.has(targetKey) || inflightRef.current.has(targetKey)) continue;
      // Stateless calculateBuild warms the cache without mutating calculateEditor's session revision.
      const pending = Promise.resolve()
        .then(() => backend.calculateBuild(targetRequest))
        .then((result) => {
          if (cacheBackendRef.current.backend === backend && cacheBackendRef.current.dataVersion === dataVersion) {
            rememberResult(targetKey, result);
          }
          return result;
        })
        .finally(() => {
          if (inflightRef.current.get(targetKey) === pending) inflightRef.current.delete(targetKey);
        });
      inflightRef.current.set(targetKey, pending);
      pending.catch(() => {});
    }
  }, [dataVersionRef, rememberResult]);

  const recalc = useCallback((next: BuildState) => {
    const seq = ++seqRef.current;
    const version = versionRef.current;
    const configContext = configContextActiveRef.current;
    const request = buildEditorRequest(next, configContext);
    const requestJson = JSON.stringify(request);
    const expectedVersion = dataVersionRef?.current;
    const versionMatches = expectedVersion === undefined || cacheBackendRef.current.dataVersion === expectedVersion;
    const optimisticKey = calcCacheKey(cacheBackendRef.current.dataVersion ?? expectedVersion, requestJson);
    const cached = cacheBackendRef.current.backend && versionMatches ? cacheRef.current.get(optimisticKey) : undefined;
    if (cached) {
      rememberResult(optimisticKey, cached);
      setCalculated({ version, result: cached, ms: 0 });
      setCalculating(false);
      setCalcError(null);
      if (cacheBackendRef.current.backend) {
        prewarmWeaponSets(next, seq, configContext, cacheBackendRef.current.backend);
      }
      return;
    }

    setCalculating(true);
    setCalcError(null);
    const started = performance.now();
    getBackend()
      .then((backend) => {
        syncCacheBackend(backend);
        const key = calcCacheKey(backend.dataVersion ?? dataVersionRef?.current, requestJson);
        const hit = cacheRef.current.get(key);
        if (hit) {
          rememberResult(key, hit);
          return { backend, key, result: hit, fromCache: true };
        }
        const inflight = inflightRef.current.get(key);
        const run = inflight ?? (backend.calculateEditor ?? backend.calculateBuild).call(backend, request);
        return run.then((result) => {
          if (cacheBackendRef.current.backend === backend) rememberResult(key, result);
          return { backend, key, result, fromCache: false };
        });
      })
      .then(({ backend, result, fromCache }) => {
        if (seqRef.current === seq) {
          setCalculated({ version, result, ms: fromCache ? 0 : performance.now() - started });
          prewarmWeaponSets(next, seq, configContext, backend);
        }
      })
      .catch((err) => {
        if (seqRef.current === seq) setCalcError(formatApiError(err));
      })
      .finally(() => {
        if (seqRef.current === seq) setCalculating(false);
      });
  }, [versionRef, dataVersionRef, rememberResult, syncCacheBackend, prewarmWeaponSets]);

  // Opening Config refreshes context for the current inputs. The flag belongs to
  // the view, never the saved build or planner/export requests.
  useEffect(() => {
    if (configContextActive && stateRef.current) recalc(stateRef.current);
  }, [configContextActive, recalc, stateRef]);

  return { calculated, setCalculated, calculating, calcError, recalc };
}
