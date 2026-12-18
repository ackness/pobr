import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { Miniflare } from 'miniflare';

const publicDir = fileURLToPath(new URL('../public', import.meta.url));
const workerModules = {
  '_worker.js': {
    type: 'esm',
    contents: readFileSync(new URL('../public/_worker.js', import.meta.url), 'utf8'),
  },
  'build-import.mjs': {
    type: 'esm',
    contents: readFileSync(new URL('../public/build-import.mjs', import.meta.url), 'utf8'),
  },
};

export function createWorker(outboundService) {
  return new Miniflare({
    cf: false,
    enableDevRegistry: false,
    workers: [
      {
        config: {
          name: 'pobr-worker',
          compatibilityDate: '2026-07-30',
          manifest: {
            mainModule: '_worker.js',
            modulesRoot: publicDir,
            modules: workerModules,
          },
        },
        dev: {
          outboundService: {
            type: 'fetcher',
            handler: outboundService,
          },
        },
      },
    ],
  });
}
