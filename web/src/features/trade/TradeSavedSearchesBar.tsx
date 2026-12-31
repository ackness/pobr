import { useEffect, useMemo, useRef, useState } from "react";
import {
  BookmarkIcon,
  CheckIcon,
  CopyIcon,
  DownloadIcon,
  PencilIcon,
  SaveIcon,
  Share2Icon,
  ShieldCheckIcon,
  Trash2Icon,
  UploadIcon,
} from "lucide-react";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import {
  Dialog,
  DialogBackdrop,
  DialogCloseIconButton,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "../../components/ui/Dialog";
import { Input, NativeSelect, Textarea } from "../../components/ui/Field";
import type { RealmId } from "../../engine/realm";
import { useI18n, type TranslationKey } from "../../i18n";
import { useTransientFlag } from "../../lib/useTransientFlag";
import {
  createSavedSearch,
  decodeSharedTradeSearch,
  deleteSavedSearch,
  duplicateSavedSearch,
  encodeSharedTradeSearch,
  loadSavedSearches,
  persistSavedSearches,
  renameSavedSearch,
  upsertSavedSearch,
  type SavedTradeSearch,
  type SavedTradeSearchDraft,
} from "./savedSearches";

export function TradeSavedSearchesBar({
  realm,
  league,
  defaultName,
  buildDraft,
  onApplySearch,
}: {
  realm: RealmId;
  league: string;
  defaultName: string;
  buildDraft: (name: string) => SavedTradeSearchDraft;
  onApplySearch: (search: SavedTradeSearch, source: "saved" | "shared") => void;
}) {
  const { t } = useI18n();
  const [saved, setSaved] = useState<SavedTradeSearch[]>(() => loadSavedSearches());
  const [selectedId, setSelectedId] = useState<string>(() => saved[0]?.id ?? "");
  const [inlineMode, setInlineMode] = useState<null | "save" | "rename">(null);
  const [nameInput, setNameInput] = useState("");
  const composingRef = useRef(false);

  const [shareOpen, setShareOpen] = useState(false);
  const [shareCode, setShareCode] = useState("");
  const [sharePayload, setSharePayload] = useState<SavedTradeSearchDraft | null>(null);
  const [shareCopied, triggerShareCopied, clearShareCopied] = useTransientFlag(2000);

  const [importOpen, setImportOpen] = useState(false);
  const [importText, setImportText] = useState("");

  const selected = useMemo(
    () => saved.find((item) => item.id === selectedId) ?? null,
    [saved, selectedId],
  );

  useEffect(() => {
    if (selectedId && !saved.some((item) => item.id === selectedId)) {
      setSelectedId(saved[0]?.id ?? "");
    }
  }, [saved, selectedId]);

  const decodedImport = useMemo(() => {
    if (!importText.trim()) return null;
    return decodeSharedTradeSearch(importText);
  }, [importText]);

  function commitList(next: SavedTradeSearch[]) {
    setSaved(next);
    persistSavedSearches(next);
  }

  function openSaveNew() {
    setNameInput(defaultName);
    setInlineMode("save");
  }

  function openRename() {
    if (!selected) return;
    setNameInput(selected.name);
    setInlineMode("rename");
  }

  function handleInlineSubmit() {
    const trimmed = nameInput.trim();
    if (!trimmed) return;
    if (inlineMode === "save") {
      const created = createSavedSearch(buildDraft(trimmed));
      commitList(upsertSavedSearch(saved, created));
      setSelectedId(created.id);
    } else if (inlineMode === "rename" && selected) {
      commitList(renameSavedSearch(saved, selected.id, trimmed));
    }
    setInlineMode(null);
    setNameInput("");
  }

  function handleUpdateSelected() {
    if (!selected) return;
    const draft = buildDraft(selected.name);
    const updated: SavedTradeSearch = {
      ...draft,
      id: selected.id,
      updatedAt: Date.now(),
    };
    commitList(upsertSavedSearch(saved, updated));
  }

  function handleDuplicate() {
    if (!selected) return;
    const { next, created } = duplicateSavedSearch(
      saved,
      selected.id,
      t("tradePage.savedSearchCopySuffix"),
    );
    commitList(next);
    if (created) setSelectedId(created.id);
  }

  function handleDelete() {
    if (!selected) return;
    const next = deleteSavedSearch(saved, selected.id);
    commitList(next);
    setSelectedId(next[0]?.id ?? "");
    if (inlineMode === "rename") setInlineMode(null);
  }

  function openShareDialog() {
    const payload = buildDraft(
      selected?.name || defaultName || `${realm}/${league || "trade"}`,
    );
    setSharePayload(payload);
    setShareCode(encodeSharedTradeSearch(payload));
    clearShareCopied();
    setShareOpen(true);
  }

  async function handleCopyShare() {
    if (!shareCode) return;
    try {
      await navigator.clipboard.writeText(shareCode);
      triggerShareCopied();
    } catch {
      // Clipboard may be unavailable; textarea remains selectable.
    }
  }

  function handleApplyImport(saveLocally: boolean) {
    if (!decodedImport) return;
    if (saveLocally) {
      const stored = createSavedSearch({
        name: decodedImport.name,
        realm: decodedImport.realm,
        league: decodedImport.league,
        slot: decodedImport.slot,
        isJewelMode: decodedImport.isJewelMode,
        category: decodedImport.category,
        budget: decodedImport.budget,
        uniqueOnly: decodedImport.uniqueOnly,
        searchMode: decodedImport.searchMode,
        statGroups: decodedImport.statGroups,
        customFilters: decodedImport.customFilters,
        keptMods: decodedImport.keptMods,
        categoryFilters: decodedImport.categoryFilters,
      });
      commitList(upsertSavedSearch(saved, stored));
      setSelectedId(stored.id);
    }
    onApplySearch(decodedImport, "shared");
    setImportOpen(false);
    setImportText("");
  }

  const importFilterCount = decodedImport
    ? decodedImport.customFilters.length +
      decodedImport.keptMods.length +
      Object.entries(decodedImport.categoryFilters).filter(
        ([, val]) => val !== "" && val !== "any",
      ).length
    : 0;

  return (
    <div className="rounded-app-sm border border-border/80 bg-bg/50 px-3 py-2 space-y-2">
      <div className="flex flex-wrap items-center gap-1.5">
        <span className="inline-flex items-center gap-1.5 font-medium text-fg-subtle mr-1">
          <BookmarkIcon className="size-3.5 text-primary" aria-hidden="true" />
          {t("tradePage.savedSearchesLabel")}
        </span>

        {saved.length > 0 ? (
          <NativeSelect
            size="sm"
            aria-label={t("tradePage.savedSearchesLabel")}
            value={selectedId}
            onValueChange={setSelectedId}
            className="min-w-44 max-w-64"
          >
            {saved.map((item) => (
              <option key={item.id} value={item.id}>
                {item.name} ({t(`trade.${item.realm}` as TranslationKey)}
                {item.league ? ` · ${item.league}` : ""})
              </option>
            ))}
          </NativeSelect>
        ) : (
          <span className="text-[0.6875rem] text-muted">{t("tradePage.savedSearchesEmpty")}</span>
        )}

        {selected && (
          <div className="flex flex-wrap items-center gap-1">
            <Button
              size="sm"
              variant="secondary"
              onClick={() => onApplySearch(selected, "saved")}
            >
              <DownloadIcon className="size-3" aria-hidden="true" />
              {t("tradePage.savedSearchLoad")}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              onClick={handleUpdateSelected}
              title={t("tradePage.savedSearchUpdate")}
            >
              <SaveIcon className="size-3" aria-hidden="true" />
              {t("tradePage.savedSearchUpdate")}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              onClick={openRename}
              aria-label={t("tradePage.savedSearchRename")}
              title={t("tradePage.savedSearchRename")}
            >
              <PencilIcon className="size-3" aria-hidden="true" />
            </Button>
            <Button
              size="sm"
              variant="ghost"
              onClick={handleDuplicate}
              aria-label={t("tradePage.savedSearchDuplicate")}
              title={t("tradePage.savedSearchDuplicate")}
            >
              <CopyIcon className="size-3" aria-hidden="true" />
            </Button>
            <Button
              size="sm"
              variant="ghost"
              onClick={handleDelete}
              aria-label={t("tradePage.savedSearchDelete")}
              title={t("tradePage.savedSearchDelete")}
            >
              <Trash2Icon className="size-3" aria-hidden="true" />
            </Button>
          </div>
        )}

        <div className="flex flex-wrap items-center gap-1 ml-auto">
          <Button size="sm" variant="outline" onClick={openSaveNew}>
            <SaveIcon className="size-3" aria-hidden="true" />
            {t(selected ? "tradePage.savedSearchSaveNew" : "tradePage.savedSearchSave")}
          </Button>
          <Button
            size="sm"
            variant="outline"
            onClick={openShareDialog}
          >
            <Share2Icon className="size-3" aria-hidden="true" />
            {t("tradePage.savedSearchShare")}
          </Button>
          <Button
            size="sm"
            variant="outline"
            onClick={() => {
              setImportText("");
              setImportOpen(true);
            }}
          >
            <UploadIcon className="size-3" aria-hidden="true" />
            {t("tradePage.savedSearchImport")}
          </Button>
        </div>
      </div>

      {inlineMode && (
        <div className="flex flex-wrap items-center gap-1.5 pt-1 border-t border-border/50">
          <Input
            aria-label={t("tradePage.savedSearchNamePlaceholder")}
            placeholder={t("tradePage.savedSearchNamePlaceholder")}
            value={nameInput}
            onValueChange={setNameInput}
            maxLength={80}
            className="flex-1 min-w-44"
            onCompositionStart={() => {
              composingRef.current = true;
            }}
            onCompositionEnd={() => {
              composingRef.current = false;
            }}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                setInlineMode(null);
                return;
              }
              if (e.key !== "Enter") return;
              if (e.nativeEvent.isComposing || composingRef.current || e.keyCode === 229) return;
              e.preventDefault();
              handleInlineSubmit();
            }}
          />
          <Button
            size="sm"
            variant="primary"
            disabled={!nameInput.trim()}
            onClick={handleInlineSubmit}
          >
            {t("tradePage.savedSearchSaveConfirm")}
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setInlineMode(null)}>
            {t("tradePage.savedSearchCancel")}
          </Button>
        </div>
      )}

      <Dialog open={shareOpen} onOpenChange={setShareOpen}>
        <DialogBackdrop className="fixed inset-0 bg-black/60 backdrop-blur-[2px] z-50" />
        <DialogContent className="fixed left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2 z-50 w-[min(32rem,calc(100vw-1.5rem))] max-h-[86dvh] overflow-y-auto rounded-app border border-border bg-surface-overlay p-5 shadow-2xl space-y-3.5">
          <div className="flex items-start justify-between gap-3">
            <div className="min-w-0">
              <DialogTitle>{t("tradePage.savedSearchShareTitle")}</DialogTitle>
              <DialogDescription>{t("tradePage.savedSearchShareDesc")}</DialogDescription>
            </div>
            <DialogCloseIconButton label={t("tradePage.savedSearchDismiss")} />
          </div>
          <Textarea rows={4} readOnly value={shareCode} onValueChange={() => {}} />
          <div className="flex flex-wrap items-center justify-between gap-2">
            <Button size="sm" variant="primary" onClick={() => void handleCopyShare()}>
              {shareCopied ? (
                <CheckIcon className="size-3.5" aria-hidden="true" />
              ) : (
                <CopyIcon className="size-3.5" aria-hidden="true" />
              )}
              {t(shareCopied ? "tradePage.savedSearchShareCopied" : "tradePage.savedSearchShareCopy")}
            </Button>
            <Badge variant="outline">
              {t(`trade.${sharePayload?.realm ?? realm}` as TranslationKey)}
              {(sharePayload?.league ?? league) ? ` · ${sharePayload?.league ?? league}` : ""}
            </Badge>
          </div>
          <p className="flex items-start gap-1.5 text-[0.6875rem] text-muted leading-relaxed">
            <ShieldCheckIcon className="size-3.5 text-positive shrink-0 mt-0.5" aria-hidden="true" />
            <span>{t("tradePage.savedSearchSharePrivacy")}</span>
          </p>
        </DialogContent>
      </Dialog>

      <Dialog open={importOpen} onOpenChange={setImportOpen}>
        <DialogBackdrop className="fixed inset-0 bg-black/60 backdrop-blur-[2px] z-50" />
        <DialogContent className="fixed left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2 z-50 w-[min(32rem,calc(100vw-1.5rem))] max-h-[86dvh] overflow-y-auto rounded-app border border-border bg-surface-overlay p-5 shadow-2xl space-y-3.5">
          <div className="flex items-start justify-between gap-3">
            <div className="min-w-0">
              <DialogTitle>{t("tradePage.savedSearchImportTitle")}</DialogTitle>
              <DialogDescription>{t("tradePage.savedSearchImportDesc")}</DialogDescription>
            </div>
            <DialogCloseIconButton label={t("tradePage.savedSearchDismiss")} />
          </div>
          <Textarea
            rows={4}
            value={importText}
            onValueChange={setImportText}
            placeholder={t("tradePage.savedSearchImportPlaceholder")}
          />
          {importText.trim() && !decodedImport && (
            <p role="alert" className="text-xs text-negative">
              {t("tradePage.savedSearchImportInvalid")}
            </p>
          )}
          {decodedImport && (
            <div className="rounded-app-sm border border-border bg-bg/60 px-3 py-2 text-xs text-fg-subtle">
              {t("tradePage.savedSearchImportPreview", {
                name: decodedImport.name,
                realm: t(`trade.${decodedImport.realm}` as TranslationKey),
                league: decodedImport.league || "—",
                category: decodedImport.category,
                count: importFilterCount,
              })}
            </div>
          )}
          <div className="flex flex-wrap items-center justify-end gap-2">
            <Button size="sm" variant="ghost" onClick={() => setImportOpen(false)}>
              {t("tradePage.savedSearchCancel")}
            </Button>
            <Button
              size="sm"
              variant="outline"
              disabled={!decodedImport}
              onClick={() => handleApplyImport(false)}
            >
              {t("tradePage.savedSearchImportApply")}
            </Button>
            <Button
              size="sm"
              variant="primary"
              disabled={!decodedImport}
              onClick={() => handleApplyImport(true)}
            >
              {t("tradePage.savedSearchImportSave")}
            </Button>
          </div>
        </DialogContent>
      </Dialog>
    </div>
  );
}
