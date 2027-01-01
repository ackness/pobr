"""Audit PoBR against the full locked pobr-data universe (no private BDs or PoB2 required)."""

import argparse
from collections import defaultdict
from contextlib import ExitStack
import json
import math
import os
from pathlib import Path
import platform
import runpy
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
BENCH = runpy.run_path(str(HERE / "benchmark.py"))
AUDIT = runpy.run_path(str(HERE / "benchmark_universe_audit.py"))
CSD = runpy.run_path(str(HERE / "benchmark_universe_csd.py"))
DATA = BENCH["DATA"]
PUBLIC_METRICS = BENCH["PUBLIC_METRICS"]
FIXTURES = BENCH["FIXTURES"]
SCORING = BENCH["SCORING"]
BASELINE_DEFAULT = HERE / "benchmark-universe-baseline.json"
LOCALES = CSD["LOCALES"]
THROUGHPUT_METRICS = AUDIT["THROUGHPUT_METRICS"]
EXPECTED_INVARIANTS = AUDIT["EXPECTED_INVARIANTS"]
NON_EXERCISED_BD_STATES = frozenset({"inactive", "inapplicable", "not_selected"})

# Re-export pure helpers for unit tests and downstream tooling.
stratify_passives = AUDIT["stratify_passives"]
stratify_mods = AUDIT["stratify_mods"]
stratify_skills = AUDIT["stratify_skills"]
support_kind = AUDIT["support_kind"]
select_clean_bases = AUDIT["select_clean_bases"]
parse_scenario_enums = AUDIT["parse_scenario_enums"]
classify_zero_effect = AUDIT["classify_zero_effect"]
render_csd_branch = CSD["render_csd_branch"]
grade_csd_decode = CSD["grade_csd_decode"]
audit_csd = CSD["audit_csd"]


def measure_throughput(cli, pack, rigs, char_passives, supports, *, warmup=2, repeats=5):
    """Measure PoBR-native CoW eval_batch and planner latency (distinct from paired PoB2 speed)."""
    sid = rigs["spell"]["sid"]
    sample_gids = [p["graph_id"] for p in char_passives[:500]]
    batch_results = {}
    for size in (200, 500):
        patches = [[{"op": "allocate_passive", "graph_id": gid}] for gid in sample_gids[:size]]
        times = []
        for step in range(warmup + repeats):
            t0 = time.perf_counter_ns()
            res = cli("eval_batch", session_id=sid, metrics=THROUGHPUT_METRICS, patches=patches)
            dt = BENCH["elapsed"](t0)
            if len(res["complete"]) != size:
                raise ValueError("Unexpected batch size in throughput probe")
            if step >= warmup:
                times.append(dt)
        dist = SCORING["distribution"](times)
        dist["batch_size"] = size
        dist["evals_per_sec_p50"] = round(size * 1000.0 / dist["p50"], 1) if dist.get("p50") else 0.0
        batch_results[f"eval_batch_{size}"] = dist

    def time_call(fn):
        times, last = [], None
        for step in range(warmup + repeats):
            t0 = time.perf_counter_ns()
            last = fn()
            dt = BENCH["elapsed"](t0)
            if step >= warmup:
                times.append(dt)
        return SCORING["distribution"](times), last

    passive_cands = sample_gids[:200]
    p_dist, p_out = time_call(lambda: cli("plan_passives", session_id=sid, candidates=passive_cands,
                                          metric="combined_dps", top_k=10))
    p_dist["candidates"] = len(passive_cands)
    p_dist["ranked"] = len(p_out.get("ranked", []))

    sup_cands = [{"gem": s["effect_id"]} for s in supports[:100]]
    s_dist, s_out = time_call(lambda: cli("plan_supports", session_id=sid, candidates=sup_cands,
                                          metric="combined_dps", top_k=10))
    s_dist["candidates"] = len(sup_cands)
    s_dist["ranked"] = len(s_out.get("ranked", []))

    witch_start = pack["classes"]["Witch"]["start_node"]
    tree_build = dict(rigs["spell"]["build"], allocated_passives=[witch_start])
    tsid = cli("open_session", build=tree_build)["session_id"]
    try:
        t_dist, t_out = time_call(lambda: cli("plan_tree", session_id=tsid,
                                              request=dict(mode="power", metric="combined_dps", include_small=False)))
        t_dist["rows"] = len(t_out.get("rows", []))
    finally:
        cli("close_session", session_id=tsid)

    return dict(
        evidence="pobr_native_throughput",
        warmup=warmup,
        repeats=repeats,
        metrics=THROUGHPUT_METRICS,
        **batch_results,
        plan_passives_200=p_dist,
        plan_supports_100=s_dist,
        plan_tree_power=t_dist,
    )


def dark_matter_overlap(universe_ids, bd_report):
    """Compare full official pobr-data universe against eligible items exercised in a schema 3 BD report."""
    if not isinstance(bd_report, dict) or bd_report.get("schema") != 3 or not isinstance(bd_report.get("datasets"), list):
        raise ValueError("Expected a schema 3 benchmark report for --bd-report")
    exercised = dict(active_skills=set(), supports=set(), affix_signatures=set())
    builds, sources = 0, []
    for ds in bd_report["datasets"]:
        sources.append(ds.get("source"))
        for row in ds.get("rows", []):
            builds += 1
            sup = row.get("support") or {}
            for cat, key in (("skill", "active_skills"), ("support", "supports"), ("affix", "affix_signatures")):
                for ident, state in sup.get(cat, []):
                    if ident and state not in NON_EXERCISED_BD_STATES:
                        exercised[key].add(ident)
    domains = {}
    for key in ("active_skills", "supports", "affix_signatures"):
        uni = set(universe_ids[key])
        hit = uni & exercised[key]
        dark = uni - hit
        domains[key] = dict(
            universe=len(uni),
            bd_exercised=len(hit),
            bd_coverage_pct=round(100.0 * len(hit) / len(uni), 2) if uni else 0.0,
            dark_matter=len(dark),
            dark_matter_pct=round(100.0 * len(dark) / len(uni), 2) if uni else 0.0,
        )
    return dict(bd_sources=sources, bd_builds=builds, domains=domains)


def compact_summary(report):
    """Strip diagnostic sample lists for release artifacts while preserving all gateable/comparable fields."""
    domains = {name: {k: v for k, v in body.items() if not k.endswith("_samples")}
               for name, body in report["domains"].items()}
    return dict(
        schema=report["schema"],
        evidence=report["evidence"],
        smoke=report["smoke"],
        binary_sha256=report["binary_sha256"],
        data=report["data"],
        harness=report["harness"],
        platform=report["platform"],
        inventory=report["inventory"],
        domains=domains,
        invariants=report["invariants"],
        csd=report["csd"],
        throughput=report["throughput"],
    )


def make_baseline(report):
    """Extract a compact, path-free, monotonic regression gate baseline from a full universe report."""
    domains = report["domains"]
    csd = report["csd"]["locales"]
    return dict(
        schema=1,
        data=dict(
            tag=report["data"]["tag"],
            game_patch=report["data"]["game_patch"],
            facts_sha256=report["data"]["facts_sha256"],
        ),
        domains=dict(
            passives=dict(
                min_complete=domains["passives"]["complete"],
                min_modeled_observable=domains["passives"]["counts"].get("modeled_observable", 0),
                max_unsupported=domains["passives"]["counts"].get("unsupported", 0),
                max_excluded=domains["passives"]["counts"].get("excluded", 0),
                max_unobserved_on_rigs=domains["passives"]["counts"].get("unobserved_on_rigs", 0),
            ),
            item_mods=dict(
                min_complete=domains["item_mods"]["complete"],
                min_modeled_observable=domains["item_mods"]["counts"].get("modeled_observable", 0),
                max_unsupported=domains["item_mods"]["counts"].get("unsupported", 0),
                max_excluded=domains["item_mods"]["counts"].get("excluded", 0),
                max_unobserved_on_rigs=domains["item_mods"]["counts"].get("unobserved_on_rigs", 0),
            ),
            active_skills=dict(
                min_complete=domains["active_skills"]["complete"],
                min_complete_with_output=domains["active_skills"]["complete_with_output"],
                max_unsupported=domains["active_skills"]["unsupported"],
                max_excluded=domains["active_skills"]["excluded"],
            ),
            supports=dict(
                min_complete_on_archetype=domains["supports"]["complete_on_archetype"],
                min_modeled_observable=domains["supports"]["counts"].get("modeled_observable", 0),
                max_unsupported=domains["supports"]["counts"].get("unsupported", 0),
                max_excluded=domains["supports"]["counts"].get("excluded", 0),
                max_host_incompatible_only=domains["supports"]["counts"].get("host_incompatible_only", 0),
                max_unobserved_on_rigs=domains["supports"]["counts"].get("unobserved_on_rigs", 0),
            ),
            socket_grants=dict(
                min_complete=domains["socket_grants"]["complete"],
                min_modeled_observable=domains["socket_grants"]["counts"].get("modeled_observable", 0),
                max_unsupported=domains["socket_grants"]["counts"].get("unsupported", 0),
                max_excluded=domains["socket_grants"]["counts"].get("excluded", 0),
            ),
        ),
        csd={
            lang: dict(
                min_exact=csd[lang]["exact"],
                min_player_exact=csd[lang]["player_reachable"]["exact"],
                max_unmatched=csd[lang]["counts"].get("unmatched", 0),
                max_multiline_split=csd[lang]["counts"].get("multiline_split", 0),
                max_wrong_value=csd[lang]["counts"].get("wrong_value", 0),
                max_wrong_stat_id=csd[lang]["counts"].get("wrong_stat_id", 0),
                max_player_unmatched=csd[lang]["player_reachable"]["counts"].get("unmatched", 0),
                max_player_wrong_stat_id=csd[lang]["player_reachable"]["counts"].get("wrong_stat_id", 0),
            )
            for lang in LOCALES
        },
        require_all_invariants=True,
    )


def check_baseline(report, baseline, *, allow_data_change=False):
    """Verify report accounting, data lock, invariants, coverage floors, and defect ceilings."""
    failures = []
    if baseline.get("schema") != 1:
        failures.append(f"unsupported baseline schema: {baseline.get('schema')}")
    if report.get("schema") != 1 or report.get("evidence") != "data_universe":
        failures.append("invalid data_universe report header")
    if report.get("smoke"):
        failures.append("smoke run cannot satisfy a universe regression gate")
    if not allow_data_change:
        for field in ("tag", "game_patch", "facts_sha256"):
            if report.get("data", {}).get(field) != baseline.get("data", {}).get(field):
                failures.append(f"data.{field} changed: {baseline['data'].get(field)} -> {report['data'].get(field)}")

    inv = report.get("invariants", {})
    checks = inv.get("checks", {})
    missing_inv = [k for k in EXPECTED_INVARIANTS if k not in checks]
    if missing_inv:
        failures.append(f"missing invariant checks: {missing_inv}")
    actual_passed = sum(bool(isinstance(v, dict) and v.get("passed")) for v in checks.values())
    if (inv.get("total_count") != len(checks) or inv.get("passed_count") != actual_passed
            or inv.get("all_passed") != (actual_passed == len(checks) and not missing_inv)):
        failures.append("invariants summary disagrees with checks map")
    if baseline.get("require_all_invariants", True) and (not inv.get("all_passed") or missing_inv):
        bad = [k for k, v in checks.items() if not (isinstance(v, dict) and v.get("passed"))]
        failures.append(f"invariants failed: {bad}")

    def check_floor(label, actual, minimum):
        if actual < minimum:
            failures.append(f"{label} regressed below floor: {actual} < {minimum}")

    def check_ceil(label, actual, maximum):
        if actual > maximum:
            failures.append(f"{label} exceeded ceiling: {actual} > {maximum}")

    doms, bdoms = report.get("domains", {}), baseline.get("domains", {})
    for name in ("passives", "item_mods", "socket_grants"):
        d, b = doms[name], bdoms[name]
        c = d["counts"]
        if sum(c.values()) != d["total"]:
            failures.append(f"{name} counts sum ({sum(c.values())}) != total ({d['total']})")
        expected_complete = d["total"] - c.get("unsupported", 0) - c.get("excluded", 0)
        if d["complete"] != expected_complete:
            failures.append(f"{name}.complete ({d['complete']}) != {expected_complete}")
        check_floor(f"{name}.complete", d["complete"], b["min_complete"])
        check_floor(f"{name}.modeled_observable", c.get("modeled_observable", 0), b["min_modeled_observable"])
        check_ceil(f"{name}.unsupported", c.get("unsupported", 0), b["max_unsupported"])
        check_ceil(f"{name}.excluded", c.get("excluded", 0), b["max_excluded"])
        if "max_unobserved_on_rigs" in b:
            check_ceil(f"{name}.unobserved_on_rigs", c.get("unobserved_on_rigs", 0), b["max_unobserved_on_rigs"])

    sk, bsk = doms["active_skills"], bdoms["active_skills"]
    sk_sum = sk["complete"] + sk["unsupported"] + sk["excluded"] + sk.get("no_level_data", 0)
    if sk_sum != sk["total"]:
        failures.append(f"active_skills partition ({sk_sum}) != total ({sk['total']})")
    check_floor("active_skills.complete", sk["complete"], bsk["min_complete"])
    check_floor("active_skills.complete_with_output", sk["complete_with_output"], bsk["min_complete_with_output"])
    check_ceil("active_skills.unsupported", sk["unsupported"], bsk["max_unsupported"])
    check_ceil("active_skills.excluded", sk["excluded"], bsk["max_excluded"])

    sp, bsp = doms["supports"], bdoms["supports"]
    sc = sp["counts"]
    if sum(sc.values()) != sp["total"]:
        failures.append(f"supports counts sum ({sum(sc.values())}) != total ({sp['total']})")
    expected_sp = sp["total"] - sc.get("unsupported", 0) - sc.get("excluded", 0) - sc.get("host_incompatible_only", 0)
    if sp["complete_on_archetype"] != expected_sp:
        failures.append(f"supports.complete_on_archetype ({sp['complete_on_archetype']}) != {expected_sp}")
    check_floor("supports.complete_on_archetype", sp["complete_on_archetype"], bsp["min_complete_on_archetype"])
    check_floor("supports.modeled_observable", sc.get("modeled_observable", 0), bsp["min_modeled_observable"])
    check_ceil("supports.unsupported", sc.get("unsupported", 0), bsp["max_unsupported"])
    check_ceil("supports.excluded", sc.get("excluded", 0), bsp["max_excluded"])
    check_ceil("supports.host_incompatible_only", sc.get("host_incompatible_only", 0),
               bsp["max_host_incompatible_only"])
    check_ceil("supports.unobserved_on_rigs", sc.get("unobserved_on_rigs", 0), bsp["max_unobserved_on_rigs"])

    for lang in LOCALES:
        c, b = report["csd"]["locales"][lang], baseline["csd"][lang]
        cc, pr = c["counts"], c["player_reachable"]
        prc = pr["counts"]
        tested_calc = sum(v for k, v in cc.items() if not k.startswith("skipped_"))
        if c["tested"] != tested_calc or c["exact"] != cc.get("exact", 0):
            failures.append(f"csd.{lang} accounting mismatch")
        if pr["tested"] != sum(prc.values()) or pr["exact"] != prc.get("exact", 0):
            failures.append(f"csd.{lang}.player_reachable accounting mismatch")
        check_floor(f"csd.{lang}.exact", c["exact"], b["min_exact"])
        check_floor(f"csd.{lang}.player_exact", pr["exact"], b["min_player_exact"])
        check_ceil(f"csd.{lang}.unmatched", cc.get("unmatched", 0), b["max_unmatched"])
        check_ceil(f"csd.{lang}.multiline_split", cc.get("multiline_split", 0), b["max_multiline_split"])
        check_ceil(f"csd.{lang}.wrong_value", cc.get("wrong_value", 0), b["max_wrong_value"])
        check_ceil(f"csd.{lang}.wrong_stat_id", cc.get("wrong_stat_id", 0), b["max_wrong_stat_id"])
        check_ceil(f"csd.{lang}.player_unmatched", prc.get("unmatched", 0), b["max_player_unmatched"])
        check_ceil(f"csd.{lang}.player_wrong_stat_id", prc.get("wrong_stat_id", 0), b["max_player_wrong_stat_id"])

    tp500 = report.get("throughput", {}).get("eval_batch_500", {})
    if not all(isinstance(tp500.get(k), (int, float)) and math.isfinite(tp500[k]) and tp500[k] > 0
               for k in ("p50", "evals_per_sec_p50")):
        failures.append("throughput.eval_batch_500 missing finite positive timing")

    return dict(passed=not failures, failures=failures)


def load_locked_runtime():
    pin = json.loads((ROOT / "pipeline/data.lock.json").read_bytes())
    pack = json.loads((DATA / "game-pack.json").read_bytes())
    meta = pack["meta"]
    if meta["facts_sha256"] != pin["facts_sha256"] or not pin["tag"].startswith("data/" + meta["game_patch"] + "-"):
        raise ValueError("Runtime game-pack.json differs from pipeline/data.lock.json")
    locales = {}
    for lang in LOCALES:
        lp = json.loads((DATA / f"locale-{lang}.json").read_bytes())
        lmeta = lp.get("meta", {})
        if lmeta.get("facts_sha256") != pin["facts_sha256"] or lmeta.get("game_patch") != meta["game_patch"]:
            raise ValueError(f"Runtime locale-{lang}.json differs from pipeline/data.lock.json")
        locales[lang] = lp
    return pin, pack, locales


def run_universe(cli, pack, locales, *, pin, binary_sha256, quick=False, bd_report=None):
    """Execute all 4 Data-Universe-First layers over an open `pobr serve --stdio` process."""
    t0 = time.perf_counter()
    local_map = {s["id"]: s.get("is_local", False) for s in pack["stats"]}
    passives_info = AUDIT["stratify_passives"](pack)
    mods_info = AUDIT["stratify_mods"](pack)
    skills_info = AUDIT["stratify_skills"](pack)
    reachable = AUDIT["player_reachable_stats"](pack, passives_info["char_with_stats"], mods_info["player"])
    inventory = AUDIT["structural_inventory"](pack, passives_info, mods_info, skills_info, reachable)

    char_passives = passives_info["char_with_stats"]
    player_mods = mods_info["player"]
    active_skills = skills_info["active_player"]
    supports = skills_info["supports"]
    if quick:
        char_passives, player_mods = char_passives[:250], player_mods[:250]
        active_skills, supports = active_skills[:120], supports[:120]

    level_by_eid = defaultdict(list)
    for lv in pack["skill_levels"]:
        if lv.get("set_index", 0) == 0:
            level_by_eid[lv["effect_id"]].append(lv["level"])

    bases = AUDIT["select_clean_bases"](pack)
    nonfinite = [0]
    with ExitStack() as stack:
        rigs, _, _ = AUDIT["open_rigs"](stack, cli, pack, bases, level_by_eid, PUBLIC_METRICS)
        domains = dict(
            passives=AUDIT["audit_passives"](cli, rigs, char_passives, PUBLIC_METRICS, nonfinite),
            item_mods=AUDIT["audit_mods"](cli, rigs, player_mods, local_map, PUBLIC_METRICS, nonfinite),
            active_skills=AUDIT["audit_active_skills"](cli, pack, active_skills, bases, level_by_eid, nonfinite),
            supports=AUDIT["audit_supports"](cli, rigs, supports, skills_info["gem_ids"], PUBLIC_METRICS, nonfinite),
            socket_grants=AUDIT["audit_socket_grants"](cli, rigs, pack, local_map, PUBLIC_METRICS, nonfinite),
        )
        invariants = AUDIT["run_invariants"](cli, pack, rigs, passives_info["char_with_stats"], nonfinite)
        throughput = measure_throughput(
            cli, pack, rigs, passives_info["char_with_stats"], skills_info["supports"],
            warmup=1 if quick else 2, repeats=2 if quick else 5,
        )

    csd = CSD["audit_csd"](cli, pack, locales, local_map, reachable)
    report = dict(
        schema=1,
        evidence="data_universe",
        smoke=bool(quick),
        pobr=BENCH["git"](ROOT, "rev-parse", "HEAD"),
        dirty=bool(BENCH["git"](ROOT, "status", "--porcelain")),
        binary_sha256=binary_sha256,
        data=dict(pin, game_patch=pack["meta"]["game_patch"]),
        harness=BENCH["harness"](),
        platform=[platform.system(), platform.machine()],
        elapsed_seconds=round(time.perf_counter() - t0, 2),
        inventory=inventory,
        domains=domains,
        invariants=invariants,
        csd=csd,
        throughput=throughput,
    )
    if bd_report is not None:
        sig = BENCH["SUPPORT"]["signature"]
        universe_ids = dict(
            active_skills={s["effect_id"] for s in skills_info["active_player"]},
            supports={s["effect_id"] for s in skills_info["supports"]},
            affix_signatures={
                sig(sorted(slot["stat_id"] for slot in m["stats"]))
                for m in mods_info["player"]
                if m.get("stats")
            },
        )
        report["dark_matter"] = dark_matter_overlap(universe_ids, bd_report)
    return report


def run_standalone(*, quick=False, bd_report=None):
    binary = ROOT / "target/release/pobr"
    if not binary.is_file():
        raise ValueError("Missing release CLI at target/release/pobr; build with scripts/check.sh --stage cli-release")
    pin, pack, locales = load_locked_runtime()
    files = BENCH["harness"]()
    binary_sha256 = BENCH["digest"](binary)
    with BENCH["process"]([binary, "serve", "--stdio", "--pack", DATA / "game-pack.json"]) as cli:
        for lang in LOCALES:
            cli("load_locale_pack", path=str(DATA / f"locale-{lang}.json"))
        report = run_universe(cli, pack, locales, pin=pin, binary_sha256=binary_sha256, quick=quick, bd_report=bd_report)
    BENCH["verify_runner"](files, binary_sha256)
    return report


def write_baseline_atomic(path, baseline):
    text = json.dumps(baseline, indent=2, sort_keys=True, allow_nan=False) + "\n"
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(prefix=".baseline-", suffix=".tmp", dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as stream:
            stream.write(text)
        os.replace(tmp_name, path)
    except Exception:
        if os.path.exists(tmp_name):
            os.unlink(tmp_name)
        raise


def print_summary(report):
    d = report["domains"]
    print(f"Data-Universe Audit ({report['data']['tag']}, elapsed={report['elapsed_seconds']}s, smoke={report['smoke']})")
    for name in ("passives", "item_mods", "socket_grants"):
        x = d[name]
        print(f"  {name:14s}: complete={x['complete']}/{x['total']} "
              f"obs={x['counts'].get('modeled_observable', 0)} "
              f"unsup={x['counts'].get('unsupported', 0)} "
              f"excl={x['counts'].get('excluded', 0)} "
              f"unobs={x['counts'].get('unobserved_on_rigs', 0)}")
    sk = d["active_skills"]
    print(f"  {'active_skills':14s}: complete={sk['complete']}/{sk['total']} "
          f"with_output={sk['complete_with_output']} unsup={sk['unsupported']} excl={sk['excluded']}")
    sp = d["supports"]
    print(f"  {'supports':14s}: complete_on_arch={sp['complete_on_archetype']}/{sp['total']} "
          f"obs={sp['counts'].get('modeled_observable', 0)} "
          f"unsup={sp['counts'].get('unsupported', 0)} "
          f"excl={sp['counts'].get('excluded', 0)} "
          f"unobs={sp['counts'].get('unobserved_on_rigs', 0)}")
    inv = report["invariants"]
    print(f"  {'invariants':14s}: {inv['passed_count']}/{inv['total_count']} passed (all_passed={inv['all_passed']})")
    for lang in LOCALES:
        c = report["csd"]["locales"][lang]
        pr = c["player_reachable"]
        print(f"  csd[{lang:5s}]    : all={c['exact']}/{c['tested']} ({c['exact_pct']}%) "
              f"player={pr['exact']}/{pr['tested']} ({pr['exact_pct']}%) "
              f"unm={c['counts'].get('unmatched', 0)} wval={c['counts'].get('wrong_value', 0)} "
              f"split={c['counts'].get('multiline_split', 0)}")
    tp = report["throughput"]
    print(f"  throughput    : batch200={tp['eval_batch_200']['p50']:.2f}ms "
          f"({tp['eval_batch_200']['evals_per_sec_p50']} evals/s), "
          f"batch500={tp['eval_batch_500']['p50']:.2f}ms "
          f"({tp['eval_batch_500']['evals_per_sec_p50']} evals/s), "
          f"plan_tree={tp['plan_tree_power']['p50']:.2f}ms")
    if "dark_matter" in report:
        dm = report["dark_matter"]
        print(f"  dark_matter   : vs {dm['bd_builds']} BDs ({','.join(dm['bd_sources'])})")
        for k, v in dm["domains"].items():
            print(f"    {k:16s}: BD touched {v['bd_exercised']}/{v['universe']} ({v['bd_coverage_pct']}%), "
                  f"dark_matter={v['dark_matter']} ({v['dark_matter_pct']}%)")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, help="new JSON report path outside the checkout")
    parser.add_argument("--bd-report", type=Path, help="optional schema 3 BD report for dark-matter analysis")
    parser.add_argument("--baseline", type=Path, help="gate against a tracked universe baseline JSON")
    parser.add_argument("--write-baseline", type=Path, help="write a compact monotonic baseline JSON")
    parser.add_argument("--allow-data-change", action="store_true", help="ignore data lock mismatch in --baseline")
    parser.add_argument("--quick", action="store_true", help="fast smoke subset (disallowed with baseline flags)")
    args = parser.parse_args()
    if args.quick and (args.baseline or args.write_baseline):
        parser.error("--quick cannot be combined with --baseline or --write-baseline")
    if args.out:
        FIXTURES["output_path"](args.out)
    bd_report = json.loads(args.bd_report.read_bytes()) if args.bd_report else None
    report = run_standalone(quick=args.quick, bd_report=bd_report)
    print_summary(report)
    if args.out:
        FIXTURES["write_report"](args.out, report)
    if not report["invariants"]["all_passed"]:
        print("ERROR: universe invariants failed; refusing to update baseline", file=sys.stderr)
        return 1
    if args.write_baseline:
        write_baseline_atomic(args.write_baseline, make_baseline(report))
        print(f"Wrote baseline to {args.write_baseline}")
    if args.baseline:
        baseline = json.loads(args.baseline.read_bytes())
        gate = check_baseline(report, baseline, allow_data_change=args.allow_data_change)
        if not gate["passed"]:
            for err in gate["failures"]:
                print(f"GATE FAILURE: {err}", file=sys.stderr)
            return 1
        print("Universe regression gate: PASSED")
    return 0


if __name__ == "__main__":
    sys.exit(main())
