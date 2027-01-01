"""Compare two private runs on unchanged builds and observations, independent of ZIP order."""

import argparse
from collections import defaultdict
import json
from pathlib import Path
import runpy
from statistics import median

RUNNER = runpy.run_path(str(Path(__file__).with_name("benchmark.py")))
SCORE = RUNNER["SCORING"]
SUPPORT = RUNNER["SUPPORT"]


def index(report):
    if report["schema"] not in (2, 3):
        raise ValueError("Expected a benchmark report with availability masks")
    by_source = defaultdict(dict)
    for dataset in report["datasets"]:
        entries = by_source[dataset["source"]]
        for row in dataset["rows"]:
            if row["id"] in entries:
                raise ValueError("Duplicate input in report")
            entries[row["id"]] = row
    return by_source


def field_diff(pairs):
    fields = {}
    for before, after in pairs:
        for group in SCORE["GROUPS"]:
            old, new = (SCORE["targets"](r, group) for r in (before, after))
            for metric in sorted(old.keys() | new.keys()):
                key = group + "." + metric
                field = fields.setdefault(key, dict(n=0, changed_label=0, ineligible=0))
                if metric not in old or metric not in new or old[metric] != new[metric]:
                    field["changed_label"] += 1
                    continue
                if not all(SCORE["comparable"](r, group, metric) for r in (before, after)):
                    field["ineligible"] += 1
                    continue
                field["n"] += 1
                for engine in SCORE["ENGINES"]:
                    data = field.setdefault(engine, dict(before=0, after=0, gained=[], lost=[],
                                                         missing_before=0, missing_after=0))
                    hits = []
                    for phase, row in (("before", before), ("after", after)):
                        value = SCORE["value"](row, engine, metric)
                        available = SCORE["numeric"](value)
                        hit = available and SCORE["error"](metric, value, old[metric])[1]
                        data["missing_" + phase] += not available
                        data[phase] += hit
                        hits.append(hit)
                    if hits[0] != hits[1]:
                        data["gained" if hits[1] else "lost"].append(before["id"])
    return fields


def timing(pairs):
    aligned = [(a, b) for a, b in pairs if all(
        r["match"] == "matched" and not r.get("failed") for r in (a, b))]
    result = {}
    for phase in ("first_ms", "warm_ms"):
        values = []
        for a, b in aligned:
            pair = [a["pobr"].get(phase), b["pobr"].get(phase)]
            if phase == "warm_ms":
                if not all(pair):
                    continue
                pair = list(map(median, pair))
            if all(SCORE["numeric"](v) and v > 0 for v in pair):
                values.append(pair)
        result[phase] = dict(before=SCORE["distribution"]([a for a, _ in values]),
                             after=SCORE["distribution"]([b for _, b in values]),
                             after_over_before=SCORE["distribution"]([b / a for a, b in values]))
    return result


def compare_mechanics(before, after):
    def keyed(suite):
        cases = {c["case"]: c for c in suite["cases"]}
        if len(cases) != len(suite["cases"]):
            raise ValueError("Duplicate mechanism case in report")
        return cases

    old, new = keyed(before), keyed(after)
    diff = dict(added=sorted(new.keys() - old.keys()), removed=sorted(old.keys() - new.keys()),
                changed=[], unverified=[], comparable=0)
    for engine in SCORE["ENGINES"]:
        diff[engine] = dict(gained=[], lost=[])
    for key in sorted(old.keys() & new.keys()):
        a, b = old[key], new[key]
        if not a.get("xml_sha256") or not b.get("xml_sha256"):
            diff["unverified"].append(key)
            continue
        fields = ("category", "subject", "metric", "operation", "expected", "tolerance", "xml_sha256")
        if before["patch"] != after["patch"] or any(a[k] != b[k] for k in fields):
            diff["changed"].append(key)
            continue
        diff["comparable"] += 1
        for engine in SCORE["ENGINES"]:
            previous, current = (v[engine]["status"] == "pass" for v in (a, b))
            if previous != current:
                diff[engine]["gained" if current else "lost"].append(key)
    return diff


def affix_index(report):
    if report.get("evidence") != "affix_ablation" or report["schema"] != 1:
        raise ValueError("Expected two affix ablation reports")
    entries = {}
    for build in report["builds"]:
        for case in build["cases"]:
            key = (build["source"], build["id"], case["instance"])
            if key in entries:
                raise ValueError("Duplicate affix occurrence")
            entries[key] = build["xml_sha256"], case
    return entries


def compare_affixes(before, after):
    left, right = affix_index(before), affix_index(after)
    changes = [k for k in ("data", "metrics", "harness") if before[k] != after[k]]
    result = dict(schema=1, evidence="affix_ablation", protocol_changes=changes,
                  smoke=bool(before["limit"] or after["limit"]), comparable=0,
                  added=sorted(right.keys() - left.keys()), removed=sorted(left.keys() - right.keys()),
                  changed_input=[], gained_isolation=[], lost_isolation=[], changed_response=[], changed_trace=[])
    for key in sorted(left.keys() & right.keys()):
        old_xml, a = left[key]
        new_xml, b = right[key]
        if (old_xml != new_xml or a["key"] != b["key"] or a["mode"] != b["mode"]
                or (a["xml"] and b["xml"] and a["xml_sha256"] != b["xml_sha256"])):
            result["changed_input"].append(key)
            continue
        if a["xml"] != b["xml"]:
            result["gained_isolation" if b["xml"] else "lost_isolation"].append(key)
        if a["state"] != b["state"]:
            result["changed_trace"].append(key)
        if not (a["xml"] and b["xml"]) or a["mode"] == "coupled" or "failure" in a or "failure" in b:
            continue
        result["comparable"] += 1
        if a["delta"] != b["delta"] or a["availability"] != b["availability"]:
            result["changed_response"].append(key)
    return result


def compare_universe(before, after):
    if before.get("evidence") != "data_universe" or after.get("evidence") != "data_universe":
        raise ValueError("Expected two data-universe audit reports")
    if before.get("schema") != 1 or after.get("schema") != 1:
        raise ValueError("Unsupported data-universe report schema")
    changes = [k for k in ("data", "harness", "platform") if before.get(k) != after.get(k)]
    smoke = bool(before.get("smoke") or after.get("smoke"))
    domains = {}
    bdoms, adoms = before["domains"], after["domains"]
    for name in sorted(bdoms.keys() & adoms.keys()):
        bd, ad = bdoms[name], adoms[name]
        if name == "active_skills":
            keys = ("complete", "complete_with_output", "unsupported", "excluded")
            domains[name] = {k: dict(before=bd.get(k, 0), after=ad.get(k, 0), delta=ad.get(k, 0) - bd.get(k, 0))
                             for k in keys}
        else:
            comp_key = "complete_on_archetype" if name == "supports" else "complete"
            bc, ac = bd.get("counts", {}), ad.get("counts", {})
            domains[name] = {
                comp_key: dict(before=bd.get(comp_key, 0), after=ad.get(comp_key, 0),
                               delta=ad.get(comp_key, 0) - bd.get(comp_key, 0)),
                **{k: dict(before=bc.get(k, 0), after=ac.get(k, 0), delta=ac.get(k, 0) - bc.get(k, 0))
                   for k in ("modeled_observable", "modeled_aux", "unsupported", "excluded", "unobserved_on_rigs")},
            }
    csd = {}
    blocs, alocs = before["csd"]["locales"], after["csd"]["locales"]
    for lang in sorted(blocs.keys() & alocs.keys()):
        bl, al = blocs[lang], alocs[lang]
        bpr, apr = bl["player_reachable"], al["player_reachable"]
        bc, ac = bl.get("counts", {}), al.get("counts", {})
        csd[lang] = dict(
            exact=dict(before=bl["exact"], after=al["exact"], delta=al["exact"] - bl["exact"]),
            player_exact=dict(before=bpr["exact"], after=apr["exact"], delta=apr["exact"] - bpr["exact"]),
            unmatched=dict(before=bc.get("unmatched", 0), after=ac.get("unmatched", 0),
                           delta=ac.get("unmatched", 0) - bc.get("unmatched", 0)),
            multiline_split=dict(before=bc.get("multiline_split", 0), after=ac.get("multiline_split", 0),
                                 delta=ac.get("multiline_split", 0) - bc.get("multiline_split", 0)),
            wrong_stat_id=dict(before=bc.get("wrong_stat_id", 0), after=ac.get("wrong_stat_id", 0),
                               delta=ac.get("wrong_stat_id", 0) - bc.get("wrong_stat_id", 0)),
            wrong_value=dict(before=bc.get("wrong_value", 0), after=ac.get("wrong_value", 0),
                             delta=ac.get("wrong_value", 0) - bc.get("wrong_value", 0)),
        )
    binv, ainv = before["invariants"]["checks"], after["invariants"]["checks"]
    gained = [k for k in sorted(binv.keys() & ainv.keys()) if not binv[k]["passed"] and ainv[k]["passed"]]
    lost = [k for k in sorted(binv.keys() & ainv.keys()) if binv[k]["passed"] and not ainv[k]["passed"]]
    out = dict(
        schema=1,
        evidence="data_universe",
        protocol_changes=changes,
        smoke=smoke,
        before=before.get("binary_sha256"),
        after=after.get("binary_sha256"),
        domains=domains,
        csd=csd,
        invariants=dict(gained=gained, lost=lost, all_passed_after=after["invariants"]["all_passed"]),
    )
    if not changes and not smoke and "throughput" in before and "throughput" in after:
        tp = {}
        for key in ("eval_batch_200", "eval_batch_500", "plan_passives_200", "plan_supports_100", "plan_tree_power"):
            bv = before["throughput"].get(key, {}).get("p50")
            av = after["throughput"].get(key, {}).get("p50")
            if SCORE["numeric"](bv) and SCORE["numeric"](av) and bv > 0 and av > 0:
                tp[key] = dict(before_p50_ms=bv, after_p50_ms=av, after_over_before=round(av / bv, 4))
        out["throughput"] = tp
    return out


def compare(before, after):
    if any(r.get("evidence") == "affix_ablation" for r in (before, after)):
        return compare_affixes(before, after)
    if any(r.get("evidence") == "data_universe" for r in (before, after)):
        return compare_universe(before, after)
    left, right = index(before), index(after)
    changes = [k for k in ("schema", "data", "pob2", "lua_sha256", "harness", "platform",
                            "warmup", "repeats", "limit", "review_sha256") if before[k] != after[k]]
    if before.get("unavailable_observations") != after.get("unavailable_observations"):
        changes.append("unavailable_observations")
    result = dict(schema=1, protocol_changes=changes, smoke=any(r["limit"] for r in (before, after)),
                  before=before["binary_sha256"], after=after["binary_sha256"], sources={})
    if "mechanics" in before and "mechanics" in after:
        result["mechanics"] = compare_mechanics(before["mechanics"], after["mechanics"])
    if "universe" in before and "universe" in after:
        result["universe"] = compare_universe(before["universe"], after["universe"])
    if "samples" in before and "samples" in after:
        old, new = ({row["xml_sha256"]: row for row in r["samples"]} for r in (before, after))
        if len(old) != len(before["samples"]) or len(new) != len(after["samples"]):
            raise ValueError("Duplicate public timing input")
        if before["release_runner_sha256"] != after["release_runner_sha256"]:
            changes.append("release_runner_sha256")
        result["revisions"] = {k: [before[k], after[k]] for k in ("pobr", "pob2")}
        result["public_inputs"] = dict(added=len(new.keys() - old.keys()), removed=len(old.keys() - new.keys()),
                                       common=len(old.keys() & new.keys()))
        if not changes and not result["smoke"]:
            result["public_latency"] = timing([(old[k], new[k]) for k in sorted(old.keys() & new.keys())])
    for source in sorted(left.keys() | right.keys()):
        old, new = left[source], right[source]
        d = result["sources"][source] = dict(added=sorted(new.keys() - old.keys()),
                                              removed=sorted(old.keys() - new.keys()),
                                              changed_game=[], changed_xml=[], failed=[],
                                              lost_alignment=[], gained_alignment=[])
        pairs = []
        for key in sorted(old.keys() & new.keys()):
            a, b = old[key], new[key]
            if a["game"] != b["game"]:
                d["changed_game"].append(key)
            elif a.get("failed") or b.get("failed"):
                d["failed"].append(key)
            elif not a.get("xml_sha256") or a["xml_sha256"] != b.get("xml_sha256"):
                d["changed_xml"].append(key)
            else:
                pairs.append((a, b))
                if (a["match"] == "matched") != (b["match"] == "matched"):
                    d["gained_alignment" if b["match"] == "matched" else "lost_alignment"].append(key)
        d.update(unchanged_inputs=len(pairs), fields=field_diff(pairs))
        # Never substitute a different build when a trace or metric is missing.
        traced = [(a, b) for a, b in pairs if "support" in a and "support" in b]
        if traced:
            d["support"] = {name: SUPPORT["summary"]([p[i] for p in traced])
                            for i, name in enumerate(("before", "after"))}
        if not changes and not result["smoke"]:
            d["pobr_latency"] = timing(pairs)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    reports = [json.loads(p.read_bytes()) for p in (args.before, args.after)]
    RUNNER["FIXTURES"]["write_report"](args.out, compare(*reports))


if __name__ == "__main__":
    main()
