#!/usr/bin/env node
// Check the interface copy in src/locales/<lang>.json against en-US.json.
// Every file registered in src/locales/index.ts ships, so each must be complete.
//   errors:   a key a language omits; invalid JSON; a value that is not a
//             string; a namespace or key absent from en-US; a {placeholder}
//             set that differs from English; a language.fallback that is not
//             a list of other registered languages; a language.gameTextFallback
//             that is not a list of other language tags; a file name that is not a
//             language tag; a file that index.ts does not register (or a
//             registered file that is missing)
//   --allow-missing reports omitted keys as warnings instead, for local work
//   on a language that is not complete yet (they render via its fallbacks).
// Usage: node scripts/check-locales.mjs [--allow-missing] [--unused-ui] [locales dir]
import { readFileSync, readdirSync, realpathSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';

export const SOURCE = 'en-US';
const PLACEHOLDER = /\{[A-Za-z0-9_]+\}/g;
const TAG = /^[a-z]{2,3}(?:-[A-Z][a-z]{3})?(?:-[A-Z]{2})?$/;
const placeholders = text => (text.match(PLACEHOLDER) ?? []).sort().join(' ');

function parse(file, errors) {
  let data;
  try {
    data = JSON.parse(readFileSync(file, 'utf8'));
  } catch (error) {
    errors.push(`${basename(file)}: invalid JSON (${error.message})`);
    return null;
  }
  if (!data || typeof data !== 'object' || Array.isArray(data)) {
    errors.push(`${basename(file)}: top level must be an object of namespaces`);
    return null;
  }
  const entries = new Map();
  for (const field of ['fallback', 'gameTextFallback']) {
    const value = data.language?.[field];
    if (value === undefined) continue;
    entries[field] = value;
    delete data.language[field];
  }
  for (const [ns, table] of Object.entries(data)) {
    if (!table || typeof table !== 'object' || Array.isArray(table)) {
      errors.push(`${basename(file)}: namespace ${ns} must be an object of strings`);
      continue;
    }
    for (const [key, value] of Object.entries(table)) {
      if (typeof value !== 'string') errors.push(`${basename(file)}: ${ns}/${key} is not a string`);
      else if (!value.trim()) errors.push(`${basename(file)}: ${ns}/${key} is empty`);
      else entries.set(`${ns}/${key}`, value);
    }
  }
  return entries;
}

/** Check every locale file in `dir`; `registry` is the source of index.ts. */
export function checkLocales(dir, { registry = readFileSync(join(dir, 'index.ts'), 'utf8'), allowMissing = false } = {}) {
  const errors = [];
  const warnings = [];
  const files = readdirSync(dir).filter(name => name.endsWith('.json')).sort();
  const registered = new Set([...registry.matchAll(/from\s+['"]\.\/([^'"/]+\.json)['"]/g)].map(match => match[1]));
  const filesBlock = registry.match(/const\s+FILES\s*=\s*\{([\s\S]*?)\}/)?.[1];
  if (filesBlock !== undefined) {
    for (const [, ident, file] of registry.matchAll(/import\s+([A-Za-z_$][\w$]*)\s+from\s+['"]\.\/([^'"/]+\.json)['"]/g)) {
      if (!new RegExp(`\\b${ident}\\b`).test(filesBlock)) errors.push(`${file}: imported in index.ts but not registered in FILES`);
    }
  }
  for (const name of files) if (!registered.has(name)) errors.push(`${name}: not registered in index.ts`);
  for (const name of registered) if (!files.includes(name)) errors.push(`${name}: registered in index.ts but missing`);
  if (!files.includes(`${SOURCE}.json`)) return { errors: [...errors, `${SOURCE}.json is missing`], warnings, summary: [] };

  const source = parse(join(dir, `${SOURCE}.json`), errors);
  const summary = [];
  for (const name of files) {
    const lang = name.slice(0, -'.json'.length);
    if (!TAG.test(lang)) errors.push(`${name}: file name is not a language tag such as zh-CN`);
    const entries = lang === SOURCE ? source : parse(join(dir, name), errors);
    if (!entries || !source) continue;
    if (entries.fallback !== undefined) {
      const valid = Array.isArray(entries.fallback) && entries.fallback.every(code =>
        typeof code === 'string' && code !== lang && registered.has(`${code}.json`) && files.includes(`${code}.json`));
      if (!valid) errors.push(`${name}: language/fallback must list other registered languages`);
    }
    if (entries.gameTextFallback !== undefined) {
      // Game-text locales come from the data pack, so they need not have an interface file.
      const valid = Array.isArray(entries.gameTextFallback) && entries.gameTextFallback.every(code =>
        typeof code === 'string' && code !== lang && code !== SOURCE && TAG.test(code));
      if (!valid) errors.push(`${name}: language/gameTextFallback must list other language tags (not ${SOURCE})`);
    }
    for (const [key, text] of entries) {
      if (!source.has(key)) errors.push(`${name}: ${key} is not in ${SOURCE}.json`);
      else if (placeholders(text) !== placeholders(source.get(key))) {
        errors.push(`${name}: ${key} placeholders [${placeholders(text)}] differ from ${SOURCE} [${placeholders(source.get(key))}]`);
      }
    }
    const missing = [...source.keys()].filter(key => !entries.has(key));
    if (missing.length) {
      const shown = missing.slice(0, 10).join(', ');
      (allowMissing ? warnings : errors).push(`${name}: ${missing.length} keys missing: ${shown}${missing.length > 10 ? ', …' : ''}`);
    }
    summary.push({ lang, keys: entries.size, missing: missing.length });
  }
  return { errors, warnings, summary };
}

/** Find UI keys in `en-US.json` not referenced literally or via translation-call dynamic templates. */
export function findUnusedUiKeys(enUiKeys, sourceTexts) {
  const corpus = sourceTexts.join('\n');
  const dynamicMatchers = [];
  const seen = new Set();
  // Only match template keys passed directly to a translation helper (t/tt/text/translate/bindT),
  // never arbitrary non-locale strings like `node.${id}` or `item.${slot}`.
  const templateRe = /\b(?:tt?|text|translate|bindT\([^)]*\))\s*\(\s*(?:[^,)`]+\s*,\s*)?`([a-zA-Z0-9_.-]+)\$\{[^}]+\}([^`]*)`/g;
  for (const match of corpus.matchAll(templateRe)) {
    const prefix = match[1];
    if (!prefix.includes('.')) continue;
    const rest = match[2];
    const suffix = rest.includes('${') ? '' : rest;
    const id = `${prefix}*${suffix}`;
    if (seen.has(id)) continue;
    seen.add(id);
    dynamicMatchers.push({ prefix, suffix });
  }
  return enUiKeys.filter(key =>
    !corpus.includes(key)
    && !dynamicMatchers.some(({ prefix, suffix }) => key.startsWith(prefix) && (!suffix || key.endsWith(suffix))));
}

function collectLocaleConsumers(webRoot) {
  const files = [];
  const walk = (dir, skipDirs = new Set()) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const full = join(dir, entry.name);
      if (entry.isDirectory()) {
        if (!skipDirs.has(entry.name)) walk(full, skipDirs);
      } else if (/\.(?:ts|tsx|mjs|js|mts)$/.test(entry.name) && !/\.test\./.test(entry.name)) {
        files.push(readFileSync(full, 'utf8'));
      }
    }
  };
  walk(join(webRoot, 'src'), new Set(['locales', 'fixtures', 'wasm']));
  walk(join(webRoot, 'scripts'));
  return files;
}

if (process.argv[1] && realpathSync(resolve(process.argv[1])) === realpathSync(fileURLToPath(import.meta.url))) {
  const { values, positionals } = parseArgs({
    options: {
      'allow-missing': { type: 'boolean' },
      'unused-ui': { type: 'boolean' },
    },
    strict: true,
    allowPositionals: true,
  });
  const allowMissing = values['allow-missing'] === true;
  const checkUnusedUi = values['unused-ui'] === true;
  const defaultLocalesDir = join(dirname(fileURLToPath(import.meta.url)), '../src/locales');
  const dir = positionals[0] ?? defaultLocalesDir;
  const { errors, warnings, summary } = checkLocales(dir, { allowMissing });
  for (const { lang, keys, missing } of summary) console.log(`${lang}: ${keys} keys${missing ? `, ${missing} missing` : ''}`);
  for (const warning of warnings) console.warn(`warning: ${warning}`);
  for (const error of errors) console.error(`error: ${error}`);
  let unused = [];
  if (checkUnusedUi) {
    const en = JSON.parse(readFileSync(join(dir, `${SOURCE}.json`), 'utf8'));
    const webRoot = dirname(fileURLToPath(import.meta.url)).replace(/\/scripts$/, '');
    unused = findUnusedUiKeys(Object.keys(en.ui ?? {}), collectLocaleConsumers(webRoot));
    for (const key of unused) console.error(`unused ui key: ${key}`);
  }
  process.exitCode = errors.length || unused.length ? 1 : 0;
}
