# PoBR User Guide

[Download the CLI](../README.md#download-the-cli) · [Run the RC locally](../web/README.md#run-the-release-candidate) · [简体中文快速入门](../README.zh-CN.md)

Open [pobr.win](https://pobr.win) in a browser. Start with the [Arc Witch](examples/arc.txt) or a copy of your own build. These instructions describe the v0.2 workbench. Keep an export of the original character before moving from an older version.

| Task | Where to look |
| --- | --- |
| Review releases | [Updates](https://pobr.win/updates) shows the latest 10 versions. Expand an earlier series or select a version for the [full changelog](../CHANGELOG.md). |
| Get a character into the workbench | [Import and export](#import-and-evaluate-a-build) · [Local and remote calculation](#choose-where-calculations-run) |
| Try a change safely | [Edit, back up and compare](#edit-and-compare) · [Plan a passive route](#passive-routes-and-jewels) · [Compare equipment](#compare-equipment) |
| Explain a number | [Coverage](#read-calculation-coverage) · [Damage and sources](#inspect-damage-and-sources) · [Survival](#survival-and-recovery) |
| Match an encounter | [Enemy and timing](#set-the-encounter) · [Trigger rates](#triggers-echoes-and-cooldowns) · [Minions](#minions-and-packs) |
| Run a local script | [CLI guide](cli.md) |

## Import and evaluate a build

1. Import from **Overview** to create a new build, or choose **New Build** or **Replace current stage** in **Build Library**.
2. Paste a PoB2 code, share link, WeGame bundle or in-game Build Planner v1 JSON. Open or drop a single `.build`, `.json` or plain-text `.txt` file. Press Ctrl+Enter or ⌘+Enter to submit pasted text.
3. Review the class, main skill and unmatched item count. Check **Coverage Gate** for missing mechanics.

WeGame shares show gem levels with linked bonuses included. The editor displays the base level so switching groups applies the bonus once. Check **Config** for encounter conditions. Open **Items → Squire Equipment** to fill in missing Squire gear. The Squire has separate hand, helmet, body, glove and boot slots. Its Strength does not grant Life. Increases and reductions to its maximum Life modify Toughness, while flat Life and more or less Life modifiers change its Life pool. The Strength modifier readout excludes innate and socketed gem attributes.

For a first comparison, leave the imported skill selected and pin the result in **Compare**. Change one piece of equipment or one passive route. Check the loss in defences alongside the damage change.

### Share a stage or export a game plan

With the local WASM engine, **Copy PoB2 code** shares the current stage including notes, skill groups, equipment text, jewel sockets, passive choices and encounter settings. PoBR stores extra calculation inputs in a `PoBR` XML section. Other tools may discard that section when saving. PoBR can import English, Simplified Chinese and Traditional Chinese modifiers on the same item. Keep PoB2 item headers and bases in English. Use English modifiers too when sharing with PoB2.

**Export .build** downloads a game plan. The format carries passive and gem IDs, weapon sets and inventory recommendations. The character starts at level 1. Select the class after importing a plan without an ascendancy. Gem level and quality default to 1 and 0 unless a hint such as `Level 18, 12% Quality` specifies them. For skills that reserve Spirit per minion, PoBR preserves the count in the hint, for example `Level 20, 0% Quality, Count 3`. A missing count stays unknown. For transformed gems, PoBR also preserves the selected monster ID in the hint. Equipment suggestions stay in the file and do not contribute stats. Check the export warning for omitted variants, jewels and unsupported gems.

## Choose where calculations run

The default browser worker processes pasted codes and local files on your device. Share links and trade searches contact external services. To calculate remotely, open **Appearance & Engine → Optional Remote API Endpoint**. Enter a trusted HTTP(S) base URL or a path such as `/engine` without credentials, query parameters or fragments. Choose **Save & Check**. The remote service receives build data for evaluation, item decoding and planning. Clear the field to restore local calculation.

The bottom of **Results** shows the active calculation core version and the game data patch when available. **Appearance & Engine** also shows the core version. An older engine may report no version, in which case the workbench displays **Core version unknown**.

Keep raw build codes, WeGame links, backups, user directories and API credentials out of public issue reports. Include a small synthetic example, the core version, the data patch and the unsupported stat IDs when possible.

## Read calculation coverage

The preview implements part of the PoE2 ruleset. An import can succeed while leaving item lines, skills, or effects unresolved. Treat numbers from incomplete evaluations as partial estimates, and check both the baseline and the candidate before interpreting a ranking or what-if delta.

Use **Calcs → Coverage Ledger** to see what can change the result.

In **Config**, relevant fields show whether a value was provided, calculated or left at its default. **Required** marks a missing input. Defaults describe one possible combat state. For example, an empty Vampiric Boost timer assumes the next strike is ready. Set the elapsed time to inspect a strike during the cooldown.

**Missing scenario inputs** groups requests by field. Select a field name to jump to its control. **Try values** gives you a temporary copy of the scenario. Enter the observations you want to test, then choose **Compare results**. The table shows changes in reported metrics, reserved Spirit, Life reserved by each converted skill group, skill costs and buff effects. A dash means a value was unavailable or absent. Entering zero for an observed trigger rate means the skill did not trigger. Leaving it blank allows other evidence to determine the rate.

Choose **Apply values** to save the trial in a single undoable edit, or **Discard** to leave the current scenario alone. A path the skill cannot take must be corrected before applying. Switching builds or editing the underlying build clears the trial.

- **Needs input** links to a shared combat setting, such as current mana.
- **Cannot model** covers unknown random outcomes such as stolen monster modifiers, random Runic modifiers, shrine buffs, arrow prefixes and a random element for damage gained or taken.
- **Complex to model** covers effects that need combat history. Examples include the Seals stored before a cast, past resource levels for a rewind and the number of grants triggered every two seconds near a rare enemy. A current condition alone cannot establish those values.
- **Not yet supported** covers explicitly deferred systems such as historic/alternate-tree jewel passive rewrites.
- **Text & Jewels** shows unmatched or ambiguous item text. Check the import summary for the original lines.

**Inactive** lists known modifiers that have no target in this calculation. For example, extra Shade life applies only when you have a skill that creates Shades. Switching skills recalculates the list. These entries appear in `coverage_gate.inactive` and do not make results incomplete.

If two enabled groups grant the same buff with different levels, quality or supports, inspect both sources in the ledger. Check the active weapon set and disable the unintended group. PoBR keeps the preview incomplete while the conflict remains.

Effects marked **Cannot model**, **Complex to model**, or **Not yet supported** have no configuration link. PoBR leaves them out of totals, keeps independent modifiers on the same item, reports them under `coverage_gate.excluded` separately from `coverage_gate.unsupported`, and still marks `complete: false` so partial totals are never mistaken for full simulation. The CLI identifies missing inputs as `missing_scenario_input:<field>` in `coverage_gate.unsupported` and intentional exclusions (`in_game_random_effect`, `complex_mechanic`, `unmodeled_alternate_tree`) in `coverage_gate.excluded`.

## Edit and compare

The workspace saves in this browser. In **Builds**, choose **Back up workspace** to save every build, stage, note and item vault together. **Restore backup** accepts a complete workspace JSON file up to 16 MiB. Confirming replaces the whole library, including unsaved edits. A single build export belongs in **Import Build**.

Changes to separate stages can merge across tabs. Browsers with Web Locks serialize simultaneous saves. Otherwise, use one editing tab to avoid overwriting changes. If two tabs edit the same stage, saving pauses on conflict. Back up that tab before reloading the saved version. If storage is full, free space and retry. Unreadable data stays intact until you confirm replacement.

In **Compare**, choose a saved stage or pin the current results. The table shows current values minus the reference. Each side keeps its own coverage warning. If a target calculation fails, retry it before reading the differences. Equipment differences count duplicate bases separately.

For a trial change, open **Config → What-If Simulator**, stage an operation, and select **Simulate What-If**. Review the before and after results and check whether the simulation reports incomplete coverage before choosing **Apply to Build**.

**Calcs → Raw JSON → Export .json** downloads the editor buffer as written. Select **Revert** first if you want to export the currently applied `BuildSpec`.

### Skills and equipment

**Skills** compares support gems against the selected skill group. Enter the gem’s own level and quality, including any change from corruption. Mark a corrupted gem even if its level did not change. Gear and support bonuses are applied separately. PoB2 codes preserve the corruption flag. The game planner export warns when it cannot represent it. Removing or disabling the selected group picks another enabled skill on the current weapon set. With none left, the main skill and its links are cleared. When you switch weapons, a shared main skill stays selected. The editor remembers a displaced main skill for when you return to its weapon set. Candidates with incomplete coverage appear separately. A warning counts newly unsupported effects even if a different unsupported effect was removed.

**Items → Paste Item** checks compatible slots and compares each replacement before you equip it. For a ring, compare both slots separately.

On an equipment or jewel card, hover over a term with a dotted underline, focus it with Tab or tap it to open the client definition. Press Escape to close it. Affinities show the required modifier tag and the bonus for each matching item count. Terms stay plain when the data pack has no definition or the imported text has more than one possible meaning.

**Tree** shows the current class’s version of each passive. Select an ascendancy to open its board at the center of the tree. **Focus Ascendancy** returns to it. The free start anchors the first path and costs no point. Search and press Enter or Shift+Enter to jump between matches. A click allocates the connected path or warns if the node is unreachable. Shared paths are gold. Weapon sets keep their numbered badges and line patterns.

In **Config**, set the enemy, combat conditions and counts for the encounter you want to compare. For example, enter the number of recent warcries for bonuses that scale with that count.

When pasting equipment, keep the displayed armour, evasion, energy shield, block and Runic Ward totals. Each supplied total already includes local rolls. Changing the base, quality, runes or modifiers in the editor recalculates defences from the base. Quality increases armour, evasion, energy shield and Runic Ward. On PoB imports, matching catalyst and explicit modifier bonuses add before rounding each raw value. Only tagged prefixes and suffixes receive explicit bonuses. Plain clipboard rolls already include them.

### Passive routes and jewels

To add points, open **Tree → N-Point Route → Add**, set a target metric and point budget, then plan the route. The projected gain applies to the preview until you allocate it. See the [worked example](../README.md#plan-the-next-ten-points).

In **Tree → N-Point Route**, choose a metric and **Refund** to compare connected branches by the change per point. **Reallocate** searches for a net gain with exactly the same number of shared points removed and added. The search samples routes and may miss a better combination. Select a row to center it. Dashed amber marks (−) show refunds, solid green marks (+) show additions, and the dashed blue line previews the hovered path. Apply the preview to save it as one undoable edit.

PoBR counts socketed Runes and Idols separately. A modifier that says **per Socket filled** counts verified augments on its own item, including Idols and Soul Cores. Empty sockets and skill gems contribute nothing. **Runic Meridians** activates the five Rune-only sockets saved in the active item set. These Runes count toward your total. Refunding the passive keeps the selections and removes their bonuses. **Wisdom of the Maji** unlocks Bonded bonuses on equipment. Refunding it removes them unless you enable the manual override in **Config**.

**Unfurled Finger** enables the third ring and **Prospero's Blade** enables two Coins. Refunding a passive keeps the items in the saved build and removes their stat bonuses. PoB2 export also keeps equipment jewel sockets and Coin slots outside the paper doll.

Campaign rewards stay outside small passive bonuses and jewel radii. Each corrupted item in an active equipment slot counts once, including a third ring while its slot is unlocked. Flasks, charms, Coins and socketed jewels are excluded.

Hover over a filled socket to inspect the jewel. Click an allocated socket to open **Tree → Jewels**. Equip a jewel from the vault, paste an item or enter one modifier per line. Selecting a jewel from another socket moves it to an empty socket or swaps the two jewels. Undo reverses the entire move. To refund a socket, remove its jewel first and choose **Refund** beside the empty socket's ID.

Prism of Belief follows the named gem when you switch skills. On Mageblood, duplicate Legacies raise the effect of every distinct Legacy. Each grants its bonus once. Each Affinity unlocks one bonus per equipped item with a matching modifier tag. Two matching rolls on one item count once. When the tags are uncertain, Calcs flags the selection and only includes confirmed bonuses. Reimport older builds to recover the gem name and Affinity selections.

In Traditional Chinese, saved jewels from v0.2.0-rc.1 can use older names for the same Affinity. For example, `獲得高階雷霆親和` and `獲得高階雷鳴親和` grant the same selection. The original item text stays in the vault.

Select a radius jewel to see its coverage. Violet circles show equipped ranges. The engine and the tree use the same client radii, including radius upgrades. The table counts allocated and total nodes by type. Select a socket ID to preview a dashed comparison circle without changing equipment. From Nothing uses its named keystone as the center. Counts describe geometry only and do not predict Timeless Jewel seed effects.

Reimport older WeGame shares to recover Time-Lost jewel effects. The importer checks the base item, rarity and socket before applying grants to small or notable passives. A missing modifier description leaves the roll unknown.

## Compare equipment

The item editor lists affixes for the selected base. Choose a prefix or suffix, then pick an available tier. The roll slider controls all values on a hybrid modifier together. The same pool supplies tier badges on rare and magic items. A badge requires an unambiguous roll within one tier and the required item level. A scaled or unresolved line can have no badge.

- In **Items**, choose a metric under **Unequip impact**. Each row shows the change after removing that piece alone. A positive value means the metric improved. Select a row to inspect the slot. A dash means the metric is unavailable in this scenario.
- **Uniques** combines eight fixed examples from patch 1.0.1.2.2 with unique items in the vault. Adjust the sample roll, expand an item to inspect it, and save it or equip it. For other items, use **Trade** with **Uniques only**. **Swap Base** and **Edit Mods** let you build a custom item. Pick a prefix or suffix, an eligible tier and roll, then add a rune and preview before applying edits.
- **Trade** accepts one item, an array or a fetch response containing item details (up to 30 items and 1 MB). Search IDs alone have no item stats. Each replacement is compared with the same equipped build. The resistance target defaults to 75% and can be changed. Requirements show the old and new item values when supplied. A dash means the requirement was unavailable. The comparison does not certify that the character meets those requirements.
- For a live search, select a realm, load or enter a league, then choose optional price and stat filters. **Jewel search** lets you save results for **Tree**. Anonymous searches fetch up to ten items. Access challenges and rate limits stop the request. You can still paste a result from the official site.

Treat incomplete comparisons as estimates. The engine can supply base implicits itself. In that case the preview skips separate implicit rolls to avoid counting the same bonus twice. Unresolved lines and conditional effects can also be excluded.

## Set the encounter

In **Config**, choose a preset or edit the enemy stats (expanded by default alongside common charges, counters and conditions; situational options stay in the expandable section below). Conditions derived automatically from active items, skills or passives appear highlighted and active without requiring manual toggles, while combat conditions and counters referenced by your passives, items or skills surface in **Relevant to Your Build** at the top without being auto-enabled. With an enemy level set, clear armour, evasion, accuracy or ailment threshold to use that level's defaults. Enter `0` for no armour. The tier reads **Custom** when your values differ from the presets.

PoB2 imports use the format’s default Pinnacle boss when a versioned configuration omits its boss setting. An explicit **No** overrides that default. The number of nearby rare or unique enemies is independent of the target. Magic, rare and unique targets reduce curse, exposure and slow effects by 15%, 30% and 50% respectively.

In **Config → Quest Rewards**, toggle campaign rewards and Expedition logbook boons or choose one effect per quest. Imported choices use the same controls. PoB2 configuration sets default omitted campaign checkboxes to on when the tree has no reward nodes. Clearing the tree preserves these rewards.

**Config → Custom Modifiers** reports skipped lines. If no line can be decoded, the previous modifiers stay in place.

### Enemy defences and range

For hits that can invert elemental resistance, each outcome applies penetration and its floor independently. Calcs shows their weighted average. Rakiata’s Flow requires an empowered attack.

When a clone or companion uses a socketed skill, **Calcs → Metrics** identifies the executor. The group still reserves Spirit once. The executor's own hit damage and action rate are unavailable, so Full DPS cannot add that action to the total. A separate copy of the skill used by the player keeps its own damage and links.

With Barrage active, **Calcs → Metrics** compares a direct attack with and without Barrage. An attack can still be empowered by another source. The first hit includes the chance to miss. Damage per use includes repeats, with armour applied separately to each hit. A fixed on-hit grant counts each hit in full.

The attack and Barrage have separate costs. Barrage's cooldown includes the empowered attack time, capped before cooldown recovery. Stored uses allow a burst. The recovery rate shows how often a single use recharges after server tick rounding. Combined DPS describes the selected state. Sustaining that output would depend on time spent casting Barrage, available resources and skill order.

For a periodic projectile such as Twister, the hit rate describes one active instance. Extra launches from Barrage do not establish how many instances overlap a target.

For **Twister**, enter the number of Whirlwind stages consumed, from zero to three. Each stage adds a Twister and increases the damage of each hit. The estimate still counts one active instance on the target. For **Crushing Earth**, enter **Stages at release**. Extra projectiles raise the stage limit. Leaving the field blank shows the base hit with a coverage warning. Zero records an actual release without stages.

Select **Plant is Overgrown** only for the affected plant. Vine Arrow and Thrashing Vines gain damage and area. Entangle expires more slowly. For **Sigil of Power**, enter the stages while standing inside it. Imported placeholders leave this state unset.

For **Flame Breath**, the cooldown limits activations. Hit DPS uses the attack cadence during the channel. One available Power Charge empowers the channel, granting extra Lightning damage and reducing ongoing Rage consumption. Check the cost delay separately. For **Bonestorm**, the minimum channel time limits releases. Enter a longer **Time channelling this skill** in Config to model a longer cycle. The projectile limit describes capacity. The estimate counts one hit per release and does not infer extra hits or time spent moving between uses.

For Slams, the same fields show the expected number of Aftershocks and their damage. A Surpassing chance can grant more than one. Only personal Slams use bonuses that specify skills you use yourself. Aftershock area is listed separately when it differs from the initial area.

For **Armour Break**, enter the amount already removed from the target’s starting Armour. Leave it at zero for a full break. If you can break Armour below zero, enter the total removed. For example, removing 1,500 from 1,000 Armour leaves −500. Negative Armour increases physical hit damage and cannot exceed the starting Armour in magnitude. Enable **Enemy already has Sundered Armour** for subsequent hits against a sundered target. Neither status increases damage over time.

**Target distance** uses metres in the editor and decimetres in BuildSpec. A blank distance assumes a target in your Presence for Presence effects. Distance-based modifiers require a distance. An attack’s accuracy penalty rises from zero at 2 m to its maximum at 9 m. It affects the hit check without reducing bonuses based on Accuracy Rating. Resolute Technique doubles Accuracy Rating and prevents critical hits. The target can still evade. Enter the actual distance to check the boundary against the effective radius in **Calcs**.

Set **Enemies within 3 m** to 0 to confirm an empty area. Leave it blank if the count is unknown. A positive count below the Surrounded threshold satisfies neither condition. Turning on **While Surrounded** rules out an empty area.

Use **Ally in your Presence** when the selected minion is in range. **Companion in your Presence** also satisfies ally conditions. A generic ally does not grant companion-only bonuses. **Calcs** shows what one nearby ally would receive before their own modifiers. A selected minion receives those bonuses only in range. An Accuracy grant is shown separately because the minion hit calculation does not use it.

Shared base Life regeneration includes flat and percentage regeneration before rate bonuses or losses. A percentage of the ally’s Life uses their own pool. Shared Armour comes from the source item alone. A share of main hand weapon damage includes each damage type after local modifiers and quality. Global attack bonuses and off-hand damage stay with the owner. The recipient applies the shared damage to attacks before conversion and enemy mitigation.

### Recent events and elapsed time

In **Config**, leave an elapsed time blank until the event occurs. Enter `0` for an event now. With Abyssal Wasting on hit, leave **Since your last hit on this target** blank to inspect the first hit. Enter a value under six seconds for a subsequent hit. Blind affects both the enemy’s accuracy and its evasion.

For Blind on Shock, enter **Since you shocked this target (s)**. An existing Shock could have come from another player. Blind uses its own duration even after Shock expires. **Slow from Presence** shows Apex of the Moment after distance, slow magnitude and enemy rarity are applied.

Enter elapsed seconds in **Config** when you know when an event last happened. This overrides its **Recently** checkbox. The four-second window ends at 4.0 seconds. Projectile damage and Fork bonuses that require a melee hit in the past eight seconds still apply until 8.0 seconds. Mark **Shocked an enemy recently** only for your own shock. The enemy’s current ailments can come from other sources. **Missing energy shield (%)** sets the current Energy Shield pool before a hit and controls conditions that check remaining shield.

Intimidate and Consecrated Ground each apply once even if several sources overlap. Runic Influx alternates over 20 seconds. Without a time, hit and damage-over-time projections each use the least mitigation in the cycle. Enter elapsed seconds for a simultaneous snapshot. Enter only Khatal's Rejuvenation stacks from linked remnants collected in the last ten seconds.

### Minions and packs

**Minion average hit** measures one hit. **Minion APS** includes speed modifiers and cooldown limits. Multiply the two for **Minion DPS**. For example, 234.6 damage every 1.5 seconds gives 156.4 DPS.

**Heft** scales the maximum Physical roll when the selected attack has a known range. An average-only attack keeps a coverage warning. Enemy Critical Weakness affects eligible minion hits when averaging critical strikes. Minion Rage gained and Armour broken per hit describe the result of that hit. They do not increase the player's current Rage or reduce armour for the same hit.

For **Muster**, enter the number of distinct Reviving Undead types currently summoned. Multiple copies of a type count once. Enter 0 for none. A blank entry leaves the bonus unresolved. The count of persistent minion types in your Presence measures a separate condition.

In **Skills → Active Minion**, choose the numbered skill when the minion has multiple actions. The selection stays with its socket group. In **Config**, enable **Ally in your Presence** only if the minion is in range. **Companion in your Presence** also enables the ally condition. Packleader prevents non-Pack Companions, so their results are unavailable.

For **Packleader**, set the number of melee attacks used in the last four seconds and the four seconds before that. Both windows count toward damage. Only the recent window or **Pack ordered to attack** lets the pack attack. In **Calcs**, each pack shows its full complement, time between first and last summon and per-member stats. These group estimates exclude special attacks and do not add to the player's DPS.

The revival time for a pack or a selected reviving minion assumes a single death with an idle timer. Enable **All active minions are companions** only if the entire active roster meets that condition. Selecting a companion alone does not establish it.

Companions receive both minion and companion bonuses. Other minions receive only minion bonuses. **Calcs** reports movement speed and area modifiers separately from attack and cast speed. Conditions that depend on a minion's own recent blocks, critical hits or revivals need its combat history. The player's recent events cannot activate them.

Command damage, speed and cooldown recovery follow the selected monster skill. For damage per persistent minion type in your Presence, count each type once even if several copies are nearby. A blank count leaves this modifier unresolved. Poison, Withered and Onslaught chances describe one eligible minion hit or kill. They do not set your own buffs or the enemy’s Withered stacks.

**Shades** have a base limit of three and last six seconds by default. **Calcs** shows the life of one Shade, its duration, and any elemental resistance bonus for the skill that creates it. A support linked to Scapegoat affects its triggered Shades. The limit does not predict how many survive to echo an attack.

**Wardbound Minions** shows the minimum Ward cost and how much the cast spends. Once you can pay the cost, the cast consumes your current Runic Ward. Each full additional step buys another caster up to the summon limit. The cast limit assumes a fresh group. Its members may expire sooner. Minion DPS still describes one selected minion.

For Loyalty or Romira’s Requital, **Missing pack life (%)** limits the damage the supported pack can take from a hit. It defaults to a full pack. The report uses one unblocked, undeflected hit after mitigation. Recoup is the base amount recovered over time. It does not increase the maximum survivable hit.

## Inspect damage and sources

In **Calcs → Full DPS**, check the enabled damage groups to include. Imported PoB2 selections are preserved. Changing a checkbox leaves the calculated skill unchanged and supports undo and redo. The **Sum of independent skill outputs** adds each selected group’s Combined DPS on the current weapon set. It excludes minion DPS and does not simulate rotations or shared ailment limits. Hit and ailment columns do not necessarily add up to Combined DPS.

In **Calcs → Attribution**, expand an equipment slot, the passive tree, a support, a buff or a jewel to inspect resolved stats and unsupported inputs. Each delta is the engine’s result after removing that source alone, minus the current value. A negative delta means a loss. The tree comparison keeps occupied jewel sockets allocated. Effects can overlap, so do not sum these deltas. Sources without a removal operation show diagnostics only.

### One action and its costs

**One skill use** separates upfront and ongoing costs. Level-scaling supports and their level-scaling effects copy the socketed gem’s effective level. Other effects keep their own level. In a native build, set `skill_parent` to that gem and keep the granting support linked. Only skills that explicitly scale ongoing costs with attack or cast speed use that modifier. Channelling can delay the first Rage payment.

Conversion and extra costs use the same base amounts. Runic Extraction counts a Mana cost converted to Life once. Each resource then uses its own efficiency and total cost modifiers. Eldritch Battery doubles the remaining Mana cost, including ongoing costs. Leave **Upfront skill life cost** blank to calculate it automatically or enter an explicit amount, including zero. The same value drives bonuses based on Life spent and flask charge generation.

Choose a skill form to calculate that part of the attack. For strike combinations, **Consecutive Final Strikes available** is a limit. Each finisher takes another action. A selected strike reports its own speed and damage, without averaging the rotation.

Shapeshifting skills activate **Currently shapeshifted**. Select **Changed to animal form recently** only for the first four seconds after a change. A dodge roll and a recent roll are also separate conditions.

Conversions and gains use the original base stats. Conversion removes the transferred share. A gain keeps the source intact. The destination applies its own modifiers. Eldritch Battery leaves Energy Shield gained or converted from other pools in place.

Discipline adds to **Total Maximum Energy Shield**. Aura magnitude scales this bonus. Increased Energy Shield does not scale it again. PoBR assumes a full conversion moves additions to the destination's total. With Eldritch Battery this adds the same amount to Mana, unaffected by increased Mana. The interaction still needs an in-game check.

Aura magnitude combines the character's modifiers with that aura's own quality and links. Positive aura grants to individual elemental resistances, maximum elemental resistances and the elemental ailment threshold round to the nearest whole unit. Other scaled grants truncate toward zero. Overwhelming Presence lowers the enemy's stun and elemental ailment thresholds in range for both you and your minions. Pin has its own buildup. A Herald's buff effect scales its grants separately from the damage of its explosion.

Your Stun Threshold starts at maximum Life and your Ailment Threshold starts at half that amount. Both ignore the one-Life override from Chaos Inoculation. A bonus based on Item Armour uses equipped items before character modifiers. An Ailment Threshold bonus based on Evasion Rating uses your final rating. Freeze-specific bonuses apply only to Freeze Threshold. The chance to avoid a stun appears separately under **Effects on you**.

For **Raise Shield**, the Shield Bash window is the full duration after a qualifying block. The skill breakdown shows its Light Stun threshold and the chance to avoid Heavy Stun buildup while raised. These figures describe a blockable hit during that action. They do not assume permanent blocking in the character’s defences. Lightning Arrow uses the nearby secondary enemy count to show how many extra targets it can reach without adding those hits to single-target DPS.

**Ancestral Boost** describes the selected use. A blank timer means the linked support is ready. Set seconds since the last boost to model a use during its interval. Count prior self-used Slams for every-second-use effects. Enter time since a rare or unique heavy stun only for the next attack. For Ancestral Advantage, enter time since the last qualifying consumption of Parried only on the next Strike or Slam. Sources do not stack. Strike echoes are listed separately because they can land on other targets. The DPS estimate uses the selected state throughout.

**One skill use** shows expected hits and time for a single charge sequence. Set whole charges in **Config** and count only enemies killed during that use. Eviscerate needs a frenzy charge to start. A charge consumed on this use activates recent-consumption bonuses, even if retained. An earlier use can still grant speed but cannot empower a new Spiral Volley. Charge Inhibition blocks consumption. Flicker Strike can hit once without power charges. For Infernal Step, enter Sacrificial Flames before use. You gain one flame before taking fire damage and striking, up to three. After 12 seconds without gaining a flame, start at zero. The sequence includes its opening action and excludes the time needed to regain charges. For Shield Wall, enter the wall's age when it breaks. Destruction by another source before 0.5 seconds reduces damage. Select **Shield Wall Slammed** when your own skill destroys it.

**Movement Speed** applies armour and shield penalties before increases. **Movement at the start of use** applies the skill’s initial penalty to that result. Mobility reduces the penalty for its linked skill only. The value excludes acceleration later in the animation. **Sprinting** adds 50% increased movement speed and activates sprint-specific modifiers. Unwavering Stance halves the inherent bonus to 25%, prevents Light Stuns and reduces Heavy Stun buildup from hits while sprinting to 35%.

### Mana and temporary spell buffs

**Wildsurge Incantation** uses the Storm and Plant skill types. A spell with both types gets the bonus once. Check the skill tags in the editor. For example, Bonestorm lacks the Storm type. Bonuses for spells that cost Life check the payment of each individual spell, including hits from other groups.

In **Config**, enter either **Current mana (points)** or **Missing mana (%)**. Editing one replaces the other. Zero points means empty. Zero percent missing means full. Use whole points for an observed overflow, up to 150% of maximum. A percentage tracks changes to your maximum mana. An amount stays fixed. The engine calculates High and Low Mana from the observation.

**Pyromantic Pact** adds Fire damage per full 100 current mana. Its additional cost uses maximum mana. At 65% mana or higher both effects double. A modifier that makes Low Mana count as full can also double them while leaving the actual points unchanged. High Mana alone determines the cost multiplier. Leave both numeric fields blank if you do not know the amount. The result then omits the unresolved extra damage and flags missing input. Zenith requires more than 90%. Archmage uses maximum mana. Pact and Archmage exclude channelling skills.

Use **Compare mana levels** to preview a hit and its DPS at different mana percentages without editing the build. These snapshots assume the skill can be used. They do not predict how long your mana will last. Check the actual mana and Pact gain under **Calcs → One skill use**. If the trigger rate is unknown, the comparison still shows the hit and leaves DPS blank.

**Minimum mana to start** can drop to zero while the nominal cost stays the same. Enter seconds since reaching Low Mana for Atmospheric Mana. For Arcane Surge, track the linked skill's spending separately from the character's total. The timer starts when a threshold is reached. Multiple active sources grant one buff.

**Elemental Archon** uses the time since spending maximum mana or starting energy shield recharge, depending on the allocated passive. If a previous Archon ended recently, enter the seconds since losing it too. Triggers during an active buff or recovery period do not refresh it. A non-instant attack ends the buff. **Calcs** shows duration, recovery and current effect.

For a spell buff, enter the observed state in **Config**. Clearing its field removes the effect.

- **Mana Tempest** uses 0 while inside, then seconds since leaving. It empowers spells with a mana cost. Attacks need a separate grant. Calcs shows split targets and the extra drain per second added by one use inside the storm. Extra targets do not multiply damage against one enemy.
- **Pinnacle of Power** needs full power charges at activation. Set that count and the elapsed seconds. The buff lasts for its modified duration. It lets fire, cold and lightning contribute to Ignite, Shock and Freeze.
- **Sigil of Power** and **Rite of Restoration** each use their own observed stage while inside. Each stage requires mana spent in the area and at least one second between gains.

### Survival and recovery

**Iron Grip** and **Iron Will** each remove the Life normally granted by Strength. Every two points of Strength instead grant 1% increased projectile attack damage with Iron Grip or 1% increased spell damage with Iron Will. Equipping both preserves both damage bonuses. The Life contribution is removed only once.

PoBR rounds each primary attribute to the nearest whole point after applying its modifiers. Life, Mana, Accuracy and bonuses per attribute point use that same value. A half point rounds up.

**Barkskin** and **Righteous Bastion** depend on previous damage and its timing. These effects appear under **Complex to model**. Current missing Energy Shield and **Blocked Recently** cannot establish the amounts. Active Guard from other sources still applies to the hit.

For **Pain Attunement**, enter the time since an enemy hit you while you were on Low Life. Its eight-second damage bonus persists after you recover. The enemy’s critical damage bonus is always 50% higher, even before the first hit.

Runic Ward protects against lethal damage. **Missing Runic Ward (%)** changes the amount available before a hit. It defaults to a full pool. With **Standing on a Leyline** and Ward remaining, **Calcs** shows the drain as a negative rate. Ward recovery stops until you leave the Leyline or it dissipates at zero Ward, ending the damage bonus.

**Embrace the Night** removes Spirit and grants 100 Nightguard plus 10 per level. Each hit reserves the damage reaching Nightguard for five seconds, up to the amount available before the hit. **Reserved Nightguard** defaults to zero. Enter the total still reserved from previous hits. **Calcs** shows the new reservation for one enemy hit. The chaos hit example starts with the same available pool. If mana also takes damage before life, the interaction is unresolved and the survival estimate excludes Nightguard.

**Leech** in **Calcs** shows one successful hit at its average roll, separately for each hand. The engine applies mitigation, limits the whole hit to 40,000 damage for leech, then applies the enemy's leech resistance. Critical hits have their own cap check. Without an enemy level, amounts are labeled before resistance. Faster leech shortens the duration. Amounts describe one instance, so they do not add to passive regeneration. Select the resource you are already leeching in **Config** for conditional bonuses.

**Skills → Spirit Reservation** shows the total Spirit pool, the amount reserved and the remaining balance for the current weapon set. Select a group in the breakdown to inspect its sockets. A negative balance shows how much Spirit is missing. For a skill that reserves multiple minions, set **Reserved minions** to the number you want, including zero. A missing count leaves the cost unknown. Select the group, then use **Bound monster** to look up the captured monster by its English name or native ID. Check the ID when multiple monsters share a name. Editing one copy leaves other groups intact. You can choose or clear the monster while its group is inactive or its count is zero. A tamed beast reserves a percentage of total Spirit. The budget adds these percentages together before rounding up once. Spectres reserve fixed points per paid minion. Without an identified monster, a positive reservation stays unknown. Soul Crystal costs are still unknown. These estimates do not verify whether a monster can be captured.

The saved weapon set can differ from the calculated set if the main skill requires another set. A skill marked **Reserved across sets** can cost Spirit on a set where its effects are inactive. Switching sets restores the previous main skill when available. Comparison snapshots keep both the saved and calculated set numbers.

Open **Cost breakdown** for the reserving skill, paid instances, extra costs, efficiency, rounding and the actions each support can affect. Several actions can use the same support. Each group pays for that support once. A reservation converted to Life draws from the Life pool instead. When a group cannot be resolved, the breakdown lists the reason and any conflicting gems. The exact cost and balance stay blank. The known rows still establish a minimum cost and can prove a shortfall even when one price is missing. Older builds with only a flat buff list have no verified budget. A positive balance alone cannot establish that an entire rotation is sustainable.

**Reservation efficiency** shows Spirit efficiency for the selected skill. For a granted skill, the gem reserving the resource determines which modifiers apply. Life and Spirit share general efficiency bonuses, including bonuses per socketed Idol. Resource-specific bonuses apply only to the matching pool. A Solid Plan halves the reservation of persistent buffs before efficiency is applied. Each life reservation uses its own gem quality and rounds up separately.

Lord of the Wilds lets you pair a Talisman with a non-unique Sceptre. Import the Sceptre with its rarity and displayed Spirit, including zero. The keystone halves total Spirit and halves the reservation efficiency of non-minion skills. With A Solid Plan the two reservation modifiers cancel for non-minion persistent buffs, while the Spirit penalty still applies.

**Life before enemy hit** includes recovery triggered before the hit. **Missing unreserved life (%)** in **Config** overrides the Full Life and Low Life checkboxes. Enter 0 for full available life. This counts as Full Life only without reservation. Low Life starts at 35% of maximum life remaining, including that boundary. A blank value leaves modifiers requiring the missing amount unresolved. Recovery on reaching Low Life is a separate one-time amount before the missing-life cap. Its cooldown starts after activation. For repeating effects such as Time of Need, **Calcs** shows Life recovered per activation and the interval separately from regeneration.

**Calcs → Metrics** shows each flask or charm starting at full charges. In **Config**, choose a charm event or enter seconds since a flask use. With Alchemist's Boon, enable **Ally in your Presence** to see how much Life and Mana each ally receives. Leave the time blank to preview a full-charge use without activating Guard or Bloodwell. Enter 0 for the instant of use. Charges gained from a skill assume an empty flask and the specified upfront life cost. Expected uses include the chance to conserve charges. Each charm keeps its own rolls. Cross-recovery uses the matching flask’s own amount before transfers. The Life and Mana metrics sum one use of each usable charm, without assuming simultaneous triggers.

For Bounty, first check the base charges under the linked skill. Each flask and charm shows its own gain from one kill with that skill and the additional gain four seconds later. The preview starts empty, applies each item's charge gain modifiers and assumes no spending between grants.

Flask cleanses happen on use. They do not prevent later applications. A free additional charm use shows its chance without assuming which charm fires. Effects that need the slot's prior charge balance or Ward at flask expiry appear under **Complex to model**. They never add a Mana payment or Guard to a full-charge preview.

With **Reverie**, life flasks have no usable charges. Non-unique life flasks show continuous recovery per second in their own rows. This recovery applies only to you, cannot be instant and does not trigger on-use effects. A native build can supply the flask’s rarity in `flask_unique`, keyed by equipped base ID. Unknown or conflicting rarity leaves the effect unresolved.

Wildwood Empowerment grants each distinct passive bonus once. Unique charms and ordinary versions of the same base grant different bonuses. A disabled charm can still grant a passive bonus. A chance on kill is reported separately from an active buff. Enter the age of an ignited trail under the target to compare that ground effect with the strongest active Ignite.

Enter **Incoming hit before mitigation** by damage type under **Config → Inspect Enemy Stats**. EHP and maximum hit apply enemy damage modifiers and extra damage within Presence before your mitigation. For damage taken as another type, each share comes from the original hit and uses the destination’s defences. Shares can exceed 100% in total. Each damage type applies flat damage taken after mitigation and before percentage modifiers. **Incoming hit is a projectile attack** enables both attack and projectile attack adjustments. An untyped hit gets neither.

The resistance panel reports the character’s resistances. Enemy elemental penetration affects incoming hits after the cap. Ignoring Lightning Resistance for lightning damage leaves the character’s resistance available for other effects.

The Armour metric shows the armour used to defend against the selected hit. When this differs from the character sheet, **Armour before hit-specific modifiers** shows the rating before the hit changes it. A chance to defend with double Armour weights the two mitigated hits for EHP and keeps the guaranteed max hit unchanged. Fixed limits cap the chance to evade and the physical damage reduction before Overwhelm. For other damage types, only the applicable shares of Armour and Evasion contribute after resistance. The physical limit applies only to the physical part of a mixed hit.

Rage from an incoming hit, regeneration and a hit that ignites appear separately. Duplicate bases without a clear slot assignment appear in the coverage report.

Enter the incoming damage before the critical bonus. Leave **Incoming critical damage bonus** blank for an ordinary hit. Entering zero still tests defences against critical hits. Select **Incoming hit is a projectile attack** for attacks only. When different armour defence percentages apply to the same hit, the preview uses the highest and reports the unverified overlap.

With **Sorcery Ward** active, maximum hit and EHP start with one full barrier. Its capacity uses your Armour and Evasion before hit-specific adjustments. Only elemental hits draw from it unless Ceremonial Ablution extends it to physical and chaos hits. All covered damage types share that capacity. For combinations with companion redirection, PoBR assumes the barrier absorbs damage first. That ordering still needs an in-game check. The skill details show the recharge delay. PoBR does not simulate refills during combat.

For Grasping Wounds and Restraint, maximum hit measures immediate survival. EHP includes the life still owed over four seconds. For Phased Form, EHP includes the extra damage due after four seconds. **Effective HP before delayed damage** shows the same expected hit with only its immediate cost. Both EHP values include avoidance. The chaos hit example shows deferred life loss per second separately.

For Mountain’s Teachings, enter the stacks held before the hit. An optional time since the last gain expires the whole stack. Armour and resistances apply before the small-hit limit. A mixed hit must qualify as a whole. The gain per enemy Power is a forecast at the current cap.

**Effects on you** lists duration, magnitude and avoidance alongside each immunity and cleanse. **Ailment immunities** counts each ailment once, even when several sources prevent it. An ailment can still apply with zero effect while you are **Unaffected**. A cleanse removes existing ailments when triggered. Neutral modifiers are omitted.

**Deflection** in **Effects on you** shows your rating and effective chance against the selected attacker. Enemy Accuracy or a monster level is needed for the chance. The [0.5.0 formula](https://poe2db.tw/us/Version_0.5.0) caps the first roll at 95%. PoBR counts complete armour steps using that unrounded chance before Luck. A successful deflection prevents [40% by default](https://poe2db.tw/us/Deflect). Conditional prevention affects average EHP for the matching incoming damage types. Maximum hit assumes no chance-based deflection.

Life and Mana Recoup show the fraction of any hit damage taken that you recover. **Effects on you** lists totals for specific damage types when they differ, extra percentages for deflected hits or channelling, and separate percentages of damage prevented. Recoup speed changes how fast you recover the amount. It adds no recovery to a hit. Check the charm itself for effects limited to its active window.

### Curses, banners and marks

An enabled curse represents a target already affected after the cast delay. A curse count includes allies’ curses. Only your applied curses enable modifiers to enemies you curse. **Cursed Ground limit** counts areas. Overlapping areas of one curse take a single curse slot. Select **Enemy outside Cursed Ground** to remove only ground effects. Ordinary curses still apply, in skill order up to the curse limit.

A curse socketed in Blasphemy uses its own quality. Blasphemy’s effective level sets the aura penalty and added radius. A support such as Vitality applies once to the persistent host, even with multiple curses. A hand-cast curse cannot grant that bonus. Keep the aura enabled for a nearby target. Disable the group to evaluate a separate hand-cast copy.

Each Glory skill has its own cost, storage limit and generation events. **Calcs** shows Glory per eligible event. For gains based on monster power, choose **Unique enemy** to include the skill's unique-monster penalty. **Banner planted** activates banner auras. A banner socketed in **Enduring Legacy** stays continuously active at that meta skill's reduced aura effect and area of effect without toggling **Banner planted**, and applies its scaled banner passive bonuses (such as resistances and life regeneration) while leaving unsocketed banners inactive. Each distinct active banner rounds its passive grants down before they stack. Only supports that modify the meta skill count toward its conditional level bonuses. A nearby companion receives the resistance bonuses of your Purity auras and sustained banners when **Companion in Presence** is enabled. A standalone planted copy of a socketed banner replaces its reduced magnitude and area for the same banner. Defiance Banner grants more armour and evasion, plus increased movement speed. The reservation skill keeps its original ID and owns its granted banner and links. Old PoB2 banner Valour values no longer increase their effect.

For a banner that inflicts Exposure, also select **Enemy in banner radius**. For a linked Exposure support, enter the seconds since that skill triggered the matching ailment or warcry hit. Leave the timer blank if it never triggered. A timer cannot make a secondary hit inflict an ailment it cannot cause. Potent Exposure needs a source on the same skill. The strongest active Exposure per element affects hits, damaging ailments and minions. Enter negative percentages for manual Exposure. Set the exact enemy rarity for reduced Exposure effectiveness. The general **Enemy Rare / Unique** switch does not distinguish the two.

In **Config**, select the Mark currently on the target. For Freezing Mark and Voltaic Mark, enter the seconds since activation to inspect the separate damage buff. Leave the time blank if it never triggered or you reapplied the Mark. An active Mark can coexist with its buff on the first activation with Eternal Mark. For Predator’s Mark from Pounce, enter the number of the target’s enemies within 6 metres of it. Socketing another Mark replaces the built-in one. A generic **Marked** target does not identify a skill.

**Used a Mark recently** records a cast. The activation timer starts only when a Mark triggers. A specific activation also starts rewards such as Onslaught. When several timers apply, the latest activation controls the generic reward. A frozen enemy alone leaves the timer unknown. **Compare damage buffs** previews the instant Freezing Mark activates, four seconds later and the end of its damage buff. To simulate a consumed Mark, clear it from the target first.

In **Config**, enter Frost Bomb pulses after the initial application (0 for the initial Exposure). Set the enemy level so the engine can check the limit. The strongest active Exposure wins for each element. For Electrocuting Arrow, enter seconds since a rod attached to the target. Its bonus ends at expiry or when the target is Electrocuted. Clear these fields when the effects end. Linking either skill alone does not activate it.

For an active secondary Frost Bomb, **Calcs** shows its own detonation time and explosion hit. Short Fuse and Long Fuse affect those values independently of the selected attack. The timer never supplies an unobserved pulse count. Herald of Plague shows the base spread radius, target limit and Hinder chance. Those values describe what can happen on a kill without assuming any nearby targets.

### Projectiles and critical hits

The Amazon's **Penetrate** adds Physical damage from the attacking weapon's own Accuracy before damage conversion. Each hand uses its own roll. Excess hit chance uses total Accuracy after range penalties and enemy Evasion. A guaranteed hit alone grants no excess.

**Target has an Open Weakness you can see** applies the target's damage taken bonus once, after mitigation. **Enemy with an Open Weakness in your Presence** controls nearby speed bonuses. Revealing weaknesses alone leaves both conditions unset.

Damage gained by the skill itself uses the original hit. For example, Lunar Assault's extra Cold damage from quality uses the full Physical base, including the portion the skill converts to Cold. Global conversion can then change the extra damage to another type. Damage bonuses scale the final type.

**Projectile path** in **Config** describes one impact. Leave it unspecified if the route is unknown. A missing-path warning means the displayed estimate omits modifiers that require earlier impacts. An impossible path prevents the planner from recommending the candidate. To inspect the first hit, choose **Set previous hits** with zero prior pierces and chains. Set the fork and terrain switches only for events that already occurred. A regular chain requires a valid next target. The calculator rejects paths blocked by guaranteed piercing or forking. Extra projectiles change the launch count without assuming simultaneous hits on one enemy. For Volt, enter the distance moved while charging since the previous use. The skill spends the accumulated charge on use. For Sione’s Temper, enter Wildshards at the roll. A successful volley adds eight projectiles and spends every shard. Lightning Rod shares the beam’s chain budget. Its actual activations depend on the rods in range.

A bonus after piercing applies once. A modifier per pierced enemy scales with the count before this impact. The preview sums those steps within each modifier and floors the resulting damage at zero. Each skill part uses its own projectile restrictions. For example, extra arrows increase Ice Shot's initial volley while its ice shards keep their fixed count.

Select the part that deals the hit. Fireball's explosion benefits from area damage while its direct projectiles do not. A radius can also select targets, as with Eviscerate. A thrown spear counts as an attack with a melee weapon even when it deals projectile damage. These distinctions leave support eligibility and action speed tied to the skill.

Weapon bonuses to critical damage change the base. Percentage increases apply to that base together. Dual-wield critical chance and multiplier show the mean across hands. Each hand still deals its own damage. Forced Outcome rerolls a nonzero critical chance unless rerolls are blocked. Each failure removes a share of the original critical bonus. A roll with no remaining bonus still triggers critical effects. Each outcome is mitigated before averaging. Culling Strike adjusts combined DPS for the part of the target’s life the hit can skip. For Culling Strike II, enter the seconds since the supported skill last culled. Its threshold bonus expires at 20 seconds.

A chance to gain Arcane Surge on a critical hit is shown separately. Select **Arcane Surge** after the buff triggers. Its increased cast speed also counts when a support transfers cast speed increases to projectile speed. **Triggered a skill recently** refers to a previous event and does not set a sustained trigger rate.

Weapon bases include hidden damage. A base conversion splits the physical roll before local modifiers. Quality scales only the remaining physical damage and local physical rolls. For splash, enter only the **other enemies** within the displayed radius. The estimate uses the same defences as the primary target and includes area modifiers. Secondary hit DPS stays separate from the primary result.

**Average Thorns hit** shows damage after enemy mitigation. Set **Scavenged Plating** to the number of stacks you have. A blank value gives no damage from stacks. The skill details show the chance to deal Thorns on a qualifying hit and any leech per Thorns hit. Combined DPS excludes Thorns because the frequency of retaliation depends on the encounter.

### Charges, warcries and infusions

**Profane Ritual** shows the maximum number of simultaneous rituals and the charges gained per completed ritual. **Bitter Dead** and **Volatile Dead** show the maximum corpses consumed per cast. Corpse Conservation can preserve a corpse after consumption, so it reduces the expected number destroyed without reducing Gorge’s flask charges per corpse. Set the time since your last consumption for recent bonuses. These forecasts do not multiply damage by the number of corpses or rituals.

**Active skill instance limit** counts simultaneous effects of the skill, including when you select a secondary hit. Overabundance can increase the number of active sigils or bells. Stages, hits an object can take and hits it can deal have separate limits. None of these counts automatically multiplies hit DPS. For Shield Wall, an extra wall increases the combined length while each segment keeps its own life and hit damage.

**Living Bomb** shows its simultaneous seed limit and the damage needed for detonation as a percentage of the target’s ailment threshold. Enter the enemy ailment threshold to see the damage amount.

For **Charged Shots**, leave the shot number at zero to average the extra damage and mana recovery over one cycle. Enter a shot number starting at 1 for an individual attack. The first tier refunds mana after payment. The cost shown remains the amount needed up front.

**Combo consumed per use** applies only to skills that spend Combo. A successful use of a skill with a fixed requirement pays that amount. For skills that spend all available Combo, enter the count before use, including zero. The skill's own maximum applies before damage and area bonuses. This preview does not estimate time spent building Combo.

For **Infernal Cry** and **Whispers of the Damned**, enter enemy power before modifiers to preview the number of empowered uses per warcry. Select the corresponding empowerment only for an attack that benefits from it. Infernal Cry requires a non-triggered melee attack. Whispers can also empower triggered attacks. Its target count includes the target taking Chaos damage. Linked life loss is shown per other target. A recent warcry, additional uses and echoes do not imply continuous empowerment.

Charge counts in **Config** describe the current hit. Select **Use maximum** for each charge type that should follow the character's current limit. The limit is calculated separately for each build, including when sharing an encounter in Compare. Entering a number switches just that charge type to a fixed count. Enter 0 to specify no charges, or clear the field to remove the count. **Provided** means a value was supplied, regardless of whether it came from an import or a manual edit. PoB2 import and export preserve fixed counts (including zero), automatic maximum charges, and the current mana percentage. Absolute mana points round-trip through the PoBR extension only. Conflicting or duplicate inputs appear under coverage. **Calcs** shows gains per eligible trigger or per minute before storage limits. Extra charges roll for the original type before Resonance converts the grant once. Random grants stay separate. With Conduit, select **Ally in your Presence** to see gains per nearby ally. Charge Regulation predicts the next removal using current counts and retention chance.

Fissures and branches are separate counts per use. Creating extra walls or waves does not imply repeated hits on a single target. Impact and expansion delays describe events within a use and leave attack and cast speed unchanged.

The active weapon set determines which support gems count toward colour bonuses. Gem Studded includes ties. Crystallised Immunities requires one leading colour. Integrated Efficiency counts only supports connected to the skill, including other gems in its meta skill.

For Trinity, enter total Affinity in **Trinity Resonance**. Each full 30 grants one damage step, up to 300. The quality speed bonus starts at 250.

For Arc, enable **Use a Lightning Infusion** to apply its extra damage and chains for this cast. For skills with a separate infused part, select that part. Comet’s Fire-Infused hit, for example, consumes one Fire Infusion. An inhibitor that prevents this consumption makes the selected part unavailable. Select the ordinary part to evaluate it instead.

The pickup timer controls separate eight-second bonuses. **Consumed an infusion recently** refers to an earlier use. Neither establishes that you still hold an infusion, so bonuses requiring one in reserve remain unmodelled. Retention reduces the expected number removed while the skill still counts as consuming the infusion. The three elemental limits, infusion duration and extra Combo chance have separate metrics.

For **Elemental Conflux**, select the active element or choose **Average bonus** to apply one third of the bonus to each element. Leaving it unspecified keeps the effect unresolved. Select **Active element** in the coverage report to jump to this choice. Use **Compare damage buffs** to recalculate Lightning, Cold and Fire separately. The last row gives their equally weighted mean after the calculations. Thresholds can make this differ from **Average bonus**. A missing result in any of the three outcomes leaves its mean blank. These comparisons run only on request and leave the saved configuration unchanged.

For Momentum, enter the distance already moved in the current use, excluding teleportation. This overrides **Have Momentum** and affects only hits from that point onward. Enter Rage before spending. The engine caps it at your maximum and shows inherent loss and its start delay separately from skill costs. Rageforged’s expected remaining Rage includes the chance to avoid spending it.

For Medved’s Felling, set Rage and **Missing unreserved life (%)** or confirm Full Life. The preview checks the additional payment against available life after the upfront cost. The payment must leave life remaining. Attack speed and the Rage grant on a melee hit share this check. **Additional life paid** is shown separately from the upfront cost.

Selecting a channelling skill activates linked Steadfast immediately. For Burgeon, enter the time spent channelling this use. For Stoicism, count from your last Dodge Roll or Travel skill. Both bonuses start at zero and grow once per full second. While rolling, Stoicism is zero. It can start building again while the roll still counts as recent.

If your gloves remove all Rage at maximum, enter the amount just before the loss. Reaching the cap clears Rage even while the random charge is on cooldown. **Calcs** shows the grant per eligible event and its cooldown. The count excludes extra rolls and does not change the observed charges.

### Triggers, echoes and cooldowns

For sustained channels, hit DPS describes the active channel. A cooldown limits how often the skill can start. It does not impose a delay between hits within a channel. For release channels without stages and with a minimum channel time, the hit rate assumes one hit per earliest release unless the skill specifies a separate hit interval. Periodic-hit skills report one active instance's hit interval independently of attack/cast speed or per-use repeats. Extra projectile or instance overlaps and time spent between channels depend on the encounter.

For crossbow ammunition, the selected gem provides magazine capacity and reload modifiers. Its granted attack provides the hit and cost per shot. The sustained attack rate includes the expected reload time per consumed bolt.

For a triggered attack or spell, enter **Observed triggers of this skill per second** in **Config**. Enter 0 for an idle skill. Results and Calcs distinguish a supplied rate, a rate calculated from energy, and a scheduled rate. Insufficient energy capacity blocks activation even when a rate is supplied. When activation is blocked, the selected skill still shows its zero DPS alongside the reason. A companion’s damage stays separate. Without an observed or calculated rate, DPS shows a dash. You can still inspect a single hit, including its Chill magnitude, Freeze buildup and chance to inflict ailments. For example, Thunderous Impact needs the number of landings that trigger it each second. For a periodic effect, **Hits per second while active** describes the running effect. It cannot tell you how often the skill activates.

An automatic trigger gem can also use regular, equal events. Supply **Energy events per second** and **Base energy per event** before energy gain modifiers. Each event can trigger the group once. Excess energy is lost. For Invocations or mixed events, use the observed rate.

For a spell with echoes, **Average Hit** measures one impact and **Attacks / Casts per Sec** (`combined_aps`) counts casts. **Calcs** shows the echo area separately. Sustained damage assumes a stationary target remains in the area. A chance to echo supplies the expected count when no fixed echoes are granted. A fixed count takes precedence, and a skill with its own pulse rate keeps that rate.

A support can give a skill a cooldown. **Stored skill uses** counts the initial burst. Sustained casts wait for each recharge, rounded up to a server tick. **Calcs** uses the unrounded recharge interval to estimate life recovered when a skill goes on cooldown. Stored uses and repeating buffs do not multiply this recovery. Count skills currently on cooldown separately from different cooldown skills used in the last eight seconds.

When a skill creates a repeating effect, **Calcs** shows its cooldown and repeat intervals separately. Cooldown recovery affects intervals marked as modifiable in the game data. Combat Frenzy’s minimum time between charge grants stays fixed at the skill’s level.

**Average Hit** for an explosion or counterattack measures one trigger with that skill’s links. Weapon attacks require a martial weapon. A granted attack with its own damage range ignores weapon damage. Shield attacks use the shield’s local defences in whole steps. For Herald of Blood, enter the slain enemy’s accumulated Blood Loss in **Config**. For Herald of Chayula, enter the Decay consumed. Neither explosion uses the weapon’s base damage or supplies a repeat rate. Missing amounts leave those hits unresolved.

For Witchtoads, the estimated rate assumes each area is at its limit of activity and every spawn reaches a target. An observed rate overrides this estimate. The spawn limit counts simultaneous toads. Herald of Ash shows Ignite DPS per 100 points of overkill. Once the threshold is met, the full overkill amount counts. The elemental hit multiplier from supports does not scale this amount. The Ignite stays separate from primary DPS.

For Combustion, enter seconds since killing a foe ignited by the linked skill. Its temporary fire damage applies to attacks. Innervate uses the last Shock or Electrocute from the linked skill. Ice Bite uses its last Freeze, with a longer window against Unique enemies. An explicit timer takes precedence over the Ice Bite checkbox. The elemental hit multiplier only measures linked supports.

For a support that grants **Jolt**, enter the observed number of **Jolts on target** from 0 to 6. Each stack increases Lightning damage taken by 5%. Jolts can persist after Electrocution ends. The timer alone cannot establish the count. Leave it blank when unknown. The report flags the missing input and keeps the separate Electrocution duration modifier.

**Avatar of Fire** converts 75% of each non-Fire damage type, including Chaos, after skill conversion. Only Fire damage survives. When a modifier grants a percentage of all damage as extra damage of a random element, select **Observed extra damage element** to inspect one outcome. Fire, Cold and Lightning choices round-trip through the PoB XML `physMode` field. An empty selection or an imported average leaves this roll unknown. This choice does not select a random damage type for incoming hits.

For secondary hits, inspect the linked skill's attack speed and Chill slow magnitude on its own row. A slow modifier leaves the hit damage used to determine Chill magnitude unchanged. The reported multiplier does not establish that the target was Chilled.

Whispers of Doom permits one more curse and doubles the activation delay. Temporal Chains extends enemy ailments only while applied. It leaves reflected poisons on you unchanged. Slow magnitude is shown before enemy modifiers. When the base value is unavailable, the panel can show a multiplier alone.

**Armour break multiplier** applies to ordinary hits. The skill details show a separate critical multiplier when it differs. Armour break per hit combines flat amounts with percentages of the damage dealt after mitigation. Each weapon uses its own rolls. This potential amount does not change enemy armour for that same hit. Set armour already removed in **Config** when comparing later hits.

### Ailments and damage over time

Ignite, Bleeding and Poison use the hit after your damage modifiers and before enemy mitigation. A modifier to damage with hits changes this starting value once.

An independent damage rate uses its own damage type and modifiers. Spell or projectile bonuses apply only when the skill grants them. Penetration, attack speed and critical rolls do not multiply this rate. Select the ground or rune stage to inspect it separately. A range used only to inflict an ailment adds no direct hit. Check coverage for unresolved applications such as repeated Ignites.

With critical averaging enabled, each hit uses the magnitude modifiers for its own outcome. Critical-only increases add to ordinary increases. Sustained Poison ranks ordinary and critical damage rolls together, keeping the strongest applications up to the stack limit. Ignite uses this estimate when the enemy ailment threshold is known and includes accumulated Flammability. Both hands contribute to the target’s Flammability and compete for the same Ignite and Poison slots. Each hand contributes at its own hit rate, with separate weights for original and repeated hits. For an ordinary damage range it uses a uniform approximation centered on the expected roll, including Luck. It assumes the extra hits reach the same target. Otherwise Ignite uses the expected result of one hit. Poison also shows the number of damaging stacks, per-stack DPS and duration.

When a skill or weapon rolls only minimum or maximum damage, each endpoint has a 50% chance. A Lucky roll takes the maximum 75% of the time. PoBR applies armour and the Shock chance cap to each outcome before averaging. A local effect applies only to hits from that weapon.

Necrotic Poison from hits bypasses the ordinary stack limit. Gas clouds share a single Necrotic Poison slot. A cloud that spreads an existing poison requires the magnitude of the original application, so PoBR reports it as a complex mechanic.

For reflection, **Poisons on you** is an observed count. The per-application estimate uses your own mitigation, without assuming that every reflected poison is already active. **Poisons inflicted in the last 4 s** controls recent-application bonuses.

Bleeding on monsters lasts eight seconds by default and deals 30% of the physical hit per second before mitigation. The estimate uses one landed hit and its chance to inflict Bleeding. Check **Enemy moving** or **Bleed aggravated** to double it. The two conditions do not stack. An on-hit chance to aggravate an older bleed is separate from the chance to aggravate a new bleed on application.

Pin, Electrocution, Heavy Stun and Freeze share Immobilisation buildup. Shock chance, Chill magnitude and buildup use damage after enemy mitigation. The breakdown shows the damage contributing to Freeze and Chill separately, including the selected minion’s hit. A poison cloud that simulates a hit solely for Poison cannot trigger other on-hit effects.

The limits on simultaneous Chills and Shocks describe what you can inflict. Magnitude is shown per ailment. Set **Enemy shocked** and **Enemy electrocuted** separately. Leave the shock magnitude blank for the base 20% or enter the total observed percentage. The calculator does not assume the target is already at your limit.

Each damage type contributes once per ailment, even if several modifiers allow it. Excluding Lightning damage from Shock chance still lets eligible Physical damage count. A skill that cannot Shock blocks every source. Extra damage types that contribute to Bleeding or Poison increase its magnitude without granting a chance to inflict it.

**Withered stacks** increase damage taken over time, up to 10 stacks. Withering Disintegration also raises chaos hit damage taken and prevents your own damage over time. Your minions keep their own restrictions.

For Withering Presence and Malice, **Calcs** shows the peak overlap from each aura while the enemy remains in range. Enter the current enemy stacks separately. Other sources can contribute stacks, and a newly arrived enemy may have none.

**Decay** is a resource on the target. **Calcs** separates the selected skill’s Decay per hit or per second from Chaos damage over time. For a sustained consumer, enter **Decay per second from other sources** or select **Enemy always has Decay**. The extra damage applies for the fraction of consumption covered, capped at 100%. This estimate assumes one consumer on one target.

### Conditional effects and remnants

For Demon Form, leave **Demonflame stacks** blank for the ten-stack preview, or enter 0 when first transforming. The same stack limit applies to spell damage and life loss. **Net life per second** includes passive recovery and ongoing losses, excluding hits and one-time recovery. The cooldown begins when the form ends. For a linked skill that grants Guard to nearby allies, enable **Ally in your Presence** to see how much each ally receives. This leaves your own Guard unchanged.

Linked skills show their own effects per hit. For guaranteed Blind, Debilitate and the Ruby–Emerald jewel’s four-second Exposure, enter the time since your last hit or enable **Assume prior hits for guaranteed effects**. An explicit timer takes precedence. Stolen Sight needs a blinded enemy in your Presence. For active Onslaught, select **Onslaught** or enter the time since a guaranteed trigger. For a killing blow with a Boosted skill, enter the time since that specific kill even if you have switched skills. Concurrent sources grant one speed bonus. Daze amplifies stun buildup. Crush lowers physical damage reduction by 15 percentage points, even below zero.

For stacking buffs, **Calcs** shows the maximum and time to refill from empty. Select **Lost a Ghost Shroud recently** only if a hit consumed a shroud. For Virtuous Barrier, enter the current Strength, Dexterity and Intelligence Motes in **Config**, including zero. The limits depend on equipped skill gems. Random gains and losses are never assumed.

Select a persistent remnant skill to inspect its generation and pickup effects. Drop counts include extra remnants per eligible event. A duplicate pickup only repeats the reward. A delayed remnant pays out only after the configured time since pickup reaches the support delay. For the passive that grants regeneration on a recent pickup, enter seconds since collection. Its four-second window starts at pickup, even if the reward is delayed.

Enter the number of **Purple Flames** in one batch (up to 10). Their eight-second damage buff starts when the reward arrives. With a delayed reward, also enter the time since pickup. The Purple Flame timer takes precedence over the general remnant timer, so a later pickup of another colour cannot refresh this batch. The timer alone cannot establish the count. **Calcs** shows the delay, effective stacks and bonus per stack. **Compare damage buffs** previews 0, 1, 5 and 10 stacks at delivery and, when available, 10 stacks together with a fresh Freezing Mark activation. Selfless Remnants grants no personal damage bonus.

## Use the CLI

[Download a binary and its matching data](../README.md#download-the-cli), then follow the [CLI guide](cli.md) to import a code, calculate the same example, test a change or automate a session. The [developer guide](developer-guide.md#try-a-session) covers the request format and SDK.
