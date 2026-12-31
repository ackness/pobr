"""Generate controlled shared XML and grade the responses declared in the mechanism library."""

from collections import Counter
from hashlib import sha256
import math
from pathlib import Path
import runpy
from xml.etree import ElementTree as ET

LIBRARY = runpy.run_path(str(Path(__file__).with_name("benchmark_library.py")))
CASES, PATCH = LIBRARY["CASES"], LIBRARY["PATCH"]
# Keep the Witch's route constant on both sides of each socket test.
PATH = "4739,22419,18407,47555,39886,56935,57710,8616,46819,14543,49512,51194,18793,33639,24087"
SOCKET = "13511"
# An omitted campaign checkbox or boss setting can have different importer defaults.
QUEST_FLAGS = (
    "questAct 1ClearfellBeira", "questAct 1FreythornKing In The Mists", "questAct 1Ogham ManorCandlemass",
    "questAct 2Spires of DesharSisters of Garukhan Shrine", "questAct 3Azak BogIgnagduk",
    "questAct 3Jiquani's MachinariumBlackjaw", "questAct 4Eye of HinekoraSilent Hall",
    "questInterlude 2Khari CrossingMolten Shrine", "questInterlude 3Kriar VillageLythara",
)


def fixture(*, skill="CometPlayer", level=20, quality=0, support=None, ring=None, other_ring=None,
            socket=None, jewel=None, amulet=None, belt=None, buff=None, buff_quality=0,
            chilled=False, ignited=False, enemy_low=False, element=None, cold_resist=0,
            life_reward=False, mana_reward=False, buff_level=20, flames=None, boots=None, enemy_armour=None,
            weapon=None, quiver=None):
    root = ET.Element("PathOfBuilding2")
    ET.SubElement(root, "Build", level="90", className="Witch", targetVersion="0_1", mainSocketGroup="1")
    nodes = "" if socket is None else PATH + ("," + SOCKET if socket else "")
    tree = ET.SubElement(root, "Tree", activeSpec="1")
    spec = ET.SubElement(tree, "Spec", classId="1", ascendClassId="0", treeVersion="1_0", nodes=nodes)
    sockets = ET.SubElement(spec, "Sockets")
    gear = ET.SubElement(root, "Items", activeItemSet="1", weaponSet="1")
    slots = ET.Element("ItemSet", id="1")
    for item_id, slot, text in [("1", "Ring 1", ring), ("2", None, jewel), ("3", "Amulet", amulet),
                                ("4", "Ring 2", other_ring), ("5", "Belt", belt), ("6", "Boots", boots),
                                ("7", "Weapon 1", weapon), ("8", "Weapon 2", quiver)]:
        if text is None:
            continue
        if slot in ("Ring 1", "Ring 2") and not text.startswith("Rarity:"):
            text = "Rarity: RARE\nSample\nIron Ring\nImplicits: 0" + ("\n" + text if text else "")
        ET.SubElement(gear, "Item", id=item_id).text = text
        if slot:
            ET.SubElement(slots, "Slot", name=slot, itemId=item_id)
        else:
            ET.SubElement(sockets, "Socket", nodeId=SOCKET, itemId=item_id)
    gear.append(slots)
    skills = ET.SubElement(root, "Skills", activeSkillSet="1")
    skill_set = ET.SubElement(skills, "SkillSet", id="1")
    for effect, lvl, q, link in [(skill, level, quality, support), (buff, buff_level, buff_quality, None)]:
        if not effect:
            continue
        group = ET.SubElement(skill_set, "Skill", enabled="true", mainActiveSkill="1")
        ET.SubElement(group, "Gem", skillId=effect, level=str(lvl), quality=str(q), enabled="true")
        if link:
            ET.SubElement(group, "Gem", skillId=link, level="1", quality="0", enabled="true")
    config = ET.SubElement(ET.SubElement(root, "Config", activeConfigSet="1"), "ConfigSet", id="1")
    for key in QUEST_FLAGS:
        enabled = (key.endswith("Molten Shrine") and life_reward or key.endswith("Silent Hall") and mana_reward)
        ET.SubElement(config, "Input", name=key, boolean=str(enabled).lower())
    ET.SubElement(config, "Input", name="enemyIsBoss", string="None")
    for key in ("resistancePenalty", "enemyFireResist", "enemyColdResist", "enemyLightningResist", "enemyChaosResist"):
        ET.SubElement(config, "Input", name=key, number=str(cold_resist if key == "enemyColdResist" else 0))
    for flag, enabled in [("Chilled", chilled), ("Ignited", ignited), ("LowLife", enemy_low)]:
        if enabled:
            ET.SubElement(config, "Input", name="conditionEnemy" + flag, boolean="true")
    if enemy_armour is not None:
        ET.SubElement(config, "Input", name="enemyArmour", number=str(enemy_armour))
    if element is not None:
        ET.SubElement(config, "Input", name="elementalConfluxElement", number=str(element))
    if flames is not None:
        ET.SubElement(config, "Input", name="purpleFlameStacks", number=str(flames))
    return ET.tostring(root, encoding="utf-8")


def check(before, after, metric, operation, expected, *, skill="CometPlayer", tolerance=1e-6):
    if operation not in ("delta", "ratio"):
        raise ValueError("Unknown response operation")
    for result in (before, after):
        if not result:
            return {"status": "unavailable"}
        if (result.get("level"), result.get("weapon"), result.get("skill"), result.get("stat_set"),
                result.get("part"), result.get("minion")) != (90, 1, skill, 1, 1, None):
            return {"status": "unaligned"}
        value = result["metrics"].get(metric)
        if (metric in result.get("unavailable", {}) or type(value) not in (int, float)
                or not math.isfinite(value)):
            return {"status": "unavailable"}
    a, b = (r["metrics"][metric] for r in (before, after))
    if operation == "ratio" and a <= 0:
        return {"status": "unavailable"}
    observed = b - a if operation == "delta" else b / a
    passed = math.isclose(observed, expected, abs_tol=tolerance, rel_tol=1e-6)
    return dict(status="pass" if passed else "mismatch", before=a, after=b, observed=observed)


def select(filters):
    names = {c.name for c in CASES}
    if len(names) != len(CASES):
        raise ValueError("Mechanism case names must be unique")
    if not filters:
        return CASES
    requested = set(filters)
    if requested - names - {c.subject for c in CASES} - {c.category for c in CASES}:
        raise ValueError("Unknown selector. Run scripts/benchmark_library.py to list cases.")
    return [c for c in CASES if requested.intersection((c.category, c.subject, c.name))]


def summarize(results):
    categories = {}
    subjects = []
    for category in sorted({r["category"] for r in results}):
        rows = [r for r in results if r["category"] == category]
        groups = sorted({r["subject"] for r in rows})
        summary = categories[category] = dict(tests=len(rows), subjects=len(groups))
        for engine in ("pobr", "pob2"):
            summary[engine] = sum(r[engine]["status"] == "pass" for r in rows)
            summary[engine + "_all_pass"] = 0
        for subject in groups:
            checks = [r for r in rows if r["subject"] == subject]
            entry = dict(category=category, subject=subject, tests=len(checks))
            for engine in ("pobr", "pob2"):
                counts = Counter(r[engine]["status"] for r in checks)
                entry[engine] = counts
                summary[engine + "_all_pass"] += counts["pass"] == len(checks)
            subjects.append(entry)
    totals = {engine: Counter(r[engine]["status"] for r in results) for engine in ("pobr", "pob2")}
    return dict(categories=categories, subjects=subjects, totals=totals)


def run(evaluate, cases=CASES):
    results, cache = [], {}
    for case in cases:
        inputs = [fixture(**v) for v in (case.before, case.after)]
        if inputs[0] == inputs[1] or case.before.get("skill") != case.after.get("skill"):
            raise ValueError(f"Expected two distinct states of the same skill for {case.name}")
        for xml in inputs:
            if xml not in cache:
                cache[xml] = evaluate(xml)
        skill = case.before.get("skill", "CometPlayer")
        row = dict(category=case.category, case=case.name, subject=case.subject, basis=case.basis,
                   metric=case.metric, operation=case.operation, expected=case.expected,
                   tolerance=case.tolerance, skill=skill, xml_sha256=[sha256(x).hexdigest() for x in inputs])
        # A passing observable can coexist with gaps in other parts of the build.
        pair = [cache[x].get("pobr", {}) for x in inputs]
        row["pobr_complete"] = all(v.get("coverage", {}).get("complete") for v in pair)
        if not row["pobr_complete"]:
            row["pobr_reasons"] = [v.get("reasons", {}) for v in pair]
        for engine in ("pobr", "pob2"):
            a, b = (cache[x].get(engine) for x in inputs)
            row[engine] = check(a, b, case.metric, case.operation, case.expected,
                                skill=skill, tolerance=case.tolerance)
        if case.category == "affix" and all(pair):
            # A zero-effect control could otherwise pass even when the text never decoded.
            old, new = (cache[x]["affix_rolls"] for x in inputs)
            if not any(stat == case.subject for stat, _ in new - old):
                row["pobr"]["status"] = "subject_missing"
        results.append(row)
    return dict(patch=PATCH, evidence="synthetic_response", inputs=len(cache), cases=results,
                library_size=len(CASES), complete_pairs=sum(r["pobr_complete"] for r in results),
                **summarize(results))
