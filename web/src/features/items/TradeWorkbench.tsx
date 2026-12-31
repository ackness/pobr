import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { CheckIcon, CopyIcon, ExternalLinkIcon, RefreshCwIcon } from "lucide-react";
import { RealmSelector } from "../../components/shared/RealmSelector";
import { Button } from "../../components/ui/Button";
import { Input, NativeSelect, Textarea } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { PAPER_SLOT_MAP, type PaperSlotId } from "../../engine/presets";
import { isValidLeagueName } from "../../engine/realm";
import { parseTradeItems, type Candidate } from "../../engine/trade";
import { useI18n, type TranslationKey } from "../../i18n";
import {
  buildOfficialTradeQueryUrl,
  buildOfficialTradeUrl,
  categoriesForSlot,
} from "../trade/tradeCatalog";
import { Candidates } from "./Candidates";

// Public Trade2 explicit filters from the 1.0 China realm stats snapshot.
const filters = [
  ["681332047", "trade.attack"],
  ["2891184298", "trade.cast"],
  ["3556824919", "trade.crit"],
  ["1839076647", "trade.projectile"],
  ["1589917703", "trade.minion"],
  ["2482852589", "trade.es"],
  ["3299347043", "metric.max_life"],
  ["3372524247", "metric.fire_res"],
  ["4220027924", "metric.cold_res"],
  ["1671376347", "metric.lightning_res"],
  ["2923486259", "metric.chaos_res"],
] as const;

function TradeSearch({
  slot,
  jewels,
  league,
  onLeagueChange,
  onUserLeagueEdit,
}: {
  slot: PaperSlotId;
  jewels: boolean;
  league: string;
  onLeagueChange: (league: string) => void;
  onUserLeagueEdit: (league: string) => void;
}) {
  const { t } = useI18n();
  const { activeMarket, setRealmLeague, stageKey } = useBuild();
  const realm = activeMarket.realm;
  const datalistId = useId();
  const options = useMemo(() => categoriesForSlot(slot, jewels), [slot, jewels]);
  const [category, setCategory] = useState(options[0] ?? "");
  const activeCategory = options.includes(category) ? category : (options[0] ?? "");
  const [leagues, setLeagues] = useState<string[]>([]);
  const [price, setPrice] = useState("");
  const [currency, setCurrency] = useState("divine");
  const [unique, setUnique] = useState(false);
  const [stats, setStats] = useState<Record<string, string>>({});
  const [leagueNotice, setLeagueNotice] = useState<TranslationKey>();
  const [loadingLeagues, setLoadingLeagues] = useState(false);
  const [copiedLink, setCopiedLink] = useState(false);
  const pending = useRef<AbortController | null>(null);
  const requestSeq = useRef(0);
  const prevContext = useRef({ stageKey, realm });

  const cancelPending = useCallback(() => {
    requestSeq.current += 1;
    pending.current?.abort();
    pending.current = null;
    setLoadingLeagues(false);
  }, []);

  useEffect(() => () => {
    requestSeq.current += 1;
    pending.current?.abort();
    pending.current = null;
  }, []);

  // Cancel in-flight league fetches and clear stale realm/stage dropdown items when stage or realm changes.
  useEffect(() => {
    if (prevContext.current.stageKey === stageKey && prevContext.current.realm === realm) return;
    prevContext.current = { stageKey, realm };
    cancelPending();
    setLeagues([]);
    setLeagueNotice(undefined);
  }, [stageKey, realm, cancelPending]);

  const trimmedLeague = league.trim();
  const hasValidLeague = isValidLeagueName(trimmedLeague);
  const priceNum = Number(price);
  const invalidPrice = Boolean(price) && (!Number.isFinite(priceNum) || priceNum <= 0);
  const statFilters = useMemo(
    () =>
      Object.entries(stats)
        .filter(([, v]) => v.trim() !== "" && Number.isFinite(Number(v)))
        .map(([key, v]) => ({ id: `explicit.stat_${key}`, value: { min: Number(v) } })),
    [stats],
  );
  const prefilledUrl = useMemo(() => {
    if (!hasValidLeague || !activeCategory) {
      return buildOfficialTradeUrl(realm, hasValidLeague ? trimmedLeague : "");
    }
    return buildOfficialTradeQueryUrl({
      realm,
      league: trimmedLeague,
      category: activeCategory,
      unique,
      statGroups: [{ type: "and", filters: statFilters }],
      price: price && Number.isFinite(priceNum) && priceNum > 0 ? { max: priceNum, currency } : undefined,
    });
  }, [realm, hasValidLeague, trimmedLeague, activeCategory, unique, statFilters, price, priceNum, currency]);

  if (!options.length) return null;

  const disabledReason = !hasValidLeague
    ? t("tradePage.searchDisabledNoLeague")
    : invalidPrice
      ? t("tradePage.searchDisabledPrice")
      : null;
  const canOpen = !disabledReason && Boolean(activeCategory);

  function handleLeagueInput(nextLeague: string) {
    cancelPending();
    setLeagueNotice(undefined);
    onUserLeagueEdit(nextLeague);
    const trimmed = nextLeague.trim();
    if (leagues.includes(trimmed)) {
      setRealmLeague(realm, trimmed);
    }
  }

  function commitCurrentLeague() {
    if (trimmedLeague) setRealmLeague(realm, trimmedLeague);
  }

  async function loadLeagues() {
    const targetRealm = realm;
    const targetLeague = league.trim();
    const seq = ++requestSeq.current;
    pending.current?.abort();
    const controller = new AbortController();
    pending.current = controller;
    setLoadingLeagues(true);
    setLeagueNotice(undefined);

    try {
      const response = await fetch(`/api/trade/leagues?realm=${targetRealm}`, {
        signal: controller.signal,
        method: "GET",
        credentials: "omit",
      });
      if (controller.signal.aborted || seq !== requestSeq.current) return;
      if (!response.ok) {
        setLeagueNotice("tradePage.leaguesFallbackHint");
        return;
      }
      const data = (await response.json()) as { leagues?: unknown[] };
      if (controller.signal.aborted || seq !== requestSeq.current) return;
      const validLeagues = Array.isArray(data.leagues)
        ? data.leagues.filter((item): item is string => isValidLeagueName(item))
        : [];
      setLeagues(validLeagues);
      if (validLeagues.length > 0) {
        const picked = validLeagues.includes(targetLeague) ? targetLeague : validLeagues[0]!;
        onLeagueChange(picked);
        setRealmLeague(targetRealm, picked);
      }
    } catch {
      if (controller.signal.aborted || seq !== requestSeq.current) return;
      setLeagueNotice("tradePage.leaguesFallbackHint");
    } finally {
      if (seq === requestSeq.current) {
        if (pending.current === controller) pending.current = null;
        setLoadingLeagues(false);
      }
    }
  }

  const copiedTimerRef = useRef<number | null>(null);
  useEffect(
    () => () => {
      if (copiedTimerRef.current !== null) window.clearTimeout(copiedTimerRef.current);
    },
    [],
  );

  async function handleCopyLink() {
    if (!canOpen) return;
    commitCurrentLeague();
    try {
      await navigator.clipboard.writeText(prefilledUrl);
      setCopiedLink(true);
      if (copiedTimerRef.current !== null) window.clearTimeout(copiedTimerRef.current);
      copiedTimerRef.current = window.setTimeout(() => {
        copiedTimerRef.current = null;
        setCopiedLink(false);
      }, 1800);
    } catch {
      // Ignore clipboard failures in restricted environments.
    }
  }

  return (
    <div className="space-y-2.5">
      <div className="flex flex-wrap gap-2">
        <Input
          className="flex-1 min-w-28"
          aria-label={t("trade.league")}
          placeholder={t("trade.league")}
          value={league}
          onValueChange={handleLeagueInput}
          onBlur={commitCurrentLeague}
          list={datalistId}
          maxLength={128}
        />
        <datalist id={datalistId}>
          {leagues.map((l) => (
            <option key={l} value={l} />
          ))}
        </datalist>
        <Button
          size="sm"
          variant="outline"
          disabled={loadingLeagues}
          onClick={() => void loadLeagues()}
        >
          <RefreshCwIcon
            className={`size-3.5 ${loadingLeagues ? "motion-safe:animate-spin" : ""}`}
            aria-hidden="true"
          />
          {t("trade.leagues")}
        </Button>
      </div>
      {leagueNotice && (
        <p role="status" className="text-[0.6875rem] text-muted">
          {t(leagueNotice)}
        </p>
      )}
      <div className="flex flex-wrap items-center gap-2">
        {options.length > 1 && (
          <NativeSelect
            aria-label={t("items.editBase")}
            value={activeCategory}
            onValueChange={setCategory}
          >
            {options.map((o) => (
              <option key={o} value={o}>
                {t(`trade.${o.split(".")[1]}` as TranslationKey)}
              </option>
            ))}
          </NativeSelect>
        )}
        <Input
          type="number"
          min={0}
          className="flex-1 min-w-24"
          placeholder={t("trade.price")}
          value={price}
          onValueChange={setPrice}
        />
        <NativeSelect
          aria-label={t("trade.currency")}
          value={currency}
          onValueChange={setCurrency}
        >
          {(["divine", "exalted", "chaos"] as const).map((c) => (
            <option key={c} value={c}>
              {t(`trade.${c}`)}
            </option>
          ))}
        </NativeSelect>
      </div>
      <details open={jewels} className="rounded-app-sm border border-border bg-bg/50 p-2.5">
        <summary className="cursor-pointer text-fg-subtle">{t("trade.filters")}</summary>
        <div className="grid gap-2 mt-3 grid-cols-[repeat(auto-fit,minmax(9rem,1fr))]">
          {filters.map(([id, label]) => (
            <label key={id} className="text-muted space-y-1">
              <span>{t(label)}</span>
              <Input
                type="number"
                value={stats[id] ?? ""}
                onValueChange={(v) => setStats({ ...stats, [id]: v })}
                placeholder={t("trade.min")}
              />
            </label>
          ))}
        </div>
      </details>
      <label className="flex items-center gap-2 text-fg-subtle">
        <input
          type="checkbox"
          className="accent-[var(--primary)]"
          checked={unique}
          onChange={(e) => setUnique(e.target.checked)}
        />
        {t("trade.onlyUnique")}
      </label>
      <div className="flex flex-wrap items-center gap-2 pt-0.5">
        {canOpen ? (
          <a
            href={prefilledUrl}
            target="_blank"
            rel="noreferrer noopener"
            onClick={commitCurrentLeague}
            className="inline-flex items-center justify-center gap-1.5 h-[calc(var(--control-h)-0.25rem)] px-2.5 rounded-app-sm bg-primary text-primary-fg border border-primary hover:bg-primary/90 shadow-[var(--shadow-sm)] text-xs font-medium whitespace-nowrap select-none transition-[transform,background-color,border-color,color,opacity] duration-140 ease-out active:scale-[0.98]"
          >
            <ExternalLinkIcon className="size-3.5" aria-hidden="true" />
            {t("tradePage.openPrefilledMarket")}
          </a>
        ) : (
          <Button size="sm" variant="primary" disabled title={disabledReason ?? undefined}>
            <ExternalLinkIcon className="size-3.5" aria-hidden="true" />
            {t("tradePage.openPrefilledMarket")}
          </Button>
        )}
        <Button
          size="sm"
          variant="outline"
          disabled={!canOpen}
          title={disabledReason ?? undefined}
          onClick={() => void handleCopyLink()}
        >
          {copiedLink ? (
            <CheckIcon className="size-3.5 text-positive" aria-hidden="true" />
          ) : (
            <CopyIcon className="size-3.5" aria-hidden="true" />
          )}
          {t(copiedLink ? "tradePage.copiedMarketLink" : "tradePage.copyMarketLink")}
        </Button>
        {disabledReason && (
          <span className="text-[0.6875rem] text-warning">{disabledReason}</span>
        )}
      </div>
    </div>
  );
}

export function TradeWorkbench({ slot, onEquip }: { slot: PaperSlotId; onEquip: () => void }) {
  const { t } = useI18n();
  const { activeMarket, stageKey } = useBuild();
  const [text, setText] = useState("");
  const [invalid, setInvalid] = useState(false);
  const [entries, setEntries] = useState<Candidate[]>();
  const [jewels, setJewels] = useState(false);
  const [target, setTarget] = useState("75");
  const [league, setLeague] = useState(activeMarket.league);
  const latestMarketLeague = useRef(activeMarket.league);
  latestMarketLeague.current = activeMarket.league;
  const prevMarket = useRef({ stageKey, realm: activeMarket.realm });

  // Restore the active realm's league and clear stale listings when stage or realm changes.
  useEffect(() => {
    if (prevMarket.current.stageKey === stageKey && prevMarket.current.realm === activeMarket.realm) {
      return;
    }
    prevMarket.current = { stageKey, realm: activeMarket.realm };
    setLeague(latestMarketLeague.current);
    setEntries(undefined);
    setInvalid(false);
  }, [stageKey, activeMarket.realm]);

  const load = useCallback((items: Candidate[]) => {
    setInvalid(false);
    setEntries(items);
  }, []);

  const handleUserLeagueEdit = useCallback((nextLeague: string) => {
    setLeague(nextLeague);
    setEntries(undefined);
  }, []);

  return (
    <div className="space-y-4 text-xs">
      <RealmSelector league={league} />
      <div className="flex flex-wrap items-center gap-2">
        {[false, true].map((mode) => (
          <Button
            key={String(mode)}
            size="sm"
            variant={mode === jewels ? "secondary" : "ghost"}
            aria-pressed={mode === jewels}
            onClick={() => {
              setJewels(mode);
              setEntries(undefined);
            }}
          >
            {mode ? t("trade.jewels") : t(PAPER_SLOT_MAP.get(slot)!.labelKey)}
          </Button>
        ))}
        {!jewels && (
          <label className="inline-flex items-center gap-2 text-muted ml-auto whitespace-nowrap">
            {t("trade.target")}
            <Input
              type="number"
              className="max-w-16"
              value={target}
              onValueChange={setTarget}
            />
            %
          </label>
        )}
      </div>
      {jewels && <p className="text-muted">{t("trade.jewelHint")}</p>}
      <TradeSearch
        key={String(jewels)}
        slot={slot}
        jewels={jewels}
        league={league}
        onLeagueChange={setLeague}
        onUserLeagueEdit={handleUserLeagueEdit}
      />
      <div className="space-y-2 border-t border-border/70 pt-3">
        <p className="text-[0.6875rem] text-muted">{t("tradePage.pasteSectionHint")}</p>
        <Textarea
          value={text}
          onValueChange={setText}
          maxLength={1048577}
          rows={3}
          placeholder={t("trade.paste")}
        />
        <div className="flex flex-wrap items-center gap-2">
          <Button
            size="sm"
            variant="secondary"
            disabled={!text.trim()}
            onClick={() => {
              try {
                load(parseTradeItems(text));
              } catch {
                setEntries(undefined);
                setInvalid(true);
              }
            }}
          >
            {t(jewels ? "trade.read" : "trade.compare")}
          </Button>
          {text && (
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                setText("");
                setInvalid(false);
              }}
            >
              {t("tradePage.pasteClear")}
            </Button>
          )}
        </div>
        {invalid && (
          <p role="alert" className="text-negative">
            {t("trade.invalid")}
          </p>
        )}
      </div>
      {entries &&
        (entries.length ? (
          <Candidates
            entries={entries}
            slot={slot}
            jewels={jewels}
            target={target ? Number(target) : undefined}
            onEquip={onEquip}
          />
        ) : (
          <p role="status">{t("trade.empty")}</p>
        ))}
    </div>
  );
}
