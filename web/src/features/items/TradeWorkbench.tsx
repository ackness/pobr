import { useCallback, useEffect, useId, useRef, useState } from "react";
import { RealmSelector } from "../../components/shared/RealmSelector";
import { Button } from "../../components/ui/Button";
import { Input, NativeSelect, Textarea } from "../../components/ui/Field";
import { useBuild } from "../../engine/BuildProvider";
import { PAPER_SLOT_MAP, type PaperSlotId } from "../../engine/presets";
import { isValidLeagueName, type RealmId } from "../../engine/realm";
import { parseTradeItems, type Candidate } from "../../engine/trade";
import { useI18n, type TranslationKey } from "../../i18n";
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

const categories: Record<string, string> = {
  helmet: "armour.helmet",
  body: "armour.chest",
  gloves: "armour.gloves",
  boots: "armour.boots",
  amulet: "accessory.amulet",
  ring: "accessory.ring",
  belt: "accessory.belt",
  flask: "flask",
  charm: "flask.charm",
  shield: "armour.shield",
  focus: "armour.focus",
  quiver: "armour.quiver",
};
const weapons = [
  "bow",
  "crossbow",
  "wand",
  "spear",
  "dagger",
  "sceptre",
  "staff",
  "warstaff",
  "onemace",
  "twomace",
  "claw",
  "flail",
  "talisman",
  "onesword",
  "oneaxe",
] as const;

function TradeSearch({
  slot,
  jewels,
  league,
  onLeagueChange,
  onUserLeagueEdit,
  onLoad,
  onClearResults,
}: {
  slot: PaperSlotId;
  jewels: boolean;
  league: string;
  onLeagueChange: (league: string) => void;
  onUserLeagueEdit: (league: string) => void;
  onLoad: (entries: Candidate[]) => void;
  onClearResults: () => void;
}) {
  const { t } = useI18n();
  const { activeMarket, setRealmLeague, stageKey } = useBuild();
  const realm = activeMarket.realm;
  const datalistId = useId();
  const options = jewels
    ? ["jewel"]
    : PAPER_SLOT_MAP.get(slot)!.allowedGroups.flatMap((g) =>
        g === "weapon_main"
          ? weapons.map((w) => "weapon." + w)
          : categories[g]
            ? [categories[g]]
            : [],
      );
  const [category, setCategory] = useState(options[0]);
  const activeCategory = options.includes(category) ? category : options[0];
  const [leagues, setLeagues] = useState<string[]>([]);
  const [price, setPrice] = useState("");
  const [currency, setCurrency] = useState("divine");
  const [unique, setUnique] = useState(false);
  const [stats, setStats] = useState<Record<string, string>>({});
  const [error, setError] = useState<TranslationKey>();
  const [busy, setBusy] = useState(false);
  const [url, setUrl] = useState("");
  const [blockedRealms, setBlockedRealms] = useState<Partial<Record<RealmId, "trade.limit" | "trade.blocked">>>({});
  const pending = useRef<AbortController | null>(null);
  const requestSeq = useRef(0);
  const prevContext = useRef({ stageKey, realm });

  const cancelPending = useCallback(() => {
    requestSeq.current += 1;
    pending.current?.abort();
    pending.current = null;
    setBusy(false);
  }, []);

  useEffect(() => () => {
    requestSeq.current += 1;
    pending.current?.abort();
    pending.current = null;
  }, []);

  // Cancel in-flight fetches and clear stale realm/stage links and leagues when stage or realm changes.
  useEffect(() => {
    if (prevContext.current.stageKey === stageKey && prevContext.current.realm === realm) return;
    prevContext.current = { stageKey, realm };
    cancelPending();
    setLeagues([]);
    setUrl("");
    setError(undefined);
  }, [stageKey, realm, cancelPending]);

  if (!options.length) return null;
  const blockedError = blockedRealms[realm];
  const blocked = blockedError !== undefined;
  const visibleError = error ?? blockedError;

  function handleLeagueInput(nextLeague: string) {
    cancelPending();
    setUrl("");
    setError(undefined);
    onUserLeagueEdit(nextLeague);
    const trimmed = nextLeague.trim();
    if (leagues.includes(trimmed)) {
      setRealmLeague(realm, trimmed);
    }
  }

  async function request(list: boolean) {
    if (blocked) return;
    const targetRealm = realm;
    const targetLeague = league.trim();
    if (!list && !targetLeague) return;

    const seq = ++requestSeq.current;
    pending.current?.abort();
    const controller = new AbortController();
    pending.current = controller;
    setBusy(true);
    setError(undefined);
    setUrl("");
    if (!list) onClearResults();

    try {
      const payload = {
        realm: targetRealm,
        league: targetLeague,
        category: activeCategory,
        unique,
        stats: Object.entries(stats)
          .filter(([, v]) => v.trim())
          .map(([key, v]) => ({ id: "explicit.stat_" + key, min: Number(v) })),
        price: price ? { max: Number(price), currency } : undefined,
      };
      const response = await fetch(
        list ? `/api/trade/leagues?realm=${targetRealm}` : "/api/trade/search",
        {
          signal: controller.signal,
          method: list ? "GET" : "POST",
          credentials: "omit",
          headers: { "content-type": "application/json" },
          body: list ? undefined : JSON.stringify(payload),
        },
      );
      if (controller.signal.aborted || seq !== requestSeq.current) return;
      if (!response.ok) {
        const failureKey: TranslationKey =
          response.status === 429
            ? "trade.limit"
            : response.status === 403
              ? "trade.blocked"
              : "trade.error";
        if (response.status === 429 || response.status === 403) {
          setBlockedRealms((prev) => ({ ...prev, [targetRealm]: failureKey }));
        }
        setError(failureKey);
        return;
      }
      const data = await response.json();
      if (controller.signal.aborted || seq !== requestSeq.current) return;
      if (list) {
        const validLeagues = Array.isArray(data.leagues)
          ? data.leagues.filter(isValidLeagueName)
          : [];
        setLeagues(validLeagues);
        if (validLeagues.length > 0) {
          const picked = validLeagues.includes(targetLeague) ? targetLeague : validLeagues[0]!;
          onLeagueChange(picked);
          setRealmLeague(targetRealm, picked);
        }
      } else {
        setUrl(typeof data.url === "string" ? data.url : "");
        setRealmLeague(targetRealm, targetLeague);
        onLoad(Array.isArray(data.result) && data.result.length ? parseTradeItems(JSON.stringify(data)) : []);
      }
    } catch {
      if (controller.signal.aborted || seq !== requestSeq.current) return;
      setError("trade.error");
    } finally {
      if (seq === requestSeq.current) {
        if (pending.current === controller) pending.current = null;
        setBusy(false);
      }
    }
  }
  return (
    <div className="space-y-2.5">
      <fieldset disabled={busy || blocked} className="min-w-0 space-y-2.5">
        <div className="flex flex-wrap gap-2">
          <Input
            className="flex-1 min-w-28"
            aria-label={t("trade.league")}
            placeholder={t("trade.league")}
            value={league}
            onValueChange={handleLeagueInput}
            list={datalistId}
            maxLength={128}
          />
          <datalist id={datalistId}>
            {leagues.map((l) => (
              <option key={l} value={l} />
            ))}
          </datalist>
          <Button size="sm" variant="outline" onClick={() => void request(true)}>
            {t("trade.leagues")}
          </Button>
        </div>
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
        <Button
          size="sm"
          onClick={() => void request(false)}
          disabled={!league.trim() || (!!price && Number(price) <= 0)}
        >
          {t(busy ? "overview.loadingSample" : "trade.search")}
        </Button>
      </fieldset>
      {visibleError && (
        <p role="alert" className="text-negative">
          {t(visibleError)}
        </p>
      )}
      {url && (
        <a className="text-primary underline" href={url} target="_blank" rel="noreferrer">
          {t("trade.open")}
        </a>
      )}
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

  const clearResults = useCallback(() => {
    setEntries(undefined);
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
      <div className="space-y-2">
        <Textarea
          value={text}
          onValueChange={setText}
          maxLength={1048577}
          rows={3}
          placeholder={t("trade.paste")}
        />
        <Button
          size="sm"
          variant="outline"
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
        {invalid && (
          <p role="alert" className="text-negative">
            {t("trade.invalid")}
          </p>
        )}
      </div>
      <TradeSearch
        key={String(jewels)}
        slot={slot}
        jewels={jewels}
        league={league}
        onLeagueChange={setLeague}
        onUserLeagueEdit={handleUserLeagueEdit}
        onLoad={load}
        onClearResults={clearResults}
      />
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
