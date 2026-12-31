"""Public contract tests use synthetic observations and no external engines."""

import base64
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import runpy
import tempfile
import unittest
from xml.etree import ElementTree as ET
import zipfile
import zlib

runner = runpy.run_path(str(Path(__file__).with_name("benchmark.py")))
scoring = runner["SCORING"]
XML = b"""<PathOfBuilding2><Build level="76"><PlayerStat stat="Life" value="800"/>
<MinionStat stat="Life" value="300"/></Build><Config/><Notes>private</Notes>
<Import/><PoBR>overrides</PoBR></PathOfBuilding2>"""


def code(data):
    return base64.urlsafe_b64encode(zlib.compress(data))


def row(a, b):
    common = dict(level=76, weapon=1, skill="Spell", stat_set=1, part=1, attack=1)
    return dict(pobr=dict(common, metrics=a), pob2=dict(common, metrics=b),
                xml_sha256="hash", skill_name_match=True, saved_minion={})


def annotate(case, panel, damage=(), review=None):
    stats = dict(defensiveStats=panel, skills=[dict(dps=damage)], stats_source="dom")
    scoring["annotate"](case, "ninja", {"main_skill": "Spell"}, stats, review)


class FixtureInput(unittest.TestCase):
    def test_projection_changed_during_a_run_invalidates_the_result(self):
        files = runner["harness"]()
        self.assertIn("web/src/engine/wegameMeta.ts", files)
        files["benchmark-wegame.ts"] = "stale"
        with self.assertRaisesRegex(ValueError, "changed during replay"):
            runner["verify_runner"](files, "unchanged")

    def test_strip_saved_outputs_and_overrides_before_both_imports(self):
        clean, encoded, saved, _ = runner["shared_input"](XML)
        self.assertEqual(saved, {"Life": 300})
        self.assertEqual(runner["decode"](encoded.encode()), clean.encode())
        self.assertIn("Config", clean)
        for tag in ("PlayerStat", "MinionStat", "Notes", "Import", "PoBR"):
            self.assertNotIn(tag, clean)

    def test_reject_unsafe_and_trailing_content(self):
        with self.assertRaises(ValueError):
            runner["shared_input"](b"<!DOCTYPE x>" + XML)
        for data in (b"x" * (4 * 1024**2 + 1), XML):
            compressed = zlib.compress(data) + (b"tail" if data == XML else b"")
            with self.assertRaises(ValueError):
                runner["decode"](base64.urlsafe_b64encode(compressed))

    def test_validate_fixture_identity_and_refuse_repeated_samples(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "sample.zip"
            item = dict(name="one", game_version="1.0", stats_source="dom",
                        code_sha256=sha256(code(XML)).hexdigest())
            index = dict(builds=[item], build_count=1, schema_version=2, format="pobr-ninja-build-fixtures-v2")
            with zipfile.ZipFile(path, "w") as archive:
                archive.writestr("index.json", json.dumps(index))
                archive.writestr("builds/one/stats.json", '{"stats_source":"dom"}')
                archive.writestr("builds/one/code.txt", code(XML))
                archive.writestr("builds/one/decoded.xml", XML)
            seen = set()
            self.assertEqual(list(runner["dataset"](path, seen))[0][2], XML)
            with self.assertRaisesRegex(ValueError, "Duplicate"):
                list(runner["dataset"](path, seen))
            with zipfile.ZipFile(path) as archive, self.assertRaisesRegex(ValueError, "mismatch"):
                runner["read_case"](archive, "ninja", dict(item, code_sha256="wrong"))


class Agreement(unittest.TestCase):
    def test_macro_pairing_missing_labels_zero_negative_and_missing_output(self):
        first = row(dict(max_life=101, fire_res=-5, max_es=0), dict(max_life=90, fire_res=-9))
        annotate(first, dict(life=100, fireResistance=-6, energyShield=0, armour=None, ward=False))
        second = row(dict(max_es=9), dict(max_es=0))
        annotate(second, dict(energyShield=0))
        summary = scoring["agreement"]([first, second], "panel")
        self.assertEqual(summary["build_mean"], dict(n=2, pobr_pct=50, pob2_pct=50, delta_pp=0))
        self.assertEqual(set(summary["fields"]), {"max_life", "fire_res", "max_es"})
        es = summary["fields"]["max_es"]
        self.assertEqual((es["labels"], es["n"], es["pobr_available"], es["pob2_available"]), (2, 1, 2, 1))
        self.assertEqual((es["pobr_unavailable"], es["pob2_unavailable"]), (0, 1))
        self.assertEqual((es["all_eligible"]["n"], es["all_eligible"]["pobr_hits"], es["all_eligible"]["pob2_hits"]),
                         (2, 1, 1))
        self.assertEqual(summary["all_eligible_build_mean"]["pobr_pct"], 50)
        self.assertEqual(summary["all_eligible_build_mean"]["pob2_pct"], 50)
        self.assertEqual(es["pobr"]["median_signed"], 9)
        # Missing PoBR panel output cannot inflate all_eligible_build_mean.
        missing = row(dict(max_life=100, fire_res=75), dict(max_life=100, fire_res=75))
        missing["pobr"]["unavailable"] = {"fire_res": "missing"}
        annotate(missing, dict(life=100, fireResistance=75))
        panel = scoring["agreement"]([missing], "panel")
        self.assertEqual(panel["build_mean"]["pobr_pct"], 100)
        self.assertEqual(panel["all_eligible_build_mean"]["pobr_pct"], 50)
        self.assertEqual(panel["all_eligible_build_mean"]["pob2_pct"], 100)
        missing["pobr"].update(coverage=dict(unsupported=0, ambiguous=0, unmatched=0, import_unsupported=0),
                               reasons={}, first_ms=1, warm_ms=[1])
        missing["pob2"].update(first_ms=1, warm_ms=[1])
        summarized = scoring["summarize"]([missing])["panel"]
        self.assertEqual((summarized["build_mean"]["pp_to_tie"], summarized["all_eligible_build_mean"]["pp_to_tie"]),
                         (0, 50))

    def test_dps_has_one_actor_one_unit_and_one_matching_observation(self):
        dps = dict(name="Spell", value_kind="dps", dps=100)
        case = row(dict(combined_dps=0), dict(combined_dps=110))
        for labels in ([dps, dps], [dict(dps, value_kind="dot")], [dict(dps, value_kind="avg")]):
            annotate(case, {}, labels)
            self.assertNotIn("site_dps", case["labels"])
        annotate(case, {}, [dps])
        stats = scoring["agreement"]([case], "site_dps")["fields"]["combined_dps"]
        self.assertEqual((stats["pobr_pct"], stats["pob2_pct"], stats["pobr"]["nonpositive"]), (0, 100, 1))
        case["pob2"]["skill"] = "Another"
        annotate(case, {}, [dps])
        self.assertEqual(scoring["agreement"]([case], "site_dps")["fields"]["combined_dps"]["n"], 0)

    def test_missing_trigger_keeps_denominator_and_does_not_score_as_zero(self):
        rows = [row(dict(combined_dps=0, hit_dps=0), dict(combined_dps=0, hit_dps=0)),
                row(dict(combined_dps=80, hit_dps=100), dict(combined_dps=120, hit_dps=100))]
        rows[0]["pobr"]["unavailable"] = dict(combined_dps="missing", hit_dps="missing")
        for case, dps in zip(rows, [0, 100]):
            annotate(case, {}, [dict(name="Spell", value_kind="dps", dps=dps)])
        stats = scoring["agreement"](rows, "site_dps")["fields"]["combined_dps"]
        self.assertEqual((stats["n"], stats["pobr_unavailable"], stats["pobr_zero"]), (1, 1, 0))
        self.assertEqual(stats["all_eligible"]["n"], 2)
        self.assertEqual(stats["all_eligible"]["pobr_pct"], 0)
        eligible = stats["all_eligible"]
        self.assertEqual((eligible["pobr_hits"], eligible["pob2_hits"], eligible["hits_to_tie"]), (0, 1, 1))
        hits = scoring["agreement"](rows, "site_hit_dps")["fields"]["hit_dps"]
        self.assertEqual((hits["pobr_pct"], hits["all_eligible"]["pobr_pct"]), (100, 50))
        rows[1]["pob2"]["metrics"]["hit_dps"] = 120
        tied = scoring["agreement"](rows, "site_hit_dps")["fields"]["hit_dps"]["all_eligible"]
        self.assertEqual((tied["pobr_only"], tied["pob2_only"], tied["hits_to_tie"]), (1, 1, 0))

    def test_per_use_output_stays_visible_but_cannot_be_scored_as_dps(self):
        case = row(dict(combined_dps=100, hit_dps=100), dict(hit_dps=100))
        case["pob2"].update(combined_unit="average_damage", average_damage=100)
        annotate(case, {}, [dict(name="Spell", value_kind="dps", dps=100)])
        field = scoring["agreement"]([case], "site_dps")["fields"]["combined_dps"]
        self.assertEqual((field["labels"], field["pob2_average_damage"], field["n"]), (1, 1, 0))
        self.assertNotIn("all_eligible", field)
        self.assertEqual(scoring["agreement"]([case], "site_hit_dps")["fields"]["hit_dps"]["n"], 1)

    def test_saved_minion_is_separate_and_attack_must_match(self):
        case = row(dict(minion_dps=99), dict(minion_dps=103))
        case["saved_minion"] = {"TotalDPS": 100}
        case["pobr"]["minion"] = case["pob2"]["minion"] = "Pet"
        annotate(case, {}, [dict(name="Spell", value_kind="dps", dps=200)])
        self.assertEqual(case["labels"]["site_dps"], {"minion_dps": 200})
        self.assertEqual(case["labels"]["saved_minion"], {"minion_dps": 100})
        case["pob2"]["attack"] = 2
        annotate(case, {})
        self.assertFalse(scoring["comparable"](case, "saved_minion", "minion_dps"))
        # Background saved_minion stats do not override a player-skill selection.
        player = row(dict(combined_dps=100), dict(combined_dps=100))
        player["saved_minion"] = {"Life": 300}
        annotate(player, {}, [dict(name="Spell", value_kind="dps", dps=100)])
        self.assertEqual(player["labels"]["site_dps"], {"combined_dps": 100})
        self.assertEqual(player["dps_status"], "combined_dps")

    def test_wegame_proxy_uses_the_selected_catalog_id_and_checked_scale(self):
        case = row(dict(combined_dps=80), dict(combined_dps=100))
        case.update(bridge={"activeId": "spell"}, native=case["pobr"])
        spell = dict(id="spell", dps=100, raw_dps_x100=10000)
        stats = dict(defensiveStats={"life": 0}, stats_source="none",
                     skillsDps=[dict(spell, id="other", dps=900), spell])
        scoring["annotate"](case, "wegame", {}, stats, {})
        self.assertEqual(case["labels"], {"panel": {}, "api_proxy": {"combined_dps": 100}})
        case["pob2"]["unstable"] = {"combined_dps": True}
        self.assertFalse(scoring["comparable"](case, "api_proxy", "combined_dps"))
        spell["raw_dps_x100"] = 100
        scoring["annotate"](case, "wegame", {}, stats, {})
        self.assertEqual(case["dps_status"], "invalid")
        self.assertNotIn("api_proxy", case["labels"])

    def test_unavailable_conversion_does_not_remove_native_panel_or_add_a_zero(self):
        native = dict(metrics={"max_life": 100}, coverage={"unmatched": 0, "import_unsupported": 0,
                      "unsupported": 1, "ambiguous": 0, "complete": False},
                      reasons={"unsupported.missing_scenario_input": 2}, first_ms=4, warm_ms=[1, 2, 3])
        case = dict(native=native, failed={"bridge": "export_build_code"})
        scoring["annotate"](case, "wegame", {}, dict(defensiveStats={"life": 100},
                            stats_source="wegame_panel_attr"), {})
        summary = scoring["summarize"]([case])
        self.assertEqual(summary["failures"], 1)
        self.assertEqual(summary["native"]["panel"], dict(n=1, pct=100))
        self.assertEqual(summary["native"]["affected_builds"]["unsupported.missing_scenario_input"], 1)
        self.assertEqual(summary["panel"]["fields"]["max_life"]["n"], 0)
        self.assertEqual(summary["speed"]["warm_ms"]["pob2_over_pobr"]["n"], 0)
        self.assertNotIn("pobr_leads", summary["speed"]["warm_ms"])
        # Availability drift across the bridge counts as bridge_changes, and empty warm_ms does not crash.
        drifted = row(dict(max_life=100), dict(max_life=100))
        drifted["pobr"]["unavailable"] = {"max_life": "missing"}
        drifted["native"] = dict(native, warm_ms=[])
        scoring["annotate"](drifted, "wegame", {}, dict(defensiveStats={"life": 100},
                            stats_source="wegame_panel_attr"), {})
        ns = scoring["native_summary"]([drifted])
        self.assertEqual((ns["bridge_changed_builds"], ns["bridge_changes"]["max_life"], ns["warm_ms"]["n"]),
                         (1, 1, 0))

    def test_verified_interval_and_quarantine_are_bound_to_one_xml(self):
        case = row(dict(max_life=101), dict(max_life=102))
        review = dict(xml_sha256="hash", exclude={"panel": ["max_life"]}, game={"max_life": [99, 101]})
        annotate(case, {"life": 120}, review=review)
        self.assertEqual(case["labels"]["panel"], {})
        summary = scoring["agreement"]([case] * 20, "game")["build_mean"]
        self.assertEqual(summary["ci95_pp"], [100, 100])
        with self.assertRaises(ValueError):
            annotate(case, {}, review=dict(review, xml_sha256="different"))

    def test_speed_pairs_per_build_medians_and_excludes_failed_or_unaligned(self):
        rows = [dict(match="skill"), dict(match="matched", failed={"pob2": "load"})]
        for a, b in [(1, 10), (100, 100), (5, 25)]:
            rows.append(dict(match="matched", pobr=dict(first_ms=a, warm_ms=[a, a, 300]),
                             pob2=dict(first_ms=b, warm_ms=[b, b, 300])))
        warm = scoring["speed"](rows)["warm_ms"]
        self.assertEqual(warm["pobr"], dict(n=3, p50=5, p95=100))
        self.assertEqual(warm["pob2_over_pobr"]["p50"], 5)
        self.assertFalse(warm["pobr_leads"])
        rows[3]["pob2"]["warm_ms"] = [101, 101, 300]
        self.assertTrue(scoring["speed"](rows)["warm_ms"]["pobr_leads"])

    def test_timing_discards_invalid_pairs_and_reports_empty_distributions(self):
        for a, b in [(0, 1), (2, -1), (float("nan"), 1), (1, float("inf"))]:
            result = scoring["speed"]([dict(match="matched", pobr=dict(first_ms=a, warm_ms=[a]),
                                           pob2=dict(first_ms=b, warm_ms=[b]))])
            for phase in result.values():
                self.assertEqual(phase, {key: {"n": 0} for key in ("pobr", "pob2", "pob2_over_pobr")})


class Snapshots(unittest.TestCase):
    def test_pack_freeze_and_check_membership_without_personal_metadata(self):
        data = runner["FIXTURES"]
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            stage = root / "captures"
            src = stage / "private-folder"
            src.mkdir(parents=True)
            (src / "code.txt").write_bytes(code(XML))
            (src / "stats.json").write_text('{"stats_source":"none"}')
            (src / "notes.md").write_text("private")
            path = root / "one.zip"
            data["pack"](stage, "ninja", "1.0", path)
            with zipfile.ZipFile(path) as z:
                self.assertEqual(len(z.namelist()), 4)
                self.assertNotIn(b"private", z.read("index.json"))
            with self.assertRaises(ValueError):
                data["pack"](stage, "ninja", "1.0", path)
            frozen = data["snapshot"]([path])
            self.assertNotIn("private", json.dumps(frozen))
            # Changing labels invalidates the archive lock but preserves the input list.
            (src / "stats.json").write_text('{"stats_source":"dom","defensiveStats":{"life":10}}')
            other = root / "two.zip"
            data["pack"](stage, "ninja", "1.0", other)
            changed = data["snapshot"]([other])
            self.assertNotEqual(changed, frozen)
            self.assertEqual(changed["members_sha256"], frozen["members_sha256"])
            (src / "wegame.json").write_text('{"version":1,"format":"wegame"}')
            (src / "stats.json").write_text('{"stats_source":"none"}')
            wg = root / "wg.zip"
            data["pack"](stage, "wegame", "1.0", wg)
            self.assertEqual(data["snapshot"]([wg, path])["members_sha256"],
                             data["snapshot"]([path, wg])["members_sha256"])

    def test_preflight_sees_duplicate_clean_xml_and_rejects_malformed_stats(self):
        data = runner["FIXTURES"]
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for i, xml in enumerate((XML, XML.replace(b"private", b"different"))):
                folder = root / "builds" / str(i)
                folder.mkdir(parents=True)
                (folder / "code.txt").write_bytes(code(xml))
                (folder / "stats.json").write_text('{"stats_source":"dom","defensiveStats":{}}')
            out = root / "bad.zip"
            with self.assertRaisesRegex(ValueError, "sanitized"):
                data["pack"](root / "builds", "ninja", "1.0", out)
            self.assertFalse(out.exists())
            (folder / "stats.json").write_text('{"stats_source":"dom","defensiveStats":{},"skills":[1]}')
            with self.assertRaisesRegex(ValueError, "skill objects"):
                data["pack"](root / "builds", "ninja", "1.0", out)
            self.assertFalse(out.exists())

    def test_changed_lists_compare_only_common_inputs_with_unchanged_field_labels(self):
        comparison = runpy.run_path(str(Path(__file__).with_name("benchmark_compare.py")))

        def sample(key, value):
            r = row(dict(combined_dps=value, max_life=50), dict(combined_dps=100, max_life=50))
            r.update(id=key, game="1.0")
            annotate(r, {"life": 50}, [dict(name="Spell", value_kind="dps", dps=100)])
            return r

        def report(rows):
            return dict(schema=3, data={}, pob2="a", lua_sha256="b", harness={}, platform=[],
                        repeats=2, warmup=1, review_sha256=None, limit=5, binary_sha256="cli",
                        datasets=[dict(source="ninja", rows=rows)])

        old = report([sample(k, 90) for k in ("retired", "one", "two", "three", "four")])
        new = report([sample(k, 101) for k in ("three", "two", "one", "added", "four")])
        a, b, c, _, d = new["datasets"][0]["rows"]
        a["xml_sha256"] = "modified"
        b["labels"]["panel"]["max_life"] = 60
        c["pobr"]["unavailable"] = {"combined_dps": "missing"}
        d["match"] = "skill"
        diff = comparison["compare"](old, new)
        stats = diff["sources"]["ninja"]
        self.assertTrue(diff["smoke"])
        self.assertNotIn("pobr_latency", stats)
        self.assertEqual(stats["added"], ["added"])
        self.assertEqual(stats["removed"], ["retired"])
        self.assertEqual(stats["changed_xml"], ["three"])
        self.assertEqual(stats["lost_alignment"], ["four"])
        self.assertEqual(stats["fields"]["panel.max_life"]["changed_label"], 1)
        combined = stats["fields"]["site_dps.combined_dps"]
        self.assertEqual((combined["n"], combined["ineligible"]), (2, 1))
        self.assertEqual(combined["pobr"]["lost"], ["one"])
        self.assertEqual(combined["pobr"]["missing_after"], 1)
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            comparison["compare"](old, report([a, a]))
        for side in (old, new):
            side["limit"] = None
            for entry in side["datasets"][0]["rows"]:
                entry["pobr"].update(first_ms=5, warm_ms=[1, 3])
        c["pobr"]["warm_ms"] = [3, 5]
        diff = comparison["compare"](old, new)
        speed = diff["sources"]["ninja"]["pobr_latency"]["warm_ms"]["after_over_before"]
        self.assertEqual((speed["n"], speed["p50"]), (2, 1.5))
        changed = comparison["compare"](old, dict(new, unavailable_observations=["strength"]))
        self.assertEqual(changed["protocol_changes"], ["unavailable_observations"])
        self.assertNotIn("pobr_latency", changed["sources"]["ninja"])
        # Invalid or empty timings in compare.timing are discarded cleanly without crashing.
        empty_warm = dict(a, pobr=dict(a["pobr"], warm_ms=[], first_ms=0))
        empty_diff = comparison["timing"]([(empty_warm, b)])
        self.assertEqual((empty_diff["first_ms"]["before"]["n"], empty_diff["warm_ms"]["before"]["n"]), (0, 0))
        new["pob2"] = "new-version"
        changed = comparison["compare"](old, new)
        self.assertEqual(changed["protocol_changes"], ["pob2"])
        self.assertNotIn("pobr_latency", changed["sources"]["ninja"])


class SupportEvidence(unittest.TestCase):
    def test_bridge_compares_grant_multiplicity_rarity_and_displayed_totals(self):
        grant = [42, 840, True, "base_spirit", 2]
        packet = dict(provenance=dict(entity_id="Items/Sceptres/Test"),
                      slots=[dict(stat_id="base_spirit", value=100), dict(stat_id="local_spirit", value=10)])
        native = dict(radius_jewel_grants=[grant, grant], unique_radius_jewel_sockets=[42], packets=[packet])
        bridge = {}
        runner["audit_projection"](native, native, bridge)
        self.assertEqual(bridge["radius_grants"], dict(native=2, missing=0, extra=0))
        self.assertEqual(bridge["sceptre_spirit"], dict(native=1, missing=0, extra=0))
        runner["audit_projection"](native, dict(radius_jewel_grants=[grant]), bridge)
        self.assertEqual(bridge["radius_grants"], dict(native=2, missing=2, extra=1))
        self.assertEqual(bridge["jewelInputs"], {"42": "projection_gap"})
        self.assertEqual(bridge["sceptre_spirit"]["missing"], 1)

    def test_jewel_projection_checks_socket_and_selector_values(self):
        def jewel(socket, gem):
            slot = dict(stat_id="unique_jewel_specific_skill_level_+_skill", value=gem)
            return dict(socketed_jewel_anoints=[[socket, [7]]],
                        socketed_jewels=[[42, [dict(slots=[slot])]]])
        bridge = {"jewelInputs": {"43": "decode_gap"}}
        runner["audit_projection"](jewel(42, 10), jewel(43, 11), bridge)
        for kind in ("jewel_anoints", "jewel_selector_slots"):
            self.assertEqual(bridge[kind], dict(native=1, missing=1, extra=1))
        self.assertEqual(bridge["jewelInputs"], {"42": "projection_gap", "43": "decode_gap"})

    def test_inactive_rolls_preserve_the_denominator_and_do_not_earn_trace_credit(self):
        instance = "import_item_7_0_1"
        slots = [dict(stat_id="roll"), dict(stat_id="roll")]
        doc = dict(build=dict(packets=[dict(instance_id=instance, slots=slots)]),
                   meta=dict(activeWeaponSet=1, skillGroups=[], slotItemIds={"Ring 1": "7"}))
        issue = dict(instance_id=instance, stat_id="roll", reason="no_recipient")
        for count, expected in [(0, "traced"), (1, "partial"), (2, "conditional")]:
            gate = dict(unsupported=[], ambiguous=[], inactive=[issue] * count)
            result = dict(coverage_gate=gate, source_stats={instance: slots})
            evidence = runner["SUPPORT"]["observe"](doc, result, {})
            self.assertEqual(evidence["affix"][0][1], expected)
            stats = runner["SUPPORT"]["summary"]([dict(support=evidence)])["categories"]["affix"]
            self.assertEqual((stats["eligible"], stats["located_pct"]), (1, 0 if count else 100))

    def test_routes_keep_missing_unknown_and_blocked_sources_out_of_located_counts(self):
        support = runner["SUPPORT"]
        keys = [f"import_item_7_{n}_0" for n in range(5)]
        packets = [dict(instance_id=k, slots=[dict(stat_id="roll")]) for k in keys]
        meta = dict(activeWeaponSet=1, skillGroups=[], slotItemIds={"Ring 1": "7", "Jewel 44": "8"},
                    vaultItems={"7": "Rarity: UNIQUE\nTest\nRing"})
        doc = dict(build=dict(packets=packets, allocated_passives=[44]), meta=meta)
        routes = {k: [dict(kind=kind)] for k, kind in zip(keys, (
            "displayed_defence", "gem_bonus", "missing_spirit", "requires_grant", "unknown_future_kind"))}
        result = dict(coverage_gate=dict(unsupported=[], ambiguous=[]),
                      source_stats={keys[0]: [1]}, source_routes=routes)
        observe = support["observe"]
        obs = observe(doc, result, {}, {"jewelInputs": {"44": "decode_gap"}})
        self.assertEqual([s for _, s in obs["affix"]],
                         ["traced", "routed", "missing_input", "conditional", "untraced"])
        self.assertEqual(obs["unique"][0][1], "missing_input")
        self.assertEqual(obs["jewel"], [[None, "decode_gap"]])
        stats = support["summary"]([dict(support=obs)])["categories"]["affix"]
        self.assertEqual((stats["eligible"], stats["traced_pct"], stats["located_pct"],
                          stats["located_type_mean_pct"]), (5, 20, 40, 40))
        del routes[keys[2]]
        routes["socket_jewel:44"] = [dict(kind="jewel_radius")]
        obs = observe(doc, result, {})
        self.assertEqual(obs["unique"][0][1], "partial")
        self.assertEqual(obs["jewel"], [[None, "routed"]])
        result["coverage_gate"]["unsupported"] = [dict(instance_id=keys[1], reason="unknown_stat")]
        self.assertEqual(observe(doc, result, {})["unique"][0][1], "decode_gap")
        # Item-level marker and jewel-item diagnostics attach to their owning unique/jewel.
        result["coverage_gate"]["unsupported"] = [
            dict(instance_id="import_item_7_augments", reason="duplicate_augment"),
            dict(instance_id="socket_jewel_item:44", reason="missing_item"),
        ]
        obs = observe(doc, result, {})
        self.assertEqual((obs["unique"][0][1], obs["jewel"][0][1]), ("rule_gap", "rule_gap"))

    def test_links_follow_their_host_and_do_not_claim_unknown_or_sibling_effects(self):
        group = lambda host: dict(enabled=True, gems=[
            dict(skillId=host, isSupport=False, enabled=True), dict(skillId="Link", isSupport=True, enabled=True)])
        doc = dict(build=dict(active_buffs=[["A", 1], ["B", 1]], active_buff_supports=[["A", "Link"], ["B", "Link"]]),
                   meta=dict(activeWeaponSet=1, mainSocketGroup=0, skillGroups=[group("A"), group("B")]))
        result = dict(coverage_gate=dict(unsupported=[], ambiguous=[]), source_routes={
            "active_buff:A:1": [dict(kind="granted_buff", target="Child")],
            "buff_support:A:Link": [dict(kind="buff_link", target="Child")],
            "buff_support:B:Link": [dict(kind="needs_input", var="event")]})
        obs = runner["SUPPORT"]["observe"](doc, result, {"A": "skill", "B": "skill", "Link": "support"})
        self.assertEqual(obs["support"], [["Link", "routed"], ["Link", "missing_input"]])
        self.assertEqual(obs["skill"], [["A", "routed"], ["B", "untraced"]])
        result["source_routes"]["buff_support:B:Link"] = [dict(kind="unplanted_banner")]
        obs = runner["SUPPORT"]["observe"](doc, result, {"A": "skill", "B": "skill", "Link": "support"})
        self.assertEqual(obs["support"], [["Link", "routed"], ["Link", "conditional"]])
        result["coverage_gate"]["unsupported"] = [
            dict(instance_id="active_buff_q:B", reason="orphan_buff_quality"),
            dict(instance_id="meta_link:A", reason="orphan_meta_link"),
        ]
        obs = runner["SUPPORT"]["observe"](doc, result, {"A": "skill", "B": "skill", "Link": "support"})
        self.assertEqual(obs["skill"], [["A", "rule_gap"], ["B", "rule_gap"]])
        # Older binaries without EvalReport.skill_level still align and trace via build.skill_level.
        legacy_doc = dict(build=dict(level=90, skill_level=["A", 20]),
                          meta=dict(activeWeaponSet=1, mainSocketGroup=1, skillGroups=[group("A")]),
                          summary=dict(unmatched_item_lines=0))
        legacy_res = dict(complete=True, metrics={}, coverage_gate=dict(unsupported=[], ambiguous=[], modeled_slots=1),
                          active_skill_stats={"damage": [1, "base"]})
        self.assertEqual(runner["details"](legacy_doc, legacy_res)["skill"], "A")
        self.assertEqual(runner["SUPPORT"]["observe"](legacy_doc, legacy_res, {"A": "skill", "Link": "support"})["skill"],
                         [["A", "traced"]])
        # Wrapper skills align via EvalReport.active_skill_effect while tracing keeps build/skill_level.
        wrapped_res = dict(legacy_res, skill_level=["A", 20], active_skill_effect="A_Child")
        self.assertEqual(runner["details"](legacy_doc, wrapped_res)["skill"], "A_Child")
        self.assertEqual(runner["SUPPORT"]["observe"](legacy_doc, wrapped_res, {"A": "skill", "Link": "support"})["skill"],
                         [["A", "traced"]])

    def test_multistat_one_observation_with_gaps_inactive_and_unselected_separate(self):
        support = runner["SUPPORT"]
        inst = "import_item_7_0_1"
        gem = dict(skillId="Spell", isSupport=False, enabled=True)
        link = dict(skillId="Fast", isSupport=True, enabled=True)
        group = dict(enabled=True, sets=[True, False, False], gems=[gem, link])
        meta = dict(activeWeaponSet=1, mainSocketGroup=1,
                    skillGroups=[group, dict(group, gems=[dict(gem, skillId="Other"), link]),
                                 dict(group, enabled=False)],
                    vaultItems={"7": "Rarity: UNIQUE\nPrivate\nAmulet", "9": "Rarity: RARE\nJewel\nRuby"},
                    slotItemIds={"Amulet": "7", "Jewel 44": "9"})
        packet = dict(instance_id=inst, slots=[dict(stat_id="min"), dict(stat_id="max")])
        doc = dict(build=dict(packets=[packet]), meta=meta)
        issue = dict(instance_id=inst, reason="unexecuted_mod_key")
        missing = dict(instance_id="linked_support:0:Fast", reason="missing_scenario_input:rage")
        result = dict(coverage_gate=dict(unsupported=[issue, missing], ambiguous=[]),
                      skill_level=["Spell", 1], active_skill_stats={"s": 2},
                      source_stats={inst: packet["slots"], "linked_support:0:Fast": [1]})
        catalog = {"Spell": "skill", "Other": "skill", "Fast": "support"}
        obs = support["observe"](doc, result, catalog)
        self.assertNotIn("Private", json.dumps(obs))
        stats = support["summary"]([dict(support=obs)])["categories"]
        self.assertEqual(stats["affix"]["counts"], {"rule_gap": 1})
        self.assertEqual(stats["unique"]["counts"], {"rule_gap": 1})
        self.assertEqual(stats["support"]["counts"], {"missing_input": 1, "inactive": 1, "not_selected": 1})
        self.assertEqual(stats["support"]["identified_pct"], 100)
        self.assertEqual(stats["support"]["traced_pct"], 0)
        self.assertEqual(stats["skill"]["counts"], {"traced": 1, "not_selected": 1, "inactive": 1})
        self.assertIsNone(stats["jewel"]["traced_pct"])

    def test_occurrence_and_type_weighting_and_inapplicable_links(self):
        observations = [["common", "traced"]] * 3 + [["rare", "deferred"], ["other", "inapplicable"]]
        summary = runner["SUPPORT"]["summary"]([dict(support={"support": observations})])
        stats = summary["categories"]["support"]
        self.assertEqual((stats["enabled"], stats["eligible"]), (5, 4))
        self.assertEqual((stats["traced_pct"], stats["type_mean_pct"]), (75, 50))

    def test_isolate_only_unique_local_buff_links_without_mutating_the_build(self):
        key = "ProlongedDurationSupportPlayerTwo"
        link = ["FreezingMarkPlayer", key]
        build = dict(active_buff_supports=[link], socketed_supports=[key])
        report = dict(buff_stats={"FreezingMarkPlayer": {"duration_seconds": 10.8}})
        observed = {"support": [[key, "untraced"]]}

        def remove(variant):
            self.assertEqual(variant["active_buff_supports"], [])
            self.assertEqual(variant["socketed_supports"], [key])
            return dict(buff_stats={"FreezingMarkPlayer": {"duration_seconds": 8}})

        probe = runner["SUPPORT"]["probe_links"]
        checks = probe(build, report, observed, remove)
        self.assertEqual(checks[0]["status"], "changed")
        self.assertAlmostEqual(checks[0]["with_link"] / checks[0]["without_link"], 1.35)
        self.assertEqual(build["active_buff_supports"], [link])
        self.assertEqual(probe(build, report, observed, lambda _: {})[0]["status"], "unavailable")
        self.assertEqual(probe(build, report, observed, lambda _: report)[0]["status"], "unchanged")
        for state in ("routed", "missing_input"):
            self.assertEqual(probe(build, report, {"support": [[key, state]]}, remove)[0]["status"], "changed")
        observed["support"].append([key, "inactive"])
        self.assertEqual(probe(build, report, observed, remove), [])

    def test_local_response_separates_resolved_gem_from_same_target_output(self):
        def result(level=20, target="Child", **metrics):
            gem = dict(kind="buff_gem", target=target, level=level, quality=0)
            routes = {"active_buff:Host:19": [gem]}
            return dict(source_routes=routes, buff_stats={target: metrics, "Host": {"other": level}})

        measured = result(cost=10)
        compare = runner["SUPPORT"]["host_response"]
        for variant, expected in [(result(19, cost=10), "gem_only"), (result(cost=8), "output_changed"),
                                  (result(cost=10), "unchanged"), (result(), "availability_only"),
                                  (result(target="Other", cost=8), "unaligned"), ({}, "unavailable")]:
            self.assertEqual(compare("Host", "Link", measured, variant)["status"], expected)
        responses = []
        checks = runner["SUPPORT"]["probe_links"](
            dict(active_buff_supports=[["Host", "Link"]]), measured, {"support": [["Link", "routed"]]},
            lambda _: result(19, cost=10), responses=responses)
        self.assertEqual(checks, [])
        self.assertEqual(responses[0]["gem"], {"level": [20, 19]})
        self.assertEqual(responses[0]["changed"], {})
        for route in [dict(kind="outside_projection", target="Child"), dict(kind="unplanted_banner")]:
            measured["source_routes"]["buff_support:Host:Link"] = [route]
            self.assertEqual(compare("Host", "Link", measured, result(cost=8))["status"], route["kind"])

    def test_mechanics_require_the_right_actor_and_a_measured_positive_baseline_for_ratios(self):
        cases = runner["CASES"]
        check = cases["check"]
        a = dict(level=90, weapon=1, skill="CometPlayer", stat_set=1, part=1, metrics={"x": 100})
        b = dict(a, metrics={"x": 120})
        for result, status in [(b, "pass"), (a, "mismatch"), (dict(b, minion="Pet"), "unaligned"),
                               (dict(b, unavailable={"x": "missing"}), "unavailable")]:
            self.assertEqual(check(a, result, "x", "ratio", 1.2)["status"], status)
        self.assertEqual(check(dict(a, metrics={"x": 0}), b, "x", "ratio", 1)["status"], "unavailable")
        self.assertEqual(check(a, a, "x", "delta", 0)["status"], "pass")
        self.assertEqual({case[0] for case in cases["CASES"]}, set(runner["SUPPORT"]["CATEGORIES"]))
        for case in cases["select"]([]):
            left, right = [cases["fixture"](**state) for state in (case.before, case.after)]
            self.assertNotEqual(left, right)
            for xml in (left, right):
                self.assertEqual(runner["shared_input"](xml)[0].encode(), xml)
            self.assertTrue(case.basis and case.subject)
            self.assertGreater(case.tolerance, 0)
            self.assertIn(case.operation, ("delta", "ratio"))

    def test_explicit_target_and_campaign_rewards_isolate_the_change(self):
        cases = runner["CASES"]

        def inputs(**options):
            xml = ET.fromstring(cases["fixture"](**options))
            return {i.get("name"): i.attrib for i in xml.findall("Config/ConfigSet/Input")}

        baseline = inputs()
        self.assertEqual(baseline["enemyIsBoss"]["string"], "None")
        for element in ("Fire", "Cold", "Lightning", "Chaos"):
            self.assertEqual(baseline["enemy" + element + "Resist"]["number"], "0")
        self.assertTrue(all(baseline[key]["boolean"] == "false" for key in cases["QUEST_FLAGS"]))
        for option, name in (("life_reward", "questInterlude 2Khari CrossingMolten Shrine"),
                             ("mana_reward", "questAct 4Eye of HinekoraSilent Hall")):
            changed = inputs(**{option: True})
            self.assertEqual([k for k in baseline if baseline[k] != changed[k]], [name])
            self.assertEqual(changed[name]["boolean"], "true")
        self.assertEqual(inputs(flames=0)["purpleFlameStacks"]["number"], "0")

    def test_mechanism_selection_caching_and_partial_subjects(self):
        cases = runner["CASES"]
        with self.assertRaises(ValueError):
            cases["select"](["affix", "no_such_test"])
        selected = cases["select"](["SupportRapidCastingPlayerTwo", "rapid_casting_hit"])
        self.assertEqual({v.name for v in selected}, {"rapid_casting_ii", "rapid_casting_hit"})
        calls = []

        def evaluate(xml):
            calls.append(xml)
            speed = 1.2 if b"SupportRapidCastingPlayerTwo" in xml else 1
            metrics = {"combined_aps": speed, "main_hand_avg_hit": 50}
            result = dict(level=90, weapon=1, skill="CometPlayer", stat_set=1, part=1,
                          coverage={"complete": False}, metrics=metrics)
            return dict(pobr=result, pob2=dict(result, metrics={**metrics, "combined_aps": 1}))

        suite = cases["run"](evaluate, selected)
        self.assertEqual(len(calls), 2)
        self.assertEqual(suite["complete_pairs"], 0)
        self.assertEqual(suite["totals"]["pob2"], {"mismatch": 1, "pass": 1})
        self.assertEqual(suite["categories"]["support"]["pobr_all_pass"], 1)
        self.assertEqual(suite["categories"]["support"]["pob2_all_pass"], 0)
        self.assertEqual(suite["cases"][0]["xml_sha256"], [sha256(x).hexdigest() for x in calls])

    def test_inventory_overlap_counts_identities_and_occurrences_separately(self):
        observer = runner["SUPPORT"]
        observed = dict(support=[["SupportRapidCastingPlayerTwo", "traced"]] * 3 +
                        [["other", "untraced"], ["disabled", "inactive"], [None, "decode_gap"]],
                        unique=[[observer["signature"](["Mageblood", "Utility Belt"]), "rule_gap"]])
        overlap = observer["inventory_overlap"]([{"support": observed}], runner["CASES"]["CASES"])
        self.assertEqual(overlap["support"], dict(observed_types=2, tested_types=1,
                                                  identified_occurrences=4, tested_occurrences=3))
        self.assertEqual(overlap["unique"]["tested_types"], 1)
        self.assertEqual(overlap["jewel"]["tested_types"], 0)

    def test_compare_cases_requires_unchanged_inputs_and_expectations(self):
        compare = runpy.run_path(str(Path(__file__).with_name("benchmark_compare.py")))["compare_mechanics"]
        a = dict(category="affix", subject="strength", metric="strength", operation="delta",
                 expected=10, tolerance=1e-6, xml_sha256=["a", "b"],
                 pobr={"status": "pass"}, pob2={"status": "mismatch"})
        old = dict(patch="p", cases=[dict(a, case=str(i)) for i in range(5)])
        new = dict(patch="p", cases=[dict(a, case="3", xml_sha256=None), dict(a, case="2", expected=20),
                                     dict(a, case="1", xml_sha256=["b", "c"]), dict(a, case="new"),
                                     dict(a, case="0", pobr={"status": "unavailable"}, pob2={"status": "pass"})])
        delta = compare(old, new)
        self.assertEqual(delta["comparable"], 1)
        self.assertEqual(delta["changed"], ["1", "2"])
        self.assertEqual(delta["unverified"], ["3"])
        self.assertEqual((delta["added"], delta["removed"]), (["new"], ["4"]))
        self.assertEqual((delta["pobr"]["lost"], delta["pob2"]["gained"]), (["0"], ["0"]))


class AffixAblation(unittest.TestCase):
    suite = runpy.run_path(str(Path(__file__).with_name("benchmark_affixes.py")))
    edits = suite["EDIT"]

    def test_keep_rolls_and_ownership_when_ids_shift(self):
        fingerprint = self.edits["fingerprint"]
        slot = dict(stat_id="strength", value=12)
        old = dict(instance_id="import_item_7_3_66", slots=[slot], provenance=dict(rolls=[10]))
        new = dict(instance_id="import_item_7_1_65", slots=[dict(slot, value=10)], provenance={})
        original = fingerprint({"packets": [old]})
        self.assertEqual(original, fingerprint({"packets": [new]}))
        for changed in [dict(new, instance_id="import_item_8_1_65"), dict(new, slots=[slot])]:
            self.assertNotEqual(original, fingerprint({"packets": [changed]}))
        self.assertNotEqual(original, fingerprint({"packets": [new], "level": 1}))

    def test_move_item_metadata_and_drop_only_the_target_and_its_reflection(self):
        first = dict(instance_id="import_item_1_1_1", provenance=dict(augments={"names": ["one"]}))
        second = dict(instance_id="import_item_1_2_2", provenance={})
        other = dict(instance_id="import_item_10_1_3", provenance={})

        def copy(item):
            refs = [other["instance_id"], item["instance_id"]]
            return dict(instance_id=item["instance_id"] + "_reflected", provenance=dict(reflection=refs))

        build = dict(packets=[first, other, second, copy(first), copy(second)])
        after, mode = self.edits["without"](build, first)
        self.assertEqual(mode, "carried")
        self.assertEqual([p["instance_id"] for p in after["packets"]],
                         [other["instance_id"], second["instance_id"], copy(second)["instance_id"]])
        self.assertEqual(other["provenance"], {})
        self.assertEqual(second["provenance"], {})
        self.assertEqual(len(build["packets"]), 5)
        for packet in after["packets"][1:]:
            self.assertEqual(packet["provenance"]["augments"], first["provenance"]["augments"])
        self.assertEqual(self.edits["without"](dict(packets=[first, other]), first)[1], "coupled")

    def test_jewel_keeps_its_socket_and_diagnostic_edits_do_not_change_packets(self):
        jewel = dict(instance_id="import_item_2_3_7")
        issue = dict(instance_id="import_item_2_4", reason="ambiguous_item_line")
        build = dict(packets=[], socketed_jewels=[[7, [jewel]], [8, []]], import_unsupported=[issue])
        after, mode = self.edits["without"](build, jewel)
        self.assertEqual((mode, after["socketed_jewels"]), ("socket", [[7, []], [8, []]]))
        after, mode = self.edits["without"](build, issue)
        self.assertEqual((mode, after["import_unsupported"]), ("diagnostic", []))
        self.assertEqual(after["socketed_jewels"][0][1], [jewel])

    def test_raw_edits_fix_implicit_counts_and_keep_interleaved_tagged_mods(self):
        raw = "Base\nImplicits: 1\nimplicit\nstart\n{tags:life}other\nend"
        edits = {tuple(indices): text for indices, text in self.edits["candidate_edits"](raw, set())}
        self.assertIn("Implicits: 0\nstart", edits[2,])
        self.assertNotIn((2, 3), edits)
        self.assertEqual(edits[3, 5], "Base\nImplicits: 1\nimplicit\n{tags:life}other")
        wrapped = "Base\nImplicits: 0\none\ntwo\nthree\nfour"
        self.assertIn(([2, 3, 4, 5], "Base\nImplicits: 0"), list(self.edits["candidate_edits"](wrapped, set())))

    def test_raw_verification_rejects_side_effects_and_duplicate_item_ids(self):
        xml = '<Items><Item id="2">Base\nImplicits: 0\nroll</Item></Items>'
        expected = {"2": {self.edits["fingerprint"](dict(level=71)): [4]}}

        def verify(text, level):
            return list(self.edits["isolate"]("<root>" + text + "</root>", expected,
                                              lambda _: dict(build=dict(level=level))))

        self.assertFalse(verify(xml, 72))
        self.assertFalse(verify(xml + xml, 71))
        result, = verify(xml, 71)
        self.assertEqual((result[0], result[3]), (4, [2]))
        self.assertNotIn(b"roll", result[2])

    def test_deletion_cannot_shift_positional_ranges_to_a_different_roll(self):
        text = "Base\nImplicits: 1\n{range:0.2}(20-30)% increased Arrow Speed\n{range:1}+(28-30) to Dexterity"
        item = '<Item id="{}">' + text.replace("{", "{{").replace("}", "}}") + (
            '<ModRange id="1" range="0.2"/><ModRange id="2" range="1"/></Item>')
        xml = "<root><Items>" + item.format(1) + item.format(2) + "</Items></root>"
        expected = {str(n): {self.edits["fingerprint"]({"level": n}): [n]} for n in (1, 2)}

        def verify(encoded):
            root = ET.fromstring(runner["decode"](encoded.encode()))
            edited, = [e for e in root.findall("Items/Item") if not e.findall("ModRange")]
            self.assertEqual(edited.text, "Base\nImplicits: 0\n{range:1}+(28-30) to Dexterity")
            return dict(build={"level": int(edited.get("id"))})

        actual = list(self.edits["isolate"](xml, expected, verify))
        self.assertEqual([(i, positions) for i, _, _, positions in actual], [(1, [2]), (2, [2])])
        legacy = ET.fromstring(item.format(1).replace("{range:1}", ""))
        self.assertFalse(self.edits["inline_rolls"](legacy))
        self.assertEqual(len(legacy.findall("ModRange")), 2)

    def test_mask_unavailable_batch_cells_before_comparing_zero_and_deltas(self):
        keys = self.suite["METRICS"]
        size = len(keys)
        result = dict(metric_ids=keys, values=[0] * (2 * size), unavailable_indices=[size],
                      complete=[True, False], unsupported_counts=[0, 1], excluded_counts=[0, 0])
        a, b = self.suite["batch"](lambda *args, **kwargs: result, 1, [[], []])
        self.assertEqual(self.suite["changes"](a[0], b[0]), ({}, [keys[0]]))
        result["unavailable_indices"] = [-1]
        with self.assertRaises(ValueError):
            self.suite["batch"](lambda *args, **kwargs: result, 1, [[], []])

    def test_peer_signs_require_the_same_actor_and_four_valid_readings(self):
        compare = self.suite["compare_response"]
        before = row(dict(max_life=100, strength=12), dict(max_life=100, strength=12))
        after = row(dict(max_life=90, strength=13), dict(max_life=101, strength=10))
        before["pobr"]["unavailable"] = {"strength": "unknown"}
        result = compare(before, after)
        self.assertEqual(result["compared"], 1)
        self.assertEqual(result["responses"]["max_life"]["relation"], "opposite")
        for engine in ("pobr", "pob2"):
            after[engine]["skill"] = "Other"
        self.assertEqual(compare(before, after), {"status": "unaligned"})

    def test_average_damage_does_not_hide_the_attack_rate_comparison(self):
        before = row(dict(combined_aps=2, combined_dps=200), dict(combined_aps=2, combined_dps=200))
        after = row(dict(combined_aps=3, combined_dps=300), dict(combined_aps=3))
        after["pob2"].update(combined_unit="average_damage", average_damage=100)
        result = self.suite["compare_response"](before, after)
        self.assertEqual(result["incompatible_units"], {"combined_dps": "average_damage"})
        self.assertEqual(result["compared"], 1)
        self.assertEqual(result["responses"]["combined_aps"]["relation"], "close")

    def test_distinguish_exercise_isolation_response_and_diagnostics(self):
        case = dict(key="a", mode="packet", xml=True, delta={})
        data = [case, dict(case, delta={"armour": -20}), dict(case, key="b", xml=False),
                dict(case, key=None, mode="diagnostic"), dict(case, key="c", failure="xml_disagreement")]
        result = self.suite["summarize"]([{"cases": data}], [])
        self.assertEqual([result[k]["occurrences"] for k in ("identified", "tested", "isolated", "changed")],
                         [4, 3, 2, 1])
        self.assertEqual((result["identified"]["types"], result["diagnostics_isolated"], result["failures"]),
                         (3, 1, 1))

    def test_affix_diffs_hold_the_input_and_the_edit_fixed(self):
        compare = runpy.run_path(str(Path(__file__).with_name("benchmark_compare.py")))["compare"]
        case = dict(instance="a", mode="packet", key="s", xml=True, xml_sha256="edit",
                    delta={}, availability=[], state="untraced")

        def report(*cases):
            return dict(schema=1, evidence="affix_ablation", data={}, harness={}, metrics=[], limit=None,
                        builds=[dict(source="ninja", id="input", xml_sha256="build", cases=cases)])

        old = report(case, dict(case, instance="b"), dict(case, instance="c"))
        new = report(dict(case, delta={"strength": -10}), dict(case, instance="b", xml=False),
                     dict(case, instance="c", xml_sha256="other"))
        result = compare(old, new)
        self.assertEqual(result["comparable"], 1)
        for key, instance in [("changed_response", "a"), ("lost_isolation", "b"), ("changed_input", "c")]:
            self.assertEqual(result[key], [("ninja", "input", instance)])
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            compare(old, report(case, case))

    def test_no_change_is_not_evidence_when_the_subject_did_not_decode(self):
        suite = runner["CASES"]
        case = suite["select"](["strength_isolation"])[0]
        record = dict(level=90, weapon=1, skill="CometPlayer", stat_set=1, part=1, metrics={"dexterity": 10})
        result = suite["run"](lambda _: dict(pobr=record, pob2=record, affix_rolls=Counter()), [case])
        self.assertEqual(result["totals"]["pobr"], {"subject_missing": 1})


class ReleaseBenchmark(unittest.TestCase):
    release = runpy.run_path(str(Path(__file__).with_name("release-benchmark.py")))

    def test_locked_patch_matches_public_mechanism_cases(self):
        self.release["RELEASE"]["check_data_lock"]()

    def test_only_stable_releases_and_peeled_tag_commits(self):
        stable = self.release["stable_tag"]
        published = dict(tag_name="v1.2.3", draft=False, prerelease=False, published_at="2026-03-16")
        self.assertEqual(stable(dict(published, target_commitish="main")), "v1.2.3")
        for change in (dict(prerelease=True), dict(draft=True), dict(published_at=None),
                       dict(tag_name="v1.2.3-rc.1"), dict(tag_name="v1.2.3\nx=y")):
            with self.assertRaises(ValueError):
                stable(dict(published, **change))
        ref = "refs/tags/v1.2.3"
        raw = "a" * 40 + "\t" + ref
        tag_commit = self.release["tag_commit"]
        self.assertEqual(tag_commit("v1.2.3", raw), "a" * 40)
        self.assertEqual(tag_commit("v1.2.3", raw + "\n" + "b" * 40 + "\t" + ref + "^{}"), "b" * 40)
        with self.assertRaises(ValueError):
            tag_commit("v1.2.4", raw)

    def test_public_report_checks_both_commits_binary_cases_and_measurements(self):
        release = self.release
        cases = runner["CASES"]
        suite = cases["run"](lambda _: {})
        for row in suite["cases"]:
            for engine in ("pobr", "pob2"):
                row[engine] = dict(before=1, after=1, observed=0 if row["operation"] == "delta" else 1,
                                   status="mismatch")
                if row[engine]["observed"] == row["expected"]:
                    row[engine]["status"] = "pass"
        suite.update(cases["summarize"](suite["cases"]))
        hashes = {h for row in suite["cases"] for h in row["xml_sha256"]}
        timing = dict(first_ms=5, warm_ms=[1] * release["REPEATS"])
        samples = [dict(xml_sha256=h, match="matched", pobr=timing, pob2=timing) for h in hashes]
        report = dict(schema=3, datasets=[], review_sha256=None, dirty=False, limit=None,
                      pobr="a" * 40, pobr_tag="v0.1.0", pob2_repo=release["UPSTREAM"], tag="v1.2.3",
                      pob2="b" * 40, binary_sha256="c" * 64, harness=runner["harness"](),
                      release_runner_sha256=runner["digest"](Path(release["__file__"])),
                      data=json.loads((runner["ROOT"] / "pipeline/data.lock.json").read_bytes()),
                      warmup=release["WARMUP"], repeats=release["REPEATS"], affix_inventory=release["inventory"](),
                      samples=samples, mechanics=suite, speed=scoring["speed"](samples))
        expected = [report[k] for k in ("pobr", "pobr_tag", "tag", "pob2", "binary_sha256")]
        release["verify"](report, *expected)
        unaligned = [dict(sample, match="skill") for sample in samples]
        with self.assertRaisesRegex(ValueError, "No valid paired timing summary"):
            release["verify"](dict(report, samples=unaligned, speed=scoring["speed"](unaligned)), *expected)
        notes = release["notes"](report)
        for key in ("pobr", "pob2"):
            self.assertIn("/commit/" + report[key], notes)
        for change in (dict(pobr="b" * 40), dict(pob2="a" * 40), dict(tag="v1.2.4"), dict(dirty=True),
                       dict(binary_sha256="d" * 64), dict(datasets=[{}]), dict(affix_inventory=[]),
                       dict(samples=samples[1:]), dict(mechanics=dict(suite, cases=suite["cases"][1:]))):
            with self.subTest(field=next(iter(change))), self.assertRaises(ValueError):
                release["verify"](dict(report, **change), *expected)
        compare = runpy.run_path(str(Path(__file__).with_name("benchmark_compare.py")))["compare"]
        report.update(lua_sha256="hash", platform=["Linux", "x86_64"])
        changed = dict(report, samples=samples[:-1])
        diff = compare(report, changed)
        self.assertEqual(diff["public_inputs"]["removed"], 1)
        self.assertEqual(diff["public_latency"]["warm_ms"]["before"]["n"], len(samples) - 1)
        self.assertNotIn("public_latency", compare(report, dict(changed, pob2="d" * 40)))
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            compare(report, dict(changed, samples=samples + samples))
        suite["cases"][0]["pob2"]["observed"] = 123
        with self.assertRaisesRegex(ValueError, "grade"):
            release["verify"](report, *expected)

    def test_unstable_public_reading_stops_the_run(self):
        pair = row({}, {})
        for engine in ("pobr", "pob2"):
            pair[engine]["first_ms"] = 3
        values = iter(range(100))
        calls = {key: lambda: {"metrics": {"strength": next(values)}} for key in pair if key in ("pobr", "pob2")}
        with self.assertRaisesRegex(ValueError, "Unstable"):
            self.release["measure"]([], "<xml/>", pair, calls)


if __name__ == "__main__":
    unittest.main()
