import { afterEach, describe, expect, it, vi } from 'vitest';
import { allowAgentStep, initAgentBridge } from './agentBridge';

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('agentBridge', () => {
  it('allows non-destructive steps and refuses steps marked data-agent-confirm', () => {
    expect(allowAgentStep({ ref: 'c1', component: 'button', label: 'Save', action: 'press', args: [] })).toBe(true);
    expect(allowAgentStep({
      ref: 'c2',
      component: 'button',
      label: 'Change and clear',
      action: 'press',
      args: [],
      confirm: 'Delete the build "Main" and all stages?',
    })).toBe(false);
  });

  it('initializes without throwing when document and WebMCP are absent', () => {
    const { agent, unregister } = initAgentBridge();
    expect(typeof agent.snapshot).toBe('function');
    expect(typeof agent.query).toBe('function');
    expect(typeof agent.act).toBe('function');
    expect(agent.snapshot()).toEqual([]);
    expect(() => unregister()).not.toThrow();
  });

  it('registers and unregisters WebMCP tools when document.modelContext is present', async () => {
    const registered = new Map<string, Record<string, unknown>>();
    const registerTool = vi.fn(async (tool: { name: string } & Record<string, unknown>, options?: { signal?: AbortSignal }) => {
      registered.set(tool.name, tool);
      options?.signal?.addEventListener('abort', () => { registered.delete(tool.name); });
    });
    const unregisterTool = vi.fn(async (name: string) => {
      registered.delete(name);
    });
    vi.stubGlobal('document', {
      modelContext: { registerTool, unregisterTool },
      querySelectorAll: () => [],
    });

    const { unregister } = initAgentBridge();
    await Promise.resolve();
    expect(registerTool).toHaveBeenCalledTimes(3);
    expect([...registered.keys()].sort()).toEqual(['act', 'query', 'snapshot']);

    expect(registered.get('snapshot')?.annotations).toEqual(
      expect.objectContaining({ readOnlyHint: true, untrustedContentHint: true }),
    );
    expect(registered.get('query')?.annotations).toEqual(
      expect.objectContaining({ untrustedContentHint: true }),
    );
    expect(registered.get('act')?.annotations).toEqual(
      expect.objectContaining({ consequentialHint: true, untrustedContentHint: true }),
    );

    unregister();
    await Promise.resolve();
    expect(registered.size).toBe(0);
  });
});
