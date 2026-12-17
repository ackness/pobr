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

declare module 'vitest/browser' {
  interface BrowserCommands {
    emulateMedia: (options: { reducedMotion?: 'reduce' | 'no-preference' | null }) => Promise<void>;
  }
}

await Promise.all([ensureChineseScript('zh-CN'), ensureChineseScript('zh-TW')]);

afterEach(async () => {
  localStorage.clear();
  await commands.emulateMedia({ reducedMotion: 'no-preference' });
});
