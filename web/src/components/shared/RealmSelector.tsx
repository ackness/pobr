import { useBuild } from "../../engine/BuildProvider";
import {
  isRealmId,
  REALM_IDS,
  REALMS,
  type ActiveMarket,
  type RealmPreference,
} from "../../engine/realm";
import { useI18n } from "../../i18n";
import { Badge } from "../ui/Badge";
import { cn } from "../ui/cn";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "../ui/SegmentedControl";

export interface RealmSelectorProps {
  /** Live league value (e.g. from Trade search input). Defaults to `activeMarket.league`. */
  league?: string;
  compact?: boolean;
  /** `"inline"` omits outer border/padding and duplicate league badges for single-row toolbars. */
  variant?: "card" | "inline";
  onModeChange?: (mode: RealmPreference) => void;
  className?: string;
}

function formatMarketReason(
  market: ActiveMarket,
  t: ReturnType<typeof useI18n>["t"],
): string {
  switch (market.reason) {
    case "override":
      if (market.sourceRealm && market.sourceRealm !== market.realm) {
        return t("realm.reason.overrideFromSource", {
          source: t(REALMS[market.sourceRealm].labelKey),
        });
      }
      return t("realm.reason.override");
    case "character":
      return t("realm.reason.character");
    case "setting":
      return t("realm.reason.setting");
    case "locale":
      return t("realm.reason.locale");
  }
}

export function RealmSelector({
  league,
  compact = false,
  variant = "card",
  onModeChange,
  className,
}: RealmSelectorProps) {
  const { t } = useI18n();
  const { activeMarket, setMarketOverride } = useBuild();
  const mode: RealmPreference = activeMarket.isOverride ? activeMarket.realm : "auto";
  const realmLabel = t(REALMS[activeMarket.realm].labelKey);
  const effectiveLeague = (league ?? activeMarket.league).trim();
  const reasonLabel = formatMarketReason(activeMarket, t);

  function handleChange(value: string | null) {
    if (value === "auto") {
      setMarketOverride(undefined);
      onModeChange?.("auto");
    } else if (isRealmId(value)) {
      setMarketOverride(value);
      onModeChange?.(value);
    }
  }

  const control = (
    <SegmentedControl
      aria-label={t("realm.selectorLabel")}
      data-size="sm"
      value={mode}
      onValueChange={handleChange}
    >
      <SegmentedControlIndicator />
      <SegmentedControlItem value="auto">{t("realm.auto")}</SegmentedControlItem>
      {REALM_IDS.map((realmId) => (
        <SegmentedControlItem key={realmId} value={realmId}>
          {t(REALMS[realmId].labelKey)}
        </SegmentedControlItem>
      ))}
    </SegmentedControl>
  );

  if (variant === "inline") {
    return (
      <div
        className={cn("flex flex-wrap items-center gap-2.5 min-w-0", className)}
        data-testid="realm-selector"
        data-effective-realm={activeMarket.realm}
        data-market-reason={activeMarket.reason}
      >
        {control}
        <span
          className={cn(
            "text-xs whitespace-nowrap",
            activeMarket.isOverride ? "text-warning font-medium" : "text-fg-subtle",
          )}
        >
          {realmLabel}
        </span>
        {!compact && (
          <span
            className="text-[0.6875rem] text-muted truncate"
            data-testid="realm-reason"
            title={reasonLabel}
          >
            · {reasonLabel}
          </span>
        )}
      </div>
    );
  }

  return (
    <div
      className={cn(
        "rounded-app-sm border border-border bg-bg/50 px-2.5 py-2 space-y-1.5",
        className,
      )}
      data-testid="realm-selector"
      data-effective-realm={activeMarket.realm}
      data-market-reason={activeMarket.reason}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        {control}

        <div className="flex flex-wrap items-center gap-1.5">
          <Badge variant={activeMarket.isOverride ? "warning" : "primary"}>
            {t("realm.activeMarket", { realm: realmLabel })}
          </Badge>
          {effectiveLeague ? (
            <Badge variant="outline">
              {t("realm.leagueLabel", { league: effectiveLeague })}
            </Badge>
          ) : (
            <Badge variant="neutral">{t("realm.leagueUnset")}</Badge>
          )}
        </div>
      </div>

      {!compact && (
        <p className="text-[0.6875rem] text-muted leading-snug" data-testid="realm-reason">
          {reasonLabel}
        </p>
      )}
    </div>
  );
}
