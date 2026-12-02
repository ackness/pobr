/**
 * Calcs panel actions: source attribution and per-effect skill metrics. Both are
 * stateless detail lanes — they never touch the baseline calculation lane, and
 * attribution is memoized against the exact state it was computed from.
 */

import { useCallback, useState } from 'react';
import type { AttributionResponse, SkillMetricsResponse } from '../../api/types';
import { getBackend } from '../../api/backend';
import { skillMetricsForState, toRequest } from './serialization';
import type { SessionCore } from './core';
import type { BuildState } from './types';

export function useCalcsActions(core: SessionCore) {
  const { state, stateRef } = core;
  const [attributed, setAttributed] = useState<{ state: BuildState; fields: string[]; report: AttributionResponse } | null>(null);

  const runAttribution = useCallback(
    async (fields: string[]) => {
      if (!state) throw new Error('build not ready');
      if (attributed?.state === state && fields.every(field => attributed.fields.includes(field))) return attributed.report;
      const backend = await getBackend();
      const report = await backend.attribution({ request: toRequest(state), fields });
      if (stateRef.current === state) setAttributed({ state, fields, report });
      return report;
    },
    [state, attributed, stateRef],
  );

  const runSkillMetrics = useCallback(async (): Promise<SkillMetricsResponse> => {
    if (!state) throw new Error('build not ready');
    return skillMetricsForState(state);
  }, [state]);

  return { runAttribution, runSkillMetrics,
    sourceContributions: attributed?.state === state ? attributed.report : null };
}
