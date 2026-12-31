import type { Locale } from "../i18n/types";

export type RealmId = "intl" | "cn";
export type RealmPreference = "auto" | RealmId;
export type MarketReason = "override" | "character" | "setting" | "locale";

export interface RealmSpec {
  readonly id: RealmId;
  readonly tradeHost: string;
  readonly labelKey: "trade.intl" | "trade.cn";
}

/** Extensible registry of supported PoE2 realms and their official trade hosts. */
export const REALMS: Readonly<Record<RealmId, RealmSpec>> = {
  intl: {
    id: "intl",
    tradeHost: "https://www.pathofexile.com",
    labelKey: "trade.intl",
  },
  cn: {
    id: "cn",
    tradeHost: "https://poe.game.qq.com",
    labelKey: "trade.cn",
  },
};

export const REALM_IDS: readonly RealmId[] = Object.keys(REALMS) as RealmId[];

/** Locale fallback mapping used when a stage has no verified source realm and Settings is "auto". */
export const DEFAULT_REALM_BY_LOCALE: Readonly<Record<Locale, RealmId>> = {
  en: "intl",
  "zh-CN": "cn",
  "zh-TW": "intl",
};

export const DEFAULT_REALM_STORAGE_KEY = "pobr.defaultRealm.v1";
export const REALM_LEAGUES_STORAGE_KEY = "pobr.realmLeagues.v1";

export type RealmLeagueMap = Partial<Record<RealmId, string>>;

export interface ResolveMarketInput {
  sourceRealm?: RealmId;
  verifiedLeague?: string;
  marketOverride?: RealmId;
  defaultRealm: RealmPreference;
  locale: Locale;
  lastLeagues?: RealmLeagueMap;
}

export interface ActiveMarket {
  realm: RealmId;
  league: string;
  reason: MarketReason;
  sourceRealm?: RealmId;
  isOverride: boolean;
}

export function isRealmId(value: unknown): value is RealmId {
  return typeof value === "string" && Object.hasOwn(REALMS, value);
}

export function isRealmPreference(value: unknown): value is RealmPreference {
  return value === "auto" || isRealmId(value);
}

export function isValidLeagueName(value: unknown): value is string {
  return (
    typeof value === "string" &&
    value.length <= 128 &&
    value.trim().length > 0 &&
    !/^\s*\.+\s*$|[/\\?#\p{Cc}]/u.test(value)
  );
}

export function defaultRealmForLocale(locale: Locale): RealmId {
  return DEFAULT_REALM_BY_LOCALE[locale] ?? "intl";
}

/**
 * Resolve the active trade market from stage metadata, Settings default, and UI locale.
 * Precedence: per-stage manual override > verified character source realm > Settings explicit default > locale registry.
 * League precedence: verified character league (only on its source realm) > remembered league for that realm > "".
 */
export function resolveActiveMarket(input: ResolveMarketInput): ActiveMarket {
  const sourceRealm = isRealmId(input.sourceRealm) ? input.sourceRealm : undefined;
  const override = isRealmId(input.marketOverride) ? input.marketOverride : undefined;

  let realm: RealmId;
  let reason: MarketReason;
  if (override) {
    realm = override;
    reason = "override";
  } else if (sourceRealm) {
    realm = sourceRealm;
    reason = "character";
  } else if (isRealmId(input.defaultRealm)) {
    realm = input.defaultRealm;
    reason = "setting";
  } else {
    realm = defaultRealmForLocale(input.locale);
    reason = "locale";
  }

  const verified =
    sourceRealm === realm && isValidLeagueName(input.verifiedLeague)
      ? input.verifiedLeague.trim()
      : "";
  const remembered = isValidLeagueName(input.lastLeagues?.[realm])
    ? input.lastLeagues![realm]!.trim()
    : "";

  return {
    realm,
    league: verified || remembered,
    reason,
    sourceRealm,
    isOverride: override !== undefined,
  };
}

function browserStorage(): Storage | undefined {
  if (typeof window === "undefined") return undefined;
  try {
    return window.localStorage;
  } catch {
    return undefined;
  }
}

export function loadDefaultRealm(
  storage: Pick<Storage, "getItem"> | undefined = browserStorage(),
): RealmPreference {
  if (!storage) return "auto";
  try {
    const raw = storage.getItem(DEFAULT_REALM_STORAGE_KEY);
    return isRealmPreference(raw) ? raw : "auto";
  } catch {
    return "auto";
  }
}

export function saveDefaultRealm(
  pref: RealmPreference,
  storage: Pick<Storage, "setItem"> | undefined = browserStorage(),
): void {
  if (!storage || !isRealmPreference(pref)) return;
  try {
    storage.setItem(DEFAULT_REALM_STORAGE_KEY, pref);
  } catch {
    // Ignore storage quota or restricted-mode errors.
  }
}

export function loadRealmLeagues(
  storage: Pick<Storage, "getItem"> | undefined = browserStorage(),
): RealmLeagueMap {
  if (!storage) return {};
  try {
    const raw = storage.getItem(REALM_LEAGUES_STORAGE_KEY);
    if (!raw) return {};
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return {};
    const leagues: RealmLeagueMap = {};
    for (const realm of REALM_IDS) {
      const value = (parsed as Record<string, unknown>)[realm];
      if (isValidLeagueName(value)) leagues[realm] = value.trim();
    }
    return leagues;
  } catch {
    return {};
  }
}

export function saveRealmLeagues(
  leagues: RealmLeagueMap,
  storage: Pick<Storage, "setItem"> | undefined = browserStorage(),
): void {
  if (!storage) return;
  const sanitized: RealmLeagueMap = {};
  for (const realm of REALM_IDS) {
    const value = leagues[realm];
    if (isValidLeagueName(value)) sanitized[realm] = value.trim();
  }
  try {
    storage.setItem(REALM_LEAGUES_STORAGE_KEY, JSON.stringify(sanitized));
  } catch {
    // Ignore storage quota or restricted-mode errors.
  }
}

/** Update and persist the last valid league for a single realm without affecting other realms. */
export function rememberRealmLeague(
  current: RealmLeagueMap,
  realm: RealmId,
  league: string,
  storage: Pick<Storage, "setItem"> | undefined = browserStorage(),
): RealmLeagueMap {
  if (!isRealmId(realm) || !isValidLeagueName(league)) return current;
  const trimmed = league.trim();
  if (current[realm] === trimmed) return current;
  const next: RealmLeagueMap = { ...current, [realm]: trimmed };
  saveRealmLeagues(next, storage);
  return next;
}
