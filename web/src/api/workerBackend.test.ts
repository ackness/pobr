import { afterEach, describe, expect, it, vi } from 'vitest';
import type { PobrBackend } from './backend';
import { serveBackend, type Endpoint } from './rpc';

class FakeWorker {
  static instances: FakeWorker[] = [];
  onmessage: ((event: MessageEvent) => void) | null = null;
  onerror: ((event: ErrorEvent) => void) | null = null;
  onmessageerror: ((event: MessageEvent) => void) | null = null;
  terminated = false;
  readonly serverEndpoint: Endpoint;

  constructor(backend: Partial<PobrBackend>) {
    FakeWorker.instances.push(this);
    this.serverEndpoint = {
      onmessage: null,
      postMessage: (message: unknown) => {
        if (this.terminated) return;
        queueMicrotask(() => {
          if (!this.terminated) this.onmessage?.({ data: message } as MessageEvent);
        });
      },
    };
    serveBackend(backend as PobrBackend, this.serverEndpoint);
  }

  postMessage(message: unknown) {
    if (this.terminated) return;
    queueMicrotask(() => {
      if (!this.terminated) this.serverEndpoint.onmessage?.({ data: message } as MessageEvent);
    });
  }

  terminate() {
    this.terminated = true;
  }
}

describe('worker crash recovery', () => {
  afterEach(() => {
    FakeWorker.instances = [];
    vi.resetModules();
    vi.unstubAllGlobals();
  });

  it.each(['onerror', 'onmessageerror'] as const)(
    'terminates the dead worker on runtime %s, resets backendPromise, and re-initializes the replacement worker',
    async (failureEvent) => {
      let spawnCount = 0;
      const initCalls: number[] = [];
      let hangNextDecode = false;

      class MockWorker extends FakeWorker {
        constructor() {
          const workerId = ++spawnCount;
          super({
            async init() {
              initCalls.push(workerId);
            },
            async breakdownDescriptors() {
              return {};
            },
            async displayCatalog() {
              return [];
            },
            async decodeBuild(code: string) {
              if (hangNextDecode) return new Promise(() => undefined);
              return { code: `${code}#w${workerId}` } as never;
            },
          });
        }
      }

      vi.stubGlobal('Worker', MockWorker);
      vi.resetModules();
      const { getBackend } = await import('./backend');

      // Initial boot uses worker #1 and records explicit init().
      const first = await getBackend();
      await first.init();
      expect(spawnCount).toBe(1);
      expect(initCalls).toEqual([1]);
      expect(await first.decodeBuild('ok')).toEqual({ code: 'ok#w1' });

      // Simulate an in-flight call interrupted by a runtime worker crash.
      hangNextDecode = true;
      const pending = first.decodeBuild('in-flight');
      const worker1 = FakeWorker.instances[0];
      if (failureEvent === 'onerror') {
        worker1.onerror?.({ message: 'out of memory' } as ErrorEvent);
      } else {
        worker1.onmessageerror?.({} as MessageEvent);
      }

      await expect(pending).rejects.toThrow(
        failureEvent === 'onerror' ? /out of memory/ : /could not be read/,
      );
      expect(worker1.terminated).toBe(true);

      // Next getBackend() spawns worker #2 and automatically re-runs init() before resolving.
      hangNextDecode = false;
      const recovered = await getBackend();
      expect(recovered).not.toBe(first);
      expect(spawnCount).toBe(2);
      expect(initCalls).toEqual([1, 2]);
      expect(await recovered.decodeBuild('after')).toEqual({ code: 'after#w2' });
    },
  );
});
