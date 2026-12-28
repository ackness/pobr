import { useCallback, useEffect, useMemo, useState } from "react";
import type { Locale } from "../i18n/types";
import { registerArtLocaleEntries } from "../lib/artAtlas";
import {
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

export function useCatalog(locale: Locale, className = "") {
  const [index, setCatalog] = useState<CatalogIndex | null>(null);
  const catalog = useMemo(() => index && forClass(index, className), [index, className]);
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
    itemHelp,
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
