import { useCallback, useEffect, useRef, useState } from "react";
import { ExternalLinkIcon, RefreshCwIcon } from "lucide-react";
import { RealmSelector } from "../../components/shared/RealmSelector";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { REALMS } from "../../engine/realm";
import { useI18n, type TranslationKey } from "../../i18n";
import { buildOfficialTradeUrl, type TradeRealm } from "./tradeHelpers";

/**
 * Shared trade market state contract used by TradePage & TradeSlotSearch.
 * Backed by `useBuild().activeMarket` (stage override > verified source > Settings default > locale).
 */
export interface TradeMarketState {
  realm: TradeRealm;
  league: string;
  leagues: readonly string[];
  loadingLeagues: boolean;
  blocked: boolean;
  realmError?: TranslationKey;
  realmReason?: string;
  setRealm: (realm: TradeRealm) => void;
  setLeague: (league: string) => void;
  loadLeagues: () => Promise<void>;
}

export function useDefaultTradeMarketState(): TradeMarketState {
  const { t } = useI18n();
  const {
    activeMarket,
    setMarketOverride,
    setRealmLeague,
    stageKey,
  } = useBuild();
  const realm = activeMarket.realm;
  const [leagueInput, setLeagueInput] = useState(activeMarket.league);
  const [leaguesByRealm, setLeaguesByRealm] = useState<Record<TradeRealm, string[]>>({
    intl: [],
    cn: [],
  });
  const [blockedByRealm, setBlockedByRealm] = useState<Partial<Record<TradeRealm, boolean>>>({});
  const [loadingLeagues, setLoadingLeagues] = useState(false);
  const [realmError, setRealmError] = useState<TranslationKey>();
  const pendingRef = useRef<AbortController | null>(null);
  const seqRef = useRef(0);

  // Sync league input and abort pending league lookups whenever realm, remembered league, or stage changes.
  useEffect(() => {
    pendingRef.current?.abort();
    pendingRef.current = null;
    seqRef.current += 1;
    setLoadingLeagues(false);
    setRealmError(undefined);
    setLeagueInput(activeMarket.league);
  }, [realm, activeMarket.league, stageKey]);

  useEffect(() => () => pendingRef.current?.abort(), []);

  const setRealm = useCallback(
    (next: TradeRealm) => {
      pendingRef.current?.abort();
      pendingRef.current = null;
      seqRef.current += 1;
      setLoadingLeagues(false);
      setRealmError(undefined);
      setMarketOverride(next);
    },
    [setMarketOverride],
  );

  const setLeague = useCallback(
    (next: string) => {
      setLeagueInput(next);
      if (next.trim()) setRealmLeague(realm, next);
    },
    [realm, setRealmLeague],
  );

  const loadLeagues = useCallback(async () => {
    pendingRef.current?.abort();
    const controller = new AbortController();
    pendingRef.current = controller;
    const seq = ++seqRef.current;
    const targetRealm = realm;
    setLoadingLeagues(true);
    setRealmError(undefined);
    try {
      const response = await fetch(`/api/trade/leagues?realm=${targetRealm}`, {
        signal: controller.signal,
        method: "GET",
        credentials: "omit",
      });
      if (seq !== seqRef.current) return;
      if (!response.ok) {
        if (response.status === 403 || response.status === 429) {
          setBlockedByRealm((prev) => ({ ...prev, [targetRealm]: true }));
        }
        setRealmError(
          response.status === 429
            ? "trade.limit"
            : response.status === 403
              ? "trade.blocked"
              : "trade.error",
        );
        return;
      }
      const data = (await response.json()) as { leagues?: string[] };
      controller.signal.throwIfAborted();
      if (seq !== seqRef.current) return;
      const nextLeagues = Array.isArray(data.leagues) ? data.leagues : [];
      setLeaguesByRealm((prev) => ({ ...prev, [targetRealm]: nextLeagues }));
      if (!leagueInput.trim() && nextLeagues[0]) {
        setLeagueInput(nextLeagues[0]);
        setRealmLeague(targetRealm, nextLeagues[0]);
      }
    } catch (err) {
      if (seq === seqRef.current && (err as { name?: string })?.name !== "AbortError") {
        setRealmError("trade.error");
      }
    } finally {
      if (seq === seqRef.current) setLoadingLeagues(false);
    }
  }, [realm, leagueInput, setRealmLeague]);

  const realmReason =
    activeMarket.reason === "override" &&
    activeMarket.sourceRealm &&
    activeMarket.sourceRealm !== activeMarket.realm
      ? t("realm.reason.overrideFromSource", {
          source: t(REALMS[activeMarket.sourceRealm].labelKey),
        })
      : t(`realm.reason.${activeMarket.reason}` as TranslationKey);

  return {
    realm,
    league: leagueInput,
    leagues: leaguesByRealm[realm],
    loadingLeagues,
    blocked: Boolean(blockedByRealm[realm]),
    realmError,
    realmReason,
    setRealm,
    setLeague,
    loadLeagues,
  };
}

export function TradeRealmBar({
  market,
  lastSearchUrl,
}: {
  market: TradeMarketState;
  lastSearchUrl?: string;
}) {
  const { t } = useI18n();
  const marketUrl = lastSearchUrl || buildOfficialTradeUrl(market.realm, market.league);

  return (
    <div className="surface-card px-[var(--space-panel)] py-2.5 space-y-2 text-xs">
      <RealmSelector league={market.league} />
      <div className="flex flex-wrap items-center gap-2">
        <Input
          aria-label={t("trade.league")}
          className="flex-1 min-w-36 max-w-64"
          placeholder={t("trade.league")}
          value={market.league}
          onValueChange={market.setLeague}
          list="trade-page-leagues"
          maxLength={128}
        />
        <datalist id="trade-page-leagues">
          {market.leagues.map((l) => (
            <option key={l} value={l} />
          ))}
        </datalist>
        <Button
          size="sm"
          variant="outline"
          disabled={market.loadingLeagues || market.blocked}
          onClick={() => void market.loadLeagues()}
        >
          <RefreshCwIcon
            className={`size-3.5 ${market.loadingLeagues ? "motion-safe:animate-spin" : ""}`}
            aria-hidden="true"
          />
          {t("trade.leagues")}
        </Button>
        <a
          href={marketUrl}
          target="_blank"
          rel="noreferrer"
          className="ml-auto inline-flex items-center gap-1 text-primary hover:underline font-medium"
        >
          {t("trade.open")}
          <ExternalLinkIcon className="size-3" aria-hidden="true" />
        </a>
      </div>
      {market.realmError && (
        <p role="alert" className="text-negative">
          {t(market.realmError)}
        </p>
      )}
    </div>
  );
}
