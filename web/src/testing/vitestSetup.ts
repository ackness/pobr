import { ensureChineseScript } from '../lib/scriptFallback.mjs';

await Promise.all([ensureChineseScript('zh-CN'), ensureChineseScript('zh-TW')]);
