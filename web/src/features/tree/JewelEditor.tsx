import { useLayoutEffect, useMemo, useRef } from "react";
import { Button } from "../../components/ui/Button";
import { Textarea } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { findItemBase, parseJewelText, resolveEquipmentLines } from "../../engine/equipment";
import { detectModLocale, type ParsedItemMeta } from "../../engine/pobXmlMeta";
import { useI18n } from "../../i18n";
import { createEntryId } from "../../engine/workspaceStore";
import { ItemPreview } from "../items/ItemPreview";
import { Poe2ItemFrame } from "../items/Poe2ItemFrame";

export function useSocketedJewels() {
  const { build, vaultItems, jewelSocketItemIds, catalog, localeNames } = useBuild();
  return useMemo(() => {
    const vault = new Map(vaultItems.map((item) => [item.id, item]));
    const filled = new Map<number, ParsedItemMeta | null>();
    for (const [node, id] of Object.entries(jewelSocketItemIds)) {
      const item = vault.get(id);
      if (Number(node) > 0 && item) filled.set(Number(node), item);
    }
    // Even packets without display text protect a socket from refunds.
    for (const [id, packets] of build.socketed_jewels ?? []) {
      if (!packets.length || filled.has(id)) continue;
      const raw = packets.find((p) => p.provenance?.raw_text)?.provenance?.raw_text;
      filled.set(id, raw ? parseJewelText(`jewel:${id}`, raw) : null);
    }
    for (const [id, nodes] of build.socketed_jewel_anoints ?? []) {
      if (nodes.length && !filled.has(id)) filled.set(id, null);
    }
    for (const [id] of build.radius_jewel_grants ?? []) {
      if (!filled.has(id)) filled.set(id, null);
    }
    for (const [id, item] of filled) {
      if (!item || item.baseTypeId) continue;
      const base = findItemBase(item, catalog, localeNames);
      if (base) filled.set(id, { ...item, baseTypeId: base.id });
    }
    return filled;
  }, [vaultItems, jewelSocketItemIds, build.socketed_jewels, build.socketed_jewel_anoints, build.radius_jewel_grants, catalog, localeNames]);
}

export function JewelEditor({ socketId, jewel, draft, setDraft }: {
  socketId: number;
  jewel: ParsedItemMeta | null | undefined;
  draft: string;
  setDraft: (value: string) => void;
}) {
  const { t, locale } = useI18n();
  const {
    build, catalog, localeNames, translateName, vaultItems, jewelSocketItemIds,
    decodeItemText, setJewelSocket, swapJewelSockets, notify,
  } = useBuild();
  const jewels = useMemo(() => {
    const equipped = new Map(Object.entries(jewelSocketItemIds).map(([id, item]) => [item, Number(id)]));
    return vaultItems.flatMap((item) => {
      const source = equipped.get(item.id);
      if (item.assignedSlot || source === socketId) return [];
      const base = findItemBase(item, catalog, localeNames);
      const isJewel = base ? base.slot_group === "jewel" : /\b(jewel|ruby|emerald|sapphire|diamond)$/i.test(item.baseName);
      if (!source && !item.storedJewel && !isJewel) return [];
      return [{ item, base, source }];
    });
  }, [vaultItems, catalog, localeNames, jewelSocketItemIds, socketId]);

  const pending = useRef<AbortController | null>(null);
  useLayoutEffect(() => () => pending.current?.abort(), [build, draft, socketId, decodeItemText]);

  const apply = async (rawText: string, item?: ParsedItemMeta) => {
    const raw = rawText.trim();
    if (!raw) return;
    pending.current?.abort();
    if (item?.storedJewel) return setJewelSocket(socketId, item);
    const parsed = item ?? parseJewelText(createEntryId("jwl"), raw);
    const base = findItemBase(parsed, catalog, localeNames);
    if (base && base.slot_group !== "jewel") return notify(t("tree.notJewel"), "warning");
    const controller = new AbortController();
    pending.current = controller;
    const text = [...parsed.implicits, ...parsed.explicits].join("\n");
    const language = detectModLocale(text, locale);
    let lines;
    try {
      lines = await decodeItemText(text, language, "jewel", controller.signal);
    } catch {
      if (!controller.signal.aborted) notify(t("scenario.customModsFailed"), "negative");
      return;
    }
    if (controller.signal.aborted) return;
    const { slots, resolved, omitted } = resolveEquipmentLines(parsed, lines);
    setJewelSocket(socketId, parsed, {
      instance_id: `ui_jewel:${parsed.id}`,
      domain: { kind: "clipboard", slot: "jewel", locale: language },
      slots,
      provenance: {
        entity_id: parsed.title || `jewel_${socketId}`,
        origin: "authored",
        unique: parsed.rarity === "NORMAL" && !base ? undefined : parsed.rarity === "UNIQUE",
        raw_text: raw,
      },
    }, omitted);
    if (omitted) notify(t("scenario.customModsPartial", { count: resolved, skipped: omitted }), "warning");
    else notify(t("items.pasteResolved", { count: resolved }), resolved ? "positive" : "warning");
  };

  return (
    <>
      {jewel ? (
        <Poe2ItemFrame item={jewel} baseId={jewel.baseTypeId} engineSlot="jewel" />
      ) : (
        <p className="text-xs text-muted">{t(jewel === null ? "tree.jewelMissingText" : "tree.jewelEmpty")}</p>
      )}

      {jewels.length > 0 ? (
        <div className="space-y-1.5">
          <div className="text-[0.6875rem] font-medium text-fg-subtle">{t("tree.jewelFromVault")}</div>
          <div className="max-h-32 overflow-y-auto divide-y divide-border rounded-app-sm border border-border bg-bg/40">
            {jewels.map(({ item, base, source }) => {
              const title = translateName(item.title);
              const action = t(source == null ? "plan.equip" : jewel === undefined ? "tree.moveJewel" : "tree.swapJewel");
              return (
                <div key={item.id} className="flex items-center justify-between gap-2 px-2.5 py-1.5 text-xs">
                  <ItemPreview
                    item={item}
                    baseId={base?.id}
                    side="left"
                    aria-label={`${action} ${title}${source == null ? "" : ` #${source}`}`}
                    onClick={() => source == null ? apply(item.rawText, item) : swapJewelSockets(source, socketId)}
                    className="flex w-full items-center gap-2 text-left cursor-pointer hover:text-primary"
                  >
                    <span className="min-w-0 flex-1">
                      <span className="block font-medium truncate">{title}</span>
                      <span className="block text-[0.6875rem] text-muted truncate">
                        {translateName(item.baseName)} {source != null ? ` · #${source}` : null}
                      </span>
                    </span>
                    <span className="rounded-app-sm border border-border-strong px-2.5 py-1">{action}</span>
                  </ItemPreview>
                </div>
              );
            })}
          </div>
        </div>
      ) : null}

      <details open={!jewel || !jewels.length} className="rounded-app-sm border border-border bg-bg/40 p-2.5 space-y-2">
        <summary className="text-[0.6875rem] font-medium text-fg-subtle cursor-pointer select-none">
          {t("tree.jewelEditRaw")}
        </summary>
        <div className="space-y-2 pt-2">
          <Textarea
            rows={4}
            value={draft}
            aria-label={t("tree.jewelEditRaw")}
            onValueChange={setDraft}
            placeholder={t("tree.jewelPasteHint")}
          />
          <Button
            size="sm"
            variant="primary"
            disabled={!draft.trim() || draft.trim() === jewel?.rawText.trim()}
            onClick={() => apply(draft)}
          >
            {t("items.saveChanges")}
          </Button>
        </div>
      </details>
    </>
  );
}
