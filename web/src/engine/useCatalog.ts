import { useCallback, useEffect, useState } from "react";
import type { Locale } from "../i18n/types";
import {
  displayAscendancyName,
  displayBaseName,
  displayPassiveName,
  displaySkillName,
  loadAffixTiers,
  loadCraftMods,
  loadDisplayPacks,
  loadLocaleNames,
  loadSocketables,
  loadUiCatalog,
  localizeMinionName,
  translateDisplayName,
  translateModLine,
  translateSupportText,
  type AffixTierIndex,
  type CatalogIndex,
  type CraftModEntry,
  type DisplayLocaleMaps,
  type LocaleNameMaps,
  type SocketableItem,
} from "./catalog";

export function useCatalog(locale: Locale) {
  const [catalog, setCatalog] = useState<CatalogIndex | null>(null);
  const [localeNames, setLocaleNames] = useState<LocaleNameMaps>({
    en: {},
    "zh-TW": {},
    "zh-CN": {},
  });
  const [displayPacks, setDisplayPacks] = useState<DisplayLocaleMaps>({
    "zh-CN": null,
    "zh-TW": null,
  });
  const [affixTiers, setAffixTiers] = useState<AffixTierIndex | null>(null);
  const [craftMods, setCraftMods] = useState<CraftModEntry[]>([]);
  const [socketables, setSocketables] = useState<SocketableItem[]>([]);

  useEffect(() => {
    let alive = true;
    void Promise.all([
      loadUiCatalog(),
      loadAffixTiers(),
      loadCraftMods(),
      loadSocketables(),
    ]).then(([cat, tiers, mods, socks]) => {
      if (!alive) return;
      if (cat) setCatalog(cat);
      if (tiers) setAffixTiers(tiers);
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
    });
    return () => { alive = false; };
  }, [locale]);

  const localizeBase = useCallback(
    (baseId: string) =>
      displayBaseName(catalog?.baseById.get(baseId), baseId, locale, localeNames),
    [catalog, locale, localeNames],
  );
  const localizeSkill = useCallback(
    (effectId: string) =>
      displaySkillName(catalog?.skillById.get(effectId), effectId, locale, localeNames),
    [catalog, locale, localeNames],
  );
  const localizePassive = useCallback(
    (graphId: number) =>
      displayPassiveName(catalog?.passiveById.get(graphId), graphId, locale, localeNames),
    [catalog, locale, localeNames],
  );
  const localizeAscendancy = useCallback(
    (ascId: string, fallback: string) =>
      displayAscendancyName(ascId, fallback, locale, localeNames),
    [locale, localeNames],
  );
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
    localeNames,
    displayPacks,
    affixTiers,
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
  };
}
