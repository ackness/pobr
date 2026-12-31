import { describe, expect, test } from "bun:test";
import type { IndexedTradeStat } from "./tradeCatalogLoader";
import { EMPTY_CATEGORY_FILTERS } from "./tradeHelpers";
import {
  applySavedSearchToMarket,
  createSavedSearch,
  decodeSharedTradeSearch,
  deleteSavedSearch,
  duplicateSavedSearch,
  encodeSharedTradeSearch,
  loadSavedSearches,
  persistSavedSearches,
  renameSavedSearch,
  SAVED_SEARCHES_STORAGE_KEY,
  SHARE_CODE_PREFIX,
  upsertSavedSearch,
  type SavedTradeSearchDraft,
} from "./savedSearches";

function createMemoryStorage(): Storage {
  const map = new Map<string, string>();
  return {
    get length() {
      return map.size;
    },
    clear() {
      map.clear();
    },
    getItem(key: string) {
      return map.has(key) ? map.get(key)! : null;
    },
    key(index: number) {
      return [...map.keys()][index] ?? null;
    },
    removeItem(key: string) {
      map.delete(key);
    },
    setItem(key: string, value: string) {
      map.set(key, value);
    },
  };
}

function makeDraft(overrides: Partial<SavedTradeSearchDraft> = {}): SavedTradeSearchDraft {
  return {
    name: "Budget Fire Ring",
    realm: "intl",
    league: "Dawn of the Hunt",
    slot: "ring1",
    isJewelMode: false,
    category: "accessory.ring",
    budget: { maxPrice: "2", currency: "divine" },
    uniqueOnly: false,
    searchMode: "standard",
    statGroups: {},
    customFilters: [
      { statId: "explicit.stat_3372524247", min: "35", label: "Fire Resistance", group: "explicit" },
    ],
    keptMods: [
      {
        text: "+70 to maximum Life",
        matchedFilterId: "explicit.stat_3299347043",
        matchedValue: 70,
        localOnly: false,
      },
    ],
    categoryFilters: {
      ...EMPTY_CATEGORY_FILTERS,
      corrupted: "no",
      minItemLevel: "75",
    },
    ...overrides,
  };
}

describe("saved trade searches persistence and CRUD", () => {
  test("saves, persists, renames, duplicates, and deletes searches with safe storage fallback", () => {
    // Safe fallback when storage is unavailable or throws.
    expect(loadSavedSearches(null)).toEqual([]);
    expect(persistSavedSearches([], null)).toBe(false);
    const throwingStorage = {
      ...createMemoryStorage(),
      getItem() {
        throw new Error("SecurityError");
      },
      setItem() {
        throw new Error("QuotaExceededError");
      },
    } as Storage;
    expect(loadSavedSearches(throwingStorage)).toEqual([]);
    expect(persistSavedSearches([], throwingStorage)).toBe(false);

    const storage = createMemoryStorage();
    const first = createSavedSearch(makeDraft({ name: "Endgame Bow", slot: "weapon1", category: "weapon.bow" }), 1000);
    let list = upsertSavedSearch([], first);
    expect(persistSavedSearches(list, storage)).toBe(true);
    expect(storage.getItem(SAVED_SEARCHES_STORAGE_KEY)).toBeTruthy();
    expect(loadSavedSearches(storage)).toEqual([first]);

    // Rename updates name and timestamp.
    list = renameSavedSearch(list, first.id, "Crit Phys Bow", 2000);
    expect(list[0]?.name).toBe("Crit Phys Bow");
    expect(list[0]?.updatedAt).toBe(2000);

    // Duplicate produces a new ID and distinct copy name.
    const dup = duplicateSavedSearch(list, first.id, "(Copy)", 3000);
    expect(dup.created).not.toBeNull();
    expect(dup.created?.id).not.toBe(first.id);
    expect(dup.created?.name).toBe("Crit Phys Bow (Copy)");
    expect(dup.next).toHaveLength(2);

    // Delete removes only the targeted entry.
    const afterDelete = deleteSavedSearch(dup.next, first.id);
    expect(afterDelete).toHaveLength(1);
    expect(afterDelete[0]?.id).toBe(dup.created?.id);
  });

  test("round-trips shareable URL-safe codes with Unicode (zh-CN/zh-TW) and strips private fields", () => {
    const poisoned = {
      ...makeDraft({
        name: "国服高血火抗戒指",
        realm: "cn",
        league: "猎魔赛季",
      }),
      // Private fields that must NEVER be persisted or encoded into share codes.
      seller: "PrivateSellerName",
      account: { name: "SecretAccount" },
      whisper: "@Seller Hi, I would like to buy your item",
      whisperToken: "secret-whisper-token-123",
      characterName: "MyPrivateHero",
    } as SavedTradeSearchDraft;

    const code = encodeSharedTradeSearch(poisoned);
    expect(code.startsWith(SHARE_CODE_PREFIX)).toBe(true);
    expect(/^[A-Za-z0-9_-]+$/.test(code.slice(SHARE_CODE_PREFIX.length))).toBe(true);
    expect(code).not.toContain("PrivateSellerName");
    expect(code).not.toContain("SecretAccount");
    expect(code).not.toContain("secret-whisper-token");
    expect(code).not.toContain("MyPrivateHero");

    const decoded = decodeSharedTradeSearch(code);
    expect(decoded).not.toBeNull();
    expect(decoded?.name).toBe("国服高血火抗戒指");
    expect(decoded?.realm).toBe("cn");
    expect(decoded?.league).toBe("猎魔赛季");
    expect(decoded?.budget).toEqual({ maxPrice: "2", currency: "divine" });
    expect(decoded?.categoryFilters.corrupted).toBe("no");
    expect(decoded?.categoryFilters.minItemLevel).toBe("75");
    expect((decoded as unknown as Record<string, unknown>).seller).toBeUndefined();
    expect((decoded as unknown as Record<string, unknown>).whisperToken).toBeUndefined();
    expect((decoded as unknown as Record<string, unknown>).characterName).toBeUndefined();

    // Rejects malformed / wrong version / oversized codes safely.
    expect(decodeSharedTradeSearch("")).toBeNull();
    expect(decodeSharedTradeSearch("pobr-ts1:!!!invalid!!!")).toBeNull();
    expect(decodeSharedTradeSearch('{"v":99,"name":"future"}')).toBeNull();
  });
});

describe("cross-realm loading and unmapped filter flagging", () => {
  const sampleCatalog: IndexedTradeStat[] = [
    {
      id: "explicit.stat_3372524247",
      group: "explicit",
      en: "+#% to Fire Resistance",
      cn: "火焰抗性 +#%",
      isLocal: false,
      realms: 3, // both intl (1) and cn (2)
      searchText: "fire resistance 火焰抗性",
    },
    {
      id: "pseudo.pseudo_intl_only_stat",
      group: "pseudo",
      en: "Intl-only pseudo stat",
      isLocal: false,
      realms: 1, // intl ONLY
      searchText: "intl-only pseudo stat",
    },
  ];

  test("rebuilds supported filters onto recipient realm and visibly flags unmapped/local/incompatible filters", () => {
    const shared = createSavedSearch(
      makeDraft({
        name: "Intl Bow Search",
        realm: "intl",
        league: "Dawn",
        slot: "weapon1",
        category: "weapon.bow",
        customFilters: [
          { statId: "explicit.stat_3372524247", min: "30", label: "Fire Res" },
          { statId: "pseudo.pseudo_intl_only_stat", min: "50", label: "Intl Pseudo" },
          { statId: "bad.filter.id!", min: "10", label: "Broken Stat" },
        ],
        keptMods: [
          {
            text: "+60 to maximum Life",
            matchedFilterId: "explicit.stat_3299347043",
            matchedValue: 60,
            localOnly: false,
          },
          {
            text: "Regenerate 25 Life per second",
            localOnly: true,
          },
        ],
        categoryFilters: {
          ...EMPTY_CATEGORY_FILTERS,
          minPdps: "450",
          minArmour: "500", // incompatible with weapon.bow
          corrupted: "no",
        },
      }),
    );

    const applied = applySavedSearchToMarket(shared, "cn", sampleCatalog);
    expect(applied.crossRealm).toBe(true);
    expect(applied.originRealm).toBe("intl");
    expect(applied.originLeague).toBe("Dawn");

    // Supported filters (Fire Res + promoted Life kept mod) are rebuilt into customFilters.
    expect(applied.customFilters.map((f) => [f.statId, f.min])).toEqual([
      ["explicit.stat_3372524247", "30"],
      ["explicit.stat_3299347043", "60"],
    ]);

    // Compatible weapon/item-state filters survive; incompatible armour filter is cleared & flagged.
    expect(applied.categoryFilters.minPdps).toBe("450");
    expect(applied.categoryFilters.minArmour).toBe("");
    expect(applied.categoryFilters.corrupted).toBe("no");

    // Local-only kept mod is preserved as carriedLocalConditions (never silently dropped).
    expect(applied.carriedLocalConditions).toEqual([
      {
        id: "saved_mod:1",
        label: "Regenerate 25 Life per second",
        kind: "equipped_mod",
        rawText: "Regenerate 25 Life per second",
      },
    ]);

    // Every unmapped/incompatible/local filter is visibly flagged with an explicit reason.
    expect(applied.unmappedFilters).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ id: "pseudo.pseudo_intl_only_stat", reason: "unsupported_realm" }),
        expect.objectContaining({ id: "bad.filter.id!", reason: "invalid_stat_id" }),
        expect.objectContaining({ id: "saved_mod:1", reason: "local_only_mod" }),
        expect.objectContaining({ id: "cat:minArmour", reason: "incompatible_category" }),
      ]),
    );
  });

  test("flags non-curated cross-realm stats as unverified when catalog is not loaded yet", () => {
    const shared = createSavedSearch(
      makeDraft({
        realm: "intl",
        customFilters: [
          { statId: "explicit.stat_3372524247", min: "20" }, // curated dual-realm -> ok
          { statId: "desecrated.stat_8816597", min: "5", label: "Desecrated roll" }, // unverified without catalog
        ],
        keptMods: [],
      }),
    );

    const applied = applySavedSearchToMarket(shared, "cn", null);
    expect(applied.customFilters.map((f) => f.statId)).toEqual(["explicit.stat_3372524247"]);
    expect(applied.unmappedFilters).toEqual([
      {
        id: "desecrated.stat_8816597",
        label: "Desecrated roll ≥ 5",
        reason: "unverified_cross_realm",
      },
    ]);
  });
});
