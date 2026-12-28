import { useLayoutEffect, useMemo, useRef } from "react";
import { Button } from "../../components/ui/Button";
import { Textarea } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { findItemBase, resolveEquipmentLines } from "../../engine/equipment";
import { detectModLocale, parseRawItemText, type ParsedItemMeta } from "../../engine/pobXmlMeta";
import { useI18n } from "../../i18n";
import { Poe2ItemFrame } from "../items/Poe2ItemFrame";

export function JewelEditor({ socketId, jewel, draft, setDraft }: {
  socketId: number;
  jewel: ParsedItemMeta | null | undefined;
  draft: string;
  setDraft: (value: string) => void;
}) {
  const { t, locale } = useI18n();
  const {
    build, catalog, localeNames, translateName, vaultItems, jewelSocketItemIds,
    decodeItemText, upsertVaultItem, setJewelSocketPackets, notify,
  } = useBuild();
  const jewels = useMemo(() => vaultItems.filter((item) =>
    !item.assignedSlot && (
      /jewel|ruby|emerald|sapphire|diamond|time-lost/i.test(item.baseName) ||
      findItemBase(item, catalog, localeNames)?.slot_group === "jewel"
    ),
  ), [vaultItems, catalog, localeNames]);

  const pending = useRef<AbortController | null>(null);
  useLayoutEffect(() => () => pending.current?.abort(), [build, draft, socketId, decodeItemText]);

  const apply = async (rawText: string, vaultId?: string) => {
    const raw = rawText.trim();
    if (!raw) return;
    pending.current?.abort();
    const controller = new AbortController();
    pending.current = controller;
    const parsed = parseRawItemText(vaultId ?? `jwl_${socketId}`, raw);
    const text = [...parsed.implicits, ...parsed.explicits].join("\n") || raw;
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
    if (!vaultId) upsertVaultItem(parsed);
    setJewelSocketPackets(socketId, [{
      instance_id: `ui_jewel:${socketId}`,
      domain: { kind: "clipboard", slot: "jewel", locale: language },
      slots,
      provenance: {
        entity_id: parsed.title || `jewel_${socketId}`,
        origin: "authored",
        raw_text: raw,
      },
    }], parsed.id);
    if (omitted) notify(t("scenario.customModsPartial", { count: resolved, skipped: omitted }), "warning");
    else notify(t("items.pasteResolved", { count: resolved }), resolved ? "positive" : "warning");
  };

  return (
    <>
      {jewel ? (
        <Poe2ItemFrame item={jewel} engineSlot="jewel" />
      ) : (
        <p className="text-xs text-muted">{t(jewel === null ? "plan.incomplete" : "tree.jewelEmpty")}</p>
      )}

      {jewels.length > 0 ? (
        <div className="space-y-1.5">
          <div className="text-[0.6875rem] font-medium text-fg-subtle">{t("tree.jewelFromVault")}</div>
          <div className="max-h-32 overflow-y-auto divide-y divide-border rounded-app-sm border border-border bg-bg/40">
            {jewels.map((item) => {
              const current = jewelSocketItemIds[socketId] === item.id;
              const title = translateName(item.title);
              return (
                <div key={item.id} className="flex items-center justify-between gap-2 px-2.5 py-1.5 text-xs">
                  <div className="min-w-0">
                    <div className="font-medium text-fg truncate">{title}</div>
                    <div className="text-[0.6875rem] text-muted truncate">{translateName(item.baseName)}</div>
                  </div>
                  <Button
                    size="sm"
                    variant={current ? "secondary" : "outline"}
                    disabled={current}
                    aria-label={`${t("plan.equip")} ${title}`}
                    onClick={() => apply(item.rawText, item.id)}
                  >
                    {t("plan.equip")}
                  </Button>
                </div>
              );
            })}
          </div>
        </div>
      ) : null}

      <details open={!jewel} className="rounded-app-sm border border-border bg-bg/40 p-2.5 space-y-2">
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
          <div className="flex items-center gap-2">
            <Button size="sm" variant="primary" disabled={!draft.trim()} onClick={() => apply(draft)}>
              {t("items.saveChanges")}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                pending.current?.abort();
                setJewelSocketPackets(socketId, [], null);
                setDraft("");
              }}
            >
              {t("items.remove")}
            </Button>
          </div>
        </div>
      </details>
    </>
  );
}
