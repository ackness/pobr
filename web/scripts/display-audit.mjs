#!/usr/bin/env node
// What the Web would show for real builds, checked without a browser: the frontend's own engine
// path (WASM exports + scriptFallback.mjs + UI locale tables) run over build codes, reporting
// errors, raw ids in names, untranslated text and unsupported lines.
//
//   node web/scripts/display-audit.mjs [--release <tag> | --package <dir | .tar.gz> | --data-root <dir>]
//        [--refresh] [--langs en-US,zh-CN,zh-TW] [--json FILE] [--samples N] [--no-lines] [--skill-metrics] [--strict]
//        <set dir | build dir | code.txt ...>
//
// Engine: by default the current Web build (web/src/wasm/pkg + web/public/data, from
// `mise run web build`); --data-root (or POBR_DATA_ROOT) loads a candidate schema-3 snapshot
// directory directly with the local WASM without modifying web/public/data; --package takes a
// standalone WASM package (a release asset or `pnpm --dir web package-wasm` output); --release
// downloads that release's package once (--refresh downloads it again, e.g. after a re-run
// replaced the asset).
// Builds: a set dir from `mise run builds:fetch` (builds/<name>/code.txt), a dir of
// <name>/code.txt, a build dir or code files. --strict exits 1 on errors or raw-id names.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, resolve, sep } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';
import { gunzipSync } from 'node:zlib';
import { snapshotFiles } from './sync-data.mjs';
import { sha256 } from './wasm-build-inputs.mjs';
import {
  cleanLine,
  itemBaseRequest,
  isContinuation,
  linesToTranslateForLocale,
  localizedLinesDetailedForLocale,
} from '../src/lib/itemLineLocalization.mjs';
import { applyLocalizedTexts, chineseScript, encodeNameRequests, ensureChineseScript, scopedClassName } from '../src/lib/scriptFallback.mjs';
import { gemDisplayNameWith, isSyntheticSkill, markUntranslatedWith, skillDisplayNameWith } from '../src/lib/skillDisplayCore.mjs';

const repoRoot = fileURLToPath(new URL('../../', import.meta.url));
const webDir = join(repoRoot, 'web');

// ---- UI locale tables and pure display formatters (matches web/src/lib) ----
export const SOURCE_LANG = 'en-US';
const LOCALE_TABLES = Object.fromEntries(
  ['en-US', 'zh-CN', 'zh-TW'].map(code => [
    code,
    JSON.parse(readFileSync(join(webDir, 'src/locales', `${code}.json`), 'utf8')),
  ]),
);
const escapeRegExp = text => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
function formatMessage(template, values) {
  return template.replace(/\{(\w+)\}/g, (match, key) => (Object.hasOwn(values, key) ? String(values[key]) : match));
}
export function uiText(lang, key, values) {
  const declared = LOCALE_TABLES[lang]?.language?.fallback ?? [];
  const chain = [...new Set([lang, ...declared.filter(code => Object.hasOwn(LOCALE_TABLES, code)), SOURCE_LANG])];
  let template;
  for (const code of chain) {
    template = LOCALE_TABLES[code]?.ui?.[key];
    if (template !== undefined) break;
  }
  if (template === undefined) return key;
  return values ? formatMessage(template, values) : template;
}

export function parseLangs(value) {
  const langs = [...new Set(String(value ?? '').split(',').map(lang => lang.trim()).filter(Boolean))];
  if (!langs.length) throw new Error('--langs must specify at least one language');
  return langs;
}

export function checkMissingLanguages(langs, availableLocales, files) {
  // English is built in. Other requested languages need both a loaded locale
  // and its native display catalog, not just English fallback with no raw IDs.
  return langs.filter(lang => lang !== SOURCE_LANG
    && (!availableLocales.some(locale => locale.code === lang)
      || !Object.hasOwn(files, `i18n/${lang}/display_texts.json`)));
}

const RELEASE_TAG_RE = /^[A-Za-z0-9][A-Za-z0-9._+-]{0,127}$/;
const SAFE_TOP_PREFIX_RE = /^[A-Za-z0-9][A-Za-z0-9._+-]*$/;
const RELEASE_ARCHIVE_RE = /^pobr-wasm-[A-Za-z0-9._+-]+-web\.tar\.gz$/;
const MAX_DATA_JSON_BYTES = 256 * 1024 * 1024;
const REQUIRED_PACKAGE_MEMBERS = ['manifest.json', 'pobr-data.json.gz', 'pobr_wasm.js', 'pobr_wasm_bg.wasm'];

export function validateReleaseTag(tag) {
  if (typeof tag !== 'string' || !RELEASE_TAG_RE.test(tag)) {
    throw new Error(`Invalid release tag: ${tag}`);
  }
  return tag;
}

export function releaseCacheDir(tag, root = repoRoot) {
  const safeTag = validateReleaseTag(tag);
  const cacheRoot = resolve(root, '.cache/display-audit');
  const dir = resolve(cacheRoot, safeTag);
  if (dir === cacheRoot || !dir.startsWith(`${cacheRoot}${sep}`)) {
    throw new Error(`Release cache path escapes cache root: ${tag}`);
  }
  return dir;
}

/** A blank rendered line is only a valid continuation when a prior non-empty text line in the same block absorbed it. */
export function isAuditedContinuation(source, renderedText, hasPriorLineInBlock, isNameRow = false) {
  return !isNameRow && hasPriorLineInBlock && isContinuation(source, renderedText);
}

export function validateArchiveListing(members, descriptions) {
  const cleanMembers = members.map(entry => entry.trimEnd()).filter(Boolean);
  const cleanDescs = descriptions.map(entry => entry.trimEnd()).filter(Boolean);
  if (!cleanMembers.length || cleanMembers.length !== cleanDescs.length) {
    throw new Error('Empty or ambiguous tar archive listing');
  }
  const seen = new Set();
  const seenStripped = new Set();
  const files = new Set();
  let topPrefix = null;
  for (let i = 0; i < cleanMembers.length; i++) {
    const raw = cleanMembers[i];
    const desc = cleanDescs[i];
    if (!desc.startsWith('-') && !desc.startsWith('d')) {
      throw new Error(`Archive links or special entries are forbidden: ${raw}`);
    }
    // oxlint-disable-next-line no-control-regex -- intentionally rejects control characters in tar member paths
    if (raw.startsWith('/') || /[\\:\x00-\x1f]/.test(raw)) {
      throw new Error(`Unsafe archive path: ${raw}`);
    }
    const normalized = raw.replace(/\/+$/, '');
    const parts = normalized.split('/');
    if (!normalized || parts.some(part => !part || part === '.' || part === '..')) {
      throw new Error(`Unsafe archive path: ${raw}`);
    }
    if (parts.length < 2 && !desc.startsWith('d')) {
      throw new Error(`Archive entries must live under a single top-level directory: ${raw}`);
    }
    if (!SAFE_TOP_PREFIX_RE.test(parts[0])) {
      throw new Error(`Unsafe archive top-level directory: ${raw}`);
    }
    topPrefix ??= parts[0];
    if (parts[0] !== topPrefix) {
      throw new Error(`Archive must have a single top-level directory (${topPrefix}): ${raw}`);
    }
    if (seen.has(normalized)) {
      throw new Error(`Duplicate archive entry: ${raw}`);
    }
    seen.add(normalized);
    if (parts.length >= 2) {
      const stripped = parts.slice(1).join('/');
      if (seenStripped.has(stripped)) {
        throw new Error(`Duplicate stripped archive entry: ${raw}`);
      }
      seenStripped.add(stripped);
      if (desc.startsWith('-')) files.add(stripped);
    }
  }
  return { prefix: topPrefix, files };
}

// ---- engine and data ----
export function extract(archive, cleanupDirs = []) {
  const listingOpts = { maxBuffer: 64 * 1024 * 1024, timeout: 60_000, env: { ...process.env, LC_ALL: 'C' } };
  const members = execFileSync('tar', ['-tzf', archive], listingOpts).toString('utf8').split('\n');
  const descriptions = execFileSync('tar', ['-tvzf', archive], listingOpts).toString('utf8').split('\n');
  const { prefix, files } = validateArchiveListing(members, descriptions);
  for (const name of REQUIRED_PACKAGE_MEMBERS) {
    if (!files.has(name)) throw new Error(`Archive missing required member: ${name}`);
  }
  const baseDir = join(repoRoot, '.cache/display-audit');
  mkdirSync(baseDir, { recursive: true });
  const out = mkdtempSync(join(baseDir, 'extract-'));
  cleanupDirs.push(out);
  // Extract only the fixed allowlisted members to stdout so arbitrary paths never touch disk.
  // SAFE_TOP_PREFIX_RE forbids leading '-' and glob characters, and `--` ends option parsing across GNU and BSD tar.
  for (const name of REQUIRED_PACKAGE_MEMBERS) {
    const bytes = execFileSync('tar', ['-xOzf', archive, '--', `${prefix}/${name}`], listingOpts);
    writeFileSync(join(out, name), bytes, { flag: 'wx' });
  }
  return out;
}
export function verifyArchiveChecksum(dir, archiveName) {
  const sumsPath = join(dir, 'SHA256SUMS');
  if (!existsSync(sumsPath)) throw new Error(`Missing SHA256SUMS in release cache: ${dir}`);
  const sums = new Map();
  for (const line of readFileSync(sumsPath, 'utf8').trim().split('\n')) {
    if (!line.trim()) continue;
    const match = /^([a-f0-9]{64})  (.+)$/.exec(line);
    if (!match) throw new Error(`Invalid SHA256SUMS line: ${line}`);
    const [, digest, name] = match;
    if (basename(name) !== name || name.includes('/') || name.includes('\\')) {
      throw new Error(`Unsafe SHA256SUMS entry: ${name}`);
    }
    if (sums.has(name)) throw new Error(`Duplicate SHA256SUMS entry: ${name}`);
    sums.set(name, digest);
  }
  const expected = sums.get(archiveName);
  if (!expected) throw new Error(`SHA256SUMS has no entry for ${archiveName}`);
  const actual = sha256(readFileSync(join(dir, archiveName)));
  if (actual !== expected) throw new Error(`SHA-256 mismatch for ${archiveName}: expected ${expected}, got ${actual}`);
}
export function selectReleaseArchive(dir, tag) {
  const safeTag = validateReleaseTag(tag);
  const expected = `pobr-wasm-${safeTag}-web.tar.gz`;
  const webArchives = readdirSync(dir).sort().filter(name => name.endsWith('-web.tar.gz'));
  if (!webArchives.length) {
    throw new Error(`No ${expected} downloaded for release ${safeTag}`);
  }
  if (webArchives.length > 1) {
    throw new Error(`Ambiguous release archives for ${safeTag}: ${webArchives.join(', ')}`);
  }
  if (webArchives[0] !== expected || !RELEASE_ARCHIVE_RE.test(webArchives[0])) {
    throw new Error(`Unexpected release archive for ${safeTag}: expected ${expected}, found ${webArchives[0]}`);
  }
  return expected;
}
function releasePackage(tag, refresh = false, cleanupDirs = []) {
  const safeTag = validateReleaseTag(tag);
  const expectedArchive = `pobr-wasm-${safeTag}-web.tar.gz`;
  const dir = releaseCacheDir(safeTag);
  const cachedArchives = !refresh && existsSync(dir)
    ? readdirSync(dir).filter(name => name.endsWith('-web.tar.gz'))
    : [];
  const hasValidCache = cachedArchives.length === 1
    && cachedArchives[0] === expectedArchive
    && existsSync(join(dir, 'SHA256SUMS'));
  if (!hasValidCache) {
    rmSync(dir, { recursive: true, force: true });
    mkdirSync(dir, { recursive: true });
    execFileSync('gh', ['release', 'download', safeTag, '--repo', 'ackness/pobr',
      '--pattern', expectedArchive, '--pattern', 'SHA256SUMS',
      '--dir', dir, '--clobber'], { stdio: 'inherit' });
  }
  const archiveName = selectReleaseArchive(dir, safeTag);
  verifyArchiveChecksum(dir, archiveName);
  return extract(join(dir, archiveName), cleanupDirs);
}
function loadEngineSource(opt, cleanupDirs = []) {
  const pkg = opt.release ? releasePackage(opt.release, opt.refresh, cleanupDirs)
    : opt.package ? (opt.package.endsWith('.tar.gz') ? extract(resolve(opt.package), cleanupDirs) : resolve(opt.package)) : null;
  if (pkg) {
    const data = JSON.parse(gunzipSync(readFileSync(join(pkg, 'pobr-data.json.gz')), { maxOutputLength: MAX_DATA_JSON_BYTES }).toString('utf8'));
    const manifest = JSON.parse(readFileSync(join(pkg, 'manifest.json'), 'utf8'));
    return { dir: pkg, label: `package ${manifest.packageVersion}`, version: data.version, files: data.files };
  }
  const dir = join(webDir, 'src/wasm/pkg');
  const explicitDataRoot = opt['data-root'] || process.env.POBR_DATA_ROOT || null;
  if (explicitDataRoot) {
    if (!existsSync(join(dir, 'pobr_wasm.js'))) {
      throw new Error('No local WASM build found: run `mise run web build`, or pass --package / --release');
    }
    const resolvedRoot = resolve(explicitDataRoot);
    const dataVersion = opt['data-root']
      ? readFileSync(join(resolvedRoot, 'CURRENT'), 'utf8').trim()
      : undefined;
    const snapshot = snapshotFiles({ dataRoot: resolvedRoot, version: dataVersion });
    const files = Object.fromEntries([...snapshot.copies].map(([rel, path]) => [rel, readFileSync(path, 'utf8')]));
    const version = JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8')).version;
    return { dir, dataRoot: resolvedRoot, label: `web build ${version} (data-root ${resolvedRoot})`, version: snapshot.version, files, local: true };
  }
  const dataRoot = join(webDir, 'public/data');
  if (!existsSync(join(dir, 'pobr_wasm.js')) || !existsSync(join(dataRoot, 'manifest.json'))) {
    throw new Error('No Web build found: run `mise run web build`, or pass --package / --release');
  }
  const manifest = JSON.parse(readFileSync(join(dataRoot, 'manifest.json'), 'utf8'));
  if (!Array.isArray(manifest.files)) {
    throw new Error('web/public/data holds a release pack, not per-file data: re-sync it with `mise run web build`, or pass --package');
  }
  // The same bytes the browser fetches under h/<digest>/, read from the plain version directory.
  const files = Object.fromEntries(manifest.files.map(rel => [rel, readFileSync(join(dataRoot, manifest.version, rel), 'utf8')]));
  const version = JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8')).version;
  return { dir, label: `web build ${version}`, version: manifest.version, files, local: true };
}

function gameTextChain(lang, declaredLocales = new Map()) {
  if (lang === SOURCE_LANG) return [];
  const extra = (LOCALE_TABLES[lang]?.language?.gameTextFallback ?? []).filter(code => code !== lang && code !== SOURCE_LANG);
  const seen = new Set();
  const chain = [];
  const pending = [...extra].reverse();
  pending.push(lang);
  while (pending.length) {
    const code = pending.pop();
    if (seen.has(code) || code === SOURCE_LANG) continue;
    seen.add(code);
    chain.push(code);
    pending.push(...[...(declaredLocales.get(code)?.fallback ?? [])].reverse());
  }
  return chain;
}
function legacyGameLocale(lang, declaredLocales = new Map()) {
  if (lang === 'zh-CN' || lang === 'zh-TW') return lang;
  return gameTextChain(lang, declaredLocales).find(code => code === 'zh-CN' || code === 'zh-TW');
}
function localizedName(lang, english, zhCN, zhTW, declaredLocales = new Map()) {
  const names = { 'zh-CN': zhCN, 'zh-TW': zhTW };
  for (const code of gameTextChain(lang, declaredLocales)) {
    const name = names[code]?.trim();
    if (name) return code === lang ? name : chineseScript(name, lang);
  }
  return english;
}
function classDisplayName(names, english, lang, kind, declaredLocales = new Map()) {
  if (lang === SOURCE_LANG) return english;
  const groups = kind ? [kind] : ['ascendancies', 'classes'];
  const locale = legacyGameLocale(lang, declaredLocales);
  for (const group of groups) {
    const name = locale && scopedClassName(names, english, group, locale);
    if (name !== undefined) return name;
  }
  const legacy = groups.map(group => names[group]?.[english]).find(Boolean);
  return localizedName(lang, english, legacy, undefined, declaredLocales);
}
export function markUntranslated(name, original, lang) {
  return markUntranslatedWith(name, original, lang, uiText);
}
export function gemDisplayName(entry, lang, declaredLocales = new Map()) {
  return gemDisplayNameWith(
    entry,
    lang,
    (code, english, zhCn, zhTw) => localizedName(code, english, zhCn, zhTw, declaredLocales),
    uiText,
  );
}
export function skillDisplayName(id, lang, byId, originalName, declaredLocales = new Map()) {
  return skillDisplayNameWith(
    id,
    lang,
    byId,
    (code, english, zhCn, zhTw) => localizedName(code, english, zhCn, zhTw, declaredLocales),
    uiText,
    originalName,
  );
}

export function unwrapSkillDisplayName(text, lang) {
  if (!text || lang === SOURCE_LANG) return { core: text, markedUntranslated: false };
  let unwrapped = text;
  const triggered = escapeRegExp(uiText(lang, 'skills.triggeredEffect'));
  const additional = escapeRegExp(uiText(lang, 'skills.additionalEffect'));
  const detailPattern = `(?:${triggered}|${additional})(?: \\d+)?`;
  const parentheticalTemplate = uiText(lang, 'format.parenthetical');
  if (parentheticalTemplate.includes('{label}') && parentheticalTemplate.includes('{detail}')) {
    const markerLabel = '__POBR_LABEL__';
    const markerDetail = '__POBR_DETAIL__';
    const rendered = parentheticalTemplate.replace('{label}', markerLabel).replace('{detail}', markerDetail);
    const parentheticalRe = new RegExp(
      `^${escapeRegExp(rendered).replace(markerLabel, '(.+)').replace(markerDetail, detailPattern)}$`,
    );
    const match = unwrapped.match(parentheticalRe);
    if (match) unwrapped = match[1];
  }
  const untranslatedTemplate = uiText(lang, 'skills.untranslated');
  if (untranslatedTemplate.includes('{name}')) {
    const marker = '__POBR_NAME__';
    const rendered = untranslatedTemplate.replace('{name}', marker);
    const untranslatedRe = new RegExp(`^${escapeRegExp(rendered).replace(marker, '(.+)')}$`);
    const match = unwrapped.match(untranslatedRe);
    if (match) return { core: match[1], markedUntranslated: true };
  }
  return { core: unwrapped, markedUntranslated: false };
}

// ---- checks ----
const CJK = /[㐀-鿿]/;
const PLACEHOLDER = /\?\?\?|coming soon|敬请期待|敬請期待/i;
const LEAKED_VALUE = /\bundefined\b|\bnull\b|\bNaN\b|\[object Object\]|\{\d+\}/;
export function rawIdReason(text, skillId) {
  if (!text?.trim()) return 'empty';
  if (/^Metadata\//.test(text)) return 'metadata id';
  if (text === skillId) return 'skill id';
  if (/^[A-Z][a-z0-9]+(?:[A-Z][a-z0-9]+){2,}$/.test(text)) return 'CamelCase id';
  if (/^[a-z0-9]+(?:_[a-z0-9+%]+)+$/.test(text)) return 'snake_case key';
  if (LEAKED_VALUE.test(text)) return 'leaked value';
  if (PLACEHOLDER.test(text)) return 'placeholder';
  return null;
}
/** Raw ids only: the catalog also lists internal placeholder skills ("Coming Soon"). */
export function isCatalogRawId(text, id, lang = SOURCE_LANG) {
  const { core } = unwrapSkillDisplayName(text, lang);
  return !['placeholder', null].includes(rawIdReason(core, id));
}
/** Text that should be Chinese but is not: Latin words and no CJK at all. */
export const untranslated = text => !CJK.test(text) && /[A-Za-z]{3,}/.test(text.replace(/\{[^}]*\}|[+-]?\d[\d.,%]*/g, ''));
const statOf = (stats, id) => stats.find(stat => stat.id === id)?.value;

// Display stats that crates/pobr-calc and display/catalog.rs can legitimately compute as
// f64::INFINITY (serialized by serde_json as JSON null), e.g. Chaos Inoculation immunity
// or an infinite-duration curse. All other display stats must be finite numbers.
export const UNBOUNDED_STAT_IDS = new Set([
  'PhysicalMaxHit', 'FireMaxHit', 'ColdMaxHit', 'LightningMaxHit', 'ChaosMaxHit',
  'SecondMinimalMaximumHitTaken',
  'PhysicalDotEHP', 'FireDotEHP', 'ColdDotEHP', 'LightningDotEHP', 'ChaosDotEHP',
  'TotalEHP', 'TotalEHPLowestMaxHit',
  'NumberOfDamagingHits', 'NumberOfMitigatedHits',
  'EHPSurvivalTime',
  'Duration',
  'LifeHitPool',
  'PhysicalManaEffectiveLife', 'FireManaEffectiveLife', 'ColdManaEffectiveLife', 'LightningManaEffectiveLife', 'ChaosManaEffectiveLife',
  'PhysicalMoMHitPool', 'FireMoMHitPool', 'ColdMoMHitPool', 'LightningMoMHitPool', 'ChaosMoMHitPool',
  'PhysicalTotalHitPool', 'FireTotalHitPool', 'ColdTotalHitPool', 'LightningTotalHitPool', 'ChaosTotalHitPool',
  'PhysicalTotalPool', 'FireTotalPool', 'ColdTotalPool', 'LightningTotalPool', 'ChaosTotalPool',
]);

export function auditDisplayStats(stats, add) {
  for (const stat of stats ?? []) {
    if (stat.value === null && UNBOUNDED_STAT_IDS.has(stat.id)) continue;
    if (!Number.isFinite(stat.value)) add('non-finite stat', `${stat.id}=${stat.value}`);
  }
}

export function collectAuditItems(build) {
  return [
    ...(build.items?.equipped ?? []).map(item => ({ ...item, where: item.slot })),
    ...(build.weapon_swap?.alternate_items ?? []).map(item => ({ ...item, where: `swap:${item.slot}` })),
    ...(build.weapon_swap?.third_items ?? []).map(item => ({ ...item, where: `swap3:${item.slot}` })),
    ...(build.items?.flasks ?? []).map(item => ({ ...item, where: item.slot })),
    ...(build.items?.limbs ?? []).map(item => ({ ...item, where: item.slot })),
    ...(build.items?.socket_jewels ?? []).map(item => ({ ...item, where: `socket ${item.socket_node}` })),
    ...(build.items?.equipment_jewels ?? []).map(item => ({ ...item, where: item.slot })),
  ];
}

export function collectAuditNodeIds(build) {
  const nodeIds = [];
  const seenNodes = new Set();
  for (const id of [
    ...(build.tree?.allocated_nodes ?? []),
    ...(build.weapon_swap?.exclusive_nodes?.[0] ?? []),
    ...(build.weapon_swap?.exclusive_nodes?.[1] ?? []),
    ...(build.weapon_swap?.third_exclusive_nodes ?? []),
  ]) {
    if (seenNodes.has(id)) continue;
    seenNodes.add(id);
    nodeIds.push(id);
  }
  return nodeIds;
}

const SKILL_METRIC_KEYS = [
  'combined_dps', 'hit_dps', 'dot_dps', 'average_hit',
  'action_rate', 'mana_cost', 'life_cost', 'cooldown',
];

function skillMetricLocation(row) {
  return row.group_index != null && row.active_skill_index != null
    ? `g${row.group_index} #${row.active_skill_index} ${row.skill_id}`
    : row.skill_id;
}

/** Baseline checks run on skillMetricsJson even when --skill-metrics is not passed. */
export function auditSkillMetricsBasics(report, add) {
  for (const problem of report?.item_errors ?? []) add('skill metrics item error', JSON.stringify(problem));
  for (const skill of report?.skills ?? []) {
    if (skill.error) add('skill metrics error', `${skillMetricLocation(skill)}: ${skill.error}`);
    for (const [field, value] of Object.entries(skill.metrics ?? {})) {
      if (!Number.isFinite(value)) add('non-finite skill metric', `${skill.skill_id}.${field}=${value}`);
    }
    if (skill.event) {
      for (const field of ['average_hit', 'chance_percent']) {
        const value = skill.event[field];
        if (value !== undefined && !Number.isFinite(value)) {
          add('non-finite skill metric', `${skill.skill_id}.event.${field}=${value}`);
        }
      }
    }
  }
}

/** Recalculating every effect also exercises skills outside the selected group. */
export function auditSkillMetrics(report, add) {
  const counts = { calculated: 0, events: 0, failed: 0 };
  for (const problem of report?.item_errors ?? []) add('skill metrics item error', JSON.stringify(problem));
  for (const row of report?.skills ?? []) {
    const where = skillMetricLocation(row);
    if (row.error) {
      add('skill metrics error', `${where}: ${row.error}`);
    } else if (row.status === 'event' && row.metrics === null && isSyntheticSkill(row.skill_id)
        && row.event?.kind === (row.skill_id === 'ThornsPlayer' ? 'thorns' : 'enemy_explode')
        && [row.event.average_hit, row.event.chance_percent].every(v => v === undefined || Number.isFinite(v))) {
      counts.events++;
      continue;
    } else if (row.status === 'calculated' && row.metrics) {
      if (SKILL_METRIC_KEYS.every(key => Number.isFinite(row.metrics[key]))
          && Object.values(row.metrics).every(Number.isFinite)) {
        counts.calculated++;
        continue;
      }
      add('non-finite skill metrics', where);
    } else {
      add('skill metrics unresolved', where);
    }
    counts.failed++;
  }
  return counts;
}

/** Report sections, most serious first. `strict` sections fail --strict. */
export const SECTIONS = [
  { title: 'Errors', strict: true, test: kind => /error|exception|unresolved$|non-finite|<= 0|missing item/.test(kind) },
  { title: 'Raw ids and placeholders in names', strict: true, test: kind => / is (metadata id|skill id|CamelCase id|snake_case key|placeholder|leaked value|empty)| shows /.test(kind) },
  { title: 'Names and lines left untranslated', test: kind => /untranslated|in English/.test(kind) },
  // Translated lines and names whose text is the translation repository's own, not the client's.
  { title: 'Supplement (non-official) text', test: kind => / is supplement text /.test(kind) },
  { title: 'Calculation coverage', test: kind => /^unsupported|^unparsed|^gem stat|not in tree|^0 DPS/.test(kind) },
  // Unresolved gems ("· (unresolved)" on the Skills page) and catalog fallbacks.
  { title: 'Other', test: () => true },
];
export const sectionOf = kind => SECTIONS.find(section => section.test(kind));

// ---- inputs ----
function codeFiles(path) {
  const abs = resolve(path);
  if (statSync(abs).isFile()) return [abs];
  const dir = existsSync(join(abs, 'builds')) ? join(abs, 'builds') : abs;
  if (existsSync(join(dir, 'code.txt'))) return [join(dir, 'code.txt')];
  return readdirSync(dir).sort().map(entry => join(dir, entry, 'code.txt')).filter(existsSync);
}

export async function runCli(argv = process.argv.slice(2)) {
  const { values: opt, positionals } = parseArgs({
    args: argv,
    allowPositionals: true,
    options: {
      package: { type: 'string' },
      release: { type: 'string' },
      'data-root': { type: 'string' },
      json: { type: 'string' },
      langs: { type: 'string', default: 'en-US,zh-CN,zh-TW' },
      'no-lines': { type: 'boolean', default: false },
      'skill-metrics': { type: 'boolean', default: false },
      samples: { type: 'string', default: '5' },
      strict: { type: 'boolean', default: false },
      refresh: { type: 'boolean', default: false },
    },
  });
  const sourceModes = Number(Boolean(opt.package)) + Number(Boolean(opt.release)) + Number(Boolean(opt['data-root']));
  if (!positionals.length || sourceModes > 1) {
    console.error('usage: display-audit.mjs [--release <tag> | --package <dir|.tar.gz> | --data-root <dir>] [--json FILE] [--skill-metrics] [--strict] <set dir | build dir | code.txt ...>');
    process.exit(2);
  }
  const SAMPLES = Number(opt.samples);
  if (!Number.isInteger(SAMPLES) || SAMPLES < 0) { console.error(`--samples must be a whole number, got ${opt.samples}`); process.exit(2); }
  let LANGS;
  try {
    LANGS = parseLangs(opt.langs);
  } catch (error) {
    console.error(error.message);
    process.exit(2);
  }

  const cleanupDirs = [];
  try {
    const source = loadEngineSource(opt, cleanupDirs);
    await Promise.all(LANGS.map(ensureChineseScript));
    const engine = await import(pathToFileURL(join(source.dir, 'pobr_wasm.js')).href);
    engine.initSync({ module: readFileSync(join(source.dir, 'pobr_wasm_bg.wasm')) });
    const expectedSchema = Number(readFileSync(join(webDir, 'src/api/types.ts'), 'utf8')
      .match(/EXPECTED_SCHEMA_VERSION\s*=\s*(\d+)/)?.[1]);
    const engineSchema = typeof engine.schemaVersion === 'function' ? engine.schemaVersion() : undefined;
    if (engineSchema !== expectedSchema) {
      const message = `engine schema ${engineSchema ?? 'unknown'} != this checkout's web schema ${expectedSchema}`;
      if (source.local) throw new Error(`${message}: web/src/wasm/pkg is stale, rebuild it with \`mise run web build\``);
      console.error(`warning: ${message}`);
    }
    for (const exportName of ['localizeLinesDetailedJson', 'localizeNamesDetailedJson', 'classNamesJson', 'passiveTreeJson']) {
      if (typeof engine[exportName] !== 'function') {
        throw new Error(`engine lacks ${exportName} (schema ${engineSchema ?? 'unknown'}): rebuild WASM or audit with a schema >= 23 package`);
      }
    }
    for (const [path, content] of Object.entries(source.files)) engine.stageDataFile(path, content);
    engine.initStagedData();
    if (!engine.isDataReady()) throw new Error('game data init failed');
    const availableLocales = JSON.parse(engine.availableLocales());
    const declaredLocales = new Map(availableLocales.map(locale => [locale.code, locale]));
    const missingLanguages = checkMissingLanguages(LANGS, availableLocales, source.files);
    if (missingLanguages.length) console.error(`Missing display languages: ${missingLanguages.join(', ')}`);

    /** Calls one export; a thrown error or an `{error:…}` JSON body both count as failures. */
    function call(name, ...args) {
      try {
        const raw = engine[name](...args);
        const value = typeof raw === 'string' && /^[[{"]/.test(raw) ? JSON.parse(raw) : raw;
        if (value && typeof value === 'object' && !Array.isArray(value) && value.error && Object.keys(value).length <= 2) {
          return { error: typeof value.error === 'string' ? value.error : JSON.stringify(value.error) };
        }
        return { value };
      } catch (error) { return { error: String(error?.message ?? error) }; }
    }

    // All catalog, passive-tree, and localization queries run directly through WASM, matching wasmBackend.ts.
    const gems = JSON.parse(engine.gemCatalogJson());
    const byId = new Map(gems.map(entry => [entry.skill_id, entry]));
    const classNames = JSON.parse(engine.classNamesJson());
    const trees = new Map();
    const getTree = version => {
      const key = version ?? '';
      if (!trees.has(key)) {
        const loaded = call('passiveTreeJson', key);
        if (loaded.error) throw new Error(`passiveTreeJson(${key}): ${loaded.error}`);
        trees.set(key, new Map(loaded.value.map(node => [node.skill, node])));
      }
      return trees.get(key);
    };

    function translate(lines, lang) {
      if (lang === SOURCE_LANG || !lines.length) return lines.map(text => ({ text, origin: null }));
      const raw = JSON.parse(engine.localizeLinesDetailedJson(lang, JSON.stringify(lines)));
      return applyLocalizedTexts(raw, lang);
    }
    function translateNames(requests, lang) {
      if (lang === SOURCE_LANG || !requests.length) return requests.map(req => ({ text: req.name, origin: null }));
      const raw = JSON.parse(engine.localizeNamesDetailedJson(lang, encodeNameRequests(requests)));
      return applyLocalizedTexts(raw, lang);
    }

    const AUDITED_ITEM_KINDS = new Set(['implicit', 'explicit', 'enchant', 'rune', 'name', 'base', 'class_req']);

    function auditBuild(name, code) {
      const r = { name, problems: [], groups: [], counts: {} };
      const add = (kind, detail) => r.problems.push({ kind, detail });

      const decoded = call('decodeBuildJson', code);
      if (decoded.error) { add('decode error', decoded.error); return r; }
      const build = decoded.value;
      r.character = `${build.character?.class_name}/${build.character?.ascendancy_name} L${build.character?.level}`;
      for (const [kind, english] of [['classes', build.character?.class_name], ['ascendancies', build.character?.ascendancy_name]]) {
        if (!english) continue;
        const kindLabel = kind === 'classes' ? 'class' : 'ascendancy';
        for (const lang of LANGS) {
          const shown = classDisplayName(classNames, english, lang, kind, declaredLocales);
          const why = rawIdReason(shown);
          if (why) add(`${kindLabel} name is ${why} [${lang}]`, `${english} → "${shown}"`);
          else if (lang !== 'en-US' && untranslated(shown)) add(`${kindLabel} name untranslated [${lang}]`, `${english} → "${shown}"`);
        }
      }

      // Socket groups as the Skills page labels them.
      const label = (gem, lang) => gem.skill_id ? skillDisplayName(gem.skill_id, lang, byId, undefined, declaredLocales)
        : gem.name_spec ? `${gem.name_spec} · (unresolved)` : '(unresolved)';
      build.socket_groups.forEach((group, index) => {
        const row = { index, slot: group.slot, source: group.source, enabled: group.enabled, gems: [] };
        for (const gem of group.gems) {
          const names = Object.fromEntries(LANGS.map(lang => [lang, label(gem, lang)]));
          row.gems.push({ skill_id: gem.skill_id, ...names });
          if (!gem.skill_id) { add('unresolved gem', `g${index}: ${gem.name_spec ?? '(no name)'}`); continue; }
          if (!byId.has(gem.skill_id) && !isSyntheticSkill(gem.skill_id)) {
            const isSecondary = [...byId.values()].some(e => e.additional_skill_ids?.includes(gem.skill_id));
            add(isSecondary ? 'gem shown via secondary-skill alias' : 'gem not in catalog (prettified id)',
              `g${index}: ${gem.skill_id} → "${names[LANGS[0]]}"`);
          }
          for (const lang of LANGS) {
            const { core, markedUntranslated } = unwrapSkillDisplayName(names[lang], lang);
            const why = rawIdReason(core, gem.skill_id);
            if (why) add(`gem name is ${why} [${lang}]`, `g${index}: ${gem.skill_id} → "${names[lang]}"`);
            else if (lang !== 'en-US' && (markedUntranslated || untranslated(core))) {
              add(`gem name untranslated [${lang}]`, `g${index}: ${gem.skill_id} → "${names[lang]}"`);
            }
          }
        }
        r.groups.push(row);
      });

      // The calculation the session requests after import (full DPS when any group asks for it).
      const request = { pob_code: code, breakdowns: [],
        ...(build.socket_groups.some(group => group.include_in_full_dps) ? { full_dps: true } : {}) };
      const calc = call('calculateBuildJson', JSON.stringify(request));
      if (calc.error) { add('calculate error', calc.error); return r; }
      const out = calc.value;
      const stats = out.stats ?? [];
      const life = statOf(stats, 'Life'), es = statOf(stats, 'EnergyShield');
      r.summary = { life, es, combined_dps: out.main_skill?.combined_dps, full_dps: out.full_dps?.dps,
        main_skill: out.main_skill?.skill_id ?? null, minions: (out.minions ?? []).map(m => `${m.name}:${Math.round(m.dps)}`) };
      if (out.main_event && isSyntheticSkill(out.main_event.skill_id)) r.summary.main_event = out.main_event.skill_id;
      else if (!out.main_skill) add('main skill unresolved', `main_socket_group=${build.main_socket_group}`);
      else {
        for (const lang of LANGS) {
          const shown = skillDisplayName(out.main_skill.skill_id, lang, byId, undefined, declaredLocales);
          const { core } = unwrapSkillDisplayName(shown, lang);
          const why = rawIdReason(core, out.main_skill.skill_id);
          if (why) add(`main skill name is ${why} [${lang}]`, `${out.main_skill.skill_id} → "${shown}"`);
        }
        const minionDps = (out.minions ?? []).reduce((sum, m) => sum + (m.dps || 0), 0);
        const trigger = out.unmodelled_meta_trigger;
        if (trigger) {
          const names = LANGS.map(lang => `${lang} "${skillDisplayName(trigger.meta_gem_id, lang, byId, undefined, declaredLocales)}"`).join(', ');
          add('0 DPS explained: unmodelled meta trigger', `${trigger.host_skill_id} ← ${trigger.meta_gem_id} (${names})`);
        } else if (!(out.main_skill.combined_dps > 0) && !(minionDps > 0) && !(out.full_dps?.dps > 0)) {
          add('0 DPS (main, minions and full)', `${out.main_skill.skill_id} combined=${out.main_skill.combined_dps}`);
        }
      }
      auditDisplayStats(stats, add);
      if (!(life > 0) && !(es > 0)) add('Life and ES <= 0', `Life=${life} ES=${es}`);
      const minions = out.minions ?? [];
      const nonEnglishLangs = LANGS.filter(lang => lang !== 'en-US');
      const minionLocalized = new Map(nonEnglishLangs.map(lang => [
        lang,
        minions.length
          ? translateNames(minions.map(m => ({ kind: 'monster', id: m.monster_variety_id, name: m.name ?? '' })), lang)
          : [],
      ]));
      minions.forEach((minion, idx) => {
        const why = rawIdReason(minion.name, minion.minion_id);
        if (why) add(`minion name is ${why}`, `${minion.minion_id} → "${minion.name}"`);
        if (!(minion.life > 0)) add('minion Life <= 0', `${minion.name} life=${minion.life}`);
        // Calcs shows the MonsterVarieties.Name record of the minion's variety, else minion.name.
        for (const lang of nonEnglishLangs) {
          const name = minionLocalized.get(lang)[idx];
          const whyTranslated = rawIdReason(name.text, minion.minion_id);
          if (whyTranslated) add(`minion name is ${whyTranslated} [${lang}]`, `${minion.minion_id} → "${name.text}"`);
          else if (untranslated(name.text)) add(`minion name shown in English [${lang}]`, `${minion.minion_id} → "${minion.name}"`);
          else if (name.origin) add(`minion name is supplement text [${lang}]`, `${minion.minion_id} → "${name.text}" (${name.origin})`);
        }
      });
      for (const skill of out.full_dps?.skills ?? []) {
        if (skill.error) add('full DPS skill error', `${skill.skill_id}: ${skill.error}`);
      }
      r.counts.unsupported = out.unsupported_modifiers?.length ?? 0;
      for (const line of out.unsupported_modifiers ?? []) add('unsupported modifier', line);
      for (const issue of out.item_errors ?? []) add('item error', JSON.stringify(issue));

      const allItems = collectAuditItems(build);
      for (const item of allItems) {
        if (!item.text?.trim()) add('missing item (empty text)', item.where);
      }

      // Other exports the UI calls with the same request.
      const usage = call('lineUsageJson', JSON.stringify(request));
      if (usage.error) add('lineUsage error', usage.error);
      else {
        for (const u of usage.value.usage?.unparsed ?? []) add('unparsed line', u.text);
        for (const g of usage.value.usage?.gem_stats ?? []) add(`gem stat ${g.status}`, `${g.owner}: ${g.stat}${g.reason ? ` (${g.reason})` : ''}`);
      }
      const metrics = call('skillMetricsJson', JSON.stringify(request));
      if (metrics.error) add('skillMetrics error', metrics.error);
      else {
        if (opt['skill-metrics']) r.skillMetrics = auditSkillMetrics(metrics.value, add);
        else auditSkillMetricsBasics(metrics.value, add);
        for (const skill of metrics.value?.skills ?? []) {
          for (const lang of LANGS) {
            const shown = skillDisplayName(skill.skill_id, lang, byId, undefined, declaredLocales);
            const { core } = unwrapSkillDisplayName(shown, lang);
            const why = rawIdReason(core, skill.skill_id);
            if (why) add(`skillMetrics name is ${why} [${lang}]`, `${skill.skill_id} → "${shown}"`);
          }
        }
      }

      // Item and passive lines through WASM localizeLinesDetailedJson / localizeNamesDetailedJson,
      // batched once per build per language while keeping blank separators between items/nodes so
      // multi-line descriptions never span across boundaries.
      if (!opt['no-lines']) {
        const itemRows = [];
        for (const item of allItems) {
          if (!item.text?.trim()) continue;
          const classified = call('classifyItemLinesJson', item.text);
          if (classified.error) { add('classifyItemLines error', `${item.where}: ${classified.error}`); continue; }
          if (itemRows.length) itemRows.push({ separator: true, text: '' });
          for (const line of classified.value) {
            if (AUDITED_ITEM_KINDS.has(line.kind) && line.text.trim()) {
              if (line.kind === 'base') {
                itemRows.push({ where: item.where, kind: line.kind, text: '', original: line.text, nameRequest: itemBaseRequest(line.text, item.text) });
              } else {
                itemRows.push({ where: item.where, kind: line.kind, text: line.text, original: line.text });
              }
            } else {
              itemRows.push({ separator: true, text: '' });
            }
          }
        }

        const tree = getTree(build.tree?.tree_version ?? '');
        const nodeIds = collectAuditNodeIds(build);
        const passiveNameRows = [];
        const passiveStatRows = [];
        for (const id of nodeIds) {
          const node = tree.get(id);
          if (!node) { add('allocated node not in tree', String(id)); continue; }
          const where = `node ${id} ${node.id} ${node.name ?? ''}`;
          if (node.name) {
            passiveNameRows.push({ where, kind: 'passive name', text: node.name, nameRequest: { kind: 'passive', id: node.id, name: node.name } });
          } else {
            if (passiveStatRows.length) passiveStatRows.push({ separator: true, text: '' });
            passiveStatRows.push({ where, kind: 'passive name', text: node.id });
          }
          if (node.stats?.length) {
            if (passiveStatRows.length && node.name) passiveStatRows.push({ separator: true, text: '' });
            for (const stat of node.stats) {
              passiveStatRows.push({ where, kind: 'passive', text: cleanLine(stat) });
            }
          }
        }

        const itemSourceLines = itemRows.map(row => row.text);
        const itemBaseRequests = itemRows.flatMap(row => row.nameRequest ? [row.nameRequest] : []);
        const passiveNameRequests = passiveNameRows.map(row => row.nameRequest);
        const passiveStatLines = passiveStatRows.map(row => row.text);

        for (const lang of LANGS) {
          const isSource = lang === SOURCE_LANG;
          const locale = legacyGameLocale(lang, declaredLocales);
          // 1. Item batch (names + text lines via shared itemLineLocalization helpers)
          let itemFailed = false;
          let renderedBases = [];
          let renderedItemTexts = [];
          try {
            const sent = isSource ? itemSourceLines : linesToTranslateForLocale(itemSourceLines, locale);
            const rawDetailed = !isSource && sent.some(Boolean) ? translate(sent, lang) : sent.map(text => ({ text, origin: null }));
            renderedItemTexts = localizedLinesDetailedForLocale(itemSourceLines, lang, locale, rawDetailed);
            renderedBases = translateNames(itemBaseRequests, lang);
          } catch (error) {
            add(`translateLines error [${lang}]`, String(error));
            itemFailed = true;
          }
          if (!itemFailed) {
            let missed = 0, counted = 0, supplement = 0, baseIdx = 0, hasPriorText = false;
            itemRows.forEach((row, i) => {
              if (row.separator) { hasPriorText = false; return; }
              const isName = Boolean(row.nameRequest);
              const rendered = isName ? renderedBases[baseIdx++] : renderedItemTexts[i];
              counted++;
              if (isAuditedContinuation(row.original, rendered.text, hasPriorText, isName)) return;
              if (!isName && rendered.text?.trim()) hasPriorText = true;
              else if (isName) hasPriorText = false;
              const why = rawIdReason(rendered.text);
              if (why) add(`item line shows ${why} [${lang}]`, `${row.where}: "${rendered.text}"`);
              else if (!isSource) {
                const what = `item ${row.kind} line`;
                if (untranslated(rendered.text)) {
                  missed++;
                  add(`${what} untranslated [${lang}]`, `${row.where}: ${rendered.text}`);
                } else if (rendered.origin) {
                  supplement++;
                  add(`${what} is supplement text [${lang}]`, `${row.where}: ${rendered.text} (${rendered.origin})`);
                }
              }
            });
            if (!isSource) {
              r.counts[`item_lines_${lang}`] = `${counted - missed}/${counted}`;
              if (supplement) r.counts[`item_supplement_lines_${lang}`] = `${supplement}/${counted - missed}`;
            }
          }

          // 2. Passive batch (names + cleaned stats)
          let passiveFailed = false;
          let renderedPassiveNames = [];
          let renderedPassiveStats = [];
          try {
            renderedPassiveNames = translateNames(passiveNameRequests, lang);
            renderedPassiveStats = translate(passiveStatLines, lang);
          } catch (error) {
            add(`translateLines error [${lang}]`, String(error));
            passiveFailed = true;
          }
          if (!passiveFailed) {
            let missed = 0, counted = 0, supplement = 0;
            const inspectPassiveRow = (row, rendered, hasPriorText, isName) => {
              counted++;
              if (isAuditedContinuation(row.text, rendered.text, hasPriorText, isName)) return hasPriorText;
              const why = rawIdReason(rendered.text);
              if (why) add(`passive line shows ${why} [${lang}]`, `${row.where}: "${rendered.text}"`);
              else if (!isSource) {
                const what = row.kind === 'passive name' ? 'passive name' : 'passive line';
                if (untranslated(rendered.text)) {
                  missed++;
                  add(`${what} untranslated [${lang}]`, `${row.where}: ${rendered.text}`);
                } else if (rendered.origin) {
                  supplement++;
                  add(`${what} is supplement text [${lang}]`, `${row.where}: ${rendered.text} (${rendered.origin})`);
                }
              }
              return !isName && Boolean(rendered.text?.trim()) ? true : hasPriorText;
            };
            passiveNameRows.forEach((row, i) => inspectPassiveRow(row, renderedPassiveNames[i], false, true));
            let hasPriorStat = false;
            passiveStatRows.forEach((row, i) => {
              if (row.separator) { hasPriorStat = false; return; }
              hasPriorStat = inspectPassiveRow(row, renderedPassiveStats[i], hasPriorStat, row.kind === 'passive name');
            });
            if (!isSource) {
              r.counts[`passive_lines_${lang}`] = `${counted - missed}/${counted}`;
              if (supplement) r.counts[`passive_supplement_lines_${lang}`] = `${supplement}/${counted - missed}`;
            }
          }
        }
      }
      return r;
    }

    const groups = positionals.map(codeFiles);
    if (groups.some(paths => !paths.length)) { console.error('each input must contain at least one code.txt'); process.exit(2); }
    const inputs = [...new Set(groups.flat())];
    const results = [];
    for (const path of inputs) {
      const name = basename(path) === 'code.txt' ? basename(dirname(path)) : basename(path);
      const started = Date.now();
      let result;
      try { result = auditBuild(name, readFileSync(path, 'utf8').trim()); }
      catch (error) { result = { name, problems: [{ kind: 'audit exception', detail: String(error?.stack ?? error) }], groups: [] }; }
      result.input = path;
      result.ms = Date.now() - started;
      results.push(result);
      process.stderr.write(`${name}: ${result.problems.length} findings (${result.ms} ms)\n`);
    }

    // ---- report ----
    const tally = new Map();
    for (const r of results) {
      for (const p of r.problems) {
        const t = tally.get(p.kind) ?? { builds: new Set(), total: 0, examples: [] };
        t.builds.add(r.input); t.total++;
        if (t.examples.length < SAMPLES && !t.examples.includes(p.detail)) t.examples.push(p.detail);
        tally.set(p.kind, t);
      }
    }
    const catalogRaw = Object.fromEntries(LANGS.map(lang =>
      [lang, gems.filter(g => isCatalogRawId(skillDisplayName(g.skill_id, lang, byId, undefined, declaredLocales), g.skill_id, lang)).map(g => g.skill_id)]));
    console.log(`# PoBR display audit — ${source.label}, data ${source.version}, ${results.length} builds\n`);
    console.log(`Gem catalog: ${gems.length} skills; names that are raw ids: `
      + LANGS.map(lang => `${lang} ${catalogRaw[lang].length}`).join(', '));
    const sample = [...new Set(Object.values(catalogRaw).flat())].slice(0, SAMPLES);
    if (sample.length) console.log(`  e.g. ${sample.map(id => `${id} → "${skillDisplayName(id, catalogRaw[LANGS[0]].includes(id) ? LANGS[0] : LANGS.at(-1), byId, undefined, declaredLocales)}"`).join(', ')}`);
    for (const section of SECTIONS) {
      const rows = [...tally].filter(([kind]) => sectionOf(kind) === section)
        .sort((a, b) => b[1].builds.size - a[1].builds.size || b[1].total - a[1].total);
      if (!rows.length) continue;
      console.log(`\n## ${section.title}\n`);
      for (const [kind, t] of rows) {
        console.log(`- **${kind}**: ${t.builds.size}/${results.length} builds, ${t.total} times`);
        for (const example of t.examples) console.log(`    - ${example.slice(0, 200)}`);
      }
    }
    console.log('\n## Per build\n');
    for (const r of results) {
      const kinds = {};
      for (const p of r.problems) kinds[p.kind] = (kinds[p.kind] ?? 0) + 1;
      const s = r.summary ?? {};
      console.log(`- ${r.name} (${r.character ?? '?'}): main ${s.main_skill ? skillDisplayName(s.main_skill, 'en-US', byId, undefined, declaredLocales) : '-'}, `
        + `Life ${s.life} ES ${s.es}, DPS ${s.combined_dps?.toFixed?.(0) ?? '-'} (full ${s.full_dps?.toFixed?.(0) ?? '-'}), `
        + `${r.problems.length} findings${Object.keys(kinds).length ? ': ' : ''}`
        + Object.entries(kinds).sort((a, b) => b[1] - a[1]).slice(0, 4).map(([k, n]) => `${k} ×${n}`).join(', '));
    }
    const jsonResults = results.map(r => ({
      ...r,
      problems: r.problems.map(p => ({ ...p, strict: Boolean(sectionOf(p.kind)?.strict) })),
    }));
    const strictFailures = jsonResults.reduce((sum, r) => sum + r.problems.filter(p => p.strict).length, 0);
    if (opt.json) writeFileSync(opt.json, JSON.stringify({
      source: source.label, dataRoot: source.dataRoot, data: source.version,
      missingLanguages, catalogRaw, strictFailures, results: jsonResults,
    }, null, 2));
    if (opt.strict && (strictFailures || missingLanguages.length || Object.values(catalogRaw).some(ids => ids.length))) {
      process.exitCode = 1;
    }
  } finally {
    for (const dir of cleanupDirs) rmSync(dir, { recursive: true, force: true });
  }
}

if (process.argv[1] && realpathSync(resolve(process.argv[1])) === realpathSync(fileURLToPath(import.meta.url))) {
  await runCli();
}
