import { useEffect, useState } from "react";
import { ArrowLeftIcon, ClipboardCheckIcon, Columns2Icon, PuzzleIcon } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { PanelChoices, PanelHeader } from "../../components/ui/Panel";
import { useBuild } from "../../engine/BuildProvider";
import { PAPER_SLOT_MAP, type PaperSlotId } from "../../engine/presets";
import { TRADE_TABS, type TradeTab, type WorkbenchRoute } from "../../engine/routes";
import { useI18n } from "../../i18n";
import { updateSplitLayout } from "../compare/compareSnapshot";
import { CheckItemDrawer } from "./CheckItemDrawer";
import { TradeEquippedView } from "./TradeEquippedView";
import {
  DEFAULT_CHARACTER_GOALS,
  type CharacterGoals,
} from "./tradeHelpers";
import {
  TradeRealmBar,
  useDefaultTradeMarketState,
} from "./TradeRealmBar";
import { TradeSavedView } from "./TradeSavedView";
import { TradeSlotSearch } from "./TradeSlotSearch";
import { TradeUserscriptDialog } from "./TradeUserscriptDialog";

interface ReturnOrigin {
  route: WorkbenchRoute;
  slot?: PaperSlotId;
  socket?: number;
}

export function TradePage() {
  const { t } = useI18n();
  const { routeIntent, consumeRouteIntent, navigate } = useBuild();
  const market = useDefaultTradeMarketState();

  const [activeTab, setActiveTab] = useState<TradeTab>("equipped");
  const [selectedSlot, setSelectedSlot] = useState<PaperSlotId>("ring1");
  const [selectedSocket, setSelectedSocket] = useState<number | null>(null);
  const [isJewelMode, setIsJewelMode] = useState(false);
  const [returnOrigin, setReturnOrigin] = useState<ReturnOrigin | null>(null);
  const [goals, setGoals] = useState<CharacterGoals>(DEFAULT_CHARACTER_GOALS);
  const [lastSearchUrl, setLastSearchUrl] = useState("");
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [drawerInitialText, setDrawerInitialText] = useState<string | undefined>(undefined);
  const [scriptOpen, setScriptOpen] = useState(false);

  useEffect(() => {
    if (routeIntent.route !== "trade") return;
    if (!consumeRouteIntent(routeIntent.seq)) return;
    const { slot, socket, tab, returnRoute } = routeIntent.params;
    const tradeTab =
      tab && (TRADE_TABS as readonly string[]).includes(tab) ? (tab as TradeTab) : undefined;
    if (slot) {
      setSelectedSlot(slot);
      setIsJewelMode(false);
      setActiveTab(tradeTab ?? "search");
    } else if (socket) {
      setSelectedSocket(socket);
      setIsJewelMode(true);
      setActiveTab(tradeTab ?? "search");
    } else if (tradeTab) {
      setActiveTab(tradeTab);
    }
    if (returnRoute) {
      setReturnOrigin({ route: returnRoute, slot, socket });
    }
  }, [routeIntent, consumeRouteIntent]);

  function handleReturn() {
    if (!returnOrigin) return;
    if (returnOrigin.route === "items" && returnOrigin.slot) {
      navigate("items", { slot: returnOrigin.slot, tab: "details" });
      return;
    }
    if (returnOrigin.route === "tree" && returnOrigin.socket) {
      navigate("tree", { socket: returnOrigin.socket });
      return;
    }
    navigate(returnOrigin.route);
  }

  const returnLabel = returnOrigin
    ? returnOrigin.route === "items" && returnOrigin.slot
      ? `${t("nav.items")} · ${t(PAPER_SLOT_MAP.get(returnOrigin.slot)!.labelKey)}`
      : returnOrigin.route === "tree" && returnOrigin.socket
        ? `${t("nav.tree")} #${returnOrigin.socket}`
        : t(`nav.${returnOrigin.route}`)
    : null;

  const tabs: readonly (readonly [TradeTab, string])[] = [
    ["equipped", t("tradePage.tabEquipped")],
    ["search", t("tradePage.tabSearch")],
    ["saved", t("tradePage.tabSaved")],
  ];

  function openSlotSearch(slot: PaperSlotId) {
    setSelectedSlot(slot);
    setIsJewelMode(false);
    setActiveTab("search");
  }

  function openSocketSearch(socketId: number) {
    setSelectedSocket(socketId);
    setIsJewelMode(true);
    setActiveTab("search");
  }

  function openCheckDrawer(prefill?: string) {
    setDrawerInitialText(prefill);
    setDrawerOpen(true);
  }

  return (
    <div className="flex flex-col gap-4">
      <PanelHeader title={t("tradePage.title")} description={t("tradePage.description")}>
        <div className="flex flex-wrap items-center gap-2">
          {returnLabel && (
            <Button size="sm" variant="outline" onClick={handleReturn}>
              <ArrowLeftIcon className="size-3.5" aria-hidden="true" />
              {t("tradePage.returnTo", { target: returnLabel })}
            </Button>
          )}
          <Button
            size="sm"
            variant="outline"
            title={t("split.gearTradeHint")}
            onClick={() => {
              updateSplitLayout({ gearTradeSplit: true });
              navigate("items", { slot: selectedSlot });
            }}
          >
            <Columns2Icon className="size-3.5" aria-hidden="true" />
            {t("split.gearTradeFromTrade")}
          </Button>
          <Button size="sm" variant="outline" onClick={() => setScriptOpen(true)}>
            <PuzzleIcon className="size-3.5" aria-hidden="true" />
            {t("tradePage.scriptBtn")}
          </Button>
          <Button size="sm" variant="primary" onClick={() => openCheckDrawer(undefined)}>
            <ClipboardCheckIcon className="size-3.5" aria-hidden="true" />
            {t("tradePage.checkItem")}
          </Button>
        </div>
      </PanelHeader>

      <TradeRealmBar market={market} lastSearchUrl={lastSearchUrl} />

      <div className="flex flex-wrap items-center gap-1.5">
        <PanelChoices options={tabs} value={activeTab} onValueChange={setActiveTab} />
      </div>

      {activeTab === "equipped" && (
        <TradeEquippedView
          goals={goals}
          onSelectSlot={openSlotSearch}
          onSelectSocket={openSocketSearch}
        />
      )}

      {activeTab === "search" && (
        <TradeSlotSearch
          market={market}
          selectedSlot={selectedSlot}
          onSelectSlot={setSelectedSlot}
          isJewelMode={isJewelMode}
          selectedSocket={selectedSocket}
          onToggleJewelMode={setIsJewelMode}
          goals={goals}
          onChangeGoals={setGoals}
          onSearchUrl={setLastSearchUrl}
        />
      )}

      {activeTab === "saved" && (
        <TradeSavedView
          onCheckText={(rawText) => openCheckDrawer(rawText)}
          onSearchSlot={openSlotSearch}
        />
      )}

      <CheckItemDrawer
        open={drawerOpen}
        onOpenChange={setDrawerOpen}
        initialText={drawerInitialText}
        selectedSlot={selectedSlot}
        goals={goals}
        onOpenUserscript={() => {
          setDrawerOpen(false);
          setScriptOpen(true);
        }}
      />

      <TradeUserscriptDialog
        open={scriptOpen}
        onOpenChange={setScriptOpen}
        realm={market.realm}
      />
    </div>
  );
}
