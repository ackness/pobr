import { useMemo } from 'react';
import { useItemDisplayNames, itemLines, useLocalizedLines, useLocalizedNames } from '../../hooks/useLocalizedLines';
import { useSkillCatalog } from '../../hooks/useSkillName';
import type { SlotItemInput } from '../../api/types';
import { bindT, slotLabel, type Lang } from '../../lib/i18n';
import { unsupportedLine } from '../../lib/diagnosticText';
import { isContinuation } from '../../lib/continuedLines';
import { skillDisplayName } from '../../lib/skillNames';
import { ModifierText } from '../calcs/ModifierText';
import { passiveNameRequest, usePassiveNodesBySkill } from '../tree/passiveNodeNames';

/** Keep each source's adjacent lines together for whole-description translation. */
export function unincludedGroups(
  lines: readonly string[],
  lang: Lang,
  items: readonly SlotItemInput[] = [],
  skillName?: (id: string) => string,
) {
  const groups = new Map<string, { identity: string; source: string | null; node: number | null; item?: SlotItemInput; lines: string[] }>();
  for (const raw of lines) {
    const parsed = unsupportedLine(raw, lang, skillName);
    const match = /^Tree:(\d+): /.exec(raw);
    const matches = parsed.source ? [] : items.filter(item => itemLines(item.text).some(line => line === parsed.text));
    const item = matches.length === 1 ? matches[0] : undefined;
    const key = match ? `node.${match[1]}` : item ? `item.${item.slot}` : parsed.source ?? '';
    const group = groups.get(key) ?? { identity: key, source: parsed.source, node: match ? Number(match[1]) : null, item, lines: [] };
    group.lines.push(parsed.text); groups.set(key, group);
  }
  return [...groups.values()].map(group => ({ ...group, lines: joinWrappedModifiers(group.lines) }));
}

function UnincludedGroup({ group, lang }: { group: ReturnType<typeof unincludedGroups>[number]; lang: Lang }) {
  const tt = bindT(lang);
  const translated = useLocalizedLines(group.lines, lang);
  const nodes = usePassiveNodesBySkill(group.node !== null);
  const node = group.node === null ? undefined : nodes.get(String(group.node));
  const nameRequests = useMemo(() => node ? passiveNameRequest(node) : [], [node]);
  const names = useLocalizedNames(nameRequests, lang);
  const nodeName = node && !node.name ? '' : names[0];
  const itemTexts = useMemo(() => [group.item?.text], [group.item?.text]);
  const itemNames = useItemDisplayNames(itemTexts, lang);
  const source = group.item ? `${itemNames[0]} · ${slotLabel(lang, group.item.slot)}` : group.node === null ? group.source ?? tt('calcs.sourceUnavailable') : nodeName ?? tt('calcs.passiveNameUnavailable');
  return <li>{source && <h5>{source}{lang !== 'en-US' && /[A-Za-z]{3}/.test(source) && <small className="modifier-fallback">{tt('calcs.untranslated')}</small>}</h5>}<ul className="unincluded-lines">{group.lines.map((line, index) => isContinuation(line, translated[index]) ? null : <li key={index}>
    <ModifierText raw={line} translated={translated[index]} lang={lang} rawDetails={false} />
  </li>)}</ul></li>;
}

function UnincludedModifiersInner({
  lines,
  lang,
  items,
  skillName,
}: {
  lines: readonly string[];
  lang: Lang;
  items?: readonly SlotItemInput[];
  skillName?: (id: string) => string;
}) {
  const groups = useMemo(() => unincludedGroups(lines, lang, items, skillName), [lines, lang, items, skillName]);
  return <div className="unincluded-modifiers"><p>{bindT(lang)('calcs.unincludedReason')}</p><ul className="unincluded-sources">{groups.map(group => <UnincludedGroup key={group.identity} group={group} lang={lang} />)}</ul>
    {lines.length > 0 && <details className="unincluded-raw"><summary className="disclosure">{bindT(lang)('calcs.originalModifiers')}</summary><pre>{lines.join('\n')}</pre></details>}
  </div>;
}

function UnincludedModifiersWithSkills({ lines, lang, items }: { lines: readonly string[]; lang: Lang; items?: readonly SlotItemInput[] }) {
  const catalog = useSkillCatalog();
  const skillName = useMemo(() => (id: string) => skillDisplayName(id, lang, catalog), [lang, catalog]);
  return <UnincludedModifiersInner lines={lines} lang={lang} items={items} skillName={skillName} />;
}

export function UnincludedModifiers({ lines, lang, items }: { lines: readonly string[]; lang: Lang; items?: readonly SlotItemInput[] }) {
  if (lines.some(line => line.startsWith('Squire:'))) {
    return <UnincludedModifiersWithSkills lines={lines} lang={lang} items={items} />;
  }
  return <UnincludedModifiersInner lines={lines} lang={lang} items={items} />;
}

/** This complete wrapped game description is known to arrive as two diagnostic rows. */
export function joinWrappedModifiers(lines: readonly string[]): string[] {
  const result: string[] = [];
  for (const line of lines) {
    const previous = result.at(-1);
    const whole = previous && /^((?:Bonded: )?\d+(?:\.\d+)?% chance when collecting an Elemental Infusion to gain an)\n(?:Bonded: )?(additional Elemental Infusion of the same type)$/.exec(`${previous}\n${line}`);
    if (whole) result[result.length - 1] = `${whole[1]}\n${whole[2]}`;
    else result.push(line);
  }
  return result;
}
