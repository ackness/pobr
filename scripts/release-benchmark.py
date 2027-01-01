"""Resolve a stable PoB2 release, measure public cases and verify the downloadable scorecard."""

import argparse
from hashlib import sha256
import json
import math
import os
from pathlib import Path
import re
import runpy
import subprocess
import time
import urllib.request

HERE = Path(__file__).resolve().parent
BENCH = runpy.run_path(str(HERE / "benchmark.py"))
UNIVERSE = runpy.run_path(str(HERE / "benchmark_universe.py"))
RELEASE = runpy.run_path(str(HERE / "release.py"))
CASES = BENCH["CASES"]
UPSTREAM = "PathOfBuildingCommunity/PathOfBuilding-PoE2"
STABLE = re.compile(r"v?[0-9]+\.[0-9]+\.[0-9]+")
WARMUP = 4
REPEATS = 11
ENGINES = ("pobr", "pob2")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def stable_tag(release):
    tag = release.get("tag_name")
    require(release.get("draft") is False and release.get("prerelease") is False
            and release.get("published_at") and isinstance(tag, str) and STABLE.fullmatch(tag),
            "Expected a published stable PoB2 release")
    return tag


def tag_commit(tag, refs):
    ref = "refs/tags/" + tag
    remote = {name: oid for oid, name in (line.split() for line in refs.splitlines())}
    # Annotated tags name a tag object. The peeled ref names the actual source revision.
    commit = remote.get(ref + "^{}", remote.get(ref))
    require(ref in remote and re.fullmatch("[0-9a-f]{40}", commit or ""), "Missing or invalid PoB2 tag")
    return commit


def resolve():
    headers = {"Accept": "application/vnd.github+json"}
    if token := os.environ.get("GH_TOKEN"):
        headers["Authorization"] = "Bearer " + token
    request = urllib.request.Request(f"https://api.github.com/repos/{UPSTREAM}/releases/latest", headers=headers)
    with urllib.request.urlopen(request, timeout=30) as response:
        tag = stable_tag(json.load(response))
    ref = "refs/tags/" + tag
    refs = subprocess.check_output(["git", "ls-remote", "--tags", f"https://github.com/{UPSTREAM}.git",
                                    ref, ref + "^{}"], text=True, timeout=60)
    print(f"tag={tag}\ncommit={tag_commit(tag, refs)}")


def inventory():
    rows = [line.split(",") for line in (HERE / "benchmark-affixes.txt").read_text().splitlines()]
    require(rows and rows == sorted(rows) and len({tuple(row) for row in rows}) == len(rows)
            and all(row == sorted(row) and all(row) for row in rows), "Invalid public affix inventory")
    return rows


def check_inventory(rows):
    runtime_ids = {row["id"] for row in json.loads((BENCH["DATA"] / "game-pack.json").read_bytes())["stats"]}
    missing = sorted({stat for row in rows for stat in row} - runtime_ids)
    require(not missing, f"Unknown affix IDs in the locked runtime: {missing}")


def measure(samples, xml, pair, calls):
    """Time one warm pair per distinct XML input, even if several assertions use it."""
    row = dict(xml_sha256=sha256(xml.encode()).hexdigest(), match=BENCH["SCORING"]["match"](pair))
    for engine in ENGINES:
        row[engine] = dict(first_ms=pair[engine]["first_ms"], warm_ms=[])
    first = {}
    for step in range(WARMUP + REPEATS):
        order = ENGINES if (step + len(samples)) % 2 == 0 else reversed(ENGINES)
        for engine in order:
            start = time.perf_counter_ns()
            result = calls[engine]()
            latency = BENCH["elapsed"](start)
            if step >= WARMUP:
                row[engine]["warm_ms"].append(latency)
                reading = result["metrics"], result.get("unavailable_metrics", {})
                require(first.setdefault(engine, reading) == reading, "Unstable public benchmark output")
    samples.append(row)


def identity():
    sha, tag, upstream = (os.environ[k] for k in ("GITHUB_SHA", "POB2_TAG", "POB2_SHA"))
    require(STABLE.fullmatch(tag) and re.fullmatch("[0-9a-f]{40}", upstream)
            and sha == RELEASE["git"]("rev-parse", "HEAD"), "Invalid benchmark revision")
    return sha, tag, upstream


def run(checkout, out):
    sha, tag, upstream = identity()
    git = BENCH["git"]
    require(git(checkout, "rev-parse", "HEAD") == git(checkout, "rev-parse", f"refs/tags/{tag}^{{commit}}")
            == upstream, "PoB2 release tag moved or checkout differs")
    BENCH["FIXTURES"]["output_path"](out)
    args = argparse.Namespace(archives=[], snapshot=None, review=None, mechanics=True, universe=True, only=None,
                              limit=None, pob2=checkout, luajit=os.environ["LUAJIT"], warmup=WARMUP, repeats=REPEATS)
    samples = []
    report = BENCH["run"](args, measure=lambda *args: measure(samples, *args))
    require(report["pobr"] == sha and report["pob2"] == upstream
            and git(checkout, "rev-parse", "HEAD") == upstream, "Benchmark checkout changed")
    report["universe"] = UNIVERSE["compact_summary"](report["universe"])
    report.update(pobr_tag="v" + RELEASE["version"](), tag=tag, pob2_repo=UPSTREAM,
                  affix_inventory=inventory(), samples=samples, speed=BENCH["SCORING"]["speed"](samples),
                  release_runner_sha256=BENCH["digest"](Path(__file__)))
    check_inventory(report["affix_inventory"])
    BENCH["FIXTURES"]["write_report"](out, report)


def verify_reading(case, engine):
    result = case[engine]
    status = result["status"]
    if status in ("unavailable", "unaligned") or (engine == "pobr" and status == "subject_missing"):
        return
    inputs = [dict(level=90, weapon=1, skill=case["skill"], stat_set=1, part=1,
                   metrics={case["metric"]: result[key]}) for key in ("before", "after")]
    recalculated = CASES["check"](*inputs, case["metric"], case["operation"], case["expected"],
                                  skill=case["skill"], tolerance=case["tolerance"])
    require(result == recalculated, "Invalid benchmark measurement or grade")


def verify(report, sha, version, tag, upstream, binary_sha256):
    require(report["schema"] == 3 and report["datasets"] == [] and report["review_sha256"] is None
            and report["limit"] is None and report["dirty"] is False, "Expected a clean public-only run")
    require((report["pobr"], report["pobr_tag"], report["pob2_repo"], report["tag"], report["pob2"])
            == (sha, version, UPSTREAM, tag, upstream), "Benchmark revision mismatch")
    require(report["binary_sha256"] == binary_sha256 and report["harness"] == BENCH["harness"]()
            and report["release_runner_sha256"] == BENCH["digest"](Path(__file__))
            and report["data"] == json.loads((HERE.parent / "pipeline/data.lock.json").read_bytes()),
            "Benchmark inputs do not match this bundle")
    require(report["affix_inventory"] == inventory(), "Affix inventory mismatch")
    suite = report["mechanics"]
    expected = CASES["run"](lambda _: {})
    fields = ("category", "case", "subject", "basis", "metric", "operation", "expected", "tolerance", "skill",
              "xml_sha256")
    require(all(suite[k] == expected[k] for k in ("patch", "inputs", "library_size", "evidence"))
            and len(suite["cases"]) == len(expected["cases"]) > 0, "Incomplete benchmark suite")
    for result, case in zip(suite["cases"], expected["cases"], strict=True):
        require(all(result[k] == case[k] for k in fields), "Unexpected public benchmark case")
        for engine in ENGINES:
            verify_reading(result, engine)
    for engine in ENGINES:
        require(any(c[engine]["status"] in ("pass", "mismatch") for c in suite["cases"]),
                "No comparable measurements")
    require(all(suite[k] == v for k, v in CASES["summarize"](suite["cases"]).items()), "Summary mismatch")
    samples = report["samples"]
    hashes = {h for case in expected["cases"] for h in case["xml_sha256"]}
    require((report["warmup"], report["repeats"]) == (WARMUP, REPEATS) and len(samples) == len(hashes)
            and {r["xml_sha256"] for r in samples} == hashes, "Missing or duplicate benchmark input")
    for row in samples:
        for engine in ENGINES:
            times = row[engine]["warm_ms"]
            require(len(times) == REPEATS and all(math.isfinite(t) and t > 0 for t in [row[engine]["first_ms"], *times]),
                    "Invalid benchmark timings")
    require(report["speed"] == BENCH["SCORING"]["speed"](samples)
            and report["speed"]["warm_ms"]["pobr"]["n"] > 0, "No valid paired timing summary")
    require("universe" in report, "Missing data-universe audit")
    uni = report["universe"]
    baseline = json.loads(UNIVERSE["BASELINE_DEFAULT"].read_bytes())
    require(uni.get("schema") == 1 and uni.get("evidence") == "data_universe"
            and uni.get("binary_sha256") == binary_sha256
            and uni.get("harness") == report["harness"]
            and uni.get("platform") == report.get("platform")
            and uni.get("data", {}).get("tag") == report["data"]["tag"]
            and uni.get("data", {}).get("facts_sha256") == report["data"]["facts_sha256"],
            "Universe audit identity mismatch")
    gate = UNIVERSE["check_baseline"](uni, baseline)
    require(gate["passed"], f"Universe audit gate failed: {gate['failures']}")


def notes(report):
    suite, timing = report["mechanics"], report["speed"]["warm_ms"]
    count = len(suite["cases"])
    a, b = (suite["totals"][e].get("pass", 0) for e in ENGINES)
    missing_a, missing_b = (sum(suite["totals"][e].get(k, 0) for k in ("unavailable", "unaligned", "subject_missing"))
                            for e in ENGINES)
    p, q = (timing[e]["p50"] for e in ENGINES)
    uni_block = ""
    if "universe" in report:
        uni = report["universe"]
        d, inv, csd, tp = uni["domains"], uni["invariants"], uni["csd"]["locales"], uni["throughput"]
        uni_block = f"""
### Data-universe audit (PoBR-only) / 官方数据全集审计（仅 PoBR）

- Passives / 角色天赋：`{d['passives']['complete']}/{d['passives']['total']}` complete · Item mods / 玩家词缀：`{d['item_mods']['complete']}/{d['item_mods']['total']}` complete · Socket grants / 镶嵌物：`{d['socket_grants']['complete']}/{d['socket_grants']['total']}` complete
- 3-locale player CSD exact / 三语玩家描述精确回解：EN `{csd['en']['player_reachable']['exact_pct']:.2f}%` · zh-CN `{csd['zh-CN']['player_reachable']['exact_pct']:.2f}%` · zh-TW `{csd['zh-TW']['player_reachable']['exact_pct']:.2f}%`
- Data-driven invariants / 数据不变量：`{inv['passed_count']}/{inv['total_count']}` passed · CoW batch-500 P50：`{tp['eval_batch_500']['p50']:.2f} ms` (`{tp['eval_batch_500']['evals_per_sec_p50']:.0f}` evals/s)
"""
    return f"""
## Public benchmark / 公开评测

- PoBR {report['pobr_tag']} [`{report['pobr']}`](https://github.com/ackness/pobr/commit/{report['pobr']})
- PoB2 {report['tag']} [`{report['pob2']}`](https://github.com/{UPSTREAM}/commit/{report['pob2']})

| Metric / 指标 | PoBR | PoB2 |
|---|---:|---:|
| Synthetic checks passed / 合成用例通过数 | {a}/{count} | {b}/{count} |
| Unavailable or unaligned / 缺失或未对齐 | {missing_a} | {missing_b} |
| Warm RPC P50 / 热重算中位耗时 | {p:.3f} ms | {q:.3f} ms |
{uni_block}
[Evaluation scripts / 评测脚本](https://github.com/ackness/pobr/tree/{report['pobr']}/scripts) · [Protocol / 评测说明](https://github.com/ackness/pobr/blob/{report['pobr']}/docs/build-benchmark.md)

The JSON asset includes {len(report['affix_inventory'])} affix targets and {timing['pobr']['n']} paired timing inputs. Synthetic checks do not establish in-game accuracy.

JSON 附件包含 {len(report['affix_inventory'])} 种词条目标和 {timing['pobr']['n']} 个配对计时输入。合成用例的通过率不能代表游戏内准确率。
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("resolve")
    commands.add_parser("check-data", help="validate the public inventory against the installed game pack")
    execute = commands.add_parser("run")
    execute.add_argument("--pob2", type=Path, required=True)
    execute.add_argument("--out", type=Path, required=True)
    check = commands.add_parser("verify")
    check.add_argument("report", type=Path)
    check.add_argument("binary_sha256")
    args = parser.parse_args()
    if args.command == "resolve":
        resolve()
    elif args.command == "check-data":
        check_inventory(inventory())
    elif args.command == "run":
        run(args.pob2, args.out)
    else:
        sha, tag, upstream = identity()
        report = json.loads(args.report.read_bytes())
        verify(report, sha, "v" + RELEASE["version"](), tag, upstream, args.binary_sha256)
        print(notes(report))


if __name__ == "__main__":
    main()
