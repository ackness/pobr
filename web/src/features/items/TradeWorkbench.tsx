import { useState, useEffect, useRef } from "react";
import { Button } from "../../components/ui/Button";
import { Input, Textarea } from "../../components/ui/Field";
import { PAPER_SLOT_MAP, type PaperSlotId } from "../../engine/presets";
import { parseTradeItems, type Candidate } from "../../engine/trade";
import { useI18n } from "../../i18n";
import type { TranslationKey } from "../../i18n/locales/en";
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
const selectClass =
  "min-w-0 h-[var(--control-h)] rounded-app-sm border border-border-strong bg-surface-raised px-2 text-xs text-fg";

function TradeSearch({
  slot,
  jewels,
  onLoad,
}: {
  slot: PaperSlotId;
  jewels: boolean;
  onLoad: (entries: Candidate[]) => void;
}) {
  const { t } = useI18n();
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
  const [realm, setRealm] = useState("intl");
  const [league, setLeague] = useState("");
  const [leagues, setLeagues] = useState<string[]>([]);
  const [price, setPrice] = useState("");
  const [currency, setCurrency] = useState("divine");
  const [unique, setUnique] = useState(false);
  const [stats, setStats] = useState<Record<string, string>>({});
  const [error, setError] = useState<TranslationKey>();
  const [busy, setBusy] = useState(false);
  const [url, setUrl] = useState("");
  const [blocked, setBlocked] = useState(false);
  const pending = useRef<AbortController | null>(null);
  useEffect(() => () => pending.current?.abort(), []);
  if (!options.length) return null;
  async function request(list: boolean) {
    const controller = new AbortController();
    pending.current = controller;
    setBusy(true);
    setError(undefined);
    setUrl("");
    try {
      const payload = {
        realm,
        league,
        category,
        unique,
        stats: Object.entries(stats)
          .filter(([, v]) => v.trim())
          .map(([key, v]) => ({ id: "explicit.stat_" + key, min: Number(v) })),
        price: price ? { max: Number(price), currency } : undefined,
      };
      const response = await fetch(
        list ? `/api/trade/leagues?realm=${realm}` : "/api/trade/search",
        {
          signal: controller.signal,
          method: list ? "GET" : "POST",
          credentials: "omit",
          headers: { "content-type": "application/json" },
          body: list ? undefined : JSON.stringify(payload),
        },
      );
      if (!response.ok) {
        if ([403, 429].includes(response.status)) setBlocked(true);
        setError(
          response.status === 429
            ? "trade.limit"
            : response.status === 403
              ? "trade.blocked"
              : "trade.error",
        );
        return;
      }
      const data = await response.json();
      controller.signal.throwIfAborted();
      if (list) {
        setLeagues(data.leagues);
        setLeague(data.leagues[0]);
      } else {
        setUrl(data.url);
        onLoad(data.result.length ? parseTradeItems(JSON.stringify(data)) : []);
      }
    } catch {
      setError("trade.error");
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="space-y-2.5">
      <fieldset disabled={busy || blocked} className="min-w-0 space-y-2.5">
        <div className="flex flex-wrap gap-2">
          <select
            className={selectClass}
            aria-label={t("trade.realm")}
            value={realm}
            onChange={(e) => {
              setRealm(e.target.value);
              setLeague("");
              setLeagues([]);
              setUrl("");
            }}
          >
            <option value="intl">{t("trade.intl")}</option>
            <option value="cn">{t("trade.cn")}</option>
          </select>
          <Input
            className="flex-1 min-w-28"
            placeholder={t("trade.league")}
            value={league}
            onValueChange={setLeague}
            list="trade-leagues"
            maxLength={128}
          />
          <datalist id="trade-leagues">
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
            <select
              className={selectClass}
              aria-label={t("items.editBase")}
              value={category}
              onChange={(e) => setCategory(e.target.value)}
            >
              {options.map((o) => (
                <option key={o} value={o}>
                  {t(`trade.${o.split(".")[1]}` as TranslationKey)}
                </option>
              ))}
            </select>
          )}
          <Input
            type="number"
            min={0}
            className="flex-1 min-w-24"
            placeholder={t("trade.price")}
            value={price}
            onValueChange={setPrice}
          />
          <select
            className={selectClass}
            aria-label={t("trade.currency")}
            value={currency}
            onChange={(e) => setCurrency(e.target.value)}
          >
            {(["divine", "exalted", "chaos"] as const).map((c) => (
              <option key={c} value={c}>
                {t(`trade.${c}`)}
              </option>
            ))}
          </select>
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
      {error && (
        <p role="alert" className="text-negative">
          {t(error)}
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
  const [text, setText] = useState("");
  const [invalid, setInvalid] = useState(false);
  const [entries, setEntries] = useState<Candidate[]>();
  const [jewels, setJewels] = useState(false);
  const [target, setTarget] = useState("75");
  function load(items: Candidate[]) {
    setInvalid(false);
    setEntries(items);
  }
  return (
    <div className="space-y-4 text-xs">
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
      <TradeSearch key={String(jewels)} slot={slot} jewels={jewels} onLoad={load} />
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
