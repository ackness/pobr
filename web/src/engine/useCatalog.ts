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
  loadLocaleNames,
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
    void Promise.all([loadLocaleNames(locale), loadDisplayPacks(locale)]).then(([names, displays]) => {
      if (!alive) return;
      setLocaleNames(names);
      setDisplayPacks(displays);
      registerArtLocaleEntries(displays["zh-CN"]?.entries, "zh-CN");
      registerArtLocaleEntries(displays["zh-TW"]?.entries, "zh-TW");
    });
    return () => { alive = false; };
  }, [locale]);

  const localizeBase = useCallback(
    (baseId: string) =>
      displayBaseName(catalog?.baseById.get(baseId), baseId, locale, localeNames),
    [catalog, locale, localeNames],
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
    localeNames,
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
