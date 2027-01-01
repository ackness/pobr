-- Run from the PoB2 checkout's src directory with its LuaJIT and Lua modules.
local json = require("dkjson")
local function reply(data)
    io.stdout:write("@bench@", json.encode(data), "\n")
    io.stdout:flush()
end
print = function() end
-- The upstream wrapper waits for Enter on a startup error.
io.read = function() error("headless startup failed") end
dofile("HeadlessWrapper.lua")
assert(build)
reply({ready = true})

-- A line deletion must not reroll another modifier. Keep all item text in this process.
local referenceItems
local function rolls(item)
    if not item then return end
    local counts = {}
    for _, list in ipairs({item.buffModLines, item.enchantModLines, item.runeModLines,
                            item.implicitModLines, item.explicitModLines}) do
        for _, mod in ipairs(list) do
            local key = mod.line
            if key:match("%(%-?%d+%.?%d*%-%-?%d+%.?%d*%)") then
                key = key .. "\0" .. json.encode(mod.range)
            end
            counts[key] = (counts[key] or 0) + 1
        end
    end
    return counts
end

local function audit(request)
    if request.reference then
        referenceItems = {}
        for id, item in pairs(build.itemsTab.items) do
            referenceItems[id] = rolls(item)
        end
    elseif request.owner then
        local before = referenceItems[request.owner]
        local after = rolls(build.itemsTab.items[request.owner])
        if not before or not after then return "item_missing" end
        local removed = 0
        for key, n in pairs(after) do
            if n > (before[key] or 0) then return "roll_changed" end
        end
        for key, n in pairs(before) do
            removed = removed + n - (after[key] or 0)
        end
        if removed > request.removed then return "extra_removal" end
        return "verified"
    end
end

local function evaluate(request)
    local xml = request.xml
    local env
    if xml then
        local previous = build.calcsTab.mainEnv
        wipeGlobalCache()
        loadBuildFromXML(xml, "benchmark")
        env = build.calcsTab.mainEnv
        assert(env and env ~= previous and not __mainObject__.promptMsg)
    else
        env = build.calcsTab.calcs.buildOutput(build, "MAIN")
    end
    local output = env.player.output
    local effect = env.player.mainSkill.activeEffect
    local gem = effect.srcInstance or {}
    local minion = output.Minion or {}
    -- Attack outputs can expose the selected minion's hit only on its weapon.
    local minionHit = minion.AverageHit
    -- PoB2 allocates an empty OffHand table even for a single attack pass.
    local off = minion.OffHand
    if minionHit == nil and minion.MainHand and (not off or next(off) == nil) then
        minionHit = minion.MainHand.AverageHit
    end
    local average = env.player.mainSkill.skillData.showAverage
    return {
        roll_check = audit(request),
        combined_unit = average and "average_damage" or "per_second",
        average_damage = average and output.CombinedDPS or nil,
        level = build.characterLevel, weapon = env.weaponSet, skill = effect.grantedEffect.id,
        stat_set = effect.statSet.index, part = gem.skillPart or 1,
        minion = env.minion and gem.skillMinion, attack = gem.skillMinionSkill or 1,
        hit_rate = output.HitSpeed,
        metrics = {
            area_of_effect = request.mechanics and output.AreaOfEffectMod and 100 * output.AreaOfEffectMod,
            skill_duration = request.mechanics and output.DurationMod and 100 * output.DurationMod,
            interval_seconds = request.mechanics and output.Cooldown,
            mana_cost = request.mechanics and output.ManaCost,
            strength = output.Str, dexterity = output.Dex, intelligence = output.Int,
            max_life = output.Life, max_mana = output.Mana, max_es = output.EnergyShield,
            spirit = output.Spirit, max_ward = output.Ward, armour = output.Armour,
            evasion = output.Evasion, block_chance = output.BlockChance,
            fire_res = output.FireResist, cold_res = output.ColdResist,
            lightning_res = output.LightningResist, chaos_res = output.ChaosResist,
            movement_speed = output.MovementSpeedMod and 100 * output.MovementSpeedMod,
            combined_dps = not average and output.CombinedDPS or nil, hit_dps = output.TotalDPS,
            main_hand_avg_hit = output.MainHand and output.MainHand.AverageHit or output.AverageHit,
            combined_aps = output.Speed,
            minion_dps = minion.TotalDPS, minion_max_life = minion.Life,
            minion_avg_hit = minionHit, minion_aps = minion.Speed,
        }
    }
end

for line in io.lines() do
    local ok, result = pcall(function() return evaluate(assert(json.decode(line))) end)
    reply(ok and result or {failed = true})
end
