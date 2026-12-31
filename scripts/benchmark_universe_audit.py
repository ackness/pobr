"""Pack stratification, archetype rig probing, 5-domain auditing, and invariants for PoBR."""

from collections import Counter, defaultdict
import json
import math
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
PLAYER_MOD_DOMAINS = {1: "item", 2: "flask", 11: "jewel", 39: "charm"}
DEFENCE_KEYS = ("armour", "evasion", "energy_shield", "physical_damage_reduction", "block", "ward")
# Exclude weapon-set swap, flask disable, effective-mode toggle, and pinned CC flags that force 100% hit chance.
EXCLUDED_CONDS = frozenset({
    "weapon_set_two", "no_life_flask_uses", "effective_mode", "enemy_pinned", "enemy_pinned_by_you",
})
EXCLUDED_VARS = frozenset({
    "current_mana", "missing_mana_pct", "fire_adaptations", "cold_adaptations", "lightning_adaptations",
})
ARMOUR_SOCKET_CATS = frozenset({"armour", "body_armour", "boots", "gloves", "helmet"})
SHIELD_SOCKET_CATS = frozenset({"shield", "buckler", "buckler_or_targe", "non-parrying_shields"})
AUX_FIELDS = ("skill_use", "flasks", "self_effects", "buff_stats", "derived_conditions")
THROUGHPUT_METRICS = ["max_life", "max_mana", "max_es", "armour", "evasion", "combined_dps", "hit_dps"]
EXPECTED_INVARIANTS = (
    "sign_and_linearity",
    "batch_eval_parity",
    "jewel_limits_enforced",
    "gem_families_enforced",
    "lineage_duplicate_diagnosed",
    "passive_metadata_integrity",
    "no_nonfinite_metrics",
)


def passive_kind(node):
    if node.get("is_keystone"):
        return "keystone"
    if node.get("ascendancy"):
        return "ascendancy"
    if node.get("is_blighted"):
        return "blighted"
    if node.get("is_quest_reward"):
        return "quest"
    if node.get("is_notable"):
        return "notable"
    if node.get("is_attribute"):
        return "attribute"
    return "small"


def support_kind(entry, gem_ids):
    if entry.get("is_lineage"):
        return "lineage"
    if entry["effect_id"] in gem_ids or not entry.get("uncraftable_gem"):
        return "regular"
    return "non_gem"


def stratify_passives(pack):
    """Separate character-tree passives (pos != None) from Atlas/hidden nodes."""
    char_with_stats, char_empty, non_char_total, non_char_with_stats = [], 0, 0, 0
    for node in pack.get("passives", []):
        if node.get("pos") is None:
            non_char_total += 1
            non_char_with_stats += bool(node.get("stats"))
            continue
        if node.get("stats"):
            char_with_stats.append(node)
        else:
            char_empty += 1
    return dict(
        char_with_stats=char_with_stats,
        char_empty=char_empty,
        char_total=len(char_with_stats) + char_empty,
        non_char_total=non_char_total,
        non_char_with_stats=non_char_with_stats,
    )


def stratify_mods(pack):
    player, non_player, by_domain = [], 0, Counter()
    for mod in pack.get("mods", []):
        domain = mod.get("domain")
        if domain in PLAYER_MOD_DOMAINS:
            player.append(mod)
            by_domain[PLAYER_MOD_DOMAINS[domain]] += 1
        else:
            non_player += 1
    return dict(player=player, by_domain=dict(sorted(by_domain.items())), non_player=non_player)


def stratify_skills(pack):
    gem_ids = set(pack.get("gem_effects", {}).values())
    granted_ids = set(pack.get("item_granted_skills", {}).keys())
    passive_ids = {v[0] for v in pack.get("passive_skills", {}).values() if v}
    active_gem, active_granted, active_passive, active_other = [], [], [], []
    sup_by_kind = dict(regular=[], lineage=[], non_gem=[])
    for entry in pack.get("skill_sets", []):
        if not entry.get("is_primary"):
            continue
        eid = entry["effect_id"]
        if entry.get("is_support"):
            sup_by_kind[support_kind(entry, gem_ids)].append(entry)
            continue
        if eid in gem_ids:
            active_gem.append(entry)
        elif eid in granted_ids:
            active_granted.append(entry)
        elif eid in passive_ids:
            active_passive.append(entry)
        else:
            active_other.append(entry)
    return dict(
        gem_ids=gem_ids,
        active_player=[*active_gem, *active_granted, *active_passive],
        active_kinds=dict(gem=len(active_gem), item_granted=len(active_granted), passive_granted=len(active_passive)),
        active_non_player=len(active_other),
        supports=[*sup_by_kind["regular"], *sup_by_kind["lineage"], *sup_by_kind["non_gem"]],
        support_kinds={k: len(v) for k, v in sup_by_kind.items()},
    )


def player_reachable_stats(pack, char_passives, player_mods):
    reachable = {slot["stat_id"] for mod in player_mods for slot in mod.get("stats", [])}
    reachable.update(stat_id for node in char_passives for stat_id, _ in node.get("stats", []))
    reachable.update(
        stat_id
        for rows in pack.get("socket_grants", {}).values()
        for row in rows
        for stat_id, _, _ in row.get("stats", []) + row.get("bonded", [])
    )
    return reachable


def structural_inventory(pack, passives_info, mods_info, skills_info, reachable):
    char_passives = [p for p in pack.get("passives", []) if p.get("pos") is not None]
    socket_rows = sum(len(rows) for rows in pack.get("socket_grants", {}).values())
    gem_families = {f for s in pack.get("skill_sets", []) for f in s.get("gem_families", [])}
    return dict(
        stats_total=len(pack.get("stats", [])),
        player_reachable_stats=len(reachable),
        passives_character_tree=passives_info["char_total"],
        passives_character_stat_bearing=len(passives_info["char_with_stats"]),
        passives_character_empty=passives_info["char_empty"],
        passives_non_character_tree=passives_info["non_char_total"],
        mods_player=len(mods_info["player"]),
        mods_player_by_domain=mods_info["by_domain"],
        mods_non_player=mods_info["non_player"],
        active_skills_player=len(skills_info["active_player"]),
        active_skills_by_source=skills_info["active_kinds"],
        active_skills_non_player=skills_info["active_non_player"],
        supports_player=len(skills_info["supports"]),
        supports_by_kind=skills_info["support_kinds"],
        socket_grant_items=len(pack.get("socket_grants", {})),
        socket_grant_rows=socket_rows,
        base_items_total=len(pack.get("base_items", [])),
        base_items_visible=sum(not b.get("hidden") for b in pack.get("base_items", [])),
        buff_templates=len(pack.get("buff_templates", {})),
        legacies=len(pack.get("legacies", {})),
        affinities=len(pack.get("affinities", {})),
        specific_gems=len(pack.get("specific_gems", {})),
        jewel_limits=len(pack.get("jewel_limits", {})),
        gem_families=len(gem_families),
        lineage_supports=skills_info["support_kinds"]["lineage"],
        unlock_constraint_passives=sum(bool(p.get("unlock_constraint")) for p in char_passives),
        multiple_choice_passives=sum(p.get("multiple_choice_parent") is not None for p in char_passives),
        alternate_quality_sets=sum(bool(s.get("alternate_quality_stats")) for s in pack.get("skill_sets", [])),
        item_granted_skills=len(pack.get("item_granted_skills", {})),
        item_classes_with_max_sockets=sum(
            c.get("max_sockets", 0) > 0 for c in pack.get("item_classes", {}).values()
        ),
    )


def parse_scenario_enums(src_path=None):
    path = src_path or (ROOT / "crates/core/src/rules/scenario.rs")
    if not path.is_file():
        raise ValueError(f"Missing scenario enum source: {path}")
    src = path.read_text(encoding="utf-8")

    def snake(name):
        s = re.sub(r"([A-Z]+)([A-Z][a-z])", r"\1_\2", name)
        return re.sub(r"([a-z0-9])([A-Z])", r"\1_\2", s).lower()

    def variants(enum_name):
        match = re.search(rf"pub enum {enum_name}\s*\{{(.*?)\n\}}", src, re.S)
        if not match:
            raise ValueError(f"Could not parse enum {enum_name} from {path}")
        out, skip = [], False
        for raw in match.group(1).splitlines():
            line = raw.strip()
            if not line or line.startswith("//"):
                continue
            if "#[serde(skip)]" in line:
                skip = True
                continue
            if line.startswith("#["):
                continue
            if "(" in line:
                skip = False
                continue
            hit = re.match(r"^([A-Za-z0-9_]+)\s*,", line)
            if hit:
                if not skip:
                    out.append(snake(hit.group(1)))
                skip = False
        if not out:
            raise ValueError(f"Parsed zero variants for {enum_name} from {path}")
        return out

    return variants("ConditionKey"), variants("ScenarioVar")


def select_clean_bases(pack):
    """Select real non-HiddenItem bases, preferring implicit-free bases where available."""
    ic_map = {int(k): v["id"] for k, v in pack["item_classes"].items()}
    real = [b for b in pack["base_items"] if not b.get("hidden") and ic_map.get(b["item_class"]) != "HiddenItem"]
    no_imp = [b for b in real if not b.get("implicit_mods")]

    def pick(pred, label):
        hit = next((b["id"] for b in no_imp if pred(b)), None)
        if hit is not None:
            return hit
        hit = next((b["id"] for b in real if pred(b)), None)
        if hit is not None:
            return hit
        raise ValueError(f"Missing required real base item '{label}' in game pack")

    return dict(
        body_armour=pick(lambda b: "/BodyArmours/" in b["id"] and b.get("armour", {}).get("armour", 0) > 0, "body_armour"),
        helmet_ev=pick(lambda b: "/Helmets/" in b["id"] and b.get("armour", {}).get("evasion", 0) > 0, "helmet_ev"),
        boots_es=pick(lambda b: "/Boots/" in b["id"] and b.get("armour", {}).get("energy_shield", 0) > 0, "boots_es"),
        shield=pick(lambda b: "/Shields/" in b["id"] and b.get("armour", {}).get("block", 0) > 0, "shield"),
        bow=pick(lambda b: ic_map.get(b["item_class"]) == "Bow" and b.get("weapon") is not None, "bow"),
        crossbow=pick(lambda b: ic_map.get(b["item_class"]) == "Crossbow" and b.get("weapon") is not None, "crossbow"),
        quiver=pick(lambda b: ic_map.get(b["item_class"]) == "Quiver", "quiver"),
        mace=pick(lambda b: ic_map.get(b["item_class"]) == "One Hand Mace" and b.get("weapon") is not None, "mace"),
        wand=pick(lambda b: ic_map.get(b["item_class"]) == "Wand", "wand"),
        warstaff=pick(lambda b: ic_map.get(b["item_class"]) == "Warstaff" and b.get("weapon") is not None, "warstaff"),
        staff=pick(lambda b: ic_map.get(b["item_class"]) == "Staff", "staff"),
        spear=pick(lambda b: ic_map.get(b["item_class"]) == "Spear" and b.get("weapon") is not None, "spear"),
        life_flask=pick(lambda b: "/Flasks/" in b["id"] and "Life" in b["id"], "life_flask"),
        mana_flask=pick(lambda b: "/Flasks/" in b["id"] and "Mana" in b["id"], "mana_flask"),
        charm=pick(lambda b: ic_map.get(b["item_class"]) == "UtilityFlask" and "Charm" in b["id"], "charm"),
    )


def seed_packets():
    def pkt(iid, pairs):
        return dict(
            instance_id=iid,
            domain=dict(kind="item", slot="jewellery", is_local_section=False),
            slots=[dict(stat_id=s, value=float(v), is_local=False) for s, v in pairs],
        )

    return [
        pkt("seed:def", [
            ("base_spirit", 100), ("base_maximum_energy_shield", 200),
            ("base_evasion_rating", 500), ("base_physical_damage_reduction_rating", 500),
            ("base_life_regeneration_rate_per_minute", 600), ("base_mana_regeneration_rate_per_minute", 600),
            ("base_chance_to_poison_on_hit_%", 50), ("bleed_on_hit_with_attacks_%", 50),
            ("base_chance_to_ignite_%", 50), ("base_chance_to_shock_%", 50),
            ("base_life_leech_from_physical_attack_damage_permyriad", 500),
        ]),
        pkt("seed:spell_dmg", [
            ("spell_minimum_added_fire_damage", 50), ("spell_maximum_added_fire_damage", 100),
            ("spell_minimum_added_cold_damage", 50), ("spell_maximum_added_cold_damage", 100),
            ("spell_minimum_added_lightning_damage", 50), ("spell_maximum_added_lightning_damage", 100),
            ("non_skill_base_all_damage_%_to_gain_as_chaos", 20),
            ("non_skill_base_all_damage_%_to_gain_as_physical", 20),
        ]),
        pkt("seed:atk_dmg", [
            ("attack_minimum_added_physical_damage", 50), ("attack_maximum_added_physical_damage", 100),
            ("attack_minimum_added_fire_damage", 50), ("attack_maximum_added_fire_damage", 100),
            ("attack_minimum_added_cold_damage", 50), ("attack_maximum_added_cold_damage", 100),
            ("attack_minimum_added_lightning_damage", 50), ("attack_maximum_added_lightning_damage", 100),
            ("attack_minimum_added_chaos_damage", 50), ("attack_maximum_added_chaos_damage", 100),
        ]),
    ]


def build_rig(bases, packets, skill, weapon_id, offhand_id, conds, vars_dict, minion=None):
    equipped = [["weapon_main", weapon_id]]
    if offhand_id:
        equipped.append(["weapon_off", offhand_id])
    equipped.extend([
        ["armour", bases["body_armour"]],
        ["armour", bases["helmet_ev"]],
        ["armour", bases["boots_es"]],
        ["flask", bases["life_flask"]],
        ["flask", bases["mana_flask"]],
        ["charm", bases["charm"]],
    ])
    return dict(
        level=90,
        class_name="Witch",
        skill_level=list(skill),
        equipped_bases=equipped,
        active_minion=minion,
        scenario=dict(
            enemy_level=80,
            enemy_armour=1000.0,
            enemy_evasion=50000.0,
            enemy_accuracy=500.0,
            enemy_resists=[0.0, 25.0, 25.0, 25.0, 25.0],
            enemy_hit_damage=[500.0, 500.0, 500.0, 500.0, 500.0],
            enemy_ailment_threshold=50000.0,
            enemy_distance=20.0,
            incoming_chaos_hit=500.0,
            apply_crit_average=True,
            conditions=conds,
            vars=vars_dict,
        ),
        packets=packets,
    )


def open_rigs(stack, cli, pack, bases, level_by_eid, public_metrics):
    packets = seed_packets()
    all_conds, all_vars = parse_scenario_enums()
    probe = build_rig(bases, packets, ("CometPlayer", 20), bases["wand"], bases["shield"], [], {})
    sid0 = cli("open_session", build=probe)["session_id"]
    try:
        ev0 = cli("eval", session_id=sid0, metrics=["combined_dps"])
        if not ev0["complete"]:
            raise ValueError(f"Seed rig failed to evaluate cleanly: {ev0['coverage_gate']}")
        c_res = cli("eval_batch", session_id=sid0, metrics=["max_life"],
                    patches=[[{"op": "set_condition", "condition": c, "active": True}] for c in all_conds])
        clean_conds = [c for c, ok in zip(all_conds, c_res["complete"]) if ok and c not in EXCLUDED_CONDS]
        v_res = cli("eval_batch", session_id=sid0, metrics=["max_life"],
                    patches=[[{"op": "set_scenario_var", "var": v, "value": 1.0 if "seconds_since" in v else 5.0}]
                             for v in all_vars])
        clean_vars = {v: (1.0 if "seconds_since" in v else 5.0)
                      for v, ok in zip(all_vars, v_res["complete"]) if ok and v not in EXCLUDED_VARS}
    finally:
        cli("close_session", session_id=sid0)

    def best_lv(eid):
        lvs = level_by_eid.get(eid)
        return (20 if 20 in lvs else max(lvs)) if lvs else 1

    minion_var = next(
        mv["id"] for mv in pack["monster_varieties"]
        if "SkeletalWarrior" in mv["id"] or "PlayerSummonedZombie" in mv["id"]
    )
    minion_skill = None
    for s in pack["skill_sets"]:
        if s["is_primary"] and not s["is_support"] and "CreatesMinion" in s.get("skill_types", []):
            eid = s["effect_id"]
            if not level_by_eid.get(eid):
                continue
            cand = build_rig(bases, packets, (eid, best_lv(eid)), bases["wand"], bases["shield"],
                             [], {}, [minion_var, 20, 1])
            stmp = cli("open_session", build=cand)["session_id"]
            try:
                ev = cli("eval", session_id=stmp, metrics=["minion_dps"])
            finally:
                cli("close_session", session_id=stmp)
            if ev["complete"] and ev["metrics"].get("minion_dps", 0) > 0:
                minion_skill = eid
                break

    specs = {
        "spell": build_rig(bases, packets, ("CometPlayer", best_lv("CometPlayer")),
                           bases["wand"], bases["shield"], clean_conds, clean_vars),
        "proj_dur": build_rig(bases, packets, ("SparkPlayer", best_lv("SparkPlayer")),
                              bases["wand"], bases["shield"], clean_conds, clean_vars),
        "cd": build_rig(bases, packets, ("FrostBombPlayer", best_lv("FrostBombPlayer")),
                        bases["wand"], bases["shield"], clean_conds, clean_vars),
        "bow": build_rig(bases, packets, ("MeleeBowPlayer", best_lv("MeleeBowPlayer")),
                         bases["bow"], bases["quiver"], clean_conds, clean_vars),
        "melee": build_rig(bases, packets, ("SunderPlayer", best_lv("SunderPlayer")),
                           bases["mace"], bases["shield"], clean_conds, clean_vars),
    }
    if minion_skill:
        specs["minion"] = build_rig(bases, packets, (minion_skill, best_lv(minion_skill)),
                                    bases["wand"], bases["shield"], clean_conds, clean_vars,
                                    [minion_var, 20, 1])

    sessions = {}
    for name, build in specs.items():
        sid = cli("open_session", build=build)["session_id"]
        stack.callback(cli, "close_session", session_id=sid)
        ev = cli("eval", session_id=sid, metrics=public_metrics)
        if not ev["complete"]:
            raise ValueError(f"Archetype rig {name} incomplete: {ev['coverage_gate']}")
        base = cli("eval_batch", session_id=sid, metrics=public_metrics, patches=[[]])
        # Cache unconditioned baseline once per rig so negated-condition items can be re-probed cleanly.
        uncond_build = dict(build, scenario=dict(build["scenario"], conditions=[], vars={}))
        usid = cli("open_session", build=uncond_build)["session_id"]
        try:
            uev = cli("eval", session_id=usid, metrics=public_metrics)
        finally:
            cli("close_session", session_id=usid)
        sessions[name] = dict(
            sid=sid,
            build=build,
            base_vals=base["values"],
            base_unavail=set(base.get("unavailable_indices", [])),
            base_aux={k: ev.get(k) for k in AUX_FIELDS},
            base_modeled_slots=ev["coverage_gate"].get("modeled_slots", 0),
            base_no_combat_slots=ev["coverage_gate"].get("no_combat_slots", 0),
            base_rel_conds=set(ev.get("relevant_conditions", [])),
            base_rel_vars=set(ev.get("relevant_vars", [])),
            uncond_metrics=uev.get("metrics", {}),
            uncond_unavail=set(uev.get("unavailable_metrics", {})),
            uncond_aux={k: uev.get(k) for k in AUX_FIELDS},
        )
    return sessions, set(clean_conds), set(clean_vars)


def batch_probe(cli, rig, patches, public_metrics, nonfinite_counter):
    """Evaluate patches in CoW batches, returning (changed, complete, unsup, excl, inact) tuples."""
    out = []
    width = len(public_metrics)
    base_vals, base_unavail = rig["base_vals"], rig["base_unavail"]
    for start in range(0, len(patches), 250):
        chunk = patches[start : start + 250]
        res = cli("eval_batch", session_id=rig["sid"], metrics=public_metrics, patches=chunk)
        vals = res["values"]
        uset = set(res.get("unavailable_indices", []))
        for i in range(len(chunk)):
            changed = False
            for j in range(width):
                idx = i * width + j
                v = vals[idx]
                if idx not in uset and not math.isfinite(v):
                    nonfinite_counter[0] += 1
                if (idx in uset) != (j in base_unavail):
                    changed = True
                elif idx not in uset and not math.isclose(base_vals[j], v, abs_tol=1e-7, rel_tol=1e-7):
                    changed = True
            out.append((
                changed,
                res["complete"][i],
                res["unsupported_counts"][i],
                res["excluded_counts"][i],
                res["inactive_counts"][i],
            ))
    return out


def metrics_changed(base_metrics, base_unavail, ev, public_metrics):
    unavail = set(ev.get("unavailable_metrics", {}))
    metrics = ev.get("metrics", {})
    for m in public_metrics:
        if (m in unavail) != (m in base_unavail):
            return True
        if m not in unavail and not math.isclose(base_metrics.get(m, 0.0), metrics.get(m, 0.0),
                                                 abs_tol=1e-7, rel_tol=1e-7):
            return True
    return False


def classify_zero_effect(cli, base_rig, build_mutated, public_metrics, *, allow_inapplicable=False):
    """Distinguish unsupported, NoCombatEffect, auxiliary change, conditional/negated gating, and unobserved."""
    sid = cli("open_session", build=build_mutated)["session_id"]
    try:
        ev = cli("eval", session_id=sid, metrics=["max_life"])
    finally:
        cli("close_session", session_id=sid)
    gate = ev["coverage_gate"]
    unsup = gate.get("unsupported", [])
    if unsup:
        if allow_inapplicable and all(u["reason"] == "inapplicable_support" for u in unsup):
            return "host_incompatible_only"
        return "unsupported"
    if gate.get("excluded"):
        return "excluded"
    new_modeled = gate.get("modeled_slots", 0) - base_rig["base_modeled_slots"]
    new_no_combat = gate.get("no_combat_slots", 0) - base_rig["base_no_combat_slots"]
    if new_no_combat > 0 and new_modeled <= 0:
        return "no_combat_effect"
    if any(ev.get(k) != base_rig["base_aux"][k] for k in AUX_FIELDS):
        return "modeled_aux"
    new_conds = set(ev.get("relevant_conditions", [])) - base_rig["base_rel_conds"]
    new_vars = set(ev.get("relevant_vars", [])) - base_rig["base_rel_vars"]
    if new_conds or new_vars:
        # Re-probe against an unconditioned scenario so negated conditions (Cond(c, true)) can fire.
        uncond = dict(build_mutated, scenario=dict(build_mutated["scenario"], conditions=[], vars={}))
        usid = cli("open_session", build=uncond)["session_id"]
        try:
            uev = cli("eval", session_id=usid, metrics=public_metrics)
        finally:
            cli("close_session", session_id=usid)
        ugate = uev["coverage_gate"]
        if not ugate.get("unsupported") and not ugate.get("excluded"):
            if metrics_changed(base_rig["uncond_metrics"], base_rig["uncond_unavail"], uev, public_metrics):
                return "modeled_observable"
            if any(uev.get(k) != base_rig["uncond_aux"][k] for k in AUX_FIELDS):
                return "modeled_aux"
        return "conditional_untriggered"
    if gate.get("inactive"):
        return "inactive_recipient"
    if new_modeled <= 0:
        return "no_combat_effect"
    return "unobserved_on_rigs"


def pick_active_rig(results, idx, preferred_order):
    for name in preferred_order:
        if results[name][idx][4] == 0:
            return name
    return preferred_order[0]


def audit_passives(cli, rigs, char_passives, public_metrics, nonfinite):
    rig_names = list(rigs.keys())
    patches = [[{"op": "allocate_passive", "graph_id": p["graph_id"]}] for p in char_passives]
    results = {name: batch_probe(cli, rig, patches, public_metrics, nonfinite) for name, rig in rigs.items()}
    counts, by_kind = Counter(), defaultdict(Counter)
    zero_candidates, unsup_keystones = [], []
    pref = [r for r in ("cd", "spell", "melee", "bow", "proj_dur", "minion") if r in rigs]
    for i, node in enumerate(char_passives):
        kind = passive_kind(node)
        if any(results[r][i][2] > 0 for r in rig_names):
            state = "unsupported"
            if kind == "keystone":
                unsup_keystones.append(node["name"])
        elif any(results[r][i][3] > 0 for r in rig_names):
            state = "excluded"
        elif any(results[r][i][0] for r in rig_names):
            state = "modeled_observable"
        elif all(results[r][i][4] > 0 for r in rig_names):
            state = "inactive_recipient"
        else:
            zero_candidates.append((kind, node, pick_active_rig(results, i, pref)))
            continue
        counts[state] += 1
        by_kind[kind][state] += 1

    unobserved_samples = []
    for kind, node, rig_name in zero_candidates:
        rig = rigs[rig_name]
        mutated = dict(rig["build"], allocated_passives=[node["graph_id"]])
        state = classify_zero_effect(cli, rig, mutated, public_metrics)
        counts[state] += 1
        by_kind[kind][state] += 1
        if state == "unobserved_on_rigs" and len(unobserved_samples) < 25:
            unobserved_samples.append(dict(kind=kind, id=node["id"], stats=[s[0] for s in node["stats"]]))

    total = len(char_passives)
    complete = total - counts["unsupported"] - counts["excluded"]
    return dict(
        total=total,
        complete=complete,
        counts=dict(sorted(counts.items())),
        by_kind={k: dict(sorted(v.items())) for k, v in sorted(by_kind.items())},
        unsupported_keystones=sorted(unsup_keystones),
        unobserved_samples=unobserved_samples,
    )


def mod_packet(mod, local_map):
    slots = []
    for entry in mod.get("stats", []):
        lo, hi = entry["min"], entry["max"]
        val = (lo + hi) / 2.0
        if val == 0.0 and hi != 0:
            val = float(hi)
        sid = entry["stat_id"]
        slots.append(dict(stat_id=sid, value=val, is_local=local_map.get(sid, False)))
    domain = mod["domain"]
    if domain == 2:
        slot = "flask"
    elif domain == 39:
        slot = "charm"
    elif domain == 11:
        slot = "jewel"
    elif any(s["is_local"] and any(k in s["stat_id"] for k in DEFENCE_KEYS) for s in slots):
        slot = "armour"
    elif any(s["is_local"] for s in slots):
        slot = "weapon_main"
    else:
        slot = "jewellery"
    return dict(
        instance_id=f"u_mod:{mod['id']}",
        domain=dict(kind="item", slot=slot, is_local_section=False),
        slots=slots,
    )


def audit_mods(cli, rigs, player_mods, local_map, public_metrics, nonfinite):
    rig_names = list(rigs.keys())
    packets = [mod_packet(m, local_map) for m in player_mods]
    patches = [[{"op": "add_packet", "packet": pkt}] for pkt in packets]
    results = {name: batch_probe(cli, rigs[name], patches, public_metrics, nonfinite) for name in rig_names}
    counts, by_domain = Counter(), defaultdict(Counter)
    zero_candidates = []
    for i, mod in enumerate(player_mods):
        dom_name = PLAYER_MOD_DOMAINS[mod["domain"]]
        if any(results[r][i][2] > 0 for r in rig_names):
            state = "unsupported"
        elif any(results[r][i][3] > 0 for r in rig_names):
            state = "excluded"
        elif any(results[r][i][0] for r in rig_names):
            state = "modeled_observable"
        elif all(results[r][i][4] > 0 for r in rig_names):
            state = "inactive_recipient"
        else:
            pref = (["melee", "bow", "spell", "cd", "proj_dur", "minion"]
                    if packets[i]["domain"]["slot"] == "weapon_main"
                    else ["spell", "cd", "melee", "bow", "proj_dur", "minion"])
            pref = [r for r in pref if r in rigs]
            zero_candidates.append((dom_name, mod, packets[i], pick_active_rig(results, i, pref)))
            continue
        counts[state] += 1
        by_domain[dom_name][state] += 1

    unobserved_samples = []
    for dom_name, mod, pkt, rig_name in zero_candidates:
        rig = rigs[rig_name]
        mutated = dict(rig["build"], packets=[*rig["build"]["packets"], pkt])
        state = classify_zero_effect(cli, rig, mutated, public_metrics)
        counts[state] += 1
        by_domain[dom_name][state] += 1
        if state == "unobserved_on_rigs" and len(unobserved_samples) < 25:
            unobserved_samples.append(dict(domain=dom_name, mod_id=mod["id"], stats=[s["stat_id"] for s in pkt["slots"]]))

    total = len(player_mods)
    complete = total - counts["unsupported"] - counts["excluded"]
    return dict(
        total=total,
        complete=complete,
        counts=dict(sorted(counts.items())),
        by_domain={k: dict(sorted(v.items())) for k, v in sorted(by_domain.items())},
        unobserved_samples=unobserved_samples,
    )


def skill_equipment(entry, bases, pack, base_by_id, ic_map):
    """Pick legal weapon/offhand and any granting base item or passive for an active skill."""
    eid = entry["effect_id"]
    st = set(entry.get("skill_types", []))
    if "Bow" in st:
        equipped = [["weapon_main", bases["bow"]], ["weapon_off", bases["quiver"]]]
    elif "CrossbowSkill" in st or "CrossbowAmmoSkill" in st:
        equipped = [["weapon_main", bases["crossbow"]]]
    elif "Spear" in st:
        equipped = [["weapon_main", bases["spear"]], ["weapon_off", bases["shield"]]]
    elif "Quarterstaff" in eid:
        equipped = [["weapon_main", bases["warstaff"]]]
    elif "Attack" in st or "Melee" in st or "ShieldSkill" in st:
        equipped = [["weapon_main", bases["mace"]], ["weapon_off", bases["shield"]]]
    else:
        equipped = [["weapon_main", bases["wand"]], ["weapon_off", bases["shield"]]]

    grant = pack.get("item_granted_skills", {}).get(eid)
    if grant:
        bid = next((b for b in grant.get("base_items", []) if b in base_by_id), None)
        if bid:
            cls = ic_map.get(base_by_id[bid]["item_class"], "")
            if cls in ("Amulet", "Ring", "Belt", "IncursionArm", "IncursionLeg"):
                equipped.append(["jewellery", bid])
            elif (cls in ("Staff", "Warstaff", "Crossbow", "Two Hand Mace", "Two Hand Sword",
                          "Two Hand Axe", "Talisman", "TrapTool")
                  or "/TwoHandWeapons/" in bid or "/TwoHandWeapon/" in bid):
                equipped = [["weapon_main", bid]]
            elif cls == "Bow":
                equipped = [["weapon_main", bid], ["weapon_off", bases["quiver"]]]
            elif cls in ("Focus", "TowerShield", "CrestShield", "Buckler"):
                equipped = [["weapon_main", bases["wand"]], ["weapon_off", bid]]
            else:
                equipped = [["weapon_main", bid], ["weapon_off", bases["shield"]]]
    return equipped


def audit_active_skills(cli, pack, active_skills, bases, level_by_eid, nonfinite):
    ic_map = {int(k): v["id"] for k, v in pack["item_classes"].items()}
    base_by_id = {b["id"]: b for b in pack["base_items"]}
    passive_owners = {}
    for gid_str, pair in pack.get("passive_skills", {}).items():
        if pair:
            passive_owners.setdefault(pair[0], int(gid_str))

    counts, reasons = Counter(), Counter()
    for entry in active_skills:
        eid = entry["effect_id"]
        lvs = level_by_eid.get(eid)
        if not lvs:
            counts["no_level_data"] += 1
            continue
        lv = 20 if 20 in lvs else max(lvs)
        equipped = skill_equipment(entry, bases, pack, base_by_id, ic_map)
        build = dict(
            level=90,
            class_name="Witch",
            skill_level=[eid, lv],
            equipped_bases=equipped,
            scenario=dict(enemy_level=80),
        )
        if eid in passive_owners:
            build["allocated_passives"] = [passive_owners[eid]]
        sid = cli("open_session", build=build)["session_id"]
        try:
            ev = cli("eval", session_id=sid, metrics=["combined_dps", "hit_dps", "minion_dps"])
        finally:
            cli("close_session", session_id=sid)
        for v in ev.get("metrics", {}).values():
            if isinstance(v, (int, float)) and not math.isfinite(v):
                nonfinite[0] += 1
        gate = ev["coverage_gate"]
        if gate.get("unsupported"):
            counts["unsupported"] += 1
            for u in gate["unsupported"]:
                reasons[u["reason"].split(":")[0]] += 1
        elif gate.get("excluded"):
            counts["excluded"] += 1
        else:
            counts["complete"] += 1
            if (ev["metrics"].get("combined_dps", 0) > 0
                    or ev["metrics"].get("minion_dps", 0) > 0
                    or ev.get("buff_stats")
                    or ev.get("skill_use")):
                counts["complete_with_output"] += 1
    return dict(
        total=len(active_skills),
        complete=counts["complete"],
        complete_with_output=counts["complete_with_output"],
        unsupported=counts["unsupported"],
        excluded=counts["excluded"],
        no_level_data=counts["no_level_data"],
        top_unsupported_reasons=dict(reasons.most_common(12)),
    )


def audit_supports(cli, rigs, supports, gem_ids, public_metrics, nonfinite):
    rig_names = list(rigs.keys())
    patches = [[{"op": "link_support", "id": s["effect_id"]}] for s in supports]
    results = {name: batch_probe(cli, rig, patches, public_metrics, nonfinite) for name, rig in rigs.items()}
    counts, by_kind = Counter(), defaultdict(Counter)
    zero_candidates = []
    for i, entry in enumerate(supports):
        kind = support_kind(entry, gem_ids)
        compat_rigs = [r for r in rig_names if results[r][i][1]]
        if compat_rigs:
            if any(results[r][i][0] for r in compat_rigs):
                state = "modeled_observable"
            elif all(results[r][i][4] > 0 for r in compat_rigs):
                state = "inactive_recipient"
            else:
                zero_candidates.append((kind, entry, [pick_active_rig(results, i, compat_rigs)]))
                continue
        else:
            zero_candidates.append((kind, entry, rig_names))
            continue
        counts[state] += 1
        by_kind[kind][state] += 1

    unobserved_samples = []
    for kind, entry, probe_list in zero_candidates:
        eid = entry["effect_id"]
        state = "host_incompatible_only"
        for rig_name in probe_list:
            rig = rigs[rig_name]
            mutated = dict(rig["build"], linked_supports=[eid])
            cand_state = classify_zero_effect(cli, rig, mutated, public_metrics, allow_inapplicable=True)
            if cand_state == "host_incompatible_only":
                continue
            state = cand_state
            break
        counts[state] += 1
        by_kind[kind][state] += 1
        if state == "unobserved_on_rigs" and len(unobserved_samples) < 25:
            unobserved_samples.append(dict(kind=kind, effect_id=eid))

    total = len(supports)
    complete = total - counts["unsupported"] - counts["excluded"] - counts["host_incompatible_only"]
    return dict(
        total=total,
        complete_on_archetype=complete,
        counts=dict(sorted(counts.items())),
        by_kind={k: dict(sorted(v.items())) for k, v in sorted(by_kind.items())},
        unobserved_samples=unobserved_samples,
    )


def audit_socket_grants(cli, rigs, pack, local_map, public_metrics, nonfinite):
    rig_names = list(rigs.keys())
    rows = []
    for item_name, entries in sorted(pack.get("socket_grants", {}).items()):
        for idx, row in enumerate(entries):
            cat = row.get("category", "all")
            slot = ("armour" if cat in ARMOUR_SOCKET_CATS
                    else "shield" if cat in SHIELD_SOCKET_CATS
                    else "weapon_off" if cat == "focus"
                    else "jewellery" if cat == "all"
                    else "weapon_main")
            slots = []
            for stat_id, lo, hi in row.get("stats", []) + row.get("bonded", []):
                val = (lo + hi) / 2.0
                if val == 0.0 and hi != 0:
                    val = float(hi)
                slots.append(dict(stat_id=stat_id, value=val, is_local=local_map.get(stat_id, False)))
            if slots:
                rows.append((item_name, cat, dict(
                    instance_id=f"u_sock:{item_name}:{idx}",
                    domain=dict(kind="item", slot=slot, is_local_section=False),
                    slots=slots,
                )))
    patches = [[{"op": "add_packet", "packet": pkt}] for _, _, pkt in rows]
    results = {name: batch_probe(cli, rigs[name], patches, public_metrics, nonfinite) for name in rig_names}
    counts = Counter()
    for i, _ in enumerate(rows):
        if any(results[r][i][2] > 0 for r in rig_names):
            counts["unsupported"] += 1
        elif any(results[r][i][3] > 0 for r in rig_names):
            counts["excluded"] += 1
        elif any(results[r][i][0] for r in rig_names):
            counts["modeled_observable"] += 1
        elif all(results[r][i][4] > 0 for r in rig_names):
            counts["inactive_recipient"] += 1
        else:
            counts["complete_other"] += 1
    total = len(rows)
    complete = total - counts["unsupported"] - counts["excluded"]
    return dict(total=total, complete=complete, counts=dict(sorted(counts.items())))


def run_invariants(cli, pack, rigs, char_passives, nonfinite):
    """Data-driven algebraic, parity, and rev7 structural invariant checks."""
    checks = {}
    base_sid = rigs["spell"]["sid"]

    # 1. Sign & linearity (+10 vs +20 vs -10) on core additive stats.
    linear_probes = [
        ("base_maximum_life", "max_life"),
        ("base_maximum_mana", "max_mana"),
        ("base_maximum_energy_shield", "max_es"),
        ("base_strength", "strength"),
        ("base_fire_damage_resistance_%", "fire_res"),
        ("spell_damage_+%", "combined_dps"),
    ]
    lin_ok, lin_errors = True, []
    for stat_id, metric in linear_probes:
        patches = [[], *[
            [{"op": "add_packet", "packet": dict(
                instance_id=f"lin:{v}", domain=dict(kind="item", slot="jewellery", is_local_section=False),
                slots=[dict(stat_id=stat_id, value=v, is_local=False)],
            )}]
            for v in (10.0, 20.0, -10.0)
        ]]
        res = cli("eval_batch", session_id=base_sid, metrics=[metric], patches=patches)
        v0, vp10, vp20, vm10 = res["values"]
        d10, d20, dm10 = vp10 - v0, vp20 - v0, vm10 - v0
        if not (all(res["complete"]) and d10 > 0
                and math.isclose(d20, 2.0 * d10, rel_tol=1e-6, abs_tol=1e-6)
                and math.isclose(dm10, -d10, rel_tol=1e-6, abs_tol=1e-6)):
            lin_ok = False
            lin_errors.append(dict(stat_id=stat_id, metric=metric, d10=d10, d20=d20, dm10=dm10))
    checks["sign_and_linearity"] = dict(passed=lin_ok, tested=len(linear_probes), failures=lin_errors)

    # 2. eval_batch == fresh-session eval parity across 16 diverse patches.
    sample_passives = [p["graph_id"] for p in char_passives[:: max(1, len(char_passives) // 12)][:12]]
    parity_patches = [[{"op": "allocate_passive", "graph_id": gid}] for gid in sample_passives]
    parity_patches.extend([
        [{"op": "link_support", "id": "SupportRapidCastingPlayerTwo"}],
        [{"op": "link_support", "id": "SupportControlledDestructionPlayer"}],
        [{"op": "add_packet", "packet": dict(
            instance_id="par:life", domain=dict(kind="item", slot="jewellery", is_local_section=False),
            slots=[dict(stat_id="base_maximum_life", value=50.0, is_local=False)],
        )}],
        [{"op": "add_packet", "packet": dict(
            instance_id="par:unk", domain=dict(kind="item", slot="jewellery", is_local_section=False),
            slots=[dict(stat_id="unknown_universe_invariant_stat", value=1.0, is_local=False)],
        )}],
    ])
    batch = cli("eval_batch", session_id=base_sid, metrics=THROUGHPUT_METRICS, patches=parity_patches)
    uset, width = set(batch.get("unavailable_indices", [])), len(THROUGHPUT_METRICS)
    parity_ok, parity_mismatches = True, 0
    for i, patch_list in enumerate(parity_patches):
        sid = cli("open_session", build=rigs["spell"]["build"])["session_id"]
        try:
            for patch in patch_list:
                cli("apply_patch", session_id=sid, patch=patch)
            ev = cli("eval", session_id=sid, metrics=THROUGHPUT_METRICS)
        finally:
            cli("close_session", session_id=sid)
        gate = ev["coverage_gate"]
        if (ev["complete"] != batch["complete"][i]
                or len(gate.get("unsupported", [])) != batch["unsupported_counts"][i]
                or len(gate.get("excluded", [])) != batch["excluded_counts"][i]
                or len(gate.get("inactive", [])) != batch["inactive_counts"][i]):
            parity_ok = False
            parity_mismatches += 1
            continue
        unavail = ev.get("unavailable_metrics", {})
        for j, m in enumerate(THROUGHPUT_METRICS):
            idx = i * width + j
            if (idx in uset) != (m in unavail) or (
                idx not in uset and not math.isclose(batch["values"][idx], ev["metrics"][m], rel_tol=1e-9, abs_tol=1e-8)
            ):
                parity_ok = False
                parity_mismatches += 1
                break
    checks["batch_eval_parity"] = dict(passed=parity_ok, tested=len(parity_patches), mismatches=parity_mismatches)

    # 3. Data-driven jewel_limits enforcement (limit=1 -> 1 passes, 2 fails closed with jewel_limit_exceeded).
    sockets = [p["graph_id"] for p in pack["passives"] if p.get("is_jewel_socket") and p.get("pos") is not None][:2]
    limit_one = next((name for name, rule in sorted(pack["jewel_limits"].items())
                      if rule.get("limit") == 1 and not name.startswith("Metadata/")), None)
    jewel_ok = False
    if len(sockets) == 2 and limit_one:
        def jpkt(i):
            return dict(
                instance_id=f"inv_j{i}", domain=dict(kind="item", slot="jewel", is_local_section=False),
                slots=[dict(stat_id="base_maximum_life", value=10.0, is_local=False)],
                provenance=dict(entity_id="", unique=True, unique_name=limit_one),
            )
        results_j = []
        for k in (1, 2):
            b = dict(level=90, class_name="Witch", allocated_passives=sockets[:k],
                     socketed_jewels=[[sockets[i], [jpkt(i)]] for i in range(k)])
            sid = cli("open_session", build=b)["session_id"]
            try:
                results_j.append(cli("eval", session_id=sid, metrics=["max_life"]))
            finally:
                cli("close_session", session_id=sid)
        jewel_ok = (
            results_j[0]["complete"]
            and not results_j[1]["complete"]
            and any(u["reason"] == "jewel_limit_exceeded" for u in results_j[1]["coverage_gate"]["unsupported"])
        )
    checks["jewel_limits_enforced"] = dict(passed=jewel_ok, subject=limit_one)

    # 4. Data-driven gem_families uniqueness.
    by_fam = defaultdict(list)
    for s in pack["skill_sets"]:
        if s["is_primary"] and s["is_support"]:
            for fam in s.get("gem_families", []):
                by_fam[fam].append(s["effect_id"])
    fam_ok, fam_subject = False, None
    for fam, members in sorted(by_fam.items()):
        if len(members) < 2:
            continue
        b1 = dict(level=90, class_name="Witch", skill_level=["SparkPlayer", 20], linked_supports=[members[0]])
        b2 = dict(b1, linked_supports=[members[0], members[1]])
        sid1, sid2 = cli("open_session", build=b1)["session_id"], cli("open_session", build=b2)["session_id"]
        try:
            e1 = cli("eval", session_id=sid1, metrics=["combined_dps"])
            e2 = cli("eval", session_id=sid2, metrics=["combined_dps"])
        finally:
            cli("close_session", session_id=sid1)
            cli("close_session", session_id=sid2)
        if e1["complete"]:
            fam_subject = fam
            fam_ok = (
                not e2["complete"]
                and any(u["reason"] == "duplicate_support_family" for u in e2["coverage_gate"]["unsupported"])
            )
            break
    checks["gem_families_enforced"] = dict(passed=fam_ok, subject=fam_subject)

    # 5. Lineage support duplicate diagnosis via planner `diagnose`.
    lin_cands = [s["effect_id"] for s in pack["skill_sets"]
                 if s["is_primary"] and s["is_support"] and s.get("is_lineage")]
    lin_diag_ok, lin_subject = False, None
    if lin_cands:
        lin_subject = lin_cands[0]
        b = dict(level=90, class_name="Witch", skill_level=["CometPlayer", 20],
                 socketed_supports=[lin_subject, lin_subject])
        sid = cli("open_session", build=b)["session_id"]
        try:
            diag = cli("diagnose", session_id=sid)
        finally:
            cli("close_session", session_id=sid)
        findings = json.dumps(diag)
        lin_diag_ok = lin_subject in findings and "lineage" in findings.lower()
    checks["lineage_duplicate_diagnosed"] = dict(passed=lin_diag_ok, subject=lin_subject)

    # 6. Passive graph metadata integrity.
    all_gids = {p["graph_id"] for p in pack["passives"]}
    dangling_mc = [p["graph_id"] for p in pack["passives"]
                   if p.get("multiple_choice_parent") is not None and p["multiple_choice_parent"] not in all_gids]
    bad_starts = [name for name, cls in pack.get("classes", {}).items() if cls.get("start_node") not in all_gids]
    checks["passive_metadata_integrity"] = dict(
        passed=not dangling_mc and not bad_starts,
        dangling_multiple_choice=len(dangling_mc),
        invalid_class_starts=len(bad_starts),
    )

    # 7. Zero non-finite metric values across the entire universe sweep.
    checks["no_nonfinite_metrics"] = dict(passed=nonfinite[0] == 0, nonfinite_count=nonfinite[0])
    all_passed = all(c["passed"] for c in checks.values())
    return dict(all_passed=all_passed, passed_count=sum(c["passed"] for c in checks.values()),
                total_count=len(checks), checks=checks)
