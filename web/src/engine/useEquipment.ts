import { useCallback } from "react";
import type { Locale } from "../i18n/types";
import { equippedItems } from "./buildExchange";
import { type CatalogIndex } from "./catalog";
import { findItemBase, fitsSlot, parseEquipmentText } from "./equipment";
import type { ParsedItemMeta, WeaponSetHandSlots } from "./pobXmlMeta";
import {
  clearPaperSlotBase,
  cloneBuildSpec,
  replaceSlotItem,
  setHandWeaponQuality,
  setPaperSlotBase,
  setPaperSlotPacket,
  type PaperSlotId,
} from "./presets";
import {
  type EngineAdapter,
  type LineDecode,
  type SlotKind,
  type SourcePacket,
  type SourceSlot,
} from "./types";
import { createEntryId, type BuildStageEntry } from "./workspaceStore";
import type { UpdateStage } from "./useWorkspace";
import { switchWeapons } from "./weaponSets";

export function removeVaultItem(stage: BuildStageEntry, itemId: string) {
  if (equippedItems(stage).some(({ id }) => id === itemId)) return stage;
  return { ...stage, vaultItems: stage.vaultItems?.filter(({ id }) => id !== itemId) };
}

function syncActiveWeaponSetHand(
  stage: BuildStageEntry,
  paperSlot: PaperSlotId,
  itemId: string | undefined,
): [WeaponSetHandSlots, WeaponSetHandSlots, WeaponSetHandSlots] | undefined {
  if (paperSlot !== "weapon1" && paperSlot !== "weapon2") {
    return stage.weaponSetSlotIds;
  }
  const next: [WeaponSetHandSlots, WeaponSetHandSlots, WeaponSetHandSlots] = [
    { ...stage.weaponSetSlotIds?.[0] },
    { ...stage.weaponSetSlotIds?.[1] },
    { ...stage.weaponSetSlotIds?.[2] },
  ];
  const idx = (stage.activeWeaponSet ?? 1) - 1;
  const entry = next[idx]!;
  if (paperSlot === "weapon1") {
    entry.weapon1 = itemId;
    delete entry.w1Base;
    delete entry.w1Quality;
    delete entry.w1ArmourOverride;
    delete entry.w1Packets;
  } else {
    entry.weapon2 = itemId;
    delete entry.w2Base;
    delete entry.w2Quality;
    delete entry.w2ArmourOverride;
    delete entry.w2Packets;
  }
  return next;
}

export function useEquipment(
  updateStage: UpdateStage,
  activeStageRef: { current: BuildStageEntry },
  adapter: EngineAdapter,
  catalog: CatalogIndex | null,
  localizeBase: (id: string) => string,
  locale: Locale,
) {
  const upsertVaultItem = useCallback(
    (item: ParsedItemMeta) => {
      updateStage(
        (stage) => {
          const existing = stage.vaultItems ?? [];
          const nextVault = existing.some((v) => v.id === item.id)
            ? existing.map((v) => (v.id === item.id ? item : v))
            : [item, ...existing];
          return { ...stage, vaultItems: nextVault };
        },
        { pushUndo: false },
      );
    },
    [updateStage],
  );

  const deleteVaultItem = useCallback(
    (itemId: string) =>
      updateStage((stage) => removeVaultItem(stage, itemId), { pushUndo: false }),
    [updateStage],
  );

  const setJewelSocketPackets = useCallback(
    (nodeId: number, packets: SourcePacket[], vaultItemId?: string | null) => {
      updateStage((stage) => {
        const next = cloneBuildSpec(stage.build);
        const list = (next.socketed_jewels ?? []).filter(([id]) => id !== nodeId);
        if (packets.length > 0) list.push([nodeId, packets]);
        next.socketed_jewels = list;
        if (next.radius_jewel_grants)
          next.radius_jewel_grants = next.radius_jewel_grants.filter(([id]) => id !== nodeId);
        if (next.socketed_jewel_anoints)
          next.socketed_jewel_anoints = next.socketed_jewel_anoints.filter(([id]) => id !== nodeId);
        const nextSocketIds = { ...stage.jewelSocketItemIds };
        if (packets.length === 0) {
          delete nextSocketIds[nodeId];
        } else if (vaultItemId) {
          nextSocketIds[nodeId] = vaultItemId;
        } else if (vaultItemId === null) {
          delete nextSocketIds[nodeId];
        }
        return {
          ...stage,
          build: next,
          jewelSocketItemIds: nextSocketIds,
        };
      });
    },
    [updateStage],
  );

  const changeBase = useCallback(
    (paperSlot: PaperSlotId, baseId?: string) => {
      const base = baseId ? catalog?.baseById.get(baseId) : undefined;
      if (base && !fitsSlot(paperSlot, base)) return;
      updateStage((stage) => {
        const prevItemId = stage.slotItemIds?.[paperSlot];
        const slotItemIds = { ...stage.slotItemIds };
        const slotItemTexts = { ...stage.slotItemTexts };
        delete slotItemIds[paperSlot];
        delete slotItemTexts[paperSlot];
        if (baseId && (paperSlot.startsWith("squire_") || /^(ring|arm|leg|charm|flask)\d$/.test(paperSlot))) {
          slotItemTexts[paperSlot] = `Rarity: NORMAL\n${base?.name ?? baseId}\nImplicits: 0`;
        }
        const build = baseId
          ? setPaperSlotBase(
              setPaperSlotPacket(stage.build, paperSlot, null, prevItemId),
              paperSlot,
              baseId,
              catalog?.baseById,
              undefined,
              stage,
            )
          : clearPaperSlotBase(stage.build, paperSlot, catalog?.baseById, prevItemId, stage);
        return {
          ...stage,
          slotItemIds,
          slotItemTexts,
          weaponSetSlotIds: syncActiveWeaponSetHand(stage, paperSlot, undefined),
          build: setHandWeaponQuality(build, paperSlot, 0),
        };
      });
    },
    [catalog, updateStage],
  );
  const equipPaperSlotBase = useCallback(
    (paperSlot: PaperSlotId, baseId: string) => {
      if (baseId.trim()) changeBase(paperSlot, baseId.trim());
    },
    [changeBase],
  );
  const removePaperSlotBase = useCallback(
    (slot: PaperSlotId) => changeBase(slot),
    [changeBase],
  );

  const applyDecodedSlotItem = useCallback(
    (
      paperSlot: PaperSlotId,
      baseId: string | null,
      rawText: string,
      slots: SourceSlot[],
      itemLocale: Locale,
      existingVaultItemId?: string,
      omitted?: number,
    ) => {
      const targetItemId = existingVaultItemId ?? createEntryId("itm");
      const parsedMeta = parseEquipmentText(targetItemId, rawText);
      const base = baseId
        ? catalog?.baseById.get(baseId)
        : findItemBase(parsedMeta, catalog, localizeBase);
      if (base && !fitsSlot(paperSlot, base)) return false;
      parsedMeta.assignedSlot = paperSlot;
      updateStage((stage) => {
        const prevItemId = stage.slotItemIds?.[paperSlot];
        const next = replaceSlotItem(
          stage.build,
          paperSlot,
          catalog?.baseById,
          prevItemId,
          {
            baseId: base?.id ?? baseId,
            rawText,
            slots,
            locale: itemLocale,
            quality: parsedMeta.quality ?? 0,
            omitted,
          },
          stage,
        );

        const existingVault = stage.vaultItems ?? [];
        const hasTarget = existingVault.some((v) => v.id === targetItemId);
        const updatedVault = existingVault.map((v) => {
          if (v.id === targetItemId) return { ...v, ...parsedMeta };
          return v.assignedSlot === paperSlot ? { ...v, assignedSlot: undefined } : v;
        });
        const nextVault = hasTarget ? updatedVault : [parsedMeta, ...updatedVault];

        const nextSlots = { ...stage.slotItemIds, [paperSlot]: targetItemId };
        const nextWsSlotIds = syncActiveWeaponSetHand(stage, paperSlot, targetItemId);

        return {
          ...stage,
          build: next,
          vaultItems: nextVault,
          slotItemIds: nextSlots,
          weaponSetSlotIds: nextWsSlotIds,
          slotItemTexts: { ...stage.slotItemTexts, [paperSlot]: rawText },
        };
      });
      return true;
    },
    [catalog, localizeBase, updateStage],
  );

  const decodeItemText = useCallback(
    async (text: string, itemLocale: Locale, slot: SlotKind, signal?: AbortSignal) => {
      if (!adapter.decodeItemText) {
        throw new Error("Item text decoding requires WASM worker or compatible API");
      }
      const lines = text.split("\n");
      const cjkIdx: number[] = [];
      const enIdx: number[] = [];
      lines.forEach((line, i) => {
        if (!line.trim()) return;
        if (/[\u4e00-\u9fff]/.test(line)) cjkIdx.push(i);
        else enIdx.push(i);
      });
      if (cjkIdx.length > 0 && enIdx.length > 0) {
        const cjkLoc: Locale =
          itemLocale === "en" ? (locale === "zh-TW" ? "zh-TW" : "zh-CN") : itemLocale;
        const [enRes, cjkRes] = await Promise.all([
          adapter.decodeItemText(enIdx.map((i) => lines[i]!).join("\n"), "en", slot, signal),
          adapter.decodeItemText(cjkIdx.map((i) => lines[i]!).join("\n"), cjkLoc, slot, signal),
        ]);
        const merged: LineDecode[] = [];
        enIdx.forEach((orig, k) => {
          if (enRes[k]) merged[orig] = enRes[k]!;
        });
        cjkIdx.forEach((orig, k) => {
          if (cjkRes[k]) merged[orig] = cjkRes[k]!;
        });
        return merged.filter(Boolean);
      }
      return adapter.decodeItemText(text, itemLocale, slot, signal);
    },
    [adapter, locale],
  );

  const switchWeaponSet = useCallback(
    (targetSet: 1 | 2 | 3) =>
      switchWeapons(
        activeStageRef.current,
        targetSet,
        catalog,
        localizeBase,
        locale,
        decodeItemText,
        updateStage,
      ),
    [activeStageRef, catalog, localizeBase, locale, decodeItemText, updateStage],
  );
  return {
    upsertVaultItem,
    deleteVaultItem,
    setJewelSocketPackets,
    equipPaperSlotBase,
    removePaperSlotBase,
    applyDecodedSlotItem,
    decodeItemText,
    switchWeaponSet,
  };
}
