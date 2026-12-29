import { cleanPoeMarkup, NUM_OR_RANGE_RE, RADIUS_GRANT_PREFIX } from "./format";
import { BONDED_PREFIX } from "./pobXmlMeta";

interface Keyword {
  term: string;
  definition: string;
}

interface Affinity {
  labels: string[];
  tag: string;
  bonuses: string[];
}

export interface ItemHelpSource {
  keywords?: Record<string, Keyword>;
  affinity_bonuses?: Affinity[];
  csd?: { branches: { template: string }[] }[];
}

export interface ItemTerm extends Keyword {
  start: number;
  end: number;
  affinity?: Affinity;
}

const normalize = (text: string) => text.replace(/\s+/g, "").toLowerCase();
const skeleton = (text: string) => normalize(text.replace(NUM_OR_RANGE_RE, "#"));
const displayTokens = new RegExp(`${NUM_OR_RANGE_RE.source}|\\S`, "g");

// Offsets count non-space characters, with each roll or range occupying one position.
// The same word can occur twice with only the second instance marked by the client.
function markedLine(text: string) {
  const links = [];
  let cursor = 0, key = "";
  for (const match of text.matchAll(/\[([^\]|]+)(?:\|([^\]]+))?\]/g)) {
    const [full, id, alias] = match;
    key += skeleton(text.slice(cursor, match.index));
    const start = key.length;
    key += skeleton(alias ?? id);
    links.push({ id: id.toLowerCase(), start, end: key.length });
    cursor = match.index + full.length;
  }
  return { key: key + skeleton(text.slice(cursor)), links };
}

export function indexItemHelp({ keywords, affinity_bonuses, csd }: ItemHelpSource) {
  if (!keywords) return;
  const affinities = new Map<string, Affinity>();
  for (const choice of affinity_bonuses ?? []) {
    for (const label of choice.labels) affinities.set(normalize(label), choice);
  }
  // Imported text usually loses link IDs. Recover them only from an unambiguous client line.
  const templates = new Map<string, ReturnType<typeof markedLine>["links"]>();
  for (const row of csd ?? []) {
    for (const { template } of row.branches) {
      if (!template.includes("[")) continue;
      const { key, links } = markedLine(template.replace(/[+-]?\{\d*(?::[^}]+)?\}/g, "#"));
      const prior = templates.get(key);
      // Some descriptions mark "Evasion", others mark "Evasion Rating" for the same ID.
      // Keep the full label only when the target and position agree across contexts.
      templates.set(key, !prior ? links : prior.flatMap((link) => {
        const other = links.find((l) => l.id === link.id && l.start === link.start);
        return other ? [other.end > link.end ? other : link] : [];
      }));
    }
  }
  // A few localized links vary only in ID casing (e.g. shade and UnLucky).
  const links = new Map(Object.entries(keywords).map(([id, entry]) => [id.toLowerCase(), entry]));
  return { keywords: links, affinities, templates };
}

export type ItemHelp = NonNullable<ReturnType<typeof indexItemHelp>>;

export function itemTerms(label: string, raw: string, sources: readonly ItemHelp[]): ItemTerm[] {
  if (!sources.length) return [];
  const normalized = normalize(label);
  for (const source of sources) {
    const affinity = source.affinities.get(normalized);
    const rule = source.keywords.get("affinitymodifier");
    if (affinity && rule) {
      const term = label.replace(/^(?:Grants\s+|获得\s*|獲得\s*)/i, "");
      return [{ term, start: label.length - term.length, end: label.length, definition: rule.definition, affinity }];
    }
  }

  const lookup = (key: string) => sources.find((s) => s.templates.has(key))?.templates.get(key);
  const key = skeleton(label);
  const explicit = raw.includes("[") && cleanPoeMarkup(raw) === label ? markedLine(raw) : null;
  const full = explicit?.key === key ? explicit.links : lookup(key);
  // Radius and Bonded lines can wrap a second, independently marked item description.
  const prefix = !full && (RADIUS_GRANT_PREFIX.exec(label) ?? BONDED_PREFIX.exec(label));
  const offset = prefix ? prefix[0].length : 0;
  const links = offset ? lookup(skeleton(label.slice(offset))) : full;
  if (!links?.length) return [];

  const terms: ItemTerm[] = [];
  const tokens = [...label.slice(offset).matchAll(displayTokens)];
  for (const { id, start, end } of links) {
    const first = tokens[start], last = tokens[end - 1];
    if (!first || !last || start >= end) continue;
    const keyword = sources.find((s) => s.keywords.has(id))?.keywords.get(id);
    if (keyword) terms.push({ ...keyword, start: offset + first.index, end: offset + last.index + last[0].length });
  }
  return terms;
}
