import { useCallback, useRef } from "react";
import type { Locale } from "../i18n/types";
import {
  equipPlacementProbe,
  hasInvalidSinisterJewel,
  replaceJewel,
  swapJewels,
  swapPlacementProbes,
} from "./jewels";
import { equippedItems } from "./buildExchange";
import { type CatalogIndex } from "./catalog";
import { findItemBase, fitsSlot, parseEquipmentText, reconcileItemGrants, sourceLineCount } from "./equipment";
import { equipmentRolls, type ParsedItemMeta } from "./pobXmlMeta";
import {
  playerSlotFamily,
  replaceSlotItem,
  setHandWeaponQuality,
  setPaperSlotBase,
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
import { copyWeaponSets, switchWeapons } from "./weaponSets";

export function removeVaultItem(stage: BuildStageEntry, itemId: string) {
  if (equippedItems(stage).some(({ id }) => id === itemId)) return stage;
  return { ...stage, vaultItems: stage.vaultItems?.filter(({ id }) => id !== itemId) };
}

function syncActiveWeaponSetHand(
  stage: BuildStageEntry,
  paperSlot: PaperSlotId,
  itemId: string | undefined,
) {
  if (paperSlot !== "weapon1" && paperSlot !== "weapon2") {
    return stage.weaponSetSlotIds;
  }
  const next = copyWeaponSets(stage);
  const idx = (stage.activeWeaponSet ?? 1) - 1;
  const entry = { ...next[idx], [paperSlot]: itemId };
  const key = paperSlot === "weapon1" ? "w1" : "w2";
  delete entry[`${key}Index`];
  delete entry[`${key}Base`];
  delete entry[`${key}Quality`];
  delete entry[`${key}ArmourOverride`];
  delete entry[`${key}Packets`];
  next[idx] = entry;
  return next;
}

function withAllocatedPassives(
  stage: BuildStageEntry,
  allocateNodes?: readonly number[],
): BuildStageEntry {
  if (!allocateNodes?.length) return stage;
  const current = stage.build.allocated_passives ?? [];
  const nextSet = new Set(current);
  let changed = false;
  for (const id of allocateNodes) {
    if (!nextSet.has(id)) {
      nextSet.add(id);
      changed = true;
    }
  }
  if (!changed) return stage;
  return { ...stage, build: { ...stage.build, allocated_passives: [...nextSet] } };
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
    (itemId: string) => updateStage((stage) => removeVaultItem(stage, itemId), { pushUndo: false }),
    [updateStage],
  );

  const setJewelSocket = useCallback(
    (
      node: number,
      item?: ParsedItemMeta,
      packet?: SourcePacket,
      omitted?: number,
      allocateNodes?: readonly number[],
    ) =>
      updateStage((stage) => {
        const next = replaceJewel(stage, node, item, packet, omitted);
        return next === stage ? stage : withAllocatedPassives(next, allocateNodes);
      }),
    [updateStage],
  );
  const swapJewelSockets = useCallback(
    (from: number, to: number, allocateNodes?: readonly number[]) =>
      updateStage((stage) => {
        const next = swapJewels(stage, from, to);
        return next === stage ? stage : withAllocatedPassives(next, allocateNodes);
      }),
    [updateStage],
  );
  const checkJewelProbes = useCallback(
    async (probes: Array<[BuildStageEntry["build"], number]>, signal?: AbortSignal) => {
      for (const [spec, socket] of probes) {
        const report = await adapter.eval(spec, ["max_life"], signal);
        if (signal?.aborted) return false;
        if (hasInvalidSinisterJewel(report, [socket])) return false;
      }
      return true;
    },
    [adapter],
  );
  const verifyJewelEquip = useCallback(
    (node: number, item?: ParsedItemMeta, packet?: SourcePacket, omitted = 0, signal?: AbortSignal) =>
      checkJewelProbes(equipPlacementProbe(activeStageRef.current, node, item, packet, omitted), signal),
    [activeStageRef, checkJewelProbes],
  );
  const verifyJewelSwap = useCallback(
    (from: number, to: number, signal?: AbortSignal) =>
      checkJewelProbes(swapPlacementProbes(activeStageRef.current.build, from, to), signal),
    [activeStageRef, checkJewelProbes],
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
        // A bare base cannot identify a squire slot or tell Ring 1 from Ring 2.
        if (baseId && playerSlotFamily(paperSlot).length !== 1) {
          slotItemTexts[paperSlot] = `Rarity: NORMAL\n${base?.name ?? baseId}\nImplicits: 0`;
        }
        const build = setPaperSlotBase(stage.build, paperSlot, baseId, catalog?.baseById, prevItemId, stage);
        return {
          ...stage,
          slotItemIds,
          slotItemTexts,
          weaponSetSlotIds: syncActiveWeaponSetHand(stage, paperSlot, undefined),
          ...reconcileItemGrants(stage, setHandWeaponQuality(build, paperSlot, 0), paperSlot, catalog),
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
  const removePaperSlotBase = useCallback((slot: PaperSlotId) => changeBase(slot), [changeBase]);

  const applyDecodedSlotItem = useCallback(
    (
      paperSlot: PaperSlotId,
      baseId: string | null,
      rawText: string,
      slots: SourceSlot[],
      itemLocale: Locale,
      existingVaultItemId?: string,
      omitted?: number,
      runeSlots?: SourceSlot[],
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
            runeSlots,
            locale: itemLocale,
            ...equipmentRolls(parsedMeta),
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
          ...reconcileItemGrants(stage, next, paperSlot, catalog),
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
      const read = adapter.decodeItemText?.bind(adapter);
      if (!read) {
        throw new Error("Item text decoding requires WASM worker or compatible API");
      }
      const lines = text.split("\n");
      const cjkIdx: number[] = [];
      const enIdx: number[] = [];
      lines.forEach((line, i) => {
        if (!line.trim() || line.trimStart().startsWith("--------")) return;
        if (/[\u4e00-\u9fff]/.test(line)) cjkIdx.push(i);
        else enIdx.push(i);
      });
      if (cjkIdx.length > 0 && enIdx.length > 0) {
        const cjkLoc: Locale =
          itemLocale === "en" ? (locale === "zh-TW" ? "zh-TW" : "zh-CN") : itemLocale;
        // Keep gaps between language runs so unrelated fragments cannot form a modifier.
        const merged: LineDecode[] = [];
        const decode = async (indices: number[], language: Locale) => {
          const block = indices
            .map((i, k) => (k > 0 && i > indices[k - 1] + 1 ? "\n" : "") + lines[i])
            .join("\n");
          let k = 0;
          for (const row of await read(block, language, slot, signal)) {
            merged[indices[k]] = row;
            k += sourceLineCount(row);
          }
        };
        await Promise.all([decode(enIdx, "en"), decode(cjkIdx, cjkLoc)]);
        return merged.filter(Boolean);
      }
      return read(text, itemLocale, slot, signal);
    },
    [adapter, locale],
  );

  const switchSeq = useRef(0);
  const switchWeaponSet = useCallback(
    (targetSet: 1 | 2 | 3) => {
      const request = ++switchSeq.current;
      const source = activeStageRef.current;
      const commit: UpdateStage = (apply) => {
        if (request === switchSeq.current && source === activeStageRef.current) updateStage(apply);
      };
      return switchWeapons(
        source,
        targetSet,
        catalog,
        localizeBase,
        locale,
        decodeItemText,
        commit,
      );
    },
    [activeStageRef, catalog, localizeBase, locale, decodeItemText, updateStage],
  );
  return {
    upsertVaultItem,
    deleteVaultItem,
    setJewelSocket,
    swapJewelSockets,
    verifyJewelEquip,
    verifyJewelSwap,
    equipPaperSlotBase,
    removePaperSlotBase,
    applyDecodedSlotItem,
    decodeItemText,
    switchWeaponSet,
  };
}
