import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BuildSession } from '../hooks/useBuildSession';

const ui = vi.hoisted(() => ({
  confirm: vi.fn<() => Promise<boolean>>(),
}));

const hooks = await vi.hoisted(async () => {
  const { createHookHarness } = await import('../testing/hookHarness');
  return createHookHarness({
    refs: true,
    effects: { comparison: 'objectIs', cleanup: 'previous' },
  });
});

vi.mock('react', async original => hooks.mockReact(await original<typeof import('react')>()));
vi.mock('../components/shared/AppDialogs', () => ({
  useAppDialogs: () => ({ confirm: ui.confirm }),
}));

import { GlobalPaste } from './GlobalPaste';

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((res) => { resolve = res; });
  return { promise, resolve };
}

function makePasteEvent(text: string): ClipboardEvent {
  return {
    target: null,
    clipboardData: { getData: () => text },
    preventDefault: vi.fn(),
  } as unknown as ClipboardEvent;
}

describe('GlobalPaste', () => {
  let pasteListener: ((event: ClipboardEvent) => Promise<void>) | null = null;

  beforeEach(() => {
    hooks.reset();
    ui.confirm.mockReset();
    pasteListener = null;
    vi.stubGlobal('Element', class Element {});
    vi.stubGlobal('document', {
      addEventListener: vi.fn((type: string, fn: (event: ClipboardEvent) => Promise<void>) => {
        if (type === 'paste') pasteListener = fn;
      }),
      removeEventListener: vi.fn(),
    });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  const renderPaste = (session: BuildSession, onImported = vi.fn()) => {
    hooks.beginRender();
    GlobalPaste({ session, lang: 'en-US', onImported });
    hooks.runEffects();
    return onImported;
  };

  it('ignores rapid duplicate pastes while confirmation is open and recovers after cancel', async () => {
    const firstConfirm = deferred<boolean>();
    ui.confirm.mockReturnValueOnce(firstConfirm.promise);
    const importCode = vi.fn(async () => true);
    const session = { busy: false, importCode } as unknown as BuildSession;
    const onImported = renderPaste(session);
    expect(pasteListener).not.toBeNull();

    const first = pasteListener!(makePasteEvent('https://pobb.in/first'));
    const second = pasteListener!(makePasteEvent('https://pobb.in/second'));
    expect(ui.confirm).toHaveBeenCalledTimes(1);

    firstConfirm.resolve(false);
    await Promise.all([first, second]);
    expect(importCode).not.toHaveBeenCalled();
    expect(onImported).not.toHaveBeenCalled();

    // After cancelling, a subsequent paste works normally.
    ui.confirm.mockResolvedValueOnce(true);
    await pasteListener!(makePasteEvent('https://pobb.in/third'));
    expect(ui.confirm).toHaveBeenCalledTimes(2);
    expect(importCode).toHaveBeenCalledExactlyOnceWith('https://pobb.in/third', { destination: 'newBuild' });
    expect(onImported).toHaveBeenCalledTimes(1);
  });

  it('rechecks session.busy after confirmation resolves before invoking importCode', async () => {
    const confirmGate = deferred<boolean>();
    ui.confirm.mockReturnValueOnce(confirmGate.promise);
    const importCode = vi.fn(async () => true);
    const onImported = vi.fn();
    renderPaste({ busy: false, importCode } as unknown as BuildSession, onImported);

    const pending = pasteListener!(makePasteEvent('https://pobb.in/busy-race'));
    // Session becomes busy while the confirmation dialog is open.
    renderPaste({ busy: true, importCode } as unknown as BuildSession, onImported);
    confirmGate.resolve(true);
    await pending;

    expect(importCode).not.toHaveBeenCalled();
    expect(onImported).not.toHaveBeenCalled();
  });
});
