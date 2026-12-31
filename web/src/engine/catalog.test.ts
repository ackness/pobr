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
  localizeStageName,
  translateDisplayName,
  translateModLine,
  type DisplayLocaleMaps,
  type LocaleNameMaps,
} from "./catalog";
import type { UiCatalog } from "./types";
import { registerArtLocaleEntries, resolveItemSprite, type ArtManifest } from "../lib/artAtlas";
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

  test("classifyAffixTier computes exact numeric roll range position with scale inversion", () => {
    const mods = [
      {
        id: "base_maximum_life",
        side: "P" as const,
        tags: ["life"],
        tiers: [
          {
            ilvl: 80,
            rolls: [[100, 120] as [number, number]],
            en: "+{0} to maximum Life",
            cn: "+{0} 最大生命",
            tw: "+{0} 最大生命",
            units: [[1, 0] as [number, number]],
          },
        ],
      },
      {
        id: "reduced_attribute_requirements",
        side: "S" as const,
        tags: ["attribute"],
        tiers: [
          {
            ilvl: 50,
            rolls: [[-30, -10] as [number, number]],
            en: "{0}% reduced Attribute Requirements",
            cn: "属性需求降低 {0}%",
            tw: "屬性需求降低 {0}%",
            units: [[-1, 0] as [number, number]],
          },
        ],
      },
      {
        id: "fixed_stat",
        side: "S" as const,
        tags: [],
        tiers: [
          {
            ilvl: 1,
            rolls: [[5, 5] as [number, number]],
            en: "+{0} Fixed",
            cn: "+{0} 固定",
            tw: "+{0} 固定",
            units: [[1, 0] as [number, number]],
          },
        ],
      },
    ];
    expect(
      classifyAffixTier(
        {
          status: "resolved",
          stat_ids: ["base_maximum_life"],
          slots: [{ stat_id: "base_maximum_life", value: 115 }],
          template: "+{0} to maximum Life",
          any_local: false,
        },
        mods,
        82,
      )?.rollPos,
    ).toBeCloseTo(0.75, 5);
    // Negative scale inverts raw range [-30, -10]: -30 displays as 30% (top = 1.0).
    expect(
      classifyAffixTier(
        {
          status: "resolved",
          stat_ids: ["reduced_attribute_requirements"],
          slots: [{ stat_id: "reduced_attribute_requirements", value: -30 }],
          template: "{0}% reduced Attribute Requirements",
          any_local: false,
        },
        mods,
        82,
      )?.rollPos,
    ).toBeCloseTo(1.0, 5);
    expect(
      classifyAffixTier(
        {
          status: "resolved",
          stat_ids: ["fixed_stat"],
          slots: [{ stat_id: "fixed_stat", value: 5 }],
          template: "+{0} Fixed",
          any_local: false,
        },
        mods,
        82,
      )?.rollPos,
    ).toBeNull();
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

  test("translates Chinese item names, rare words, stage labels, and mod lines bidirectionally across EN / zh-CN / zh-TW", () => {
    const disp: DisplayLocaleMaps = {
      "zh-CN": {
        entries: {
          Knight: "骑士",
          Greentusk: "翠绿獠牙",
          "The Hallowed Monarch": "圣洁君临",
          Astramentis: "均衡之符",
          "Sanctuary Sword": "庇护之剑",
          "Abyssal Apparition": "深渊幻象",
          "Iron Reflexes": "霸体",
          Blood: "鲜血",
          blood: "鲜血",
        },
        rare_words: {
          Entropy: "乱世",
          Spiral: "之旋",
          Blood: "鲜血",
          Lash: "饰带",
          Damnation: "咒缚",
          Tread: "漫步",
        },
        monsters: {},
        support_texts: {},
        templates: {
          "#% increased maximum life": "生命上限提高 {0}%",
          "# to # damage": "{1} 至 {0} 伤害",
          "# to mana": "魔力 {0:+d}",
        },
      },
      "zh-TW": {
        entries: {
          Knight: "騎士",
          Greentusk: "翠綠獠牙",
          "Sanctuary Sword": "聖域之劍",
          "Abyssal Apparition": "深淵幻象",
        },
        rare_words: {
          Entropy: "混亂",
          Spiral: "螺旋",
        },
        monsters: {},
        support_texts: {},
        templates: {
          "#% increased maximum life": "增加 {0}% 最大生命",
        },
      },
    };

    // zh-CN -> EN (uniques, spaced rare names, unspaced rare names, ascendancies)
    expect(translateDisplayName("翠绿獠牙", "en", disp)).toBe("Greentusk");
    expect(translateDisplayName("圣洁君临", "en", disp)).toBe("The Hallowed Monarch");
    expect(translateDisplayName("均衡之符", "en", disp)).toBe("Astramentis");
    expect(translateDisplayName("骑士", "en", disp)).toBe("Knight");
    expect(translateDisplayName("乱世 之旋", "en", disp)).toBe("Entropy Spiral");
    expect(translateDisplayName("鲜血 饰带", "en", disp)).toBe("Blood Lash");
    expect(translateDisplayName("咒缚漫步", "en", disp)).toBe("Damnation Tread");

    // zh-CN -> zh-TW and zh-TW -> zh-CN pivot via canonical EN
    expect(translateDisplayName("庇护之剑", "zh-TW", disp)).toBe("聖域之劍");
    expect(translateDisplayName("聖域之劍", "zh-CN", disp)).toBe("庇护之剑");
    expect(translateDisplayName("乱世 之旋", "zh-TW", disp)).toBe("混亂 螺旋");

    // Bidirectional mod line fallbacks (reordered placeholders, wrappers)
    expect(translateModLine("9 至 2 伤害", "en", disp)).toBe("2 to 9 damage");
    expect(translateModLine("魔力 +12", "en", disp)).toBe("+12 to mana");
    expect(translateModLine("生命上限提高 10%", "zh-TW", disp)).toBe("增加 10% 最大生命");
    expect(translateModLine("获得技能: 深渊幻象", "en", disp)).toBe("Grants Skill: Abyssal Apparition");
    expect(translateModLine("羁绊：生命上限提高 5%", "en", disp)).toBe("Bonded: 5% increased maximum life");
    expect(translateModLine("配置 霸体", "en", disp)).toBe("Allocates Iron Reflexes");

    // Stage name localization across all 3 default prefixes while keeping custom names
    const fmt = (idx: string) => `Stage ${idx}`;
    expect(localizeStageName("阶段 1", fmt)).toBe("Stage 1");
    expect(localizeStageName("階段 2", fmt)).toBe("Stage 2");
    expect(localizeStageName("Stage 3", fmt)).toBe("Stage 3");
    expect(localizeStageName("Boss Setup", fmt)).toBe("Boss Setup");
  });

  test("translates Chinese magic flask, charm, and 2-token magic names to EN and zh-TW", () => {
    const disp: DisplayLocaleMaps = {
      "zh-CN": {
        entries: {
          Potent: "强力的",
          "of the Plentiful": "丰厚之",
          "Ultimate Life Flask": "终极生命药剂",
          Vibrant: "鲜活的",
          "of the Mixologist": "调剂之",
          "Golden Charm": "黄金咒符",
          Concentrated: "浓缩的",
          "of the Bottomless": "无底之",
          "Ultimate Mana Flask": "终极魔力药剂",
        },
        rare_words: {},
        monsters: {},
        support_texts: {},
        templates: {},
      },
      "zh-TW": {
        entries: {
          Potent: "強力的",
          "of the Plentiful": "豐厚之",
          "Ultimate Life Flask": "終極生命藥劑",
          Vibrant: "鮮活的",
          "of the Mixologist": "調劑之",
          "Golden Charm": "黃金護符",
          Concentrated: "濃縮的",
          "of the Bottomless": "無底之",
          "Ultimate Mana Flask": "終極魔力藥劑",
        },
        rare_words: {},
        monsters: {},
        support_texts: {},
        templates: {},
      },
    };

    // 3-token Chinese magic titles: zh-CN -> EN
    expect(translateDisplayName("强力的 丰厚之 终极生命药剂", "en", disp)).toBe(
      "Potent Ultimate Life Flask of the Plentiful",
    );
    expect(translateDisplayName("鲜活的 调剂之 黄金咒符", "en", disp)).toBe(
      "Vibrant Golden Charm of the Mixologist",
    );
    expect(translateDisplayName("浓缩的 无底之 终极魔力药剂", "en", disp)).toBe(
      "Concentrated Ultimate Mana Flask of the Bottomless",
    );

    // 3-token Chinese magic titles: zh-CN -> zh-TW pivot & native zh-CN preservation
    expect(translateDisplayName("强力的 丰厚之 终极生命药剂", "zh-TW", disp)).toBe(
      "豐厚之強力的終極生命藥劑",
    );
    expect(translateDisplayName("鲜活的 调剂之 黄金咒符", "zh-TW", disp)).toBe(
      "調劑之鮮活的黃金護符",
    );
    expect(translateDisplayName("浓缩的 无底之 终极魔力药剂", "zh-TW", disp)).toBe(
      "無底之濃縮的終極魔力藥劑",
    );
    expect(translateDisplayName("强力的 丰厚之 终极生命药剂", "zh-CN", disp)).toBe(
      "强力的 丰厚之 终极生命药剂",
    );

    // 2-token Chinese magic titles (suffix + base and prefix + base)
    expect(translateDisplayName("丰厚之 终极生命药剂", "en", disp)).toBe(
      "Ultimate Life Flask of the Plentiful",
    );
    expect(translateDisplayName("丰厚之 终极生命药剂", "zh-TW", disp)).toBe(
      "豐厚之終極生命藥劑",
    );
    expect(translateDisplayName("强力的 终极生命药剂", "en", disp)).toBe(
      "Potent Ultimate Life Flask",
    );
    expect(translateDisplayName("强力的 终极生命药剂", "zh-TW", disp)).toBe(
      "強力的終極生命藥劑",
    );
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
