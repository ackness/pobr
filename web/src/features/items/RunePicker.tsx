import { useMemo, useState, type Dispatch, type SetStateAction } from "react";
import { PlusIcon, SearchIcon, XIcon } from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { Badge } from "../../components/ui/Badge";
import { Input } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { pickSocketableEffect, type SocketableItem } from "../../engine/catalog";
import type { PaperSlotId } from "../../engine/presets";
import { useI18n } from "../../i18n";
import { resolveItemSprite, useArtManifest } from "../../lib/artAtlas";
export function RunePicker({
  baseId,
  slotId,
  maxSockets = 3,
  runes,
  setRunes,
  setImplicits,
  socketCount,
  setSocketCount,
}: {
  baseId?: string;
  slotId: PaperSlotId;
  maxSockets?: number;
  runes: string[];
  setRunes: (names: string[]) => void;
  setImplicits: Dispatch<SetStateAction<string[]>>;
  socketCount: number;
  setSocketCount: (n: number) => void;
}) {
  const { t, locale } = useI18n();
  const { build, socketables, translateName } = useBuild();
  const manifest = useArtManifest();
  const [runeQuery, setRuneQuery] = useState("");
  const effectiveMax = Math.max(maxSockets, runes.length, socketCount);
  const playerLevel = build.level;

  // Filter official Runes & Soul Cores
  const filteredSocketables = useMemo<SocketableItem[]>(() => {
    const q = runeQuery.trim().toLowerCase();
    if (!q || effectiveMax === 0) return [];

    return socketables
      .filter((s) => {
        const eff = pickSocketableEffect(s, slotId, baseId);
        if (!eff?.en.length) return false;
        const effStr = [...eff.en, ...eff.cn, ...eff.tw].join(" ").toLowerCase();
        return (
          s.name.toLowerCase().includes(q) ||
          s.cn.toLowerCase().includes(q) ||
          s.tw.toLowerCase().includes(q) ||
          effStr.includes(q)
        );
      })
      .slice(0, 16);
  }, [socketables, runeQuery, slotId, baseId, effectiveMax]);

  const handleAddRune = (item: SocketableItem) => {
    if (runes.length >= effectiveMax) return;
    const nextRunes = [...runes, item.name];
    setRunes(nextRunes);
    if (socketCount < nextRunes.length) setSocketCount(nextRunes.length);
    const eff = pickSocketableEffect(item, slotId, baseId);
    if (eff && eff.en.length > 0) {
      setImplicits((prev) => [...prev, ...eff.en.map((line) => `{rune}${line}`)]);
    }
    setRuneQuery("");
  };

  const handleRemoveRune = (idx: number) => {
    const removedName = runes[idx];
    const nextRunes = runes.filter((_, i) => i !== idx);
    setRunes(nextRunes);
    const found = socketables.find((s) => [s.name, s.cn, s.tw].includes(removedName));
    const eff = found ? pickSocketableEffect(found, slotId, baseId) : null;
    if (eff) {
      const toRemove = new Set(eff.en.map((l) => `{rune}${l}`));
      let removedCount = 0;
      setImplicits((prev) =>
        prev.filter((line) => {
          if (removedCount < eff.en.length && toRemove.has(line)) {
            removedCount += 1;
            return false;
          }
          return true;
        }),
      );
    }
  };

  if (effectiveMax === 0 && runes.length === 0) {
    return (
      <div className="border-t border-border pt-3 flex items-center justify-between gap-2">
        <span className="text-xs font-semibold text-muted">{t("items.socketedRunes")}</span>
        <span className="text-[0.6875rem] text-muted">{t("items.noSocketsHint")}</span>
      </div>
    );
  }

  return (
    <div className="border-t border-border pt-3 flex flex-col gap-2.5">
      <div className="flex items-center justify-between gap-2">
        <span className="text-xs font-semibold text-fg tabular-nums">
          {t("items.socketedRunes")} ({runes.length}/{Math.max(socketCount, runes.length)})
        </span>
        {effectiveMax > 0 ? (
          <span className="text-[0.6875rem] text-muted tabular-nums">
            {t("items.maxSocketsBadge", { count: effectiveMax })}
          </span>
        ) : null}
      </div>

      {runes.length > 0 ? (
        <div className="flex flex-wrap gap-1.5">
          {runes.map((rune, idx) => {
            const rSprite = resolveItemSprite(manifest, undefined, rune);
            const matched = socketables.find((s) => [s.name, s.cn, s.tw].includes(rune));
            const overLevel = matched && matched.reqLv > playerLevel;
            return (
              <span
                key={`${rune}-${idx}`}
                className="inline-flex items-center gap-1.5 rounded-app-sm border border-[var(--affix-rune-border)] bg-[var(--affix-rune-bg)] px-2 py-1 text-xs text-[var(--affix-rune)]"
              >
                {rSprite ? <ArtSprite manifest={manifest} frame={rSprite} size={15} /> : null}
                <span>{translateName(rune)}</span>
                {overLevel ? (
                  <span className="text-[0.625rem] font-medium text-warning tabular-nums">
                    {t("items.runeReqLvHint", { level: matched.reqLv })}
                  </span>
                ) : null}
                <button
                  type="button"
                  onClick={() => handleRemoveRune(idx)}
                  aria-label={t("skills.remove")}
                  className="text-[var(--affix-rune)]/75 hover:text-negative cursor-pointer"
                >
                  <XIcon className="size-3" aria-hidden="true" />
                </button>
              </span>
            );
          })}
        </div>
      ) : null}

      <div className="relative">
        <SearchIcon className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
        <Input
          disabled={runes.length >= effectiveMax}
          value={runeQuery}
          onValueChange={setRuneQuery}
          placeholder={t("items.addRunePlaceholder")}
          className="pl-8"
        />
      </div>

      {runeQuery.trim().length > 0 ? (
        <div className="max-h-40 overflow-y-auto divide-y divide-border rounded-app-sm border border-border bg-surface">
          {filteredSocketables.map((s) => {
            const eff = pickSocketableEffect(s, slotId, baseId);
            const effLine = eff
              ? (locale === "zh-CN" ? eff.cn : locale === "zh-TW" ? eff.tw : eff.en).join(" · ")
              : "";
            const rSprite = resolveItemSprite(manifest, s.id, s.name);
            const overLevel = s.reqLv > playerLevel;
            return (
              <button
                key={s.id}
                type="button"
                onClick={() => handleAddRune(s)}
                className="w-full flex items-center justify-between gap-2 px-2.5 py-1.5 text-left hover:bg-surface-raised cursor-pointer"
              >
                <div className="flex items-center gap-2 min-w-0">
                  {rSprite ? <ArtSprite manifest={manifest} frame={rSprite} size={18} /> : null}
                  <div className="min-w-0">
                    <div className="flex items-center gap-1.5">
                      <span className="text-xs font-medium text-fg truncate">
                        {locale === "zh-CN" ? s.cn : locale === "zh-TW" ? s.tw : s.name}
                      </span>
                      {overLevel ? (
                        <Badge variant="warning" className="px-1.5 py-0 text-[0.625rem] tabular-nums shrink-0">
                          {t("items.runeReqLvHint", { level: s.reqLv })}
                        </Badge>
                      ) : null}
                    </div>
                    {effLine ? <div className="text-[0.6875rem] text-muted">{effLine}</div> : null}
                  </div>
                </div>
                <PlusIcon className="size-3.5 text-primary shrink-0" />
              </button>
            );
          })}
        </div>
      ) : null}
    </div>
  );
}
