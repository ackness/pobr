import { afterEach } from 'vitest';
import { commands } from 'vitest/browser';
import 'vitest-browser-react';
import { ensureChineseScript } from '../lib/scriptFallback.mjs';
import '../styles/global.css';
import '../app/styles.css';
import '../app/feature-layout.css';
import '../app/pages.css';
import '../app/pages-skills.css';
import '../app/pages-config.css';
import '../app/pages-trade.css';
import '../app/pages-compare.css';
import '../app/pages-calcs.css';
import '../app/pages-tree.css';
import '../app/inspector.css';
import '../app/display-modes.css';

type MouseAction =
  | { kind: 'move'; x: number; y: number; steps?: number }
  | { kind: 'down' }
  | { kind: 'up' }
  | { kind: 'click'; x: number; y: number }
  | { kind: 'wheel'; deltaX: number; deltaY: number };

declare module 'vitest/browser' {
  interface BrowserCommands {
    emulateMedia: (options: { reducedMotion?: 'reduce' | 'no-preference' | null }) => Promise<void>;
    mouse: (action: MouseAction) => Promise<void>;
  }
}

const initialUrl = location.href;

// Chromium headless shell can crash on document.startViewTransition inside Vitest's test iframe;
// withViewTransition already falls back cleanly when startViewTransition is absent.
if (window !== window.top && 'startViewTransition' in document) {
  Object.defineProperty(document, 'startViewTransition', { value: undefined, configurable: true });
}

await Promise.all([ensureChineseScript('zh-CN'), ensureChineseScript('zh-TW')]);

afterEach(async () => {
  localStorage.clear();
  document.documentElement.className = '';
  document.documentElement.lang = 'en-US';
  document.documentElement.style.fontSize = '';
  delete document.documentElement.dataset.font;
  delete document.documentElement.dataset.density;
  if (location.href !== initialUrl) history.replaceState(null, '', initialUrl);
  await commands.emulateMedia({ reducedMotion: 'no-preference' });
});
