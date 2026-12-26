import { useEffect, useMemo, useState } from "react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { useArtManifest, resolveItemSprite } from "../../lib/artAtlas";
import { createEntryId } from "../../engine/workspaceStore";
import { Button } from "../../components/ui/Button";
import { useBuild } from "../../engine/BuildProvider";
import { equippedItems } from "../../engine/buildExchange";
import {
  decodeEquipment,
  evaluateEquipment,
  findItemBase,
  type Impact,
} from "../../engine/equipment";
import { PAPER_SLOT_MAP, engineSlotForBase, type PaperSlotId } from "../../engine/presets";
import type { Candidate } from "../../engine/trade";
import type { ParsedItemMeta } from "../../engine/pobXmlMeta";
import { useI18n } from "../../i18n";
import { ImpactSummary } from "./EquipmentImpact";
import { Poe2ItemFrame } from "./Poe2ItemFrame";

function Requirements({ current, next }: { current?: ParsedItemMeta; next: ParsedItemMeta }) {
  const { t } = useI18n();
  const fields = ["str", "dex", "int"] as const;
  const change = fields.filter(
    (k) => next.requirements?.[k] !== undefined || current?.requirements?.[k] !== undefined,
  );
  if (!change.length && !next.levelReq && !current?.levelReq) return null;
  return (
    <div className="flex flex-wrap gap-x-3 text-muted text-[11px] tabular-nums">
      {t("trade.requirements")}
      {(next.levelReq || current?.levelReq) && (
        <span>
          {t("items.levelReq")} {current?.levelReq ?? "—"} → {next.levelReq ?? "—"}
        </span>
      )}
      {change.map((k) => (
        <span key={k}>
          {t(`attr.${k}Short`)} {current?.requirements?.[k] ?? "—"} →{" "}
          {next.requirements?.[k] ?? "—"}
        </span>
      ))}
    </div>
  );
}

export function Candidates({
  slot,
  entries,
  jewels = false,
  target,
  onEquip,
}: {
  slot: PaperSlotId;
  entries: Candidate[];
  jewels?: boolean;
  target?: number;
  onEquip: () => void;
}) {
  const engine = useBuild();
  const manifest = useArtManifest();
  const {
    build,
    catalog,
    localeNames,
    slotItemIds,
    vaultItems,
    translateName,
    localizeBase,
    upsertVaultItem,
    applyDecodedSlotItem,
    evalBatch,
    evalSpec,
    decodeItemText,
  } = engine;
  const { t } = useI18n();
  const [error, setError] = useState(false);
  const [results, setResults] =
    useState<Array<{ impact: Impact; decoded: Awaited<ReturnType<typeof decodeEquipment>> }>>();
  const compatible = useMemo(
    () =>
      entries.flatMap(({ item, price }) => {
        const base = findItemBase(item, catalog, localeNames);
        if (
          !base ||
          (jewels
            ? base.slot_group !== "jewel"
            : !PAPER_SLOT_MAP.get(slot)!.allowedGroups.includes(base.slot_group))
        )
          return [];
        return [{ item, price, base }];
      }),
    [entries, slot, catalog, localeNames, jewels],
  );
  useEffect(() => {
    setResults(undefined);
    setError(false);
    if (jewels || !compatible.length) return;
    const controller = new AbortController();
    const { signal } = controller;
    async function compare() {
      const decoded = await Promise.all(
        compatible.map(({ item, base }) =>
          decodeEquipment(engine, slot, item, base.id, "zh-CN"),
        ),
      );
      signal.throwIfAborted();
      const impacts = await evaluateEquipment(
        engine,
        decoded.map((item) => ({ slot, item })),
        signal,
      );
      if (!signal.aborted)
        setResults(impacts.map((impact, i) => ({ impact, decoded: decoded[i] })));
    }
    void compare().catch(() => {
      if (!signal.aborted) setError(true);
    });
    return () => controller.abort();
  }, [compatible, build, slot, evalBatch, evalSpec, decodeItemText, jewels]);
  const current = vaultItems.find((v) => v.id === slotItemIds[slot]);
  const bindings = equippedItems(engine);
  return (
    <div className="flex flex-col gap-3 text-xs">
      {entries.length > compatible.length && (
        <p className="text-warning">
          {t("trade.skipped", { count: entries.length - compatible.length })}
        </p>
      )}
      {error ? (
        <p role="alert">{t("results.errorTitle")}</p>
      ) : !jewels && compatible.length > 0 && !results ? (
        <p role="status">{t("overview.loadingSample")}</p>
      ) : null}
      {compatible.map(({ item, price, base }, i) => {
        const result = results?.[i]?.decoded.rawText === item.rawText ? results[i] : undefined;
        const sprite = resolveItemSprite(manifest, base.id, item.title, item.baseName);
        const currency = price?.currency;
        const priceLabel =
          currency === "exalted" || currency === "divine" || currency === "chaos"
            ? t(`trade.${currency}`)
            : currency;
        const stored = vaultItems.find((v) => v.rawText === item.rawText);
        const equipped = stored && bindings.some(({ id }) => id === stored.id);
        return (
          <article
            key={item.id}
            className="rounded-app-sm border border-border bg-bg/50 p-3 space-y-2.5"
          >
            <details open={compatible.length === 1}>
              <summary className="cursor-pointer text-fg font-semibold hover:text-primary">
                <span className="inline-flex max-w-[90%] items-center gap-2 align-middle">
                  <ArtSprite
                    manifest={manifest}
                    frame={sprite}
                    size={36}
                    className="shrink-0"
                  />
                  <span className="min-w-0 break-words">
                    <span
                      className={item.rarity === "UNIQUE" ? "text-[var(--rarity-unique)]" : ""}
                    >
                      {translateName(item.title)}
                    </span>
                    {item.title !== item.baseName && (
                      <span className="mt-1 block text-muted font-normal">
                        {localizeBase(base.id)}
                      </span>
                    )}
                  </span>
                  {price && (
                    <span className="text-primary">
                      {price.amount} {priceLabel}
                    </span>
                  )}
                </span>
              </summary>
              <div className="mt-2">
                <Poe2ItemFrame
                  compact
                  item={item}
                  baseId={base.id}
                  localizedBaseName={localizeBase(base.id)}
                  engineSlot={
                    jewels ? "jewel" : engineSlotForBase(slot, base.id, catalog?.baseById)
                  }
                />
              </div>
            </details>
            {result && (
              <ImpactSummary
                impact={result.impact}
                omitted={result.decoded.omitted}
                target={target}
              />
            )}
            {!jewels && <Requirements current={current} next={item} />}
            <div className="flex flex-wrap gap-2">
              <Button
                size="sm"
                variant="outline"
                disabled={!!stored}
                onClick={() => upsertVaultItem({ ...item, id: createEntryId("itm") })}
              >
                {t(stored ? "items.stored" : "items.store")}
              </Button>
              {!jewels && (
                <Button
                  size="sm"
                  variant="primary"
                  disabled={!result || equipped}
                  onClick={() => {
                    if (!result) return;
                    const { slots, locale, rawText, omitted } = result.decoded;
                    applyDecodedSlotItem(
                      slot,
                      base.id,
                      rawText,
                      slots,
                      locale,
                      stored?.id,
                      omitted,
                    );
                    onEquip();
                  }}
                >
                  {t("items.pasteApply", { slot: t(PAPER_SLOT_MAP.get(slot)!.labelKey) })}
                </Button>
              )}
            </div>
          </article>
        );
      })}
    </div>
  );
}
