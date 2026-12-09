import { useSyncExternalStore } from 'react';
import { chineseScriptVersion, subscribeChineseScript } from '../lib/scriptFallback.mjs';

/** Re-renders consumers when a lazy-loaded OpenCC converter becomes ready. */
export function useChineseScriptVersion(): number {
  return useSyncExternalStore(subscribeChineseScript, chineseScriptVersion, chineseScriptVersion);
}
