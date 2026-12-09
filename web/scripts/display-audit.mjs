#!/usr/bin/env node
// What the Web would show for real builds, checked without a browser: the frontend's own engine
// path (WASM exports + scriptFallback.mjs + UI locale tables) run over build codes, reporting
// errors, raw ids in names, untranslated text and unsupported lines.
//
//   node web/scripts/display-audit.mjs [--release <tag> | --package <dir | .tar.gz> | --data-root <dir>]
//        [--refresh] [--langs en-US,zh-CN,zh-TW] [--json FILE] [--samples N] [--no-lines] [--strict]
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
import { existsSync, mkdirSync, readFileSync, readdirSync, realpathSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';
import { gunzipSync } from 'node:zlib';
import { snapshotFiles } from './sync-data.mjs';
import { applyLocalizedTexts, chineseScript, encodeNameRequests } from '../src/lib/scriptFallback.mjs';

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
const SYNTHETIC_SKILL_LABELS = {
  ThornsPlayer: 'skill.synthetic.ThornsPlayer',
  EnemyExplode: 'skill.synthetic.EnemyExplode',
};
const escapeRegExp = text => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
function formatMessage(template, values) {
  return template.replace(/\{(\w+)\}/g, (match, key) => (Object.hasOwn(values, key) ? String(values[key]) : match));
}
function uiText(lang, key, values) {
  const table = LOCALE_TABLES[lang] ?? LOCALE_TABLES[SOURCE_LANG];
  const template = table?.ui?.[key] ?? LOCALE_TABLES[SOURCE_LANG]?.ui?.[key];
  if (template === undefined) return key;
  return values ? formatMessage(template, values) : template;
}
function isContinuation(source, translated) {
  return translated === '' && source.trim() !== '';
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

// ---- engine and data ----
function extract(archive) {
  const out = join(repoRoot, '.cache/display-audit', basename(archive).replace(/\.tar\.gz$/, ''));
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  execFileSync('tar', ['-xzf', archive, '-C', out, '--strip-components=1']);
  return out;
}
function releasePackage(tag, refresh = false) {
  const dir = join(repoRoot, '.cache/display-audit', tag);
  const archive = !refresh && existsSync(dir) && readdirSync(dir).find(name => name.endsWith('-web.tar.gz'));
  if (!archive) {
    rmSync(dir, { recursive: true, force: true });
    mkdirSync(dir, { recursive: true });
    execFileSync('gh', ['release', 'download', tag, '--repo', 'ackness/pobr', '--pattern', 'pobr-wasm-*-web.tar.gz',
      '--dir', dir, '--clobber'], { stdio: 'inherit' });
  }
  return extract(join(dir, readdirSync(dir).find(name => name.endsWith('-web.tar.gz'))));
}
function loadEngineSource(opt) {
  const pkg = opt.release ? releasePackage(opt.release, opt.refresh)
    : opt.package ? (opt.package.endsWith('.tar.gz') ? extract(resolve(opt.package)) : resolve(opt.package)) : null;
  if (pkg) {
    const data = JSON.parse(gunzipSync(readFileSync(join(pkg, 'pobr-data.json.gz'))).toString('utf8'));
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
    const map = locale && names.locales?.[locale]?.[group];
    if (map && Object.hasOwn(map, english)) return map[english] ?? english;
  }
  const legacy = groups.map(group => names[group]?.[english]).find(Boolean);
  return localizedName(lang, english, legacy, undefined, declaredLocales);
}
function prettySkillId(id) {
  return id.replace(/Player(Two)?$/, '').replace(/^Support/, '').replace(/([a-z0-9])([A-Z])/g, '$1 $2');
}
function normalizeGemName(name) {
  return name.replace(/\s*([IVX]+)$/, (match, tier, offset) => (offset > 0 ? ` ${tier}` : match));
}
export function markUntranslated(name, original, lang) {
  return lang !== SOURCE_LANG && name === original && /[A-Za-z]/.test(original)
    ? uiText(lang, 'skills.untranslated', { name }) : name;
}
export function gemDisplayName(entry, lang, declaredLocales = new Map()) {
  const name = localizedName(lang, entry.name, entry.name_zh_cn, entry.name_zh_tw, declaredLocales);
  const cleaned = normalizeGemName(name.replace(/[:：]\s*\{0\}$/, '').trim());
  return markUntranslated(cleaned, normalizeGemName(entry.name.replace(/[:：]\s*\{0\}$/, '').trim()), lang);
}
export function skillDisplayName(id, lang, byId, originalName, declaredLocales = new Map()) {
  const primary = byId.get(id);
  if (primary) return gemDisplayName(primary, lang, declaredLocales);
  if (lang !== SOURCE_LANG) {
    for (const gem of byId.values()) {
      const index = gem.additional_skill_ids?.indexOf(id) ?? -1;
      if (index < 0) continue;
      const kind = uiText(lang, id.startsWith('Triggered') ? 'skills.triggeredEffect' : 'skills.additionalEffect');
      const detail = gem.additional_skill_ids.length > 1 ? `${kind} ${index + 1}` : kind;
      return uiText(lang, 'format.parenthetical', { label: gemDisplayName(gem, lang, declaredLocales), detail });
    }
  }
  if (Object.hasOwn(SYNTHETIC_SKILL_LABELS, id)) return uiText(lang, SYNTHETIC_SKILL_LABELS[id]);
  const fallback = normalizeGemName(originalName || prettySkillId(id));
  return byId.size ? markUntranslated(fallback, fallback, lang) : fallback;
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
      samples: { type: 'string', default: '5' },
      strict: { type: 'boolean', default: false },
      refresh: { type: 'boolean', default: false },
    },
  });
  const sourceModes = Number(Boolean(opt.package)) + Number(Boolean(opt.release)) + Number(Boolean(opt['data-root']));
  if (!positionals.length || sourceModes > 1) {
    console.error('usage: display-audit.mjs [--release <tag> | --package <dir|.tar.gz> | --data-root <dir>] [--json FILE] [--strict] <set dir | build dir | code.txt ...>');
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

  const source = loadEngineSource(opt);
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
  const tree = new Map(JSON.parse(engine.passiveTreeJson('')).map(node => [node.skill, node]));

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
  function translateEntries(entries, lang) {
    const named = entries.filter(entry => entry.name).map(entry => entry.name);
    const names = translateNames(named, lang);
    const texts = translate(entries.filter(entry => !entry.name).map(entry => entry.text), lang);
    let n = 0, t = 0;
    return entries.map(entry => (entry.name ? names[n++] : texts[t++]));
  }

  function auditBuild(name, code) {
    const r = { name, problems: [], groups: [], counts: {} };
    const add = (kind, detail) => r.problems.push({ kind, detail });

    const decoded = call('decodeBuildJson', code);
    if (decoded.error) { add('decode error', decoded.error); return r; }
    const build = decoded.value;
    r.character = `${build.character?.class_name}/${build.character?.ascendancy_name} L${build.character?.level}`;
    for (const [kind, english] of [['classes', build.character?.class_name], ['ascendancies', build.character?.ascendancy_name]]) {
      if (!english) continue;
      for (const lang of LANGS.filter(l => l !== 'en-US')) {
        const shown = classDisplayName(classNames, english, lang, kind, declaredLocales);
        if (untranslated(shown)) add(`${kind === 'classes' ? 'class' : 'ascendancy'} name untranslated [${lang}]`, `${english} → "${shown}"`);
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
        if (!byId.has(gem.skill_id)) {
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
    if (!out.main_skill) add('main skill unresolved', `main_socket_group=${build.main_socket_group}`);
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
    for (const stat of stats) {
      if (typeof stat.value === 'number' && !Number.isFinite(stat.value)) add('non-finite stat', `${stat.id}=${stat.value}`);
    }
    if (!(life > 0) && !(es > 0)) add('Life and ES <= 0', `Life=${life} ES=${es}`);
    for (const minion of out.minions ?? []) {
      const why = rawIdReason(minion.name, minion.minion_id);
      if (why) add(`minion name is ${why}`, `${minion.minion_id} → "${minion.name}"`);
      if (!(minion.life > 0)) add('minion Life <= 0', `${minion.name} life=${minion.life}`);
      // Calcs shows the MonsterVarieties.Name record of the minion's variety, else minion.name.
      const shown = LANGS.filter(lang => lang !== 'en-US').map(lang => [
        lang,
        translateNames([{ kind: 'monster', id: minion.monster_variety_id, name: minion.name ?? '' }], lang)[0],
      ]);
      if (shown.some(([, name]) => untranslated(name.text))) {
        add('minion name shown in English', `${minion.minion_id} → "${minion.name}"`);
      }
      for (const [lang, name] of shown) {
        if (name.origin && !untranslated(name.text)) add(`minion name is supplement text [${lang}]`, `${minion.minion_id} → "${name.text}" (${name.origin})`);
      }
    }
    for (const skill of out.full_dps?.skills ?? []) {
      if (skill.error) add('full DPS skill error', `${skill.skill_id}: ${skill.error}`);
    }
    r.counts.unsupported = out.unsupported_modifiers?.length ?? 0;
    for (const line of out.unsupported_modifiers ?? []) add('unsupported modifier', line);
    for (const issue of out.item_errors ?? []) add('item error', JSON.stringify(issue));
    for (const item of build.items?.equipped ?? []) if (!item.text?.trim()) add('missing item (empty text)', item.slot);

    // Other exports the UI calls with the same request.
    const usage = call('lineUsageJson', JSON.stringify(request));
    if (usage.error) add('lineUsage error', usage.error);
    else {
      for (const u of usage.value.usage?.unparsed ?? []) add('unparsed line', u.text);
      for (const g of usage.value.usage?.gem_stats ?? []) add(`gem stat ${g.status}`, `${g.owner}: ${g.stat}${g.reason ? ` (${g.reason})` : ''}`);
    }
    const metrics = call('skillMetricsJson', JSON.stringify(request));
    if (metrics.error) add('skillMetrics error', metrics.error);

    // Item and passive lines through WASM localizeLinesDetailedJson / localizeNamesDetailedJson,
    // batched as the Web sends them: one item's lines together (a line the display does not
    // translate, or translates locally, is sent blank and separates its neighbours), one node's
    // lines together. Adjacent lines of one multi-line description translate as one, never across
    // items or nodes.
    if (!opt['no-lines']) {
      const itemGroups = [];
      for (const item of [...(build.items?.equipped ?? []), ...(build.items?.flasks ?? []), ...(build.items?.limbs ?? []),
        ...(build.items?.socket_jewels ?? []), ...(build.items?.equipment_jewels ?? [])]) {
        const classified = call('classifyItemLinesJson', item.text);
        if (classified.error) { add('classifyItemLines error', `${item.slot ?? item.socket_node}: ${classified.error}`); continue; }
        itemGroups.push(classified.value.map(line =>
          ['implicit', 'explicit', 'enchant', 'rune', 'name', 'base'].includes(line.kind) && line.text.trim()
            ? { where: item.slot ?? `socket ${item.socket_node}`, kind: line.kind, text: line.text,
              ...(line.kind === 'base' ? { name: { kind: 'base', name: line.text } } : {}) }
            : { separator: true, text: '' }));
      }
      const nodeGroups = [];
      for (const id of build.tree?.allocated_nodes ?? []) {
        const node = tree.get(id);
        if (!node) { add('allocated node not in tree', String(id)); continue; }
        const where = `node ${id} ${node.id} ${node.name ?? ''}`;
        nodeGroups.push([node.name ? { where, kind: 'passive name', text: node.name, name: { kind: 'passive', id: node.id, name: node.name } }
          : { where, kind: 'passive name', text: node.id },
        ...(node.stats ?? []).map(text => ({ where, kind: 'passive',
          text: text.replace(/\[([^\]|]*)\|([^\]]*)\]/g, '$2').replace(/\[([^\]]*)\]/g, '$1') }))]);
      }
      for (const lang of LANGS.filter(l => l !== 'en-US')) {
        for (const [kind, groups] of [['item', itemGroups], ['passive', nodeGroups]]) {
          let rendered;
          try { rendered = groups.flatMap(group => translateEntries(group, lang)); } catch (error) { add(`translateLines error [${lang}]`, String(error)); continue; }
          const lines = groups.flat();
          let missed = 0, counted = 0, supplement = 0;
          rendered.forEach(({ text, origin }, i) => {
            if (lines[i].separator) return;
            counted++;
            // A line a multi-line description translated into the line above shows no row.
            if (isContinuation(lines[i].text, text)) return;
            const why = rawIdReason(text);
            if (why && why !== 'empty') add(`${kind} line shows ${why} [${lang}]`, `${lines[i].where}: "${text}"`);
            else {
              const what = kind === 'item' ? `item ${lines[i].kind} line` : lines[i].kind === 'passive name' ? 'passive name' : 'passive line';
              if (untranslated(text)) {
                missed++;
                add(`${what} untranslated [${lang}]`, `${lines[i].where}: ${text}`);
              } else if (origin) {
                // Translated, but by the translation repository rather than the official client.
                supplement++;
                add(`${what} is supplement text [${lang}]`, `${lines[i].where}: ${text} (${origin})`);
              }
            }
          });
          // `translated/counted`; the supplement share of the translated lines only when there is one.
          r.counts[`${kind}_lines_${lang}`] = `${counted - missed}/${counted}`;
          if (supplement) r.counts[`${kind}_supplement_lines_${lang}`] = `${supplement}/${counted - missed}`;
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
      t.builds.add(r.name); t.total++;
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
  let strictFailures = 0;
  for (const section of SECTIONS) {
    const rows = [...tally].filter(([kind]) => sectionOf(kind) === section)
      .sort((a, b) => b[1].builds.size - a[1].builds.size || b[1].total - a[1].total);
    if (!rows.length) continue;
    if (section.strict) strictFailures += rows.length;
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
  if (opt.json) writeFileSync(opt.json, JSON.stringify({
    source: source.label, dataRoot: source.dataRoot, data: source.version,
    missingLanguages, catalogRaw, results,
  }, null, 2));
  if (opt.strict && (strictFailures || missingLanguages.length || Object.values(catalogRaw).some(ids => ids.length))) process.exit(1);
}

if (process.argv[1] && realpathSync(resolve(process.argv[1])) === realpathSync(fileURLToPath(import.meta.url))) {
  await runCli();
}
