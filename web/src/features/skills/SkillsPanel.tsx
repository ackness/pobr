import { useMemo, useState } from "react";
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
import { useBuild } from "../../engine/BuildProvider";
import { isSupportCompatibleWithSkill } from "../../engine/catalog";
import { formatDelta, formatMetricValue, formatPct } from "../../engine/format";
import { cloneBuildSpec } from "../../engine/presets";
import type { UiSkillEntry } from "../../engine/types";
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

interface RankedSupportRow {
  id: string;
  name: string;
  afterDps: number;
  delta: number;
  pct: number;
  complete: boolean;
  addedUnsupported: number;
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

  const [newSkillQuery, setNewSkillQuery] = useState("");
  const [supportQuery, setSupportQuery] = useState("");
  const [onlyCompatible, setOnlyCompatible] = useState(true);
  const [buffQuery, setBuffQuery] = useState("");
  const [minionQuery, setMinionQuery] = useState("");
  const [rankingSupports, setRankingSupports] = useState(false);
  const [rankedSupports, setRankedSupports] = useState<RankedSupportRow[] | null>(
    null,
  );

  const activeSkillId = build.skill_level?.[0] ?? null;
  const activeSkillLevel = build.skill_level?.[1] ?? 20;
  const activeSkillEntry = activeSkillId
    ? catalog?.skillById.get(activeSkillId)
    : undefined;
  const selectedGroup =
    skillGroups.find((g) => g.id === activeSkillGroupId) ?? null;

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

  const linkedSet = useMemo(
    () => new Set(build.linked_supports ?? []),
    [build.linked_supports],
  );
  const supportLevelMap = useMemo(
    () => new Map(build.linked_support_levels ?? []),
    [build.linked_support_levels],
  );

  const compatibleSupports = useMemo(() => {
    const all = catalog?.supportSkills ?? [];
    const q = supportQuery.trim().toLowerCase();
    return all
      .filter((s) => {
        if (onlyCompatible && !isSupportCompatibleWithSkill(s, activeSkillEntry)) {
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
      .slice(0, 40);
  }, [catalog, supportQuery, onlyCompatible, activeSkillEntry, localizeSkill]);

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

  const handleLinkSupport = (supId: string) => {
    if (selectedGroup) {
      updateSkillGroup(selectedGroup.id, (prev) => {
        if (prev.gems.some((g) => g.skillId === supId)) return prev;
        return {
          ...prev,
          gems: [
            ...prev.gems,
            {
              skillId: supId,
              nameSpec: localizeSkill(supId),
              level: 20,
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
    if (selectedGroup) {
      updateSkillGroup(selectedGroup.id, (prev) => ({
        ...prev,
        gems: prev.gems.filter((g) => g.skillId !== supId),
      }));
    } else {
      toggleLinkedSupport(supId);
    }
  };

  const handleSetSupportLevel = (supId: string, level: number) => {
    const lv = Math.max(1, Math.min(40, level || 1));
    if (selectedGroup) {
      updateSkillGroup(selectedGroup.id, (prev) => ({
        ...prev,
        gems: prev.gems.map((g) =>
          g.skillId === supId ? { ...g, level: lv } : g,
        ),
      }));
    } else {
      setLinkedSupportLevel(supId, lv);
    }
  };

  /** Evaluates top compatible real GamePack v3 support gems against the active skill. */
  const handleRankRealSupports = async () => {
    if (!activeSkillId || !catalog) return;
    const useMinion =
      (evalReport?.metrics.combined_dps ?? 0) < 1 &&
      (evalReport?.metrics.minion_dps ?? 0) > 0;
    const baseDps = useMinion
      ? (evalReport?.metrics.minion_dps ?? 0)
      : (evalReport?.metrics.combined_dps ?? 0);
    const baseUnsup = evalReport?.coverage_gate.unsupported.length ?? 0;
    const pool = catalog.supportSkills
      .filter(
        (s) =>
          Boolean(s.base_id) &&
          !linkedSet.has(s.id) &&
          isSupportCompatibleWithSkill(s, activeSkillEntry),
      )
      .slice(0, 28);

    setRankingSupports(true);
    try {
      const results: RankedSupportRow[] = [];
      for (const sup of pool) {
        const spec = cloneBuildSpec(build);
        spec.linked_supports = [...(spec.linked_supports ?? []), sup.id];
        try {
          const rep = await evalSpec(spec);
          const afterDps = useMinion
            ? (rep.metrics.minion_dps ?? baseDps)
            : (rep.metrics.combined_dps ?? baseDps);
          const delta = afterDps - baseDps;
          const pct = baseDps > 0 ? (delta / baseDps) * 100 : 0;
          const addedUnsupported = Math.max(
            0,
            rep.coverage_gate.unsupported.length - baseUnsup,
          );
          results.push({
            id: sup.id,
            name: localizeSkill(sup.id),
            afterDps,
            delta,
            pct,
            complete: rep.complete,
            addedUnsupported,
          });
        } catch {
          // ignore invalid single candidate
        }
      }
      results.sort((a, b) => {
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

  const activeSprite = resolveSkillSprite(
    manifest,
    activeSkillId ?? undefined,
    activeSkillEntry?.base_id,
  );
  const activeBuffMap = new Map(build.active_buffs ?? []);
  const linkedList = build.linked_supports ?? [];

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
                  const mainGem =
                    grp.gems.find((g) => !g.isSupport) ?? grp.gems[0];
                  const isActive = grp.id === activeSkillGroupId;
                  const supCount = grp.gems.filter(
                    (g) => g.isSupport && g.enabled,
                  ).length;
                  const skEntry = mainGem?.skillId
                    ? catalog?.skillById.get(mainGem.skillId)
                    : undefined;
                  const sprite = resolveSkillSprite(
                    manifest,
                    mainGem?.skillId,
                    skEntry?.base_id,
                  );

                  return (
                    <div
                      key={grp.id}
                      className={`py-2.5 px-2 -mx-2 rounded-app-sm flex items-center gap-2 transition-colors ${
                        isActive
                          ? "bg-accent/65 border border-primary/40"
                          : "hover:bg-surface-raised/60"
                      }`}
                    >
                      <button
                        type="button"
                        onClick={() => selectSkillGroup(grp.id)}
                        title={t("skills.activeBadge")}
                        className={
                          isActive
                            ? "text-primary shrink-0 cursor-pointer"
                            : "text-muted hover:text-primary shrink-0 cursor-pointer"
                        }
                      >
                        <StarIcon
                          className="size-3.5"
                          fill={isActive ? "currentColor" : "none"}
                        />
                      </button>

                      <button
                        type="button"
                        onClick={() => selectSkillGroup(grp.id)}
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
                            Lv.{mainGem?.level ?? 20} · {supCount}{" "}
                            {locale === "zh-TW" ? "輔" : locale === "en" ? "sup" : "辅"}
                            {grp.slot
                              ? ` · ${t("skills.grantedBy", {
                                  slot: SLOT_LABEL_KEYS[grp.slot]
                                    ? t(SLOT_LABEL_KEYS[grp.slot]!)
                                    : grp.slot,
                                })}`
                              : ""}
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
                  {activeSprite ? (
                    <ArtSprite manifest={manifest} frame={activeSprite} size={22} />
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

        {/* Right: Selected Skill Inspector + Linked Supports + Real Support Optimizer */}
        <div className="space-y-5 min-w-0">
          {/* Active Gem Inspector */}
          <section className="rounded-app border border-border bg-surface p-4 space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex items-center gap-3 min-w-0">
                {activeSprite ? (
                  <ArtSprite
                    manifest={manifest}
                    frame={activeSprite}
                    size={40}
                    className="shrink-0 rounded-app-sm border border-border bg-bg p-0.5"
                  />
                ) : null}
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <h2 className="text-base font-semibold text-fg truncate">
                      {activeSkillId
                        ? localizeSkill(activeSkillId)
                        : t("overview.diagNoSkill")}
                    </h2>
                    <Badge variant="primary">{t("skills.activeBadge")}</Badge>
                  </div>
                  {activeSkillEntry?.types ? (
                    <div className="text-[11px] text-muted mt-0.5 truncate">
                      {activeSkillEntry.types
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
                  {t("metric.combined_dps")}
                </div>
                <div className="text-xl font-bold text-primary leading-tight">
                  {formatMetricValue(
                    "combined_dps",
                    evalReport?.metrics.combined_dps,
                  )}
                </div>
              </div>
            </div>

            {/* Level / Quality / StatSet controls */}
            {activeSkillId ? (
              <div className="grid grid-cols-3 gap-3 pt-2 border-t border-border max-w-md">
                <label className="flex flex-col gap-1 text-xs text-muted">
                  <span>{t("skills.level")}</span>
                  <Input
                    type="number"
                    min={1}
                    max={40}
                    value={String(activeSkillLevel)}
                    onValueChange={(v) => {
                      const lv = Math.max(1, Math.min(40, Number(v) || 1));
                      if (selectedGroup) {
                        updateSkillGroup(selectedGroup.id, (prev) => ({
                          ...prev,
                          gems: prev.gems.map((g) =>
                            g.skillId === activeSkillId ? { ...g, level: lv } : g,
                          ),
                        }));
                      } else {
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
                    value={String(build.skill_quality ?? 0)}
                    onValueChange={(v) => {
                      const q = Math.max(0, Math.min(30, Number(v) || 0));
                      if (selectedGroup) {
                        updateSkillGroup(selectedGroup.id, (prev) => ({
                          ...prev,
                          gems: prev.gems.map((g) =>
                            g.skillId === activeSkillId
                              ? { ...g, quality: q }
                              : g,
                          ),
                        }));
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
                    value={String(build.skill_set_index ?? 0)}
                    onValueChange={(v) => {
                      const idx = Math.max(0, Math.min(5, Number(v) || 0));
                      setSkillSetIndex(idx);
                    }}
                  />
                </label>
              </div>
            ) : null}

            {/* Linked Supports */}
            <div className="pt-3 border-t border-border space-y-2.5">
              <div className="flex items-center justify-between gap-2">
                <h3 className="text-xs font-semibold text-fg">
                  {t("skills.supportsTitle", { count: linkedList.length })}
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

              {linkedList.length === 0 ? (
                <p className="text-xs text-muted">{t("skills.supportsEmpty")}</p>
              ) : (
                <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
                  {linkedList.map((supId) => {
                    const entry = catalog?.skillById.get(supId);
                    const sprite = resolveSkillSprite(
                      manifest,
                      supId,
                      entry?.base_id,
                    );
                    const lv = supportLevelMap.get(supId) ?? 20;
                    return (
                      <div
                        key={supId}
                        className="flex items-center justify-between gap-2 rounded-app-sm border border-border bg-bg/60 px-2.5 py-2"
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
                              {localizeSkill(supId)}
                            </div>
                            {entry?.support_text ? (
                              <div className="text-[11px] text-muted truncate">
                                {translateSupport(supId, entry.support_text)}
                              </div>
                            ) : null}
                          </div>
                        </div>
                        <div className="flex items-center gap-1.5 shrink-0">
                          <input
                            type="number"
                            min={1}
                            max={30}
                            value={lv}
                            onChange={(e) =>
                              handleSetSupportLevel(
                                supId,
                                Number(e.target.value) || 20,
                              )
                            }
                            className="w-11 h-6 rounded border border-border bg-surface px-1 text-center text-xs tabular-nums"
                          />
                          <button
                            type="button"
                            onClick={() => handleUnlinkSupport(supId)}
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
                      const linked = linkedSet.has(sup.id);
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
                            <ArtSprite manifest={manifest} frame={sprite} size={20} />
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
              <div>
                <h2 className="text-sm font-semibold text-fg flex items-center gap-1.5">
                  <SparklesIcon className="size-4 text-primary" aria-hidden="true" />
                  {t("skills.plannerTitle")}
                </h2>
                <p className="text-xs text-muted mt-0.5">
                  {t("skills.plannerDesc")}
                </p>
              </div>
              <Button
                variant="primary"
                size="sm"
                disabled={rankingSupports || !activeSkillId}
                onClick={() => void handleRankRealSupports()}
              >
                {rankingSupports ? (
                  <LoaderCircleIcon className="size-3.5 animate-spin" />
                ) : null}
                {rankingSupports ? t("skills.ranking") : t("skills.rankAction")}
              </Button>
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
                        <td className="px-2.5 font-mono text-muted">{idx + 1}</td>
                        <td className="px-2.5 font-medium text-fg">{row.name}</td>
                        <td className="px-2.5 text-right font-mono tabular-nums">
                          {formatMetricValue("combined_dps", row.afterDps)}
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
                          {formatDelta(row.delta, "combined_dps")}{" "}
                          <span className="opacity-80">({formatPct(row.pct)})</span>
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
                            disabled={linkedSet.has(row.id)}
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
            ) : null}
          </section>
        </div>
      </div>
    </div>
  );
}
