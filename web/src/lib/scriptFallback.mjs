import { Converter as traditionalConverter } from 'opencc-js/cn2t';
import { Converter as simplifiedConverter } from 'opencc-js/t2cn';

// Script conversion is a display fallback, not an official game translation.
// Callers must prefer the requested locale's game data before using this.
let traditional;
let simplified;

const escapeRegExp = text => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** Writes `text` in `lang`'s script where a converter exists; other languages keep it as is. */
export function chineseScript(text, lang) {
  if (lang === 'zh-TW') return (traditional ??= traditionalConverter({ from: 'cn', to: 'tw' }))(text);
  if (lang === 'zh-CN') return (simplified ??= simplifiedConverter({ from: 'tw', to: 'cn' }))(text);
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
