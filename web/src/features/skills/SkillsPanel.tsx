import { useEffect, useMemo, useState } from "react";
import {
  AlertTriangleIcon,
  CheckCircle2Icon,
  LoaderCircleIcon,
  PlusIcon,
  SearchIcon,
  SparklesIcon,
  StarIcon,
  Trash2Icon,
} from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Field";
import {
  applySkillGroupToBuild,
  canonicalBuffEffectId,
  isBuffLikeSkill,
  useBuild,
} from "../../engine/BuildProvider";
import { isSupportCompatibleWithSkill } from "../../engine/catalog";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import type { ParsedGemMeta } from "../../engine/pobXmlMeta";
import { cloneBuildSpec } from "../../engine/presets";
import type { MetricId, UiSkillEntry } from "../../engine/types";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
import { resolveSkillSprite, useArtManifest } from "../../lib/artAtlas";

const SKILL_TAG_LABELS: Record<string, [string, string, string]> = {
  Attack: ["Attack", "攻击", "攻擊"],
  Spell: ["Spell", "法术", "法術"],
  Melee: ["Melee", "近战", "近戰"],
  Projectile: ["Projectile", "投射物", "投射物"],
  Area: ["AoE", "范围", "範圍"],
  Hit: ["Hit", "击中", "擊中"],
  Physical: ["Physical", "物理", "物理"],
  Fire: ["Fire", "火焰", "火焰"],
  Cold: ["Cold", "冰霜", "冰霜"],
  Lightning: ["Lightning", "闪电", "閃電"],
  Chaos: ["Chaos", "混沌", "混沌"],
  Minion: ["Minion", "召唤", "召喚"],
  Duration: ["Duration", "持续", "持續"],
  Channel: ["Channelling", "引导", "引導"],
  Aura: ["Aura", "光环", "光環"],
  Curse: ["Curse", "诅咒", "詛咒"],
  Mark: ["Mark", "印记", "印記"],
  Warcry: ["Warcry", "战吼", "戰吼"],
  Banner: ["Banner", "战旗", "戰旗"],
  Slam: ["Slam", "猛击", "猛擊"],
  Totem: ["Totem", "图腾", "圖騰"],
  Trap: ["Trap", "陷阱", "陷阱"],
  Grenade: ["Grenade", "榴弹", "榴彈"],
  Bow: ["Bow", "弓", "弓"],
  Crossbow: ["Crossbow", "弩", "弩"],
  Triggered: ["Triggered", "触发", "觸發"],
  Persistent: ["Persistent", "常驻", "常駐"],
  Buff: ["Buff", "增益", "增益"],
  Shapeshift: ["Shapeshift", "变形", "變形"],
  ShieldSkill: ["Shield", "盾牌", "盾牌"],
};

const SLOT_LABEL_KEYS: Record<string, TranslationKey> = {
  "Weapon 1": "paper.weapon1",
  "Weapon 2": "paper.weapon2",
  "Weapon 1 Swap": "paper.weapon1",
  "Weapon 2 Swap": "paper.weapon2",
  "Weapon 1 Set 3": "paper.weapon1",
  "Weapon 2 Set 3": "paper.weapon2",
  Helmet: "paper.helmet",
  "Body Armour": "paper.bodyarmour",
  Gloves: "paper.gloves",
  Boots: "paper.boots",
  Amulet: "paper.amulet",
  "Ring 1": "paper.ring1",
  "Ring 2": "paper.ring2",
  "Ring 3": "paper.ring3",
  Belt: "paper.belt",
};

const SUPPORT_RANK_METRICS: readonly MetricId[] = [
  "combined_dps",
  "minion_dps",
  "ehp",
  "max_life",
  "max_es",
  "life_regen",
];

interface RankedSupportRow {
  id: string;
  name: string;
  afterVal: number;
  delta: number;
  pct: number;
  complete: boolean;
  addedUnsupported: number;
}

function gemRoleKey(entry: UiSkillEntry | undefined): TranslationKey {
  const types = entry?.types ?? [];
  if (types.includes("Banner")) return "skills.roleBanner";
  if (types.includes("AppliesCurse") || types.includes("Curse"))
    return "skills.roleCurse";
  if (types.includes("Aura") || types.includes("Herald"))
    return "skills.roleAura";
  return "skills.roleActive";
}

export function SkillsPanel() {
  const { t, locale } = useI18n();
  const manifest = useArtManifest();
  const {
    build,
    catalog,
    evalReport,
    localizeSkill,
    localizeMinion,
    translateSupport,
    skillGroups,
    activeSkillGroupId,
    selectSkillGroup,
    addSkillGroup,
    removeSkillGroup,
    toggleSkillGroupEnabled,
    updateSkillGroup,
    setMainSkill,
    setSkillQuality,
    setSkillSetIndex,
    toggleLinkedSupport,
    setLinkedSupportLevel,
    toggleActiveBuff,
    setActiveBuffLevel,
    setActiveMinion,
    evalSpec,
    notify,
  } = useBuild();

  const [inspectedGroupId, setInspectedGroupId] = useState<string | null>(
    activeSkillGroupId,
  );
  const [newSkillQuery, setNewSkillQuery] = useState("");
  const [socketGemQuery, setSocketGemQuery] = useState("");
  const [supportQuery, setSupportQuery] = useState("");
  const [onlyCompatible, setOnlyCompatible] = useState(true);
  const [buffQuery, setBuffQuery] = useState("");
  const [minionQuery, setMinionQuery] = useState("");
  const [rankMetric, setRankMetric] = useState<MetricId | null>(null);
  const [rankingSupports, setRankingSupports] = useState(false);
  const [rankedSupports, setRankedSupports] = useState<
    RankedSupportRow[] | null
  >(null);

  useEffect(() => {
    setInspectedGroupId(activeSkillGroupId);
    setRankedSupports(null);
  }, [activeSkillGroupId]);

  const activeSkillId = build.skill_level?.[0] ?? null;
  const activeSkillLevel = build.skill_level?.[1] ?? 20;
  const activeSkillEntry = activeSkillId
    ? catalog?.skillById.get(activeSkillId)
    : undefined;

  const inspectedGroup = useMemo(
    () =>
      skillGroups.find((g) => g.id === inspectedGroupId) ??
      skillGroups.find((g) => g.id === activeSkillGroupId) ??
      skillGroups[0] ??
      null,
    [skillGroups, inspectedGroupId, activeSkillGroupId],
  );
  const isInspectingMainGroup =
    !inspectedGroup || inspectedGroup.id === activeSkillGroupId;

  // Primary gem (first non-support gem, e.g. container skill like Enduring Legacy / Summon Squire / Blasphemy)
  const inspectedNonSupports = useMemo(
    () => (inspectedGroup ? inspectedGroup.gems.filter((g) => !g.isSupport) : []),
    [inspectedGroup],
  );
  const inspectedPrimaryGem: ParsedGemMeta | null =
    inspectedNonSupports[0] ?? inspectedGroup?.gems[0] ?? null;
  const inspectedSocketedSkills: ParsedGemMeta[] = useMemo(
    () => inspectedNonSupports.slice(1),
    [inspectedNonSupports],
  );
  const inspectedSupports: ParsedGemMeta[] = useMemo(
    () => (inspectedGroup ? inspectedGroup.gems.filter((g) => g.isSupport) : []),
    [inspectedGroup],
  );

  const inspectedPrimaryId = inspectedPrimaryGem?.skillId || activeSkillId;
  const inspectedPrimaryEntry = inspectedPrimaryId
    ? catalog?.skillById.get(inspectedPrimaryId)
    : undefined;
  const isMetaContainer = Boolean(
    inspectedPrimaryEntry?.types?.includes("Meta") ||
      inspectedSocketedSkills.length > 0,
  );

  // Buff/aura/banner/curse IDs governed by the inspected group (for aura/buff support routing & ranking)
  const inspectedBuffIds = useMemo(() => {
    if (!inspectedGroup) return [] as string[];
    const ids: string[] = [];
    const seen = new Set<string>();
    for (const g of inspectedGroup.gems) {
      if (g.isSupport || !g.enabled || !g.skillId) continue;
      if (!isBuffLikeSkill(g.skillId, catalog)) continue;
      const eff = canonicalBuffEffectId(g.skillId, catalog);
      if (!seen.has(eff)) {
        seen.add(eff);
        ids.push(eff);
      }
    }
    return ids;
  }, [inspectedGroup, catalog]);
  const isBuffAuraGroup =
    !isInspectingMainGroup && inspectedBuffIds.length > 0;

  // All entries inside the inspected group used for RPN support compatibility
  const groupCompatTargets = useMemo(() => {
    const entries: UiSkillEntry[] = [];
    if (inspectedGroup) {
      for (const g of inspectedGroup.gems) {
        if (g.isSupport || !g.skillId) continue;
        const direct = catalog?.skillById.get(g.skillId);
        if (direct) entries.push(direct);
        const canon = canonicalBuffEffectId(g.skillId, catalog);
        if (canon !== g.skillId) {
          const ce = catalog?.skillById.get(canon);
          if (ce) entries.push(ce);
        }
      }
    } else if (activeSkillEntry) {
      entries.push(activeSkillEntry);
    }
    return entries;
  }, [inspectedGroup, catalog, activeSkillEntry]);

  const isSupportCompatibleWithGroup = (sup: UiSkillEntry): boolean => {
    if (groupCompatTargets.length === 0) return true;
    return groupCompatTargets.some((target) =>
      isSupportCompatibleWithSkill(sup, target),
    );
  };

  const defaultRankMetric: MetricId = useMemo(() => {
    const cDps = evalReport?.metrics.combined_dps ?? 0;
    const mDps = evalReport?.metrics.minion_dps ?? 0;
    if (cDps < 1 && mDps > 0) return "minion_dps";
    return "combined_dps";
  }, [evalReport]);
  const effectiveRankMetric = rankMetric ?? defaultRankMetric;

  const filteredActiveSkills = useMemo(() => {
    const all = catalog?.activeSkills ?? [];
    const q = newSkillQuery.trim().toLowerCase();
    const list = all.filter((s) => {
      if (!q) return Boolean(s.base_id);
      const loc = localizeSkill(s.id).toLowerCase();
      return (
        loc.includes(q) ||
        s.name.toLowerCase().includes(q) ||
        s.id.toLowerCase().includes(q)
      );
    });
    return list.slice(0, 24);
  }, [catalog, newSkillQuery, localizeSkill]);

  const filteredSocketableSkills = useMemo(() => {
    const all = catalog?.activeSkills ?? [];
    const q = socketGemQuery.trim().toLowerCase();
    if (!q) return [];
    return all
      .filter((s) => {
        const loc = localizeSkill(s.id).toLowerCase();
        return (
          loc.includes(q) ||
          s.name.toLowerCase().includes(q) ||
          s.id.toLowerCase().includes(q)
        );
      })
      .slice(0, 20);
  }, [catalog, socketGemQuery, localizeSkill]);

  const inspectedLinkedSet = useMemo(() => {
    if (inspectedGroup) {
      return new Set(inspectedSupports.map((g) => g.skillId));
    }
    return new Set(build.linked_supports ?? []);
  }, [inspectedGroup, inspectedSupports, build.linked_supports]);

  const supportLevelMap = useMemo(
    () => new Map(build.linked_support_levels ?? []),
    [build.linked_support_levels],
  );

  const compatibleSupports = useMemo(() => {
    const all = catalog?.supportSkills ?? [];
    const q = supportQuery.trim().toLowerCase();
    return all
      .filter((s) => {
        if (onlyCompatible && !isSupportCompatibleWithGroup(s)) {
          return false;
        }
        if (!q) return Boolean(s.base_id);
        const loc = localizeSkill(s.id).toLowerCase();
        return (
          loc.includes(q) ||
          s.name.toLowerCase().includes(q) ||
          s.id.toLowerCase().includes(q)
        );
      })
      .slice(0, 48);
  }, [
    catalog,
    supportQuery,
    onlyCompatible,
    groupCompatTargets,
    localizeSkill,
  ]);

  const filteredBuffs = useMemo(() => {
    const all = catalog?.buffSkills ?? [];
    const q = buffQuery.trim().toLowerCase();
    if (!q) return all.slice(0, 12);
    return all
      .filter((s) => {
        const loc = localizeSkill(s.id).toLowerCase();
        return loc.includes(q) || s.name.toLowerCase().includes(q);
      })
      .slice(0, 18);
  }, [catalog, buffQuery, localizeSkill]);

  const filteredMinions = useMemo(() => {
    const all = catalog?.raw.minions ?? [];
    const q = minionQuery.trim().toLowerCase();
    if (!q) return all.slice(0, 12);
    return all
      .filter(
        (m) =>
          m.name.toLowerCase().includes(q) || m.id.toLowerCase().includes(q),
      )
      .slice(0, 20);
  }, [catalog, minionQuery]);

  const handleAddActiveSkill = (entry: UiSkillEntry) => {
    addSkillGroup(entry.id, localizeSkill(entry.id));
    setNewSkillQuery("");
    setRankedSupports(null);
  };

  const handleSocketSkillIntoGroup = (entry: UiSkillEntry) => {
    if (!inspectedGroup) return;
    updateSkillGroup(inspectedGroup.id, (prev) => {
      if (prev.gems.some((g) => g.skillId === entry.id)) return prev;
      return {
        ...prev,
        gems: [
          ...prev.gems,
          {
            skillId: entry.id,
            nameSpec: localizeSkill(entry.id),
            level: 20,
            quality: 0,
            enabled: true,
            statSetIndex: 0,
            isSupport: false,
          },
        ],
      };
    });
    setSocketGemQuery("");
    notify(`${t("skills.addAction")}: ${localizeSkill(entry.id)}`, "positive");
  };

  const handleUpdateGroupGem = (
    gemIndex: number,
    patch: Partial<ParsedGemMeta>,
  ) => {
    if (!inspectedGroup) return;
    updateSkillGroup(inspectedGroup.id, (prev) => ({
      ...prev,
      gems: prev.gems.map((g, idx) => (idx === gemIndex ? { ...g, ...patch } : g)),
    }));
  };

  const handleRemoveGroupGem = (gemIndex: number) => {
    if (!inspectedGroup) return;
    updateSkillGroup(inspectedGroup.id, (prev) => ({
      ...prev,
      gems: prev.gems.filter((_, idx) => idx !== gemIndex),
    }));
  };

  const handleLinkSupport = (supId: string) => {
    if (inspectedGroup) {
      updateSkillGroup(inspectedGroup.id, (prev) => {
        if (prev.gems.some((g) => g.skillId === supId)) return prev;
        return {
          ...prev,
          gems: [
            ...prev.gems,
            {
              skillId: supId,
              nameSpec: localizeSkill(supId),
              level: 1,
              quality: 0,
              enabled: true,
              statSetIndex: 0,
              isSupport: true,
            },
          ],
        };
      });
    } else {
      toggleLinkedSupport(supId);
    }
    notify(`${t("skills.applySupport")}: ${localizeSkill(supId)}`, "positive");
  };

  const handleUnlinkSupport = (supId: string) => {
    if (inspectedGroup) {
      updateSkillGroup(inspectedGroup.id, (prev) => ({
        ...prev,
        gems: prev.gems.filter((g) => g.skillId !== supId),
      }));
    } else {
      toggleLinkedSupport(supId);
    }
  };

  const handleSetSupportLevel = (supId: string, level: number) => {
    const lv = Math.max(1, Math.min(40, level || 1));
    if (inspectedGroup) {
      updateSkillGroup(inspectedGroup.id, (prev) => ({
        ...prev,
        gems: prev.gems.map((g) =>
          g.skillId === supId ? { ...g, level: lv } : g,
        ),
      }));
    } else {
      setLinkedSupportLevel(supId, lv);
    }
  };

  /**
   * Evaluates ALL compatible real GamePack v3 support gems for the inspected skill group:
   * - Buff/Aura/Banner/Curse group: injects `(buffId, sup.id)` into `active_buff_supports`
   *   and evaluates against the build's live main calculation skill (modelling aura/banner/curse/herald
   *   effect, +gem level, +quality, and persistent buff supports like Vitality/Precision/Heightened Curse).
   * - Main active skill group (or standalone active skill): evaluates via `linked_supports`.
   * - Non-main active damage group: evaluates with that group temporarily active via `applySkillGroupToBuild`.
   */
  const handleRankRealSupports = async () => {
    if (!catalog) return;
    const metric = effectiveRankMetric;
    const pool = catalog.supportSkills.filter(
      (s) =>
        Boolean(s.base_id) &&
        !inspectedLinkedSet.has(s.id) &&
        isSupportCompatibleWithGroup(s),
    );

    const baseSpec =
      inspectedGroup && !isInspectingMainGroup && !isBuffAuraGroup
        ? applySkillGroupToBuild(build, inspectedGroup, catalog)
        : cloneBuildSpec(build);

    setRankingSupports(true);
    try {
      const baseRep =
        inspectedGroup && !isInspectingMainGroup && !isBuffAuraGroup
          ? await evalSpec(baseSpec)
          : evalReport ?? (await evalSpec(baseSpec));
      const baseVal = baseRep.metrics[metric] ?? 0;
      const baseUnsup = baseRep.coverage_gate.unsupported.length;

      const results: RankedSupportRow[] = [];
      for (const sup of pool) {
        const spec = cloneBuildSpec(baseSpec);
        if (isBuffAuraGroup) {
          const existing = spec.active_buff_supports ?? [];
          const added: Array<[string, string]> = inspectedBuffIds.map((bf) => [
            bf,
            sup.id,
          ]);
          spec.active_buff_supports = [...existing, ...added];
        } else {
          spec.linked_supports = [...(spec.linked_supports ?? []), sup.id];
        }
        try {
          const rep = await evalSpec(spec);
          const afterVal = rep.metrics[metric] ?? baseVal;
          const delta = afterVal - baseVal;
          const pct = baseVal > 0 ? (delta / baseVal) * 100 : 0;
          const addedUnsupported = Math.max(
            0,
            rep.coverage_gate.unsupported.length - baseUnsup,
          );
          results.push({
            id: sup.id,
            name: localizeSkill(sup.id),
            afterVal,
            delta,
            pct,
            complete: rep.complete,
            addedUnsupported,
          });
        } catch {
          // ignore invalid single candidate
        }
      }
      // Positive gains FIRST (clean before incomplete), then delta descending
      results.sort((a, b) => {
        const aPos = a.delta > 1e-6;
        const bPos = b.delta > 1e-6;
        if (aPos !== bPos) return aPos ? -1 : 1;
        if (aPos && bPos) {
          if (Math.abs(b.delta - a.delta) > 1e-6) return b.delta - a.delta;
        }
        if ((a.addedUnsupported === 0) !== (b.addedUnsupported === 0)) {
          return a.addedUnsupported === 0 ? -1 : 1;
        }
        return b.delta - a.delta;
      });
      setRankedSupports(results.slice(0, 15));
    } finally {
      setRankingSupports(false);
    }
  };

  /* ── Empty State (building a brand-new BD from scratch) ── */
  if (!activeSkillId && skillGroups.length === 0) {
    return (
      <div className="max-w-3xl mx-auto py-8 space-y-5">
        <div className="space-y-1">
          <h1 className="text-xl font-semibold text-fg">
            {t("skills.emptyTitle")}
          </h1>
          <p className="text-xs text-muted">{t("skills.emptyDesc")}</p>
        </div>

        <div className="rounded-app border border-border bg-surface p-4 space-y-3">
          <div className="relative">
            <SearchIcon className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
            <Input
              value={newSkillQuery}
              onValueChange={setNewSkillQuery}
              placeholder={t("skills.searchActive")}
              className="pl-8"
            />
          </div>
          <div className="grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 gap-2 max-h-[26rem] overflow-y-auto">
            {filteredActiveSkills.map((sk) => {
              const sprite = resolveSkillSprite(manifest, sk.id, sk.base_id);
              return (
                <button
                  key={sk.id}
                  type="button"
                  onClick={() => handleAddActiveSkill(sk)}
                  className="flex items-center gap-2.5 rounded-app-sm border border-border bg-bg/60 px-2.5 py-2 text-left hover:border-primary/60 hover:bg-surface-raised cursor-pointer transition-colors"
                >
                  {sprite ? (
                    <ArtSprite
                      manifest={manifest}
                      frame={sprite}
                      size={26}
                      className="shrink-0 rounded-[3px]"
                    />
                  ) : null}
                  <div className="min-w-0">
                    <div className="text-xs font-medium text-fg truncate">
                      {localizeSkill(sk.id)}
                    </div>
                    <div className="text-[10px] text-muted truncate">
                      {(sk.types ?? []).slice(0, 3).join(" · ")}
                    </div>
                  </div>
                </button>
              );
            })}
          </div>
        </div>
      </div>
    );
  }

  const inspectedSprite = resolveSkillSprite(
    manifest,
    inspectedPrimaryId ?? undefined,
    inspectedPrimaryEntry?.base_id,
  );
  const activeBuffMap = new Map(build.active_buffs ?? []);
  const inspectedSupportList: Array<{
    skillId: string;
    level: number;
    enabled: boolean;
    gemIndex: number | null;
  }> = inspectedGroup
    ? inspectedGroup.gems
        .map((g, idx) => ({ g, idx }))
        .filter(({ g }) => g.isSupport && Boolean(g.skillId))
        .map(({ g, idx }) => ({
          skillId: g.skillId,
          level: g.level,
          enabled: g.enabled,
          gemIndex: idx,
        }))
    : (build.linked_supports ?? []).map((supId) => ({
        skillId: supId,
        level: supportLevelMap.get(supId) ?? 1,
        enabled: true,
        gemIndex: null,
      }));

  const primaryGemIdx = inspectedGroup
    ? inspectedGroup.gems.findIndex((g) => !g.isSupport)
    : -1;
  const headerMetricId: MetricId =
    (evalReport?.metrics.combined_dps ?? 0) < 1 &&
    (evalReport?.metrics.minion_dps ?? 0) > 0
      ? "minion_dps"
      : "combined_dps";

  return (
    <div className="space-y-5">
      <div className="border-b border-border pb-3.5 flex flex-wrap items-end justify-between gap-3">
        <div>
          <h1 className="text-xl font-semibold text-fg tracking-tight">
            {t("skills.title")}
          </h1>
          <p className="text-xs text-muted mt-1">{t("skills.description")}</p>
        </div>
      </div>

      {/* 2-column Master-Detail Layout */}
      <div className="grid grid-cols-1 xl:grid-cols-[20rem_minmax(0,1fr)] 2xl:grid-cols-[22rem_minmax(0,1fr)] gap-5 items-start">
        {/* Left: Skill Groups List + Buffs + Minion */}
        <div className="space-y-4 min-w-0">
          {/* Add Skill Group Search */}
          <div className="rounded-app border border-border bg-surface p-3 space-y-2">
            <div className="relative">
              <SearchIcon className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
              <Input
                value={newSkillQuery}
                onValueChange={setNewSkillQuery}
                placeholder={t("skills.addGroupPlaceholder")}
                className="pl-8"
              />
            </div>
            {newSkillQuery.trim().length > 0 ? (
              <div className="max-h-56 overflow-y-auto divide-y divide-border rounded-app-sm border border-border bg-bg">
                {filteredActiveSkills.map((sk) => {
                  const sprite = resolveSkillSprite(manifest, sk.id, sk.base_id);
                  return (
                    <button
                      key={sk.id}
                      type="button"
                      onClick={() => handleAddActiveSkill(sk)}
                      className="w-full flex items-center gap-2 px-2.5 py-2 text-left text-xs hover:bg-surface-raised cursor-pointer"
                    >
                      {sprite ? (
                        <ArtSprite manifest={manifest} frame={sprite} size={20} />
                      ) : null}
                      <span className="truncate flex-1 text-fg">
                        {localizeSkill(sk.id)}
                      </span>
                      <PlusIcon className="size-3.5 text-primary shrink-0" />
                    </button>
                  );
                })}
              </div>
            ) : null}

            {/* Skill Groups */}
            <div className="divide-y divide-border">
              {skillGroups.length > 0 ? (
                skillGroups.map((grp) => {
                  const nonSupGems = grp.gems.filter((g) => !g.isSupport);
                  const mainGem = nonSupGems[0] ?? grp.gems[0];
                  const extraActiveCount = Math.max(
                    0,
                    nonSupGems.filter((g) => g.enabled).length - 1,
                  );
                  const supCount = grp.gems.filter(
                    (g) => g.isSupport && g.enabled,
                  ).length;
                  const isMainCalc = grp.id === activeSkillGroupId;
                  const isInspected = grp.id === inspectedGroup?.id;
                  const skEntry = mainGem?.skillId
                    ? catalog?.skillById.get(mainGem.skillId)
                    : undefined;
                  const sprite = resolveSkillSprite(
                    manifest,
                    mainGem?.skillId,
                    skEntry?.base_id,
                  );

                  const metaParts: string[] = [`Lv.${mainGem?.level ?? 20}`];
                  if (extraActiveCount > 0) {
                    metaParts.push(
                      `${extraActiveCount} ${
                        locale === "zh-TW"
                          ? "技"
                          : locale === "en"
                            ? "gem"
                            : "技"
                      }`,
                    );
                  }
                  metaParts.push(
                    `${supCount} ${
                      locale === "zh-TW" ? "輔" : locale === "en" ? "sup" : "辅"
                    }`,
                  );
                  if (grp.slot) {
                    metaParts.push(
                      t("skills.grantedBy", {
                        slot: SLOT_LABEL_KEYS[grp.slot]
                          ? t(SLOT_LABEL_KEYS[grp.slot]!)
                          : grp.slot,
                      }),
                    );
                  } else if (grp.source?.startsWith("Tree:")) {
                    metaParts.push(t("skills.grantedByTree"));
                  }

                  return (
                    <div
                      key={grp.id}
                      className={`py-2.5 px-2 -mx-2 rounded-app-sm flex items-center gap-2 transition-colors ${
                        isInspected
                          ? "bg-accent/65 border border-primary/40"
                          : "hover:bg-surface-raised/60"
                      }`}
                    >
                      <button
                        type="button"
                        onClick={() => selectSkillGroup(grp.id)}
                        title={
                          isMainCalc
                            ? t("skills.activeBadge")
                            : t("skills.setAsMain")
                        }
                        className={
                          isMainCalc
                            ? "text-primary shrink-0 cursor-pointer"
                            : "text-muted hover:text-primary shrink-0 cursor-pointer"
                        }
                      >
                        <StarIcon
                          className="size-3.5"
                          fill={isMainCalc ? "currentColor" : "none"}
                        />
                      </button>

                      <button
                        type="button"
                        onClick={() => {
                          setInspectedGroupId(grp.id);
                          setRankedSupports(null);
                        }}
                        className="flex items-center gap-2 min-w-0 flex-1 text-left cursor-pointer"
                      >
                        {sprite ? (
                          <ArtSprite
                            manifest={manifest}
                            frame={sprite}
                            size={24}
                            className="shrink-0 rounded-[3px]"
                          />
                        ) : null}
                        <div className="min-w-0 flex-1">
                          <div className="text-xs font-semibold text-fg truncate">
                            {mainGem?.skillId
                              ? localizeSkill(mainGem.skillId)
                              : mainGem?.nameSpec || grp.label || grp.id}
                          </div>
                          <div className="text-[11px] text-muted truncate">
                            {metaParts.join(" · ")}
                          </div>
                        </div>
                      </button>

                      <button
                        type="button"
                        onClick={() => toggleSkillGroupEnabled(grp.id)}
                        className={`text-[10px] px-1.5 py-0.5 rounded border cursor-pointer ${
                          grp.enabled
                            ? "border-positive/40 text-positive bg-positive-bg/50"
                            : "border-border text-muted"
                        }`}
                      >
                        {grp.enabled ? "ON" : "OFF"}
                      </button>
                      <button
                        type="button"
                        onClick={() => removeSkillGroup(grp.id)}
                        aria-label={t("skills.remove")}
                        className="text-muted hover:text-negative cursor-pointer"
                      >
                        <Trash2Icon className="size-3.5" />
                      </button>
                    </div>
                  );
                })
              ) : activeSkillId ? (
                <div className="py-2 flex items-center gap-2 text-xs">
                  <StarIcon
                    className="size-3.5 text-primary shrink-0"
                    fill="currentColor"
                  />
                  {inspectedSprite ? (
                    <ArtSprite
                      manifest={manifest}
                      frame={inspectedSprite}
                      size={22}
                    />
                  ) : null}
                  <span className="font-semibold text-fg truncate">
                    {localizeSkill(activeSkillId)}
                  </span>
                </div>
              ) : null}
            </div>
          </div>

          {/* Buffs / Auras / Curses */}
          <section className="rounded-app border border-border bg-surface p-3 space-y-2.5">
            <h2 className="text-xs font-semibold text-fg">
              {t("skills.buffsTitle", { count: build.active_buffs?.length ?? 0 })}
            </h2>
            <Input
              value={buffQuery}
              onValueChange={setBuffQuery}
              placeholder={t("skills.searchBuff")}
            />
            {(build.active_buffs?.length ?? 0) > 0 ? (
              <div className="space-y-1.5">
                {(build.active_buffs ?? []).map(([buffId, lv]) => (
                  <div
                    key={buffId}
                    className="flex items-center justify-between gap-2 rounded-app-sm border border-primary/35 bg-accent/40 px-2 py-1.5 text-xs"
                  >
                    <span className="truncate font-medium text-fg">
                      {localizeSkill(buffId)}
                    </span>
                    <div className="flex items-center gap-1.5 shrink-0">
                      <input
                        type="number"
                        min={1}
                        max={40}
                        value={lv}
                        onChange={(e) =>
                          setActiveBuffLevel(buffId, Number(e.target.value) || 20)
                        }
                        className="w-12 h-6 rounded border border-border bg-bg px-1 text-center text-xs tabular-nums"
                      />
                      <button
                        type="button"
                        onClick={() => toggleActiveBuff(buffId)}
                        className="text-muted hover:text-negative cursor-pointer"
                        aria-label={t("skills.remove")}
                      >
                        <Trash2Icon className="size-3.5" />
                      </button>
                    </div>
                  </div>
                ))}
              </div>
            ) : null}

            {buffQuery.trim() ? (
              <div className="max-h-40 overflow-y-auto divide-y divide-border rounded-app-sm border border-border bg-bg">
                {filteredBuffs.map((b) => {
                  const on = activeBuffMap.has(b.id);
                  return (
                    <button
                      key={b.id}
                      type="button"
                      onClick={() => toggleActiveBuff(b.id, 20)}
                      className="w-full flex items-center justify-between gap-2 px-2.5 py-1.5 text-xs text-left hover:bg-surface-raised cursor-pointer"
                    >
                      <span className="truncate text-fg">{localizeSkill(b.id)}</span>
                      <span className={on ? "text-positive" : "text-primary"}>
                        {on ? "✓" : "+"}
                      </span>
                    </button>
                  );
                })}
              </div>
            ) : null}
          </section>

          {/* Minion Picker */}
          <section className="rounded-app border border-border bg-surface p-3 space-y-2.5">
            <h2 className="text-xs font-semibold text-fg">
              {t("skills.minionsTitle")}
            </h2>
            {build.active_minion ? (
              <div className="flex items-center justify-between gap-2 rounded-app-sm border border-primary/35 bg-accent/40 px-2.5 py-2 text-xs">
                <div className="min-w-0">
                  <div className="font-medium text-fg truncate">
                    {localizeMinion(
                      build.active_minion[0],
                      catalog?.minionById.get(build.active_minion[0])?.name ??
                        build.active_minion[0],
                    )}
                  </div>
                  <div className="text-[11px] text-muted">
                    Lv.{build.active_minion[1]} · #{build.active_minion[2]}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => setActiveMinion(null)}
                  className="text-muted hover:text-negative cursor-pointer"
                >
                  <Trash2Icon className="size-3.5" />
                </button>
              </div>
            ) : (
              <p className="text-[11px] text-muted">{t("skills.minionNone")}</p>
            )}
            <Input
              value={minionQuery}
              onValueChange={setMinionQuery}
              placeholder={t("skills.searchMinion")}
            />
            {minionQuery.trim() ? (
              <div className="max-h-40 overflow-y-auto divide-y divide-border rounded-app-sm border border-border bg-bg">
                {filteredMinions.map((m) => (
                  <button
                    key={m.id}
                    type="button"
                    onClick={() => {
                      setActiveMinion([m.id, activeSkillLevel, 1]);
                      setMinionQuery("");
                    }}
                    className="w-full flex items-center justify-between gap-2 px-2.5 py-1.5 text-xs text-left hover:bg-surface-raised cursor-pointer"
                  >
                    <span className="truncate text-fg">
                      {localizeMinion(m.id, m.name)}
                    </span>
                    <PlusIcon className="size-3 text-primary shrink-0" />
                  </button>
                ))}
              </div>
            ) : null}
          </section>
        </div>

        {/* Right: Inspected Skill Group Editor + Socketed Gems + Linked Supports + Real Support Optimizer */}
        <div className="space-y-5 min-w-0">
          <section className="rounded-app border border-border bg-surface p-4 space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex items-center gap-3 min-w-0">
                {inspectedSprite ? (
                  <ArtSprite
                    manifest={manifest}
                    frame={inspectedSprite}
                    size={40}
                    className="shrink-0 rounded-app-sm border border-border bg-bg p-0.5"
                  />
                ) : null}
                <div className="min-w-0">
                  <div className="flex flex-wrap items-center gap-2">
                    <h2 className="text-base font-semibold text-fg truncate">
                      {inspectedPrimaryId
                        ? localizeSkill(inspectedPrimaryId)
                        : t("overview.diagNoSkill")}
                    </h2>
                    {isInspectingMainGroup ? (
                      <Badge variant="primary">{t("skills.activeBadge")}</Badge>
                    ) : inspectedGroup ? (
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={() => selectSkillGroup(inspectedGroup.id)}
                      >
                        <StarIcon className="size-3" />
                        {t("skills.setAsMain")}
                      </Button>
                    ) : null}
                    {inspectedGroup?.slot ? (
                      <Badge variant="neutral">
                        {t("skills.grantedBy", {
                          slot: SLOT_LABEL_KEYS[inspectedGroup.slot]
                            ? t(SLOT_LABEL_KEYS[inspectedGroup.slot]!)
                            : inspectedGroup.slot,
                        })}
                      </Badge>
                    ) : inspectedGroup?.source?.startsWith("Tree:") ? (
                      <Badge variant="neutral">{t("skills.grantedByTree")}</Badge>
                    ) : null}
                  </div>
                  {inspectedPrimaryEntry?.types ? (
                    <div className="text-[11px] text-muted mt-0.5 truncate">
                      {inspectedPrimaryEntry.types
                        .filter((tp) => tp in SKILL_TAG_LABELS)
                        .slice(0, 8)
                        .map((tp) => {
                          const entry = SKILL_TAG_LABELS[tp]!;
                          return locale === "zh-CN"
                            ? entry[1]
                            : locale === "zh-TW"
                              ? entry[2]
                              : entry[0];
                        })
                        .join(" · ")}
                    </div>
                  ) : null}
                </div>
              </div>

              <div className="text-right tabular-nums">
                <div className="text-[11px] text-muted">
                  {activeSkillId && !isInspectingMainGroup
                    ? `${localizeSkill(activeSkillId)} · ${t(`metric.${headerMetricId}` as TranslationKey)}`
                    : t(`metric.${headerMetricId}` as TranslationKey)}
                </div>
                <div className="text-xl font-bold text-primary leading-tight">
                  {formatMetricValue(
                    headerMetricId,
                    evalReport?.metrics[headerMetricId],
                  )}
                </div>
              </div>
            </div>

            {/* Level / Quality / StatSet controls for the primary gem */}
            {inspectedPrimaryId ? (
              <div className="grid grid-cols-3 gap-3 pt-2 border-t border-border max-w-md">
                <label className="flex flex-col gap-1 text-xs text-muted">
                  <span>{t("skills.level")}</span>
                  <Input
                    type="number"
                    min={1}
                    max={40}
                    value={String(
                      inspectedPrimaryGem?.level ?? activeSkillLevel,
                    )}
                    onValueChange={(v) => {
                      const lv = Math.max(1, Math.min(40, Number(v) || 1));
                      if (inspectedGroup && primaryGemIdx >= 0) {
                        handleUpdateGroupGem(primaryGemIdx, { level: lv });
                      } else if (activeSkillId) {
                        setMainSkill(activeSkillId, lv);
                      }
                    }}
                  />
                </label>

                <label className="flex flex-col gap-1 text-xs text-muted">
                  <span>{t("skills.quality")}</span>
                  <Input
                    type="number"
                    min={0}
                    max={30}
                    value={String(
                      inspectedPrimaryGem?.quality ?? build.skill_quality ?? 0,
                    )}
                    onValueChange={(v) => {
                      const q = Math.max(0, Math.min(30, Number(v) || 0));
                      if (inspectedGroup && primaryGemIdx >= 0) {
                        handleUpdateGroupGem(primaryGemIdx, { quality: q });
                      } else {
                        setSkillQuality(q);
                      }
                    }}
                  />
                </label>

                <label className="flex flex-col gap-1 text-xs text-muted">
                  <span>{t("skills.statSet")}</span>
                  <Input
                    type="number"
                    min={0}
                    max={5}
                    value={String(
                      inspectedPrimaryGem?.statSetIndex ??
                        build.skill_set_index ??
                        0,
                    )}
                    onValueChange={(v) => {
                      const idx = Math.max(0, Math.min(5, Number(v) || 0));
                      if (inspectedGroup && primaryGemIdx >= 0) {
                        handleUpdateGroupGem(primaryGemIdx, {
                          statSetIndex: idx,
                        });
                      } else {
                        setSkillSetIndex(idx);
                      }
                    }}
                  />
                </label>
              </div>
            ) : null}

            {/* Socketed Active / Aura / Banner / Curse Gems inside Meta / Container / Multi-Skill Groups */}
            {inspectedGroup && isMetaContainer ? (
              <div className="pt-3 border-t border-border space-y-2.5">
                <div className="flex items-center justify-between gap-2">
                  <h3 className="text-xs font-semibold text-fg">
                    {t("skills.socketedSkillsTitle", {
                      count: inspectedSocketedSkills.length,
                    })}
                  </h3>
                </div>

                {inspectedSocketedSkills.length > 0 ? (
                  <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
                    {inspectedGroup.gems.map((gem, idx) => {
                      if (gem.isSupport || idx === primaryGemIdx) return null;
                      const canonId = canonicalBuffEffectId(
                        gem.skillId,
                        catalog,
                      );
                      const entry =
                        catalog?.skillById.get(gem.skillId) ??
                        catalog?.skillById.get(canonId);
                      const sprite = resolveSkillSprite(
                        manifest,
                        gem.skillId,
                        entry?.base_id,
                      );
                      const roleKey = gemRoleKey(entry);
                      const isBuff = isBuffLikeSkill(gem.skillId, catalog);
                      return (
                        <div
                          key={`${gem.skillId}-${idx}`}
                          className={`flex items-center justify-between gap-2 rounded-app-sm border px-2.5 py-2 ${
                            gem.enabled
                              ? "border-primary/35 bg-accent/25"
                              : "border-border bg-bg/40 opacity-60"
                          }`}
                        >
                          <div className="flex items-center gap-2 min-w-0">
                            {sprite ? (
                              <ArtSprite
                                manifest={manifest}
                                frame={sprite}
                                size={24}
                                className="shrink-0 rounded-[3px]"
                              />
                            ) : null}
                            <div className="min-w-0">
                              <div className="flex items-center gap-1.5">
                                <span className="text-xs font-medium text-fg truncate">
                                  {gem.skillId
                                    ? localizeSkill(gem.skillId)
                                    : gem.nameSpec}
                                </span>
                                <Badge variant={isBuff ? "primary" : "neutral"}>
                                  {t(roleKey)}
                                </Badge>
                              </div>
                              <div className="text-[11px] text-muted">
                                Lv.{gem.level}
                                {gem.quality > 0 ? ` · Q${gem.quality}%` : ""}
                              </div>
                            </div>
                          </div>

                          <div className="flex items-center gap-1.5 shrink-0">
                            <input
                              type="number"
                              min={1}
                              max={40}
                              value={gem.level}
                              title={t("skills.level")}
                              onChange={(e) =>
                                handleUpdateGroupGem(idx, {
                                  level: Math.max(
                                    1,
                                    Math.min(40, Number(e.target.value) || 1),
                                  ),
                                })
                              }
                              className="w-11 h-6 rounded border border-border bg-surface px-1 text-center text-xs tabular-nums"
                            />
                            <input
                              type="number"
                              min={0}
                              max={30}
                              value={gem.quality}
                              title={t("skills.quality")}
                              onChange={(e) =>
                                handleUpdateGroupGem(idx, {
                                  quality: Math.max(
                                    0,
                                    Math.min(30, Number(e.target.value) || 0),
                                  ),
                                })
                              }
                              className="w-11 h-6 rounded border border-border bg-surface px-1 text-center text-xs tabular-nums"
                            />
                            <button
                              type="button"
                              onClick={() =>
                                handleUpdateGroupGem(idx, {
                                  enabled: !gem.enabled,
                                })
                              }
                              className={`text-[10px] px-1.5 py-0.5 rounded border cursor-pointer ${
                                gem.enabled
                                  ? "border-positive/40 text-positive bg-positive-bg/50"
                                  : "border-border text-muted"
                              }`}
                            >
                              {gem.enabled ? "ON" : "OFF"}
                            </button>
                            <button
                              type="button"
                              onClick={() => handleRemoveGroupGem(idx)}
                              aria-label={t("skills.remove")}
                              className="text-muted hover:text-negative cursor-pointer"
                            >
                              <Trash2Icon className="size-3.5" />
                            </button>
                          </div>
                        </div>
                      );
                    })}
                  </div>
                ) : null}

                {/* Add another socketed active/aura/banner/curse gem into this container group */}
                <div className="space-y-1.5">
                  <div className="relative">
                    <SearchIcon className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
                    <Input
                      value={socketGemQuery}
                      onValueChange={setSocketGemQuery}
                      placeholder={t("skills.searchSocketedSkill")}
                      className="pl-8"
                    />
                  </div>
                  {socketGemQuery.trim().length > 0 ? (
                    <div className="max-h-48 overflow-y-auto grid grid-cols-1 sm:grid-cols-2 gap-1.5 rounded-app-sm border border-border bg-bg p-2">
                      {filteredSocketableSkills.map((sk) => {
                        const sprite = resolveSkillSprite(
                          manifest,
                          sk.id,
                          sk.base_id,
                        );
                        return (
                          <button
                            key={sk.id}
                            type="button"
                            onClick={() => handleSocketSkillIntoGroup(sk)}
                            className="flex items-center gap-2 rounded-app-sm border border-border/70 bg-surface px-2 py-1.5 text-left text-xs hover:border-primary/50 cursor-pointer"
                          >
                            {sprite ? (
                              <ArtSprite
                                manifest={manifest}
                                frame={sprite}
                                size={20}
                              />
                            ) : null}
                            <span className="truncate flex-1 text-fg">
                              {localizeSkill(sk.id)}
                            </span>
                            <PlusIcon className="size-3 text-primary shrink-0" />
                          </button>
                        );
                      })}
                    </div>
                  ) : null}
                </div>
              </div>
            ) : null}

            {/* Linked Supports */}
            <div className="pt-3 border-t border-border space-y-2.5">
              <div className="flex items-center justify-between gap-2">
                <h3 className="text-xs font-semibold text-fg">
                  {t("skills.supportsTitle", {
                    count: inspectedSupportList.length,
                  })}
                </h3>
                <label className="inline-flex items-center gap-1.5 text-xs text-muted cursor-pointer">
                  <input
                    type="checkbox"
                    checked={onlyCompatible}
                    onChange={(e) => setOnlyCompatible(e.target.checked)}
                    className="accent-[var(--primary)]"
                  />
                  <span>{t("skills.onlyCompatible")}</span>
                </label>
              </div>

              {inspectedSupportList.length === 0 ? (
                <p className="text-xs text-muted">{t("skills.supportsEmpty")}</p>
              ) : (
                <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
                  {inspectedSupportList.map((sup) => {
                    const entry = catalog?.skillById.get(sup.skillId);
                    const sprite = resolveSkillSprite(
                      manifest,
                      sup.skillId,
                      entry?.base_id,
                    );
                    return (
                      <div
                        key={`${sup.skillId}-${sup.gemIndex ?? "m"}`}
                        className={`flex items-center justify-between gap-2 rounded-app-sm border border-border px-2.5 py-2 ${
                          sup.enabled ? "bg-bg/60" : "bg-bg/30 opacity-60"
                        }`}
                      >
                        <div className="flex items-center gap-2 min-w-0">
                          {sprite ? (
                            <ArtSprite
                              manifest={manifest}
                              frame={sprite}
                              size={24}
                              className="shrink-0 rounded-[3px]"
                            />
                          ) : null}
                          <div className="min-w-0">
                            <div className="text-xs font-medium text-fg truncate">
                              {localizeSkill(sup.skillId)}
                            </div>
                            {entry?.support_text ? (
                              <div className="text-[11px] text-muted truncate">
                                {translateSupport(
                                  sup.skillId,
                                  entry.support_text,
                                )}
                              </div>
                            ) : null}
                          </div>
                        </div>
                        <div className="flex items-center gap-1.5 shrink-0">
                          <input
                            type="number"
                            min={1}
                            max={30}
                            value={sup.level}
                            onChange={(e) =>
                              handleSetSupportLevel(
                                sup.skillId,
                                Number(e.target.value) || 1,
                              )
                            }
                            className="w-11 h-6 rounded border border-border bg-surface px-1 text-center text-xs tabular-nums"
                          />
                          {sup.gemIndex !== null ? (
                            <button
                              type="button"
                              onClick={() =>
                                handleUpdateGroupGem(sup.gemIndex!, {
                                  enabled: !sup.enabled,
                                })
                              }
                              className={`text-[10px] px-1.5 py-0.5 rounded border cursor-pointer ${
                                sup.enabled
                                  ? "border-positive/40 text-positive bg-positive-bg/50"
                                  : "border-border text-muted"
                              }`}
                            >
                              {sup.enabled ? "ON" : "OFF"}
                            </button>
                          ) : null}
                          <button
                            type="button"
                            onClick={() => handleUnlinkSupport(sup.skillId)}
                            aria-label={t("skills.remove")}
                            className="text-muted hover:text-negative cursor-pointer"
                          >
                            <Trash2Icon className="size-3.5" />
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}

              {/* Add Support Search */}
              <div className="space-y-2 pt-1">
                <div className="relative">
                  <SearchIcon className="size-3.5 text-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
                  <Input
                    value={supportQuery}
                    onValueChange={setSupportQuery}
                    placeholder={t("skills.searchSupport")}
                    className="pl-8"
                  />
                </div>
                {supportQuery.trim().length > 0 ? (
                  <div className="max-h-52 overflow-y-auto grid grid-cols-1 sm:grid-cols-2 gap-1.5 rounded-app-sm border border-border bg-bg p-2">
                    {compatibleSupports.map((sup) => {
                      const linked = inspectedLinkedSet.has(sup.id);
                      const sprite = resolveSkillSprite(
                        manifest,
                        sup.id,
                        sup.base_id,
                      );
                      return (
                        <button
                          key={sup.id}
                          type="button"
                          disabled={linked}
                          onClick={() => {
                            handleLinkSupport(sup.id);
                            setSupportQuery("");
                          }}
                          className="flex items-center gap-2 rounded-app-sm border border-border/70 bg-surface px-2 py-1.5 text-left text-xs hover:border-primary/50 disabled:opacity-45 cursor-pointer"
                        >
                          {sprite ? (
                            <ArtSprite
                              manifest={manifest}
                              frame={sprite}
                              size={20}
                            />
                          ) : null}
                          <span className="truncate flex-1 text-fg">
                            {localizeSkill(sup.id)}
                          </span>
                          <span className="text-primary text-[11px] shrink-0">
                            {linked ? "✓" : "+"}
                          </span>
                        </button>
                      );
                    })}
                  </div>
                ) : null}
              </div>
            </div>
          </section>

          {/* Real Catalog Support Gem Optimizer */}
          <section className="rounded-app border border-border bg-surface p-4 space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="min-w-0 flex-1">
                <h2 className="text-sm font-semibold text-fg flex items-center gap-1.5">
                  <SparklesIcon
                    className="size-4 text-primary"
                    aria-hidden="true"
                  />
                  {t("skills.plannerTitle")}
                </h2>
                <p className="text-xs text-muted mt-0.5">
                  {isBuffAuraGroup
                    ? t("skills.plannerAuraHint")
                    : t("skills.plannerMainHint")}
                </p>
              </div>
              <div className="flex items-center gap-2 shrink-0">
                <select
                  aria-label={t("items.targetMetric")}
                  value={effectiveRankMetric}
                  onChange={(e) => {
                    setRankMetric(e.target.value as MetricId);
                    setRankedSupports(null);
                  }}
                  className="h-[var(--control-h)] rounded-app-sm border border-border bg-bg px-2 text-xs text-fg"
                >
                  {SUPPORT_RANK_METRICS.map((m) => (
                    <option key={m} value={m}>
                      {t(`metric.${m}` as TranslationKey)}
                    </option>
                  ))}
                </select>
                <Button
                  variant="primary"
                  size="sm"
                  disabled={rankingSupports || !inspectedPrimaryId}
                  onClick={() => void handleRankRealSupports()}
                >
                  {rankingSupports ? (
                    <LoaderCircleIcon className="size-3.5 animate-spin" />
                  ) : null}
                  {rankingSupports ? t("skills.ranking") : t("skills.rankAction")}
                </Button>
              </div>
            </div>

            {rankedSupports && rankedSupports.length > 0 ? (
              <div className="overflow-x-auto rounded-app-sm border border-border">
                <table className="w-full border-collapse text-xs">
                  <thead className="bg-surface-raised text-muted">
                    <tr className="border-b border-border text-left">
                      <th className="py-2 px-2.5 font-medium w-8">#</th>
                      <th className="py-2 px-2.5 font-medium">
                        {t("plan.colCandidate")}
                      </th>
                      <th className="py-2 px-2.5 font-medium text-right">
                        {t("plan.colValue")}
                      </th>
                      <th className="py-2 px-2.5 font-medium text-right">
                        {t("plan.colDelta")}
                      </th>
                      <th className="py-2 px-2.5 font-medium">
                        {t("plan.colStatus")}
                      </th>
                      <th className="py-2 px-2.5 font-medium text-right">
                        {t("plan.colAction")}
                      </th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-border bg-surface">
                    {rankedSupports.map((row, idx) => (
                      <tr
                        key={row.id}
                        className="h-[var(--row-h)] hover:bg-surface-raised/60"
                      >
                        <td className="px-2.5 font-mono text-muted">
                          {idx + 1}
                        </td>
                        <td className="px-2.5 font-medium text-fg">
                          {row.name}
                        </td>
                        <td className="px-2.5 text-right font-mono tabular-nums">
                          {formatMetricValue(effectiveRankMetric, row.afterVal)}
                        </td>
                        <td
                          className={`px-2.5 text-right font-mono tabular-nums font-medium ${
                            row.delta > 0
                              ? "text-positive"
                              : row.delta < 0
                                ? "text-negative"
                                : "text-muted"
                          }`}
                        >
                          {formatDelta(row.delta, effectiveRankMetric)}{" "}
                          <span className="opacity-80">
                            ({formatPct(row.pct)})
                          </span>
                        </td>
                        <td className="px-2.5">
                          {row.complete ? (
                            <Badge variant="positive">
                              <CheckCircle2Icon className="size-3" />
                              {t("plan.complete")}
                            </Badge>
                          ) : row.addedUnsupported === 0 ? (
                            <Badge variant="positive">
                              <CheckCircle2Icon className="size-3" />
                              {t("tree.deltaClean")}
                            </Badge>
                          ) : (
                            <Badge variant="warning">
                              <AlertTriangleIcon className="size-3" />
                              {t("tree.addsUnsupported", {
                                count: row.addedUnsupported,
                              })}
                            </Badge>
                          )}
                        </td>
                        <td className="px-2.5 text-right">
                          <Button
                            size="sm"
                            variant="outline"
                            disabled={inspectedLinkedSet.has(row.id)}
                            onClick={() => handleLinkSupport(row.id)}
                          >
                            {t("skills.applySupport")}
                          </Button>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            ) : rankedSupports && rankedSupports.length === 0 ? (
              <p className="text-xs text-muted">{t("skills.plannerNoGain")}</p>
            ) : null}
          </section>
        </div>
      </div>
    </div>
  );
}
