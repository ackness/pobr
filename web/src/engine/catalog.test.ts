import { describe, expect, test } from "bun:test";
import {
  buildCatalogIndex,
  characterFor,
  forClass,
  displayBaseName,
  displayPassiveName,
  displaySkillName,
  evalSkillTypeRpn,
  isSupportCompatibleWithSkill,
  pickSocketableEffect,
  formatCraftModLine,
  classifyAffixTier,
  indexCraftMods,
  translateDisplayName,
  translateModLine,
  type DisplayLocaleMaps,
  type LocaleNameMaps,
} from "./catalog";
import type { UiCatalog } from "./types";
import { registerArtLocaleEntries, resolveItemSprite, type ArtManifest } from "../lib/artAtlas";
import {
  formatStat,
  formatStatGroup,
  indexStatDescriptions,
} from "./statDescriptions";
import { indexItemHelp, itemTerms } from "./itemHelp";

test("item links survive rolls, aliases and locale fallback without guessing unmarked words", () => {
  const fire = { term: "Fire damage", definition: "Fire" };
  const shock = { term: "Shock", definition: "Lightning ailment" };
  const en = indexItemHelp({
    keywords: { Fire: fire, Shock: shock },
    csd: [{ branches: [
      { template: "{0}% increased [Fire] Damage against [Shock|Shocked] enemies" },
      { template: "[Fire|Element] damage" },
      { template: "[Cold|Element] damage" },
    ] }],
  })!;
  const cn = indexItemHelp({
    keywords: { Shock: { term: "感电", definition: "闪电异常" } },
    csd: [{ branches: [{ template: "对[Shock|感电]敌人的[Fire|火焰]伤害提高 {0}%" }] }],
  })!;
  const line = "+(5-12)% increased Fire Damage against Shocked enemies";
  const terms = itemTerms(line, line, [en]);
  expect(terms.map(({ start, end }) => line.slice(start, end))).toEqual(["Fire", "Shocked"]);
  const label = "对感电敌人的火焰伤害提高 10%";
  expect(itemTerms(label, line, [cn, en]).map((v) => v.term)).toEqual(["感电", fire.term]);
  expect(itemTerms("Element damage", "Element damage", [en])).toEqual([]);
  expect(itemTerms("Element damage", "[Fire|Element] damage", [en])[0]).toMatchObject(fire);
  expect(itemTerms("Element damage", "[fire|Element] damage", [en])[0]).toMatchObject(fire);
  expect(itemTerms("Shock", "Shock", [en])).toEqual([]);
  expect(indexItemHelp({})).toBeUndefined();
});

test("item links track repeated words and rolls inside links using the client's marked position", () => {
  const keyword = { term: "Attack", definition: "Effect" };
  const index = indexItemHelp({
    keywords: { Attack: keyword, Limit: keyword },
    csd: [{ branches: [
      { template: "双手武器攻击的[Attack|攻击]速度提高 {0}%" },
      { template: "[Limit|允许的前缀 {0:+d}]" },
      { template: "{0} to [Attack]" },
      { template: "1 to [Attack|Attack]" },
      { template: "[Attack] Speed" },
      { template: "[Attack|Attack Speed]" },
      { template: "[Attack|攻击]速度提高 {0}%" },
    ] }],
  })!;
  for (const [line, word] of [
    ["双手武器攻击的攻击速度提高 12%", "攻击"],
    ["允许的前缀 +2", "允许的前缀 +2"],
    ["+(2-18) to Attack", "Attack"],
    ["Attack Speed", "Attack Speed"],
    ["Bonded: Attack Speed", "Attack Speed"],
    ["Small Passive Skills in Radius also grant Attack Speed", "Attack Speed"],
    ["范围内的小型天赋额外赋予：攻击速度提高 4%", "攻击"],
  ]) {
    const [link] = itemTerms(line, line, [index]);
    expect(link.start).toBe(line.lastIndexOf(word));
    expect(line.slice(link.start, link.end)).toBe(word);
  }
});

test("an affinity uses its own equipment tier list even when the client has a skill with the same term", () => {
  const choice = { labels: ["獲得高階雷鳴親和", "獲得高階雷霆親和"], tag: "lightning", bonuses: ["one", "two"] };
  const index = indexItemHelp({
    keywords: {
      Affinity: { term: "親和", definition: "Skill" },
      AffinityModifier: { term: "詞綴", definition: "Equipment" },
    },
    affinity_bonuses: [choice],
  })!;
  for (const text of ["獲得 高階雷鳴親和", "獲得高階雷霆親和"]) {
    const [term] = itemTerms(text, text, [index]);
    expect(term.definition).toBe("Equipment");
    expect(term.affinity).toBe(choice);
    expect(text.slice(term.start, term.end)).toBe(term.term);
  }
});

const hammerId = "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace8Endgame";
const supportBaseId = "Metadata/Items/Gems/SupportGemControlledDestruction";

const MINI_CATALOG: UiCatalog = {
  meta: {
    schema_version: 1,
    game_patch: "1.0.1.2.2",
    realm: "poe2",
    facts_sha256: "test",
  },
  classes: [
    {
      name: "Warrior",
      base_str: 15,
      base_dex: 7,
      base_int: 7,
      start_node: 1,
      overrides: { 2: { key: "warrior", name: "Armour" } },
      ascendancies: [{ id: "Titan", name: "Titan" }],
    },
  ],
  passives: [
    { id: 1, key: "start", name: "Start", kind: "class_start", x: 0, y: 0, out: [2, 5] },
    { id: 2, key: "p2", name: "Melee Damage", kind: "normal", x: 100, y: 0, out: [1, 3] },
    { id: 3, key: "p3", name: "Heavy Blow", kind: "notable", x: 200, y: 0, out: [2, 4] },
    { id: 4, key: "p4", name: "Titan Grip", kind: "keystone", x: 300, y: 0, out: [3] },
    { id: 5, key: "p5", name: "Armour", kind: "normal", x: 0, y: 100, out: [1, 4] },
  ],
  skills: [
    {
      id: "LightningBoltPlayer",
      active_id: "lightning_bolt",
      base_id: "Metadata/Items/Gems/SkillGemLightningBolt",
      name: "Lightning Bolt",
      color: 3,
      types: ["Spell", "Damage", "Area", "Lightning"],
    },
    {
      id: "Melee1HMacePlayer",
      active_id: "melee_1h_mace",
      name: "Mace Strike",
      color: 1,
      types: ["Attack", "Melee", "Damage"],
    },
    {
      id: "SupportControlledDestructionPlayer",
      base_id: supportBaseId,
      name: "Controlled Destruction",
      is_support: true,
      color: 3,
      allowed: ["Spell", "Damage", "AND"],
      excluded: ["Triggered"],
    },
    {
      id: "SupportMeleePhysicalDamagePlayer",
      base_id: "Metadata/Items/Gems/SupportGemHeavySwing",
      name: "Heavy Swing",
      is_support: true,
      color: 1,
      allowed: ["Attack", "Melee", "AND"],
    },
    {
      id: "ElementalWeaknessPlayer",
      active_id: "elemental_weakness",
      name: "Elemental Weakness",
      color: 3,
      is_curse: true,
      types: ["Spell", "AppliesCurse"],
    },
  ],
  bases: [
    {
      id: hammerId,
      name: "Fortified Hammer",
      slot_group: "weapon_main",
      drop_level: 79,
      weapon: [70, 86, 500, 769],
    },
  ],
  minions: [],
};

const MINI_LOCALES: LocaleNameMaps = {
  en: {
    base_items: { [hammerId]: "Fortified Hammer" },
  },
  "zh-TW": {
    base_items: {
      [hammerId]: "強化戰錘",
      [supportBaseId]: "精準破壞",
    },
    passives: { p3: "重擊" },
    active_skills: { lightning_bolt: "閃電箭矢" },
  },
  "zh-CN": {
    base_items: {},
    passives: { p3: "沉重打击" },
    active_skills: {},
  },
};

describe("catalog index, RPN, and localization", () => {
  const index = buildCatalogIndex(MINI_CATALOG);

  test("class variants keep the graph intact and leave the shared catalog unchanged", () => {
    const tree = forClass(index, "Warrior");
    expect(tree.passiveById.get(2)).toMatchObject({ name: "Armour", kind: "normal", out: [1, 3], x: 100 });
    expect(tree.raw.passives[1]).toBe(tree.passiveById.get(2)!);
    expect(forClass(index, "Monk").passiveById.get(2)?.name).toBe("Melee Damage");
    expect(forClass(index, null)).toBe(index);
    expect(forClass(index, undefined)).toBe(index);
  });

  test("characterFor tolerates null and undefined class or ascendancy names", () => {
    expect(characterFor(MINI_CATALOG.classes, null, null)).toEqual({
      activeClass: undefined,
      activeAsc: undefined,
    });
    expect(characterFor(MINI_CATALOG.classes, undefined, undefined)).toEqual({
      activeClass: undefined,
      activeAsc: undefined,
    });
    expect(characterFor(MINI_CATALOG.classes, "Warrior", null)).toEqual({
      activeClass: MINI_CATALOG.classes[0],
      activeAsc: undefined,
    });
    expect(characterFor(MINI_CATALOG.classes, "warrior", "titan")).toEqual({
      activeClass: MINI_CATALOG.classes[0],
      activeAsc: MINI_CATALOG.classes[0]!.ascendancies[0],
    });
  });

  test("indexes active, support, and buff skills", () => {
    expect(index.activeSkills.length).toBe(3);
    expect(index.supportSkills.length).toBe(2);
    expect(index.buffSkills.map((s) => s.id)).toEqual(["ElementalWeaknessPlayer"]);
  });

  test("evaluates RPN support compatibility accurately", () => {
    const bolt = index.skillById.get("LightningBoltPlayer")!;
    const mace = index.skillById.get("Melee1HMacePlayer")!;
    const cd = index.skillById.get("SupportControlledDestructionPlayer")!;
    const heavy = index.skillById.get("SupportMeleePhysicalDamagePlayer")!;

    expect(isSupportCompatibleWithSkill(cd, bolt)).toBe(true);
    expect(isSupportCompatibleWithSkill(cd, mace)).toBe(false);
    expect(isSupportCompatibleWithSkill(heavy, mace)).toBe(true);
    expect(isSupportCompatibleWithSkill(heavy, bolt)).toBe(false);
    expect(evalSkillTypeRpn(new Set(["Spell", "Triggered"]), ["Spell", "Triggered", "NOT", "AND"], true)).toBe(false);
  });

  test("falls back zh-CN -> zh-TW -> en for localized names", () => {
    const base = index.baseById.get(hammerId);
    const skillName = (id: string, locale: keyof LocaleNameMaps) =>
      displaySkillName(index.skillById.get(id), id, locale, MINI_LOCALES);
    expect(displayBaseName(base, base!.id, "zh-CN", MINI_LOCALES)).toBe("強化戰錘");
    expect(displayPassiveName(index.passiveById.get(3), 3, "zh-CN", MINI_LOCALES)).toBe("沉重打击");
    expect(skillName("LightningBoltPlayer", "zh-CN")).toBe("閃電箭矢");
    expect(skillName("SupportControlledDestructionPlayer", "zh-TW")).toBe("精準破壞");
  });

  test("cleans {0} skill placeholders and translates magic titles and radius mods", () => {
    const compSkill = {
      id: "SummonBeastPlayer",
      active_id: "summon_beast",
      name: "Companion: {0}",
      color: 2,
      types: ["Minion"],
    };
    const maps: LocaleNameMaps = {
      ...MINI_LOCALES,
      "zh-CN": { ...MINI_LOCALES["zh-CN"], active_skills: { summon_beast: "伙伴：{0}" } },
    };
    expect(displaySkillName(compSkill, compSkill.id, "zh-CN", maps)).toBe("伙伴");
    expect(displaySkillName(compSkill, compSkill.id, "en", maps)).toBe("Companion");

    const disp: DisplayLocaleMaps = {
      "zh-CN": {
        entries: {
          Seething: "沸腾的",
          "Ultimate Life Flask": "终极生命药剂",
          "of the Abundant": "充足之",
          "Iron Reflexes": "霸体",
          "Abyssal Apparition": "深渊幻象",
        },
        monsters: {},
        support_texts: {},
        templates: {
          "#% increased maximum life": "生命上限提高 {0}%",
          "# to # damage": "{1} 至 {0} 伤害",
          "# to mana": "魔力 {0:+d}",
        },
      },
      "zh-TW": null,
    };
    expect(translateModLine("2 to 9 damage", "zh-CN", disp)).toBe("9 至 2 伤害");
    expect(translateModLine("12 to Mana", "zh-CN", disp)).toBe("魔力 +12");
    const grant = "Grants Skill: <underline>{Abyssal Apparition}";
    expect(translateModLine(grant, "zh-CN", disp)).toBe("赋予技能：深渊幻象");
    expect(translateModLine(grant, "en", disp)).toBe("Grants Skill: Abyssal Apparition");
    expect(
      translateDisplayName("Seething Ultimate Life Flask of the Abundant", "zh-CN", disp),
    ).toBe("充足之沸腾的终极生命药剂");
    expect(
      translateModLine("Passives in Radius of Iron Reflexes can be Allocated", "zh-CN", disp),
    ).toBe("霸体 范围内的天赋无需连接即可配置");
    expect(
      translateModLine("Notable Passive Skills in Radius also grant 10% increased maximum Life", "zh-CN", disp),
    ).toBe("范围内的核心天赋额外赋予：生命上限提高 10%");
  });
});

test("rune previews use the actual equipment bucket and never a random effect", () => {
  const effect = (line: string) => ({ en: [line], cn: [], tw: [] });
  const effects = {
    caster: effect("spell"),
    weapon: effect("attack"),
    shield: effect("block"),
  };
  const item = { id: "r", name: "r", cn: "", tw: "", kind: "rune" as const, reqLv: 1, effects };
  expect(pickSocketableEffect(item, "weapon1", "/Wands/Wand")).toBe(effects.caster);
  expect(pickSocketableEffect(item, "weapon2", "/Shields/Shield")).toBe(effects.shield);
  expect(pickSocketableEffect(item, "squire_weapon2", "/Swords/Sword")).toBe(effects.weapon);
  expect(pickSocketableEffect(item, "boots")).toBeNull();
});

test("roll preview preserves both ranges and uses the selected locale", () => {
  const index = indexCraftMods({
    labels: [["Adds {0} to {1}", "附加 {0} 至 {1}", "附加 {0} 至 {1}", []]],
    mods: [["P", ["min", "max"], [], [[30, [[2, 6], [8, 12]], 0]]]],
    pools: [[[0], ["sword", "bow"]]],
  });
  const mods = index.get("bow")!;
  expect(index.get("sword")).toBe(mods);
  expect(index.has("wand")).toBe(false);
  const tier = mods[0]!.tiers[0]!;
  expect(formatCraftModLine(tier, 0, "en")).toBe("Adds 2 to 8");
  expect(formatCraftModLine(tier, 0.5, "zh-CN")).toBe("附加 4 至 10");
  expect(formatCraftModLine(tier, 1, "zh-TW")).toBe("附加 6 至 12");
  expect(formatCraftModLine({ ...tier, units: [[100, 0], [-1, 0]] }, 0.5, "en")).toBe("Adds 0.04 to -10");
  const hit = (max: number, level?: number) => classifyAffixTier({
    status: "resolved", stat_ids: ["min", "max"], any_local: true, template: tier.en,
    slots: [4, max].map((value, i) => ({ value, stat_id: i ? "max" : "min", is_local: true })),
  }, mods, level);
  expect(hit(8)?.tier).toBe(1);
  expect(hit(13)).toBeUndefined();
  expect(hit(8, 29)).toBeUndefined();
});

test("resolveItemSprite resolves localized unique and socketable names via display entries", () => {
  const baseFrame = { sheet: "items-body-13", x: 0, y: 0, w: 128, h: 191, gw: 2, gh: 3 };
  const uniqueFrame = { sheet: "items-uniques-large-22", x: 262, y: 2, w: 128, h: 191, gw: 2, gh: 3 };
  const aegisFrame = { sheet: "items-uniques-large-1", x: 0, y: 0, w: 128, h: 128, gw: 2, gh: 2 };
  const runeFrame = { sheet: "items-currency-0", x: 0, y: 0, w: 64, h: 64, gw: 1, gh: 1 };
  const manifest: ArtManifest = {
    schema: "1",
    game_patch: "1.0.1.2.2",
    sheets: {},
    items: { "Metadata/Items/Armours/BodyArmours/FourBodyStrDex9": baseFrame },
    items_by_name: { "Soul Core of Jiquani": runeFrame },
    uniques: { "The Fallen Formation": uniqueFrame, "Aegis Aurora": aegisFrame },
  };
  registerArtLocaleEntries({
    "The Fallen Formation": "溃灭之阵",
    "Aegis Aurora": "幻芒聖盾",
    "Soul Core of Jiquani": "佳华尼的灵核",
  });
  expect(
    resolveItemSprite(manifest, "Metadata/Items/Armours/BodyArmours/FourBodyStrDex9", "溃灭之阵", "层叠锁甲"),
  ).toBe(uniqueFrame);
  expect(resolveItemSprite(manifest, undefined, "幻芒聖盾")).toBe(aegisFrame);
  expect(resolveItemSprite(manifest, undefined, "佳华尼的灵核")).toBe(runeFrame);
  expect(
    resolveItemSprite(manifest, "Metadata/Items/Armours/BodyArmours/FourBodyStrDex9", "层叠锁甲", "层叠锁甲"),
  ).toBe(baseFrame);
});

test("resolveItemSprite skips alias fetches for localized non-uniques with known baseId and retries failed alias loads", async () => {
  const baseFrame = { sheet: "items-body-13", x: 0, y: 0, w: 128, h: 191, gw: 2, gh: 3 };
  const uniqueFrame = { sheet: "items-uniques-large-1", x: 0, y: 0, w: 128, h: 128, gw: 2, gh: 2 };
  const manifest: ArtManifest = {
    schema: "1",
    game_patch: "1.0.1.2.2",
    sheets: {},
    items: { "Metadata/Items/Armours/BodyArmours/FourBodyStrDex9": baseFrame },
    uniques: { "Retry Test Unique": uniqueFrame },
  };
  const calls: string[] = [];
  let shouldFail = true;
  const origFetch = globalThis.fetch;
  const hadWindow = "window" in globalThis;
  const origWindow = (globalThis as Record<string, unknown>).window;
  if (!hadWindow) (globalThis as Record<string, unknown>).window = globalThis;
  globalThis.fetch = (async (input: string | URL | Request) => {
    const url = String(input);
    calls.push(url);
    if (shouldFail) {
      return new Response(null, { status: 500 });
    }
    return new Response(
      JSON.stringify({
        entries: url.includes("zh-CN") ? { "Retry Test Unique": "重试测试暗金" } : {},
        monsters: {},
        support_texts: {},
        templates: {},
      }),
      { status: 200, headers: { "content-type": "application/json" } },
    );
  }) as unknown as typeof fetch;

  try {
    // Non-unique localized items with a known baseId never trigger a display-pack fetch.
    expect(
      resolveItemSprite(manifest, "Metadata/Items/Armours/BodyArmours/FourBodyStrDex9", undefined, "层叠锁甲"),
    ).toBe(baseFrame);
    expect(
      resolveItemSprite(manifest, "Metadata/Items/Armours/BodyArmours/FourBodyStrDex9", "层叠锁甲", "层叠锁甲"),
    ).toBe(baseFrame);
    await new Promise((r) => setTimeout(r, 0));
    expect(calls).toEqual([]);

    // First alias lookup for an unknown localized unique fails transiently; retry succeeds and resolves art.
    expect(
      resolveItemSprite(manifest, "Metadata/Items/Armours/BodyArmours/FourBodyStrDex9", "重试测试暗金", "层叠锁甲"),
    ).toBe(baseFrame);
    await new Promise((r) => setTimeout(r, 0));
    expect(calls).toEqual(["/data/display-zh-CN.json", "/data/display-zh-TW.json"]);

    shouldFail = false;
    expect(
      resolveItemSprite(manifest, "Metadata/Items/Armours/BodyArmours/FourBodyStrDex9", "重试测试暗金", "层叠锁甲"),
    ).toBe(baseFrame);
    await new Promise((r) => setTimeout(r, 0));
    expect(calls).toEqual([
      "/data/display-zh-CN.json",
      "/data/display-zh-TW.json",
      "/data/display-zh-CN.json",
      "/data/display-zh-TW.json",
    ]);
    expect(
      resolveItemSprite(manifest, "Metadata/Items/Armours/BodyArmours/FourBodyStrDex9", "重试测试暗金", "层叠锁甲"),
    ).toBe(uniqueFrame);
  } finally {
    globalThis.fetch = origFetch;
    if (hadWindow) (globalThis as Record<string, unknown>).window = origWindow;
    else delete (globalThis as Record<string, unknown>).window;
  }
});

test("statDescriptions renders single and compound CSD templates with units, fallback, and fail-closed guards", () => {
  const cn = indexStatDescriptions({
    specific_skill_csd: {
      "ball_lightning": [
        {
          ids: ["active_skill_base_area_of_effect_radius"],
          branches: [{ conditions: ["#"], template: "电球半径为 {0} 米", units: [[10, 0]] }],
        },
        {
          ids: ["abyssal_pact_unique_stat"],
          branches: [{ conditions: ["#"], template: "专属词条 {0}%" }],
        },
      ],
      "ball_lightning/statset_1": [
        {
          ids: ["active_skill_base_area_of_effect_radius"],
          branches: [{ conditions: ["#"], template: "二段爆炸半径为 {0} 米", units: [[10, 0]] }],
        },
      ],
      "shockwave": [
        {
          ids: ["active_skill_base_area_of_effect_radius"],
          branches: [{ conditions: ["#"], template: "震波半径为 {0} 米", units: [[10, 0]] }],
        },
      ],
    },
    skill_csd: [
      {
        ids: ["damage_+%"],
        branches: [{ conditions: ["1|#"], template: "被辅助技能的伤害提高 {0}%" }],
      },
      {
        ids: ["support_cooldown_uses"],
        branches: [{ conditions: ["1|#"], template: "被辅助技能拥有 {0:+d} 次冷却使用次数" }],
      },
      {
        ids: ["knockback_chance"],
        branches: [{ conditions: ["#"], template: "[Knockback|击退]几率@{0}%" }],
      },
    ],
    csd: [
      {
        ids: ["damage_+%"],
        branches: [{ conditions: ["1|#"], template: "周围友军的伤害提高 {0}%" }],
      },
      {
        ids: ["damage_+%"],
        branches: [
          { conditions: ["1|#"], template: "伤害提高 {0}%" },
          { conditions: ["#|-1"], template: "伤害降低 {0}%", units: [[-1, 0]] },
        ],
      },
      {
        ids: ["additional_all_attributes"],
        branches: [{ conditions: ["#"], template: "{0:+d} 全[Attributes|属性]" }],
      },
      {
        ids: ["physical_attack_damage_taken_+"],
        branches: [{ conditions: ["#"], template: "[Attack|攻击]击中承受 {0:+d} [Physical|物理]伤害" }],
      },
      {
        ids: ["life_regeneration_rate_per_minute_%"],
        branches: [{ conditions: ["!0"], template: "每秒恢复 {0}% 生命上限", units: [[60, 0]] }],
      },
      {
        ids: ["keystone_avatar_of_fire"],
        branches: [{ conditions: ["1"], template: "75% 的伤害转化为火焰伤害\\n除火焰伤害外不造成其他伤害" }],
      },
      {
        ids: ["minimum_added_fire_damage", "maximum_added_fire_damage"],
        branches: [{ conditions: ["#", "#"], template: "附加 {:d} - {:d} 点火焰伤害" }],
      },
      {
        ids: ["broken_template"],
        branches: [{ conditions: ["#"], template: "Broken {0} and {1}" }],
      },
    ],
  })!;
  const en = indexStatDescriptions({
    csd: [
      {
        ids: ["english_only_stat"],
        branches: [{ conditions: ["1|10"], template: "+{0} to English Only" }],
      },
    ],
  })!;
  const sources = [cn, en];

  // General stat_descriptions entry overrides earlier contextual aura and skill_csd wording.
  expect(formatStat(sources, "damage_+%", 25)).toBe("伤害提高 25%");
  expect(formatStat(sources, "damage_+%", -15)).toBe("伤害降低 15%");
  expect(formatStat(sources, "damage_+%", 0)).toBeNull();
  expect(formatStat(sources, "support_cooldown_uses", 1)).toBe("被辅助技能拥有 +1 次冷却使用次数");
  expect(formatStat(sources, "knockback_chance", 25)).toBe("击退几率: 25%");

  // Per-skill specific_skill_csd resolves statset_N -> activeId -> global; conflicting stats never leak globally.
  expect(formatStat(sources, "active_skill_base_area_of_effect_radius", 24)).toBeNull();
  expect(
    formatStat(sources, "active_skill_base_area_of_effect_radius", 24, undefined, { activeId: "ball_lightning" }),
  ).toBe("电球半径为 2.4 米");
  expect(
    formatStat(sources, "active_skill_base_area_of_effect_radius", 24, undefined, {
      activeId: "ball_lightning",
      statSetIndex: 1,
    }),
  ).toBe("二段爆炸半径为 2.4 米");
  expect(
    formatStat(sources, "active_skill_base_area_of_effect_radius", 18, undefined, { activeId: "shockwave" }),
  ).toBe("震波半径为 1.8 米");
  // Unambiguous specific-skill stats still resolve without an explicit skill scope.
  expect(formatStat(sources, "abyssal_pact_unique_stat", 15)).toBe("专属词条 15%");

  // Markup stripping, signed formatting, units scaling, multiline, and locale fallback.
  expect(formatStat(sources, "additional_all_attributes", 6)).toBe("+6 全属性");
  expect(formatStat(sources, "physical_attack_damage_taken_+", -4)).toBe("攻击击中承受 -4 物理伤害");
  expect(formatStat(sources, "life_regeneration_rate_per_minute_%", 90)).toBe("每秒恢复 1.5% 生命上限");
  expect(formatStat(sources, "life_regeneration_rate_per_minute_%", 0)).toBeNull();
  expect(formatStat(sources, "keystone_avatar_of_fire", 1)).toBe("75% 的伤害转化为火焰伤害\n除火焰伤害外不造成其他伤害");
  expect(formatStat(sources, "english_only_stat", 5)).toBe("+5 to English Only");
  expect(formatStat(sources, "english_only_stat", 11)).toBeNull();
  expect(formatStat(sources, "broken_template", 3)).toBeNull();
  expect(formatStat(sources, "未匹配原文", 0, "unmatched_item_line")).toBe("未匹配原文");

  // Multi-stat pairing only merges contiguous entries sharing instance_id and reason.
  const grouped = formatStatGroup(sources, [
    { instance_id: "ring", stat_id: "minimum_added_fire_damage", value: 12 },
    { instance_id: "ring", stat_id: "maximum_added_fire_damage", value: 24 },
    { instance_id: "ring", stat_id: "minimum_added_fire_damage", value: 3 },
    { instance_id: "ring", stat_id: "maximum_added_fire_damage", value: 5, reason: "unmapped_stat_id" },
    { instance_id: "other", stat_id: "unknown_stat", value: 7 },
    { instance_id: "ring:unm:1", stat_id: "raw text line", value: 0, reason: "unmatched_item_line" },
  ]);
  expect(grouped.map((g) => [g.text, g.isRawLine, g.slots.length, g.reason])).toEqual([
    ["附加 12 - 24 点火焰伤害", false, 2, undefined],
    [null, false, 1, undefined],
    [null, false, 1, "unmapped_stat_id"],
    [null, false, 1, undefined],
    ["raw text line", true, 1, "unmatched_item_line"],
  ]);
});
