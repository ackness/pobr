// Render the README demo animation to GIF, one file per language.
// Usage (from web/): mise exec -- node scripts/readme-demo/render.mjs [en zh-CN ...]
// Needs Playwright's Chromium, ffmpeg and network access for the web fonts.
import { chromium } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = fileURLToPath(new URL('.', import.meta.url));
const outDir = resolve(here, '../../../docs/assets');
const page_url = pathToFileURL(join(here, 'demo.html')).href;
const FPS = 15;
const langs = process.argv.slice(2).length ? process.argv.slice(2) : ['en', 'zh-CN'];

const browser = await chromium.launch();
try {
  for (const lang of langs) {
    const frames = mkdtempSync(join(tmpdir(), 'pobr-demo-'));
    try {
      const page = await browser.newPage({ viewport: { width: 960, height: 480 }, deviceScaleFactor: 1 });
      await page.goto(page_url + '?lang=' + encodeURIComponent(lang));
      await page.evaluate(() => document.fonts.ready);
      const duration = await page.evaluate(() => window.DURATION);
      const count = Math.round(duration * FPS);
      for (let i = 0; i < count; i++) {
        await page.evaluate(t => window.render(t), i / FPS);
        await page.screenshot({ path: join(frames, String(i).padStart(4, '0') + '.png') });
      }
      await page.close();
      const out = join(outDir, 'pobr-demo-' + lang + '.gif');
      execFileSync('ffmpeg', ['-y', '-loglevel', 'error', '-framerate', String(FPS), '-i', join(frames, '%04d.png'),
        '-vf', 'split[a][b];[a]palettegen=max_colors=128:stats_mode=diff[p];[b][p]paletteuse=dither=none:diff_mode=rectangle',
        '-loop', '0', out], { stdio: 'inherit' });
      console.log(out, count, 'frames');
    } finally {
      rmSync(frames, { recursive: true, force: true });
    }
  }
} finally {
  await browser.close();
}
