// Script conversion is a display fallback, not an official game translation.
// Callers must prefer the requested locale's game data before using this.
let traditional;
let simplified;
let traditionalPromise;
let simplifiedPromise;
let version = 0;
const listeners = new Set();

function notify() {
  version += 1;
  for (const listener of listeners) listener();
}

export function subscribeChineseScript(listener) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export function chineseScriptVersion() {
  return version;
}

/** Lazy-loads the OpenCC converter required for `lang`, caching both module and error recovery. */
export function ensureChineseScript(lang) {
  if (lang === 'zh-TW') {
    if (traditional) return Promise.resolve();
    return (traditionalPromise ??= import('opencc-js/cn2t')
      .then(({ Converter }) => {
        traditional = Converter({ from: 'cn', to: 'tw' });
        notify();
      })
      .catch(error => {
        traditionalPromise = undefined;
        throw error;
      }));
  }
  if (lang === 'zh-CN') {
    if (simplified) return Promise.resolve();
    return (simplifiedPromise ??= import('opencc-js/t2cn')
      .then(({ Converter }) => {
        simplified = Converter({ from: 'tw', to: 'cn' });
        notify();
      })
      .catch(error => {
        simplifiedPromise = undefined;
        throw error;
      }));
  }
  return Promise.resolve();
}

const escapeRegExp = text => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** Class and ascendancy maps already enforce current English and unambiguous identity.
 * A rejected scoped name cannot revive the older dictionary entry for that locale. */
export function scopedClassName(names, english, group, locale) {
  const primary = names.locales?.[locale]?.[group];
  const owned = primary && Object.hasOwn(primary, english);
  if (owned) {
    const text = primary[english]?.trim();
    if (text && text !== english) return text;
    if (locale !== 'zh-CN') return english;
  } else if (locale !== 'zh-CN' || names[group]?.[english]) {
    return undefined;
  }
  const traditional = names.locales?.['zh-TW']?.[group]?.[english]?.trim();
  return traditional ? chineseScript(traditional, 'zh-CN') : owned ? english : undefined;
}

/** Writes `text` in `lang`'s script where a converter exists; triggers lazy loading if not yet ready. */
export function chineseScript(text, lang) {
  if (lang === 'zh-TW') {
    if (traditional) return traditional(text);
    void ensureChineseScript('zh-TW').catch(() => {});
    return text;
  }
  if (lang === 'zh-CN') {
    if (simplified) return simplified(text);
    void ensureChineseScript('zh-CN').catch(() => {});
    return text;
  }
  return text;
}

/**
 * Applies whole-sentence script conversion and proper-name mention restoration
 * to one result returned by WASM `localizeLinesDetailedJson` / `localizeNamesDetailedJson`.
 */
export function applyLocalizedText(item, lang) {
  let text = item.script_convert ? chineseScript(item.text, lang) : item.text;
  const mentions = item.mentions;
  if (mentions && mentions.length > 0) {
    const replacements = new Map();
    for (const mention of mentions) {
      const target = mention.target_script_convert
        ? chineseScript(mention.target, lang)
        : mention.target;
      for (const alias of mention.aliases) {
        const trimmed = alias.trim();
        if (trimmed) replacements.set(chineseScript(trimmed, lang), target);
      }
    }
    if (replacements.size > 0) {
      const pattern = new RegExp(
        [...replacements.keys()].sort((a, b) => b.length - a.length).map(escapeRegExp).join('|'),
        'g',
      );
      text = text.replace(pattern, match => replacements.get(match));
    }
  }
  return { text, origin: item.origin ?? null };
}

/** Batch version of {@link applyLocalizedText}. */
export function applyLocalizedTexts(items, lang) {
  return items.map(item => applyLocalizedText(item, lang));
}

export function needsScriptConversion(items) {
  return items.some(item => item.script_convert || (item.mentions && item.mentions.length > 0));
}

/** Async batch helper that loads OpenCC on demand when any WASM result needs script conversion. */
export async function applyLocalizedTextsAsync(items, lang) {
  if ((lang === 'zh-CN' || lang === 'zh-TW') && needsScriptConversion(items)) {
    try {
      await ensureChineseScript(lang);
    } catch {
      // Keep native and fallback translations if the optional converter fails to load.
      return items.map(({ text, origin }) => ({ text, origin: origin ?? null }));
    }
  }
  return applyLocalizedTexts(items, lang);
}

/**
 * Serializes `GameNameRequest[]` for WASM `localizeNamesDetailedJson`.
 * Preserves an explicit `{ kind: 'itemClass', id: undefined, name }` property as
 * `"id": null` so Rust keeps strict-mode rejection instead of treating it as an
 * omitted legacy field.
 */
export function encodeNameRequests(requests) {
  return JSON.stringify(requests.map(req => (
    req.kind === 'itemClass' && Object.hasOwn(req, 'id') && req.id === undefined
      ? { ...req, id: null }
      : req
  )));
}
