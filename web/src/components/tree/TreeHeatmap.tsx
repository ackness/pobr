import { useEffect, useMemo, useRef, useState, type RefObject } from 'react';
import { getBackend } from '../../api/backend';
import type { CalculateBuildResponse } from '../../api/types';
import type { BuildSession } from '../../hooks/useBuildSession';
import { bindT, type Lang } from '../../lib/i18n';
import { AppButton, AppInput, AppSelectControl, AppTooltip } from '../shared/controls';
import { evaluateHeatmap } from './heatmap';
import { treeStatLabel } from './treePresentation';

export function useTreeHeatmap(session: BuildSession, displayCalc: CalculateBuildResponse | null,
  canvasGeneration: RefObject<number>, overlayReset: number, clearPreview: () => void) {
  // Heatmap probes run only on an explicit request, in cancellable windows.
  const [heatStat, setHeatStat] = useState('');
  const [heatDepth, setHeatDepth] = useState(5);
  const [heatData, setHeatData] = useState<Map<number, number> | null>(null);
  const [heatBusy, setHeatBusy] = useState(false);
  const [heatComplete, setHeatComplete] = useState(false);
  const [heatError, setHeatError] = useState(false);
  /** `stateVersion` when heatmap last ran (build changes show "stale" instead of auto-recomputing). */
  const [heatVersion, setHeatVersion] = useState(-1);
  /** Batch size per worker yield: keeps progress visible without blocking edits behind the full heatmap. */
  const [heatProgress, setHeatProgress] = useState<{ done: number; total: number } | null>(null);
  /** Generation token for the active heatmap run; changing stats/editing/re-running bumps it so old work stops before the next step. */
  const heatRun = useRef(0);
  const heatAbort = useRef<AbortController | null>(null);
  useEffect(() => () => heatAbort.current?.abort(), []);
  const cancelHeat = () => {
    heatRun.current += 1;
    heatAbort.current?.abort(); heatAbort.current = null;
    setHeatBusy(false);
    setHeatProgress(null);
  };
  // Any build edit renders the in-flight heatmap stale: abort it, keeping computed values marked outdated.
  useEffect(() => { cancelHeat(); }, [session.stateVersion]);
  const runHeat = () => {
    if (!heatStat || heatBusy) return;
    const request = session.currentRequest();
    if (!request) return;
    const version = session.stateVersion;
    const generation = canvasGeneration.current;
    const run = ++heatRun.current;
    const controller = new AbortController();
    heatAbort.current = controller;
    const current = () => generation === canvasGeneration.current && run === heatRun.current;
    // The colours and routes the previous calculations painted describe results that are
    // about to be replaced; they must not stay lit while the new one runs.
    setHeatData(null);
    setHeatComplete(false); setHeatError(false);
    setHeatVersion(-1);
    clearPreview();
    setHeatBusy(true);
    setHeatProgress(null);
    void (async () => {
      try {
        const backend = await getBackend();
        const complete = await evaluateHeatmap({ request, stat: heatStat, depth: heatDepth,
          signal: controller.signal, probe: backend.nodePower, onBatch: (powers, done, total) => {
            if (!current()) return;
            setHeatData(powers); setHeatVersion(version); setHeatProgress({ done, total });
          } });
        if (current()) setHeatComplete(complete);
      } catch {
        if (current()) { setHeatData(null); setHeatError(true); }
      } finally {
        if (current()) {
          setHeatBusy(false);
          setHeatProgress(null);
        }
      }
    })();
  };

  // A planner search that starts replaces the heatmap's colours the same way.
  useEffect(() => {
    if (overlayReset === 0) return;
    cancelHeat();
    setHeatData(null);
    setHeatVersion(-1);
  }, [overlayReset]);

  const heatMax = useMemo(() => {
    let max = 0;
    heatData?.forEach((d) => {
      if (d > max) max = d;
    });
    return max;
  }, [heatData]);

  /** Available heatmap stats (filtered to display stats present in the active calc output). */
  const heatStatOptions = useMemo(() => {
    const CANDIDATES = [
      'MainMinionDPS', 'TotalDPS', 'Life', 'EnergyShield', 'TotalEHP', 'Mana',
      'Armour', 'Evasion', 'Spirit',
    ];
    const present = new Set((displayCalc?.stats ?? []).filter(s => Number.isFinite(s.value)).map((s) => s.id));
    return CANDIDATES.filter((id) => present.has(id));
  }, [displayCalc]);

  return { heatStat, setHeatStat, heatDepth, setHeatDepth, heatData, setHeatData, heatBusy, heatComplete, setHeatComplete, heatError, heatVersion, setHeatVersion, heatProgress, cancelHeat, runHeat, heatStatOptions, heatMax };
}

export function TreeHeatmap({ lang, busy, stateVersion, heat }: { lang: Lang; busy: boolean; stateVersion: number; heat: ReturnType<typeof useTreeHeatmap> }) {
  const tt = bindT(lang);
  const { heatStat, setHeatStat, heatDepth, setHeatDepth, heatData, setHeatData, heatBusy, heatComplete, setHeatComplete, heatError, heatVersion, setHeatVersion, heatProgress, cancelHeat, runHeat, heatStatOptions } = heat;
  return (
    <span className="tree-heat">
          <AppTooltip content={tt('tree.heatHint')}><span tabIndex={0}>{tt('tree.heat')}</span></AppTooltip>
          <AppSelectControl
            value={heatStat}
            aria-label={tt('tree.heat')}
            onChange={(e) => {
              cancelHeat();
              setHeatStat(e.target.value);
              setHeatData(null);
              setHeatVersion(-1);
            }}
          >
            <option value="">{tt('tree.heatOff')}</option>
            {heatStatOptions.map((id) => (
              <option key={id} value={id}>
                {treeStatLabel(lang, id)}
              </option>
            ))}
          </AppSelectControl>
          {heatStat && (
            <>
              <label className="tree-heat-depth">
                {tt('tree.heatDepth')}
                <AppInput
                  type="number"
                  min={1}
                  max={12}
                  value={heatDepth}
                  onChange={(e) => {
                    const v = Number(e.target.value);
                    if (Number.isInteger(v) && v >= 1 && v <= 12) { cancelHeat(); setHeatDepth(v); setHeatData(null); setHeatComplete(false); }
                  }}
                />
              </label>
              <AppButton disabled={heatBusy || busy} onClick={runHeat}>
                {heatBusy
                  ? `${tt('tree.heatComputing')}${heatProgress ? ` ${heatProgress.done}/${heatProgress.total}` : ''}`
                  : tt('tree.heatRun')}
              </AppButton>
              {!heatBusy && !heatData && <span>{tt('tree.heatReady')}</span>}
              {heatBusy && <progress aria-label={tt('tree.heat')} value={heatProgress?.done} max={heatProgress?.total} />}
              {heatData && !heatComplete && <span role="status">{tt('tree.heatPartial')}</span>}
              {heatError && <span role="alert">{tt('tree.heatError')}</span>}
              <details className="tree-heat-legend"><summary className="disclosure">{treeStatLabel(lang, heatStat)}<span className="tree-heat-scale" aria-hidden="true" /></summary><p>{tt('tree.heatLegend').replace('{stat}', treeStatLabel(lang, heatStat))}</p></details>
              {heatBusy && <AppButton onClick={cancelHeat}>{tt('tree.heatCancel')}</AppButton>}
              {heatData && heatVersion !== stateVersion && (
                <span className="tree-hint">{tt('tree.heatStale')}</span>
              )}
            </>
          )}
        </span>
  );
}
