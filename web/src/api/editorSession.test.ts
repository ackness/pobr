import { expect, test, vi } from 'vitest';
import { calculateEditor, type EditorSessionTransport } from './editorSession';
import type { CalculateBuildRequest, CalculateBuildResponse } from './types';

test('passive variant changes rebase the editor session, while skill and tree edits retain the selected effects', async () => {
  const response = { stats: [] } as unknown as CalculateBuildResponse;
  const transport = {
    startBuildSession: vi.fn<EditorSessionTransport['startBuildSession']>()
      .mockResolvedValueOnce({ revision: 1, response })
      .mockResolvedValueOnce({ revision: 3, response })
      .mockResolvedValueOnce({ revision: 4, response }),
    patchBuildSession: vi.fn<EditorSessionTransport['patchBuildSession']>()
      .mockResolvedValue({ revision: 2, delta: { fields: {}, removed: [], statValues: [] } }),
  };
  const editor = calculateEditor(transport);
  const initial: CalculateBuildRequest = { allocated_nodes: [], variant_overrides: { '60287': 63259 } };
  const next = { ...initial, main_socket_group: 1, allocated_nodes: [60287] };
  const changed = { ...next, variant_overrides: { '60287': 37397 }, main_socket_group: 0 };
  const cleared = { ...changed, variant_overrides: {} };
  for (const request of [initial, next, changed, cleared]) await editor(request);

  expect(transport.patchBuildSession).toHaveBeenCalledExactlyOnceWith(1, { op: 'compound', patches: [
    { op: 'tree', allocated_nodes: [60287] }, { op: 'skills', main_socket_group: 1 },
  ] });
  expect(transport.startBuildSession.mock.calls).toEqual([[initial], [changed], [cleared]]);
});
