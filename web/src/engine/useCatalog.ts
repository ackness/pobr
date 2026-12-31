import { useCallback, useEffect, useMemo, useState } from "react";
import type { Locale } from "../i18n/types";
import { registerArtLocaleEntries } from "../lib/artAtlas";
import {
  formatStat as formatStatEntry,
  formatStatGroup as formatStatEntries,
  type RawStatEntry,
  type SkillDescriptionScope,
} from "./statDescriptions";
import {
  characterFor,
  displayAscendancyName,
  displayBaseName,
  displayPassiveName,
  displaySkillName,
  forClass,
  loadCraftMods,
  loadDisplayPacks,
  loadLocalePackSingle,
  loadSocketables,
  loadUiCatalog,
  localeFallbackOrder,
  localizeMinionName,
  translateDisplayName,
  translateModLine,
  translateSupportText,
  type CatalogIndex,
  type CraftModEntry,
  type DisplayLocaleMaps,
  type LocaleNameMaps,
  type SocketableItem,
} from "./catalog";

export function useCatalog(
  locale: Locale,
  className?: string | null,
  ascendancyName?: string | null,
  crossLocale = false,
) {
  const [index, setCatalog] = useState<CatalogIndex | null>(null);
  const { activeClass, activeAsc } = characterFor(index?.raw.classes, className, ascendancyName);
  const catalog = useMemo(() => index && forClass(index, className, activeAsc), [index, className, activeAsc]);
  const [localeNames, setLocaleNames] = useState<LocaleNameMaps>({
    en: {},
    "zh-TW": {},
    "zh-CN": {},
  });
  const [displayPacks, setDisplayPacks] = useState<DisplayLocaleMaps>({
    "zh-CN": null,
    "zh-TW": null,
  });
  const [craftMods, setCraftMods] = useState<Map<string, CraftModEntry[]> | null>(null);
  const [socketables, setSocketables] = useState<SocketableItem[]>([]);

  useEffect(() => {
    let alive = true;
    void Promise.all([
      loadUiCatalog(),
      loadCraftMods(),
      loadSocketables(),
    ]).then(([cat, mods, socks]) => {
      if (!alive) return;
      if (cat) setCatalog(cat);
      setCraftMods(mods);
      setSocketables(socks);
    });
    return () => {
      alive = false;
    };
  }, []);

  /* ── Localization helpers ── */
  useEffect(() => {
    let alive = true;
    // Load active locale + English fallback progressively (avoid fetching 5.4 MB zh-TW pack when in zh-CN).
    const needed: Locale[] = locale === "en" ? ["en"] : [locale, "en"];
    const timers: number[] = [];
    for (const lang of needed) {
      const apply = (pack: LocaleNameMaps[Locale]) => {
        if (!alive || Object.keys(pack).length === 0) return false;
        setLocaleNames((prev) => (prev[lang] === pack ? prev : { ...prev, [lang]: pack }));
        return true;
      };
      void loadLocalePackSingle(lang).then((pack) => {
        if (apply(pack) || !alive) return;
        // Retry once after transient disconnects / preview restarts so a switched locale never stays stuck in English fallback.
        const id = window.setTimeout(() => {
          if (!alive) return;
          void loadLocalePackSingle(lang).then(apply);
        }, 350);
        timers.push(id);
      });
    }
    void loadDisplayPacks(locale, crossLocale).then((displays) => {
      if (!alive) return;
      setDisplayPacks(displays);
      registerArtLocaleEntries(displays["zh-CN"]?.entries, "zh-CN");
      registerArtLocaleEntries(displays["zh-TW"]?.entries, "zh-TW");
    });
    return () => {
      alive = false;
      for (const id of timers) window.clearTimeout(id);
    };
  }, [locale, crossLocale]);

  // Synthesize base_items lookup maps from loaded display packs when cross-locale CJK items
  // are viewed in another UI locale (e.g. WeGame zh-CN build viewed in EN) so findItemBase works
  // without fetching the 5MB locale-zh-*.json CSD pack.
  const effectiveLocaleNames = useMemo<LocaleNameMaps>(() => {
    const bases = catalog?.raw.bases;
    if (!bases?.length) return localeNames;
    let cnPack = localeNames["zh-CN"];
    let twPack = localeNames["zh-TW"];
    let changed = false;
    if (!cnPack.base_items && displayPacks["zh-CN"]?.entries) {
      const entries = displayPacks["zh-CN"].entries;
      const base_items: Record<string, string> = {};
      for (const b of bases) {
        const zh = entries[b.name];
        if (zh) base_items[b.id] = zh;
      }
      cnPack = { ...cnPack, base_items };
      changed = true;
    }
    if (!twPack.base_items && displayPacks["zh-TW"]?.entries) {
      const entries = displayPacks["zh-TW"].entries;
      const base_items: Record<string, string> = {};
      for (const b of bases) {
        const zh = entries[b.name];
        if (zh) base_items[b.id] = zh;
      }
      twPack = { ...twPack, base_items };
      changed = true;
    }
    return changed ? { ...localeNames, "zh-CN": cnPack, "zh-TW": twPack } : localeNames;
  }, [catalog, localeNames, displayPacks]);

  const localizeBase = useCallback(
    (baseId: string) =>
      displayBaseName(catalog?.baseById.get(baseId), baseId, locale, effectiveLocaleNames),
    [catalog, locale, effectiveLocaleNames],
  );
  const itemHelp = useMemo(() => localeFallbackOrder(locale).flatMap((lang) =>
    localeNames[lang].itemHelp ?? [],
  ), [localeNames, locale]);
  const statDescriptions = useMemo(
    () =>
      localeFallbackOrder(locale)
        .map((lang) => localeNames[lang].statDescriptions)
        .filter((idx): idx is NonNullable<typeof idx> => idx !== undefined),
    [localeNames, locale],
  );
  const formatStat = useCallback(
    (statId: string, value: number, reason?: string, scope?: SkillDescriptionScope) =>
      formatStatEntry(statDescriptions, statId, value, reason, scope),
    [statDescriptions],
  );
  const formatStatGroup = useCallback(
    <T extends RawStatEntry>(stats: readonly T[], scope?: SkillDescriptionScope) =>
      formatStatEntries(statDescriptions, stats, scope),
    [statDescriptions],
  );
  const localizeSkill = useCallback(
    (effectId: string) =>
      displaySkillName(catalog?.skillById.get(effectId), effectId, locale, localeNames),
    [catalog, locale, localeNames],
  );
  const localizeAscendancy = useCallback(
    (ascId: string, fallback: string) =>
      displayAscendancyName(ascId, fallback, locale, localeNames),
    [locale, localeNames],
  );
  const localizePassive = useCallback((graphId: number) => {
    const node = catalog?.passiveById.get(graphId);
    if (activeAsc && node?.kind === "ascendancy_start" && node.asc === activeAsc.id) {
      return localizeAscendancy(activeAsc.id, activeAsc.name);
    }
    return displayPassiveName(node, graphId, locale, localeNames);
  }, [catalog, locale, localeNames, activeAsc, localizeAscendancy]);
  const localizeMinion = useCallback(
    (minionId: string, fallback: string) =>
      localizeMinionName(minionId, fallback, locale, displayPacks),
    [locale, displayPacks],
  );
  const translateName = useCallback(
    (text: string) => translateDisplayName(text, locale, displayPacks),
    [locale, displayPacks],
  );
  const translateMod = useCallback(
    (line: string) => translateModLine(line, locale, displayPacks),
    [locale, displayPacks],
  );
  const translateSupport = useCallback(
    (effectId: string, fallback?: string) =>
      translateSupportText(effectId, fallback, locale, displayPacks),
    [locale, displayPacks],
  );

  return {
    catalog,
    activeClass,
    activeAsc,
    localeNames: effectiveLocaleNames,
    displayPacks,
    itemHelp,
    statDescriptions,
    craftMods,
    socketables,
    localizeBase,
    localizeSkill,
    localizePassive,
    localizeAscendancy,
    localizeMinion,
    translateName,
    translateMod,
    translateSupport,
    formatStat,
    formatStatGroup,
  };
}
