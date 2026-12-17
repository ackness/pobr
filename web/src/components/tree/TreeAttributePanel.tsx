import { useMemo } from 'react';
import type { AttributeChoice } from '../../api/types';
import type { BuildSession } from '../../hooks/useBuildSession';
import { colon } from '../../app/text';
import { bindT, type Lang } from '../../lib/i18n';
import { isAttributeNode as isAttrNode } from '../../lib/treeGeometry';
import { distributeAttributeChoices } from './treePresentation';
import { AppInput } from '../shared/controls';
import type { PassiveNode } from '../../api/types';

/** Batch redistribution of allocated travel attribute nodes, plus the quest attribute toggles. */
export function TreeAttributePanel({ session, lang, allocatedAttrNodes }: {
  session: BuildSession;
  lang: Lang;
  allocatedAttrNodes: number[];
}) {
  const tt = bindT(lang);
  const attrCounts = useMemo(() => {
    const counts = { str: 0, dex: 0, int: 0 };
    for (const skill of allocatedAttrNodes) {
      const choice = session.attributeChoices[String(skill)];
      if (choice) counts[choice] += 1;
    }
    return counts;
  }, [allocatedAttrNodes, session.attributeChoices]);

  const distributeAttributes = (str: number, dex: number, int: number) => {
    session.setAttributeChoices(distributeAttributeChoices(allocatedAttrNodes, session.attributeChoices, { str, dex, int }));
  };

  return (
    <div className="attr-distribute" role="group" aria-label={tt('tree.attrDistribute')}>
      <h3 className="tree-attributes-heading">{tt('tree.attributesHeading')}</h3>
      {allocatedAttrNodes.length > 0 && (
        <>
          <span className="attr-distribute-title">
            {tt('tree.attrSummary').replace('{count}', String(allocatedAttrNodes.length))}
          </span>
          {(['str', 'dex', 'int'] as AttributeChoice[]).map((key) => (
            <label key={key} className={`attr-count attr-${key}`}>
              {tt(`tree.attr.${key}` as Parameters<typeof tt>[0])}
              <AppInput
                type="number"
                min={0}
                max={allocatedAttrNodes.length}
                value={attrCounts[key]}
                disabled={session.busy}
                onChange={(e) => {
                  const value = Math.max(0, Math.min(allocatedAttrNodes.length, Number(e.target.value) || 0));
                  const next = { ...attrCounts, [key]: value };
                  // Trim the other two attributes on overflow so total stays <= allocated travel nodes.
                  const order: AttributeChoice[] = ['str', 'dex', 'int'];
                  let overflow = next.str + next.dex + next.int - allocatedAttrNodes.length;
                  for (const other of order.filter((o) => o !== key)) {
                    if (overflow <= 0) break;
                    const cut = Math.min(next[other], overflow);
                    next[other] -= cut;
                    overflow -= cut;
                  }
                  distributeAttributes(next.str, next.dex, next.int);
                }}
              />
            </label>
          ))}
          <span className="attr-distribute-rest">
            {tt('tree.attrUnassigned')}{colon(lang)}{allocatedAttrNodes.length - attrCounts.str - attrCounts.dex - attrCounts.int}
          </span>
          <details className="tree-shortcuts"><summary className="disclosure">{tt('tree.keyboardShortcuts')}</summary><p className="tree-hint">{tt('tree.attrHotkeys')}</p></details>
        </>
      )}
      <span className="attr-quest" role="group" aria-label={tt('tree.questAttr')}>
        <span>{tt('tree.questAttr')}</span>
        <span className="attr-quest-options">
          {(
            [
              ['str', "questAct 4Halls Of The DeadNgamahu's Test", '+5 to Strength'],
              ['dex', "questAct 4Halls Of The DeadTawhoa's Test", '+5 to Dexterity'],
              ['int', "questAct 4Halls Of The DeadTasalio's Test", '+5 to Intelligence'],
            ] as const
          ).map(([key, cfgVar, value]) => {
            const active = session.calcParams.config_inputs[cfgVar] === value;
            return (
              <label key={key} className={`attr-count attr-${key}`}>
                <AppInput
                  type="checkbox"
                  checked={active}
                  disabled={session.busy}
                  onChange={(e) =>
                    session.setConfigInput(cfgVar, e.target.checked ? value : null)
                  }
                />
                {tt(`tree.attr.${key}` as Parameters<typeof tt>[0])}
              </label>
            );
          })}
          {!(session.dataVersion && Number.parseInt(session.dataVersion, 10) >= 1) && (
            <label className="attr-count">
              <AppInput
                type="checkbox"
                checked={
                  session.calcParams.config_inputs['questInterlude 2QimahSeven Pillars'] ===
                  '+5 to all Attributes'
                }
                disabled={session.busy}
                onChange={(e) =>
                  session.setConfigInput(
                    'questInterlude 2QimahSeven Pillars',
                    e.target.checked ? '+5 to all Attributes' : null,
                  )
                }
              />
              {tt('tree.questAllAttr')}
            </label>
          )}
        </span>
      </span>
    </div>
  );
}

/** Allocated travel attribute nodes (ascending ID order for deterministic bulk redistribution). */
export function allocatedAttributeNodes(allocatedNodes: readonly number[], byId: ReadonlyMap<number, PassiveNode>): number[] {
  return allocatedNodes
    .filter((skill) => {
      const node = byId.get(skill);
      return node ? isAttrNode(node) : false;
    })
    .sort((a, b) => a - b);
}
