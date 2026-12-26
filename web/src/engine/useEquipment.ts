import { useCallback } from "react";
import type { Locale } from "../i18n/types";
import { type CatalogIndex } from "./catalog";
import { parseRawItemText, type ParsedItemMeta, type WeaponSetHandSlots } from "./pobXmlMeta";
import {
  PAPER_SLOT_MAP,
  clearPaperSlotBase,
  cloneBuildSpec,
  engineSlotForBase,
  setPaperSlotBase,
  setPaperSlotPacket,
  type PaperSlotId,
} from "./presets";
import {
  type BuildSpec,
  type EngineAdapter,
  type LineDecode,
  type SlotKind,
  type SourcePacket,
  type SourceSlot,
} from "./types";
import { createEntryId, type BuildStageEntry } from "./workspaceStore";
import type { UpdateStage } from "./useWorkspace";
import { switchWeapons } from "./weaponSets";

function syncActiveWeaponSetHand(
  stage: BuildStageEntry,
  paperSlot: PaperSlotId,
  itemId: string | undefined,
): [WeaponSetHandSlots, WeaponSetHandSlots, WeaponSetHandSlots] | undefined {
  if (paperSlot !== "weapon1" && paperSlot !== "weapon2") {
    return stage.weaponSetSlotIds;
  }
  const next: [WeaponSetHandSlots, WeaponSetHandSlots, WeaponSetHandSlots] = [
    { ...(stage.weaponSetSlotIds?.[0] ?? {}) },
    { ...(stage.weaponSetSlotIds?.[1] ?? {}) },
    { ...(stage.weaponSetSlotIds?.[2] ?? {}) },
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

function setHandWeaponQuality(
  build: BuildSpec,
  paperSlot: PaperSlotId,
  quality: number,
): BuildSpec {
  if (paperSlot !== "weapon1" && paperSlot !== "weapon2") return build;
  const q: [number, number] = [build.weapon_quality?.[0] ?? 0, build.weapon_quality?.[1] ?? 0];
  q[paperSlot === "weapon1" ? 0 : 1] = Math.max(0, Math.min(30, quality || 0));
  return { ...build, weapon_quality: q };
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
    (item: ParsedItemMeta, equipToSlot?: PaperSlotId) => {
      updateStage(
        (stage) => {
          const existing = stage.vaultItems ?? [];
          const nextVault = existing.some((v) => v.id === item.id)
            ? existing.map((v) => (v.id === item.id ? item : v))
            : [item, ...existing];
          const nextSlots = { ...(stage.slotItemIds ?? {}) };
          if (equipToSlot) nextSlots[equipToSlot] = item.id;
          return {
            ...stage,
            vaultItems: nextVault,
            slotItemIds: nextSlots,
          };
        },
        { pushUndo: false },
      );
    },
    [updateStage],
  );

  const deleteVaultItem = useCallback(
    (itemId: string) => {
      updateStage(
        (stage) => {
          const nextSlots = { ...(stage.slotItemIds ?? {}) };
          for (const [k, v] of Object.entries(nextSlots)) {
            if (v === itemId) delete nextSlots[k as PaperSlotId];
          }
          return {
            ...stage,
            vaultItems: (stage.vaultItems ?? []).filter((v) => v.id !== itemId),
            slotItemIds: nextSlots,
          };
        },
        { pushUndo: false },
      );
    },
    [updateStage],
  );

  const setJewelSocketPackets = useCallback(
    (nodeId: number, packets: SourcePacket[], vaultItemId?: string | null) => {
      updateStage((stage) => {
        const next = cloneBuildSpec(stage.build);
        const list = (next.socketed_jewels ?? []).filter(([id]) => id !== nodeId);
        if (packets.length > 0) list.push([nodeId, packets]);
        next.socketed_jewels = list;
        const nextSocketIds = { ...(stage.jewelSocketItemIds ?? {}) };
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
      updateStage((stage) => {
        const prevItemId = stage.slotItemIds?.[paperSlot];
        const slotItemIds = { ...stage.slotItemIds };
        const slotItemTexts = { ...stage.slotItemTexts };
        delete slotItemIds[paperSlot];
        delete slotItemTexts[paperSlot];
        if (baseId && paperSlot.startsWith("squire_")) {
          const base = catalog?.baseById.get(baseId);
          slotItemTexts[paperSlot] = `Rarity: NORMAL\n${base?.name ?? baseId}\nImplicits: 0`;
        }
        const build = baseId
          ? setPaperSlotBase(
              setPaperSlotPacket(stage.build, paperSlot, null, prevItemId),
              paperSlot,
              baseId,
              catalog?.baseById,
            )
          : clearPaperSlotBase(stage.build, paperSlot, catalog?.baseById, prevItemId);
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
    ) => {
      const targetItemId = existingVaultItemId ?? createEntryId("itm");
      const parsedMeta = parseRawItemText(targetItemId, rawText);
      parsedMeta.assignedSlot = paperSlot;
      const inferredBaseId =
        baseId ??
        (parsedMeta.baseName && catalog
          ? (catalog.raw.bases.find(
              (b) =>
                !b.id.includes("Gamble") &&
                (b.name.toLowerCase() === parsedMeta.baseName.toLowerCase() ||
                  localizeBase(b.id).toLowerCase() === parsedMeta.baseName.toLowerCase()),
            )?.id ?? null)
          : null);
      updateStage((stage) => {
        const prevItemId = stage.slotItemIds?.[paperSlot];
        let next = stage.build;
        if (inferredBaseId) {
          next = setPaperSlotBase(next, paperSlot, inferredBaseId, catalog?.baseById);
        }
        const engSlot = inferredBaseId
          ? engineSlotForBase(paperSlot, inferredBaseId, catalog?.baseById)
          : (PAPER_SLOT_MAP.get(paperSlot)?.engineSlot ?? "armour");
        const packet: SourcePacket | null =
          slots.length > 0
            ? {
                instance_id: `ui_slot:${paperSlot}`,
                domain: { kind: "clipboard", slot: engSlot, locale: itemLocale },
                slots,
                provenance: {
                  entity_id: baseId ?? paperSlot,
                  origin: "authored",
                  raw_text: rawText,
                },
              }
            : null;
        next = setPaperSlotPacket(next, paperSlot, packet, prevItemId);
        next = setHandWeaponQuality(next, paperSlot, parsedMeta.quality ?? 0);

        // Preserve previously equipped item in Vault cleanly (clearing its assignedSlot) and avoid duplicates!
        const existingVault = stage.vaultItems ?? [];
        const hasTarget = existingVault.some((v) => v.id === targetItemId);
        const updatedVault = existingVault.map((v) => {
          if (v.id === targetItemId) {
            return { ...v, ...parsedMeta, id: targetItemId, assignedSlot: paperSlot };
          }
          if (v.assignedSlot === paperSlot) {
            return { ...v, assignedSlot: undefined };
          }
          return v;
        });
        const nextVault = hasTarget ? updatedVault : [parsedMeta, ...updatedVault];

        const nextSlots = { ...(stage.slotItemIds ?? {}), [paperSlot]: targetItemId };
        const nextWsSlotIds = syncActiveWeaponSetHand(stage, paperSlot, targetItemId);

        return {
          ...stage,
          build: next,
          vaultItems: nextVault,
          slotItemIds: nextSlots,
          weaponSetSlotIds: nextWsSlotIds,
          slotItemTexts: { ...(stage.slotItemTexts ?? {}), [paperSlot]: rawText },
        };
      });
    },
    [catalog, localizeBase, updateStage],
  );

  const decodeItemText = useCallback(
    async (text: string, itemLocale: Locale, slot: SlotKind) => {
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
          itemLocale === "zh-TW" ? "zh-TW" : locale === "zh-TW" ? "zh-TW" : "zh-CN";
        const [enRes, cjkRes] = await Promise.all([
          adapter.decodeItemText(enIdx.map((i) => lines[i]!).join("\n"), "en", slot),
          adapter.decodeItemText(cjkIdx.map((i) => lines[i]!).join("\n"), cjkLoc, slot),
        ]);
        const merged: LineDecode[] = new Array(lines.length);
        enIdx.forEach((orig, k) => {
          if (enRes[k]) merged[orig] = enRes[k]!;
        });
        cjkIdx.forEach((orig, k) => {
          if (cjkRes[k]) merged[orig] = cjkRes[k]!;
        });
        return merged.filter(Boolean);
      }
      return adapter.decodeItemText(text, itemLocale, slot);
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
