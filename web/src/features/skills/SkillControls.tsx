import { useMemo, useState } from "react";
import {
  Command,
  CommandInput,
  CommandItem,
  CommandList,
} from "@ui-sdk/react/command";
import { CheckIcon, PlusIcon, SearchIcon, Trash2Icon } from "lucide-react";
import { ArtSprite } from "../../components/shared/ArtSprite";
import { Badge } from "../../components/ui/Badge";
import { boundedNumberProps, Input, NativeSelect } from "../../components/ui/Field";
import { cn } from "../../components/ui/cn";
import { useBuild } from "../../engine/BuildProvider";
import { cleanPoeMarkup } from "../../engine/format";
import type { UiSkillEntry } from "../../engine/types";
import { useI18n } from "../../i18n";
import { resolveSkillSprite, useArtManifest } from "../../lib/artAtlas";
import {
  PICKER_FILTER_TAGS,
  extractPositiveSupportTags,
  skillTagLabel,
  skillTags,
} from "./skillTags";

export function useSkillIcon() {
  const manifest = useArtManifest();
  return (id: string | undefined, baseId?: string, size = 24) => (
    <ArtSprite
      manifest={manifest}
      frame={resolveSkillSprite(manifest, id, baseId)}
      size={size}
      className="shrink-0 rounded-app-sm"
    />
  );
}

const PICKERS = {
  first: ["skills.searchActive", 24],
  group: ["skills.addGroupPlaceholder", 24],
  socket: ["skills.searchSocketedSkill", 20],
  support: ["skills.searchSupport", 48],
  buff: ["skills.searchBuff", 18],
  minion: ["skills.searchMinion", 20],
} as const;

type Option = Pick<
  UiSkillEntry,
  "id" | "name" | "base_id" | "types" | "allowed" | "excluded" | "is_lineage" | "uncraftable_gem"
>;

function filterTagsForOption(item: Option, kind: keyof typeof PICKERS): Set<string> {
  if (item.types?.length) return new Set(item.types);
  if (kind === "support") return extractPositiveSupportTags(item.allowed, item.excluded);
  return new Set();
}

export function SkillPicker({
  kind,
  items,
  selected,
  conflictingSupports,
  onPick,
}: {
  kind: keyof typeof PICKERS;
  items?: readonly Option[];
  selected?: ReadonlySet<string>;
  conflictingSupports?: ReadonlyMap<string, readonly string[]>;
  onPick: (id: string) => void;
}) {
  const { t, locale } = useI18n();
  const { localizeSkill, localizeMinion } = useBuild();
  const icon = useSkillIcon();
  const [query, setQuery] = useState("");
  const [selectedTags, setSelectedTags] = useState<string[]>([]);
  const [prompt, limit] = PICKERS[kind];
  const placeholder = t(prompt);
  const first = kind === "first";
  const grid = kind === "socket" || kind === "support";
  const supportsTagFilter = kind === "first" || kind === "group" || kind === "socket" || kind === "support";
  const itemTagMap = useMemo(() => {
    const map = new Map<string, Set<string>>();
    if (!supportsTagFilter || !items?.length) return map;
    for (const item of items) map.set(item.id, filterTagsForOption(item, kind));
    return map;
  }, [supportsTagFilter, items, kind]);
  const availableTags = useMemo(() => {
    if (!supportsTagFilter || !items?.length) return [];
    const present = new Set<string>();
    for (const tags of itemTagMap.values()) {
      for (const tag of tags) present.add(tag);
    }
    return PICKER_FILTER_TAGS.filter((tag) => present.has(tag));
  }, [supportsTagFilter, items, itemTagMap]);
  const activeTags = useMemo(
    () => selectedTags.filter((tag) => availableTags.includes(tag as (typeof PICKER_FILTER_TAGS)[number])),
    [selectedTags, availableTags],
  );
  const toggleTag = (tag: string) =>
    setSelectedTags((prev) => (prev.includes(tag) ? prev.filter((x) => x !== tag) : [...prev, tag]));

  const localize = kind === "minion" ? localizeMinion : localizeSkill;
  const results = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q && !first && activeTags.length === 0) return [];
    const matches = [];
    for (const item of items ?? []) {
      if (!q && activeTags.length === 0 && !item.base_id) continue;
      if (activeTags.length > 0) {
        const tags = itemTagMap.get(item.id);
        if (!tags || !activeTags.every((tag) => tags.has(tag))) continue;
      }
      const label = localize(item.id, item.name);
      if (
        q &&
        !label.toLowerCase().includes(q) &&
        !item.name.toLowerCase().includes(q) &&
        (kind === "buff" || !item.id.toLowerCase().includes(q))
      )
        continue;
      matches.push({ item, label });
      if (matches.length === limit) break;
    }
    return matches;
  }, [query, first, activeTags, items, itemTagMap, localize, kind, limit]);

  return (
    <Command
      query={query}
      onQueryChange={setQuery}
      filter={false}
      onAction={(id) => {
        if (kind === "support" && !selected?.has(id) && conflictingSupports?.has(id)) return;
        onPick(id);
        if (kind !== "buff") setQuery("");
      }}
    >
      <div className="relative">
        <SearchIcon
          aria-hidden="true"
          className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted"
        />
        <CommandInput
          aria-label={placeholder}
          placeholder={placeholder}
          className="w-full min-w-0 h-[var(--control-h)] pl-8 pr-2 rounded-app-sm border border-border-input bg-surface-raised text-fg text-base sm:text-xs placeholder:text-muted focus:border-primary"
        />
      </div>
      {availableTags.length > 0 && (
        <div
          role="group"
          aria-label={t("skills.tagFilterLabel")}
          className="mt-1.5 flex flex-wrap items-center gap-1"
        >
          {availableTags.map((tag) => {
            const on = activeTags.includes(tag);
            return (
              <button
                key={tag}
                type="button"
                aria-pressed={on}
                onClick={() => toggleTag(tag)}
                className={cn(
                  "px-2 py-0.5 rounded-full border text-[0.6875rem] cursor-pointer transition-colors",
                  on
                    ? "border-primary/60 bg-accent text-accent-fg font-semibold"
                    : "border-border bg-bg/60 text-muted hover:text-fg hover:border-border-strong",
                )}
              >
                {skillTagLabel(tag, locale)}
              </button>
            );
          })}
          {activeTags.length > 0 && (
            <button
              type="button"
              onClick={() => setSelectedTags([])}
              className="px-1.5 py-0.5 text-[0.6875rem] text-muted hover:text-fg underline cursor-pointer"
            >
              {t("skills.tagFilterClear")}
            </button>
          )}
        </div>
      )}
      <CommandList
        className={cn(
          "mt-2 overflow-y-auto overscroll-contain empty:hidden",
          first
            ? "grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 gap-2 max-h-[26rem]"
            : grid
              ? "grid grid-cols-1 sm:grid-cols-2 gap-1.5 max-h-52"
              : "max-h-56 divide-y divide-border rounded-app-sm border border-border bg-bg",
        )}
      >
        {results.map(({ item: { id, base_id, types, is_lineage, uncraftable_gem }, label }) => {
          const picked = selected?.has(id);
          const conflictOwners =
            kind === "support" && !picked ? conflictingSupports?.get(id) : undefined;
          const isFamilyBlocked = Boolean(conflictOwners?.length);
          const conflictTitle = conflictOwners?.length
            ? t("skills.sameFamilyConflictTitle", {
                names: conflictOwners.map((cid) => localizeSkill(cid)).join(", "),
              })
            : undefined;
          return (
            <CommandItem
              key={id}
              value={id}
              label={label}
              title={conflictTitle}
              aria-label={
                picked && kind === "buff"
                  ? `${t("skills.remove")} · ${label}`
                  : conflictTitle
                    ? `${label} · ${conflictTitle}`
                    : undefined
              }
              disabled={(picked && kind !== "buff") || isFamilyBlocked}
              className={cn(
                "flex min-w-0 items-center gap-2 px-2.5 py-2 text-xs cursor-pointer hover:bg-surface-raised data-highlighted:bg-accent data-highlighted:text-accent-fg data-disabled:cursor-default data-disabled:opacity-55",
                (first || grid) &&
                  "rounded-app-sm border border-border bg-bg/60 data-highlighted:border-primary",
              )}
            >
              {kind !== "minion" &&
                kind !== "buff" &&
                icon(id, base_id, first ? 26 : 20)}
              <span className="min-w-0 flex-1">
                <span className="flex items-center gap-1.5 min-w-0">
                  <span className="truncate font-medium">{label}</span>
                  {kind === "support" && is_lineage ? (
                    <Badge variant="primary" className="px-1.5 py-0 text-[0.625rem] shrink-0">
                      {t("skills.lineageBadge")}
                    </Badge>
                  ) : null}
                  {kind !== "support" && kind !== "minion" && uncraftable_gem ? (
                    <Badge variant="outline" className="px-1.5 py-0 text-[0.625rem] shrink-0">
                      {t("skills.uncraftableBadge")}
                    </Badge>
                  ) : null}
                </span>
                {first && types && (
                  <span className="block truncate text-[0.6875rem] text-muted">
                    {skillTags(types, locale, true)}
                  </span>
                )}
              </span>
              {!first &&
                (picked ? (
                  <CheckIcon className="size-3.5 shrink-0 text-positive" />
                ) : isFamilyBlocked ? (
                  <Badge variant="warning" className="px-1.5 py-0 text-[0.625rem] shrink-0">
                    {t("skills.sameFamilyBadge")}
                  </Badge>
                ) : (
                  <PlusIcon className="size-3.5 shrink-0 text-primary" />
                ))}
            </CommandItem>
          );
        })}
      </CommandList>
    </Command>
  );
}

export function StatSetSelect({
  sets,
  value,
  onChange,
}: {
  sets: UiSkillEntry["stat_sets"];
  value: number;
  onChange: (index: number) => void;
}) {
  const { t } = useI18n();
  if (!sets || sets.length < 2) return null;
  const caption = t("skills.statSet");
  return (
    <label className="col-span-2 sm:col-span-1 flex min-w-0 flex-col gap-1 text-xs text-muted">
      {caption}
      <NativeSelect
        aria-label={caption}
        value={value}
        onValueChange={(id) => {
          const next = sets.find((s) => String(s.index) === id);
          if (next) onChange(next.index);
        }}
      >
        {!sets.some((s) => s.index === value) && (
          <option value={value} disabled>{t("skills.unlistedStatSet", { index: value })}</option>
        )}
        {sets.map(({ index, set_id, label }) => (
          <option key={index} value={index} title={set_id}>
            {label ? cleanPoeMarkup(label) : index === 0 ? t("skills.defaultStatSet") : set_id}
            {label && sets.some((s) => s.index !== index && s.label === label) && ` #${index}`}
          </option>
        ))}
      </NativeSelect>
    </label>
  );
}

const FIELDS = {
  level: ["skills.level", [1, 40]],
  quality: ["skills.quality", [0, 30]],
} as const;

export function GemInput({
  field,
  value,
  owner,
  onChange,
  fallback,
}: {
  field: keyof typeof FIELDS;
  value: number;
  owner?: string;
  onChange: (value: number) => void;
  fallback?: number;
}) {
  const { t } = useI18n();
  const [key, range] = FIELDS[field];
  const label = t(key);
  return (
    <label
      className={
        owner
          ? "w-14 shrink-0"
          : "flex min-w-0 flex-col justify-end gap-1 text-xs text-muted"
      }
    >
      {!owner && <span>{label}</span>}
      <Input
        {...boundedNumberProps(range, value, onChange, fallback)}
        aria-label={owner ? `${owner} · ${label}` : label}
        title={label}
        className="tabular-nums"
      />
    </label>
  );
}

export function RemoveButton({
  name,
  onRemove,
}: {
  name: string;
  onRemove: () => void;
}) {
  const { t } = useI18n();
  return (
    <button
      type="button"
      onClick={onRemove}
      aria-label={`${t("skills.remove")} · ${name}`}
      className="shrink-0 p-1.5 rounded-app-sm text-muted hover:text-negative cursor-pointer"
    >
      <Trash2Icon className="size-3.5" />
    </button>
  );
}
