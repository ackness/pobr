import { useMemo } from "react";
import { Button } from "@ui-sdk/react/button";
import { useBuild } from "../../engine/BuildProvider";
import { jewelCoverage, type JewelCircle } from "../../engine/jewelRadius";
import { useI18n } from "../../i18n";

const kinds = ["notable", "normal", "keystone"] as const;

export function JewelCoverage({
  circle, allocated, comparison, onFocus,
}: {
  circle: JewelCircle;
  allocated: ReadonlySet<number>;
  comparison: JewelCircle | null;
  onFocus: (circle: JewelCircle) => void;
}) {
  const { t } = useI18n();
  const { catalog, localizePassive } = useBuild();
  const fixed = circle.center.id !== circle.socketId;
  const rows = useMemo(() => {
    const nodes = catalog?.raw.passives ?? [];
    const others = fixed ? [] : nodes.filter((n) =>
      n.kind === "jewel_socket" && !n.asc && n.id !== circle.socketId && n.out?.length,
    ).sort((a, b) => Number(allocated.has(b.id)) - Number(allocated.has(a.id)))
      .map((center) => ({ ...circle, center }));
    return [circle, ...others].map((area) => ({
      area, counts: jewelCoverage(nodes, allocated, area),
    }));
  }, [circle, fixed, catalog, allocated]);

  return (
    <section className="space-y-2 text-xs">
      <h3 className="font-semibold">{t("tree.coverage")}</h3>
      <p className="text-muted leading-relaxed">{t("tree.coverageHint")}</p>
      <div className="max-h-44 overflow-auto rounded-app-sm border border-border">
        <table className="w-full text-right tabular-nums text-[0.6875rem]">
          <thead className="sticky top-0 bg-surface-raised text-muted">
            <tr>
              <th className="text-left p-1.5">{t("tree.center")}</th>
              {kinds.map((kind) => <th key={kind} className="p-1">{t(`tree.coverage.${kind}`)}</th>)}
            </tr>
          </thead>
          <tbody>
            {rows.map(({ area, counts }) => {
              const id = area.center.id;
              const selected = id === (comparison ?? circle).center.id;
              return (
                <tr key={id} className={selected ? "bg-accent text-accent-fg" : "hover:bg-surface-raised"}>
                  <td className="text-left">
                    <Button className="p-1.5 w-full text-left cursor-pointer hover:underline"
                      aria-pressed={selected} onClick={() => onFocus(area)}>
                      {fixed ? localizePassive(id) : `#${id}`}
                      {area === circle ? " ●" : allocated.has(id) ? " ✓" : ""}
                    </Button>
                  </td>
                  {kinds.map((kind) => (
                    <td key={kind} className="px-1.5">{counts[kind].allocated}/{counts[kind].total}</td>
                  ))}
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </section>
  );
}
