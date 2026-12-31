import { useCallback, useEffect, useRef, useState } from "react";
import { ExternalLinkIcon, GlobeIcon, RefreshCwIcon } from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import { Input, NativeSelect } from "../../components/ui/Field";
import { useI18n, type TranslationKey } from "../../i18n";
import {
  buildOfficialTradeUrl,
  defaultTradeRealmForLocale,
  type TradeRealm,
} from "./tradeHelpers";

/**
 * Adapter contract for plugging in an external RealmSelector (e.g. from the
 * automatic realm switching worker) without editing TradePage internals.
 */
export interface TradeMarketState {
  realm: TradeRealm;
  league: string;
  leagues: readonly string[];
  loadingLeagues: boolean;
  blocked: boolean;
  realmError?: TranslationKey;
  /** Optional explanation badge from auto realm detection (e.g. "WeGame -> China"). */
  realmReason?: string;
  setRealm: (realm: TradeRealm) => void;
  setLeague: (league: string) => void;
  loadLeagues: () => Promise<void>;
}

export function useDefaultTradeMarketState(): TradeMarketState {
  const { locale } = useI18n();
  const [realm, setRealmRaw] = useState<TradeRealm>(() => defaultTradeRealmForLocale(locale));
  const [leagueByRealm, setLeagueByRealm] = useState<Record<TradeRealm, string>>({
    intl: "",
    cn: "",
  });
  const [leaguesByRealm, setLeaguesByRealm] = useState<Record<TradeRealm, string[]>>({
    intl: [],
    cn: [],
  });
  const [loadingLeagues, setLoadingLeagues] = useState(false);
  const [blocked, setBlocked] = useState(false);
  const [realmError, setRealmError] = useState<TranslationKey>();
  const pendingRef = useRef<AbortController | null>(null);

  useEffect(() => () => pendingRef.current?.abort(), []);

  const setRealm = useCallback((next: TradeRealm) => {
    pendingRef.current?.abort();
    pendingRef.current = null;
    setLoadingLeagues(false);
    setRealmError(undefined);
    setBlocked(false);
    setRealmRaw(next);
  }, []);

  const setLeague = useCallback(
    (next: string) => {
      setLeagueByRealm((prev) => ({ ...prev, [realm]: next }));
    },
    [realm],
  );

  const loadLeagues = useCallback(async () => {
    pendingRef.current?.abort();
    const controller = new AbortController();
    pendingRef.current = controller;
    const targetRealm = realm;
    setLoadingLeagues(true);
    setRealmError(undefined);
    try {
      const response = await fetch(`/api/trade/leagues?realm=${targetRealm}`, {
        signal: controller.signal,
        method: "GET",
        credentials: "omit",
      });
      if (!response.ok) {
        if (response.status === 403 || response.status === 429) setBlocked(true);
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
      const nextLeagues = Array.isArray(data.leagues) ? data.leagues : [];
      setLeaguesByRealm((prev) => ({ ...prev, [targetRealm]: nextLeagues }));
      setLeagueByRealm((prev) => ({
        ...prev,
        [targetRealm]: prev[targetRealm] || nextLeagues[0] || "",
      }));
    } catch (err) {
      if ((err as { name?: string })?.name !== "AbortError") {
        setRealmError("trade.error");
      }
    } finally {
      if (pendingRef.current === controller) setLoadingLeagues(false);
    }
  }, [realm]);

  return {
    realm,
    league: leagueByRealm[realm],
    leagues: leaguesByRealm[realm],
    loadingLeagues,
    blocked,
    realmError,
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
    <div className="surface-card px-[var(--space-panel)] py-2.5 flex flex-wrap items-center gap-2 text-xs">
      <div className="inline-flex items-center gap-1.5 text-muted shrink-0">
        <GlobeIcon className="size-3.5 text-primary" aria-hidden="true" />
        <span className="font-medium text-fg-subtle">{t("trade.realm")}</span>
      </div>
      <NativeSelect
        size="sm"
        aria-label={t("trade.realm")}
        value={market.realm}
        onValueChange={(value) => market.setRealm(value as TradeRealm)}
        className="w-32 bg-bg/70 font-medium"
      >
        <option value="intl">{t("trade.intl")}</option>
        <option value="cn">{t("trade.cn")}</option>
      </NativeSelect>
      {market.realmReason && <Badge variant="outline">{market.realmReason}</Badge>}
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
      {market.realmError && (
        <p role="alert" className="w-full text-negative">
          {t(market.realmError)}
        </p>
      )}
    </div>
  );
}
