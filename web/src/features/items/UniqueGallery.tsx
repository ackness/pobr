import { useMemo, useState } from "react";
import { Input } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { findItemBase } from "../../engine/equipment";
import { PAPER_SLOT_MAP, type PaperSlotId } from "../../engine/presets";
import { uniqueDrafts } from "../../engine/uniqueDrafts";
import { useI18n } from "../../i18n";
import { Candidates } from "./Candidates";

export function UniqueGallery({ slot, onEquip }: { slot: PaperSlotId; onEquip: () => void }) {
  const { t } = useI18n();
  const { catalog, localeNames, translateName, localizeBase, vaultItems } = useBuild();
  const [query, setQuery] = useState("");
  const [roll, setRoll] = useState(50);
  const entries = useMemo(() => {
    const allowed = PAPER_SLOT_MAP.get(slot)!.allowedGroups;
    const q = query.trim().toLowerCase();
    const all = [
      ...uniqueDrafts(roll),
      ...vaultItems.filter((item) => item.rarity === "UNIQUE"),
    ];
    return all.flatMap((item, i) => {
      const base = findItemBase(item, catalog, localeNames);
      if (
        !base ||
        !allowed.includes(base.slot_group) ||
        all.findIndex((x) => x.rawText === item.rawText) !== i
      )
        return [];
      if (
        ![item.title, translateName(item.title), base.name, localizeBase(base.id)].some((s) =>
          s.toLowerCase().includes(q),
        )
      )
        return [];
      return [{ item }];
    });
  }, [catalog, localeNames, slot, roll, query, translateName, localizeBase, vaultItems]);
  return (
    <div className="space-y-3">
      <Input
        placeholder={t("items.searchBase", { slot: t(PAPER_SLOT_MAP.get(slot)!.labelKey) })}
        value={query}
        onValueChange={setQuery}
      />
      <label className="flex items-center gap-3 text-xs text-muted">
        {t("items.sampleRoll")}
        <input
          className="min-w-0 flex-1 accent-[var(--primary)]"
          type="range"
          min={0}
          max={100}
          value={roll}
          onChange={(e) => setRoll(Number(e.target.value))}
        />
        <span className="tabular-nums">{roll}%</span>
      </label>
      {!entries.length ? (
        <p className="text-muted text-xs">{t("items.noUnique")}</p>
      ) : (
        <Candidates entries={entries} slot={slot} onEquip={onEquip} />
      )}
    </div>
  );
}
