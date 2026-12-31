import { useCallback, useEffect, useRef, useState } from "react";
import { ExternalLinkIcon, RefreshCwIcon } from "lucide-react";
import { RealmSelector } from "../../components/shared/RealmSelector";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { useI18n, type TranslationKey } from "../../i18n";
import { buildOfficialTradeUrl, type TradeRealm } from "./tradeHelpers";

export type TradeBlockReason = "trade.limit" | "trade.blocked";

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
  setLeague: (league: string) => void;
  commitLeague: (realm?: TradeRealm, league?: string) => void;
  markRealmBlocked: (realm: TradeRealm, reason: TradeBlockReason) => void;
  loadLeagues: () => Promise<void>;
}

export function useDefaultTradeMarketState(): TradeMarketState {
  const { activeMarket, setRealmLeague, stageKey } = useBuild();
  const realm = activeMarket.realm;
  const activeLeagueRef = useRef(activeMarket.league);
  activeLeagueRef.current = activeMarket.league;
  const [leagueInput, setLeagueInput] = useState(activeMarket.league);
  const [leaguesByRealm, setLeaguesByRealm] = useState<Record<TradeRealm, string[]>>({
    intl: [],
    cn: [],
  });
  const [blockedByRealm, setBlockedByRealm] = useState<Partial<Record<TradeRealm, TradeBlockReason>>>({});
  const [loadingLeagues, setLoadingLeagues] = useState(false);
  const [lookupError, setLookupError] = useState<TranslationKey>();
  const pendingRef = useRef<AbortController | null>(null);
  const seqRef = useRef(0);

  // Sync league input and abort pending lookups only on realm or stage transitions (never per keystroke).
  useEffect(() => {
    pendingRef.current?.abort();
    pendingRef.current = null;
    seqRef.current += 1;
    setLoadingLeagues(false);
    setLookupError(undefined);
    setLeagueInput(activeLeagueRef.current);
  }, [realm, stageKey]);

  useEffect(() => () => pendingRef.current?.abort(), []);

  const commitLeague = useCallback(
    (targetRealm: TradeRealm = realm, value: string = leagueInput) => {
      const trimmed = value.trim();
      if (trimmed) setRealmLeague(targetRealm, trimmed);
    },
    [realm, leagueInput, setRealmLeague],
  );

  const setLeague = useCallback(
    (next: string) => {
      setLeagueInput(next);
      // Persist immediately when selecting a known league from the datalist.
      if (leaguesByRealm[realm].includes(next)) {
        setRealmLeague(realm, next);
      }
    },
    [realm, leaguesByRealm, setRealmLeague],
  );

  const markRealmBlocked = useCallback((targetRealm: TradeRealm, reason: TradeBlockReason) => {
    setBlockedByRealm((prev) => (prev[targetRealm] === reason ? prev : { ...prev, [targetRealm]: reason }));
  }, []);

  const loadLeagues = useCallback(async () => {
    if (blockedByRealm[realm]) return;
    pendingRef.current?.abort();
    const controller = new AbortController();
    pendingRef.current = controller;
    const seq = ++seqRef.current;
    const targetRealm = realm;
    setLoadingLeagues(true);
    setLookupError(undefined);
    try {
      const response = await fetch(`/api/trade/leagues?realm=${targetRealm}`, {
        signal: controller.signal,
        method: "GET",
        credentials: "omit",
      });
      if (seq !== seqRef.current || controller.signal.aborted) return;
      if (!response.ok) {
        if (response.status === 429) {
          markRealmBlocked(targetRealm, "trade.limit");
        } else if (response.status === 403) {
          markRealmBlocked(targetRealm, "trade.blocked");
        } else {
          setLookupError("trade.error");
        }
        return;
      }
      const data = (await response.json()) as { leagues?: string[] };
      if (seq !== seqRef.current || controller.signal.aborted) return;
      const nextLeagues = Array.isArray(data.leagues) ? data.leagues : [];
      setLeaguesByRealm((prev) => ({ ...prev, [targetRealm]: nextLeagues }));
      if (!leagueInput.trim() && nextLeagues[0]) {
        setLeagueInput(nextLeagues[0]);
        setRealmLeague(targetRealm, nextLeagues[0]);
      }
    } catch (err) {
      if (seq === seqRef.current && (err as { name?: string })?.name !== "AbortError") {
        setLookupError("trade.error");
      }
    } finally {
      if (seq === seqRef.current) setLoadingLeagues(false);
    }
  }, [realm, leagueInput, blockedByRealm, markRealmBlocked, setRealmLeague]);

  const blockedReason = blockedByRealm[realm];
  return {
    realm,
    league: leagueInput,
    leagues: leaguesByRealm[realm],
    loadingLeagues,
    blocked: Boolean(blockedReason),
    realmError: blockedReason ?? lookupError,
    setLeague,
    commitLeague,
    markRealmBlocked,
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
    <div className="@container surface-card px-[var(--space-panel)] py-3 space-y-2 text-xs">
      <div className="flex flex-wrap @5xl:flex-nowrap items-center justify-between gap-x-3 gap-y-2.5">
        <RealmSelector variant="inline" league={market.league} className="min-w-0" />
        <span className="hidden @5xl:block h-5 w-px bg-border shrink-0" aria-hidden="true" />
        <div className="order-3 @5xl:order-2 flex items-center gap-2 w-full @5xl:w-auto @5xl:flex-1 min-w-0">
          <Input
            aria-label={t("trade.league")}
            className="flex-1 min-w-0 max-w-64 @5xl:max-w-56"
            placeholder={t("trade.league")}
            value={market.league}
            onValueChange={market.setLeague}
            onBlur={() => market.commitLeague()}
            list="trade-page-leagues"
            maxLength={128}
          />
          <datalist id="trade-page-leagues">
            {market.leagues.map((l) => (
              <option key={l} value={l} />
            ))}
          </datalist>
          <Button
            variant="outline"
            className="shrink-0 whitespace-nowrap"
            disabled={market.loadingLeagues || market.blocked}
            onClick={() => void market.loadLeagues()}
          >
            <RefreshCwIcon
              className={`size-3.5 ${market.loadingLeagues ? "motion-safe:animate-spin" : ""}`}
              aria-hidden="true"
            />
            {t("trade.leagues")}
          </Button>
        </div>
        <a
          href={marketUrl}
          target="_blank"
          rel="noreferrer"
          className="order-2 @5xl:order-3 ml-auto inline-flex items-center gap-1 h-[var(--control-h)] text-primary hover:underline font-medium whitespace-nowrap shrink-0"
        >
          {t("trade.open")}
          <ExternalLinkIcon className="size-3.5" aria-hidden="true" />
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
