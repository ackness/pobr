import { useCallback, useEffect, useId, useRef, useState } from "react";
import { ExternalLinkIcon, RefreshCwIcon } from "lucide-react";
import { RealmSelector } from "../../components/shared/RealmSelector";
import { Button } from "../../components/ui/Button";
import { Input } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { isValidLeagueName } from "../../engine/realm";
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
  leagueNotice?: TranslationKey;
  setLeague: (league: string) => void;
  commitLeague: (realm?: TradeRealm, league?: string) => void;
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
  const [loadingLeagues, setLoadingLeagues] = useState(false);
  const [leagueNotice, setLeagueNotice] = useState<TranslationKey>();
  const pendingRef = useRef<AbortController | null>(null);
  const seqRef = useRef(0);

  // Sync league input and abort pending lookups only on realm or stage transitions (never per keystroke).
  useEffect(() => {
    pendingRef.current?.abort();
    pendingRef.current = null;
    seqRef.current += 1;
    setLoadingLeagues(false);
    setLeagueNotice(undefined);
    setLeagueInput(activeLeagueRef.current);
  }, [realm, stageKey]);

  const leagueRef = useRef(leagueInput);
  leagueRef.current = leagueInput;

  useEffect(() => () => pendingRef.current?.abort(), []);

  const commitLeague = useCallback(
    (targetRealm: TradeRealm = realm, value: string = leagueRef.current) => {
      const trimmed = value.trim();
      if (isValidLeagueName(trimmed)) setRealmLeague(targetRealm, trimmed);
    },
    [realm, setRealmLeague],
  );

  const setLeague = useCallback(
    (next: string) => {
      // Cancel any in-flight league lookup so a late response never clobbers manual input.
      pendingRef.current?.abort();
      pendingRef.current = null;
      seqRef.current += 1;
      setLoadingLeagues(false);
      leagueRef.current = next;
      setLeagueInput(next);
      setLeagueNotice(undefined);
      // Persist immediately when selecting a known league from the datalist.
      if (leaguesByRealm[realm].includes(next)) {
        setRealmLeague(realm, next);
      }
    },
    [realm, leaguesByRealm, setRealmLeague],
  );

  const loadLeagues = useCallback(async () => {
    pendingRef.current?.abort();
    const controller = new AbortController();
    pendingRef.current = controller;
    const seq = ++seqRef.current;
    const targetRealm = realm;
    setLoadingLeagues(true);
    setLeagueNotice(undefined);
    try {
      const response = await fetch(`/api/trade/leagues?realm=${targetRealm}`, {
        signal: controller.signal,
        method: "GET",
        credentials: "omit",
      });
      if (seq !== seqRef.current || controller.signal.aborted) return;
      if (!response.ok) {
        setLeagueNotice("tradePage.leaguesFallbackHint");
        return;
      }
      const data = (await response.json()) as { leagues?: unknown[] };
      if (seq !== seqRef.current || controller.signal.aborted) return;
      const nextLeagues = Array.isArray(data.leagues)
        ? data.leagues.filter((item): item is string => isValidLeagueName(item))
        : [];
      setLeaguesByRealm((prev) => ({ ...prev, [targetRealm]: nextLeagues }));
      if (!leagueRef.current.trim() && nextLeagues[0]) {
        leagueRef.current = nextLeagues[0];
        setLeagueInput(nextLeagues[0]);
        setRealmLeague(targetRealm, nextLeagues[0]);
      }
    } catch (err) {
      if (seq === seqRef.current && (err as { name?: string })?.name !== "AbortError") {
        setLeagueNotice("tradePage.leaguesFallbackHint");
      }
    } finally {
      if (seq === seqRef.current) setLoadingLeagues(false);
    }
  }, [realm, setRealmLeague]);

  return {
    realm,
    league: leagueInput,
    leagues: leaguesByRealm[realm],
    loadingLeagues,
    leagueNotice,
    setLeague,
    commitLeague,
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
  const leagueListId = useId();
  const validLeague = isValidLeagueName(market.league.trim()) ? market.league.trim() : "";
  const marketUrl = lastSearchUrl || buildOfficialTradeUrl(market.realm, validLeague);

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
            list={leagueListId}
            maxLength={128}
          />
          <datalist id={leagueListId}>
            {market.leagues.map((l) => (
              <option key={l} value={l} />
            ))}
          </datalist>
          <Button
            variant="outline"
            className="shrink-0 whitespace-nowrap"
            disabled={market.loadingLeagues}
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
          rel="noreferrer noopener"
          onClick={() => market.commitLeague()}
          className="order-2 @5xl:order-3 ml-auto inline-flex items-center gap-1 h-[var(--control-h)] text-primary hover:underline font-medium whitespace-nowrap shrink-0"
        >
          {t("trade.open")}
          <ExternalLinkIcon className="size-3.5" aria-hidden="true" />
        </a>
      </div>
      {market.leagueNotice && (
        <p role="status" className="text-[0.6875rem] text-muted">
          {t(market.leagueNotice)}
        </p>
      )}
    </div>
  );
}
