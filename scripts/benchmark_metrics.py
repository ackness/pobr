"""Agreement with imperfect observations. All differences are paired by build."""

from collections import Counter, defaultdict
import math
import random
from statistics import fmean, median

PANEL = {
    "strength": "strength", "dexterity": "dexterity", "intelligence": "intelligence",
    "max_life": "life", "max_mana": "mana", "max_es": "energyShield", "spirit": "spirit",
    "max_ward": "ward", "armour": "armour", "evasion": "evasionRating",
    "fire_res": "fireResistance", "cold_res": "coldResistance",
    "lightning_res": "lightningResistance", "chaos_res": "chaosResistance",
    "block_chance": "blockChance", "movement_speed": "movementSpeed",
}
DAMAGE = ("combined_dps", "hit_dps", "minion_dps")
MINION = ("minion_dps", "minion_max_life", "minion_avg_hit", "minion_aps")
POOLS = ("max_life", "max_mana", "max_es", "armour", "evasion", "max_ward", "minion_max_life")
ENGINES = ("pobr", "pob2")


def evidence(source):
    return dict(panel="pob_related" if source == "ninja" else "external_panel_unknown_method",
                site_dps="pob_related", site_hit_dps="pob_related", saved_minion="saved_calculation",
                api_proxy="external_proxy_unknown_method", game="reviewed_game_interval",
                support="pobr_source_trace", speed="paired_service_time")


def numeric(value):
    return type(value) in (float, int) and math.isfinite(value)


def band(metric, value):
    if metric in DAMAGE:
        return abs(value) * 0.1
    if metric in POOLS:
        return max(1, abs(value) * 0.01)
    return 1


def match(row):
    if any(engine not in row for engine in ENGINES):
        return "missing"
    a, b = row["pobr"], row["pob2"]
    for field in ("level", "weapon", "skill", "stat_set", "part", "minion", "attack"):
        if a.get(field) != b.get(field) or (field != "minion" and a.get(field) is None):
            return field
    return "matched"


def annotate(row, source, item, stats, review):
    row["match"] = match(row)
    row["squire_items"] = len(stats.get("squireDomItems") or [])
    sheet = stats["defensiveStats"] if stats["stats_source"] != "none" else {}
    labels = {"panel": {k: sheet[v] for k, v in PANEL.items() if numeric(sheet.get(v))}}
    row["labels"] = labels
    if source == "wegame":
        # The API's DPS definition is undocumented. Keep this proxy outside the panel score.
        active = row.get("bridge", {}).get("activeId")
        records = stats.get("skillsDps") or []
        matches = [d for d in records if active and d.get("id") == active]
        row["dps_status"] = "unmatched_id" if records else "missing"
        if len(matches) > 1:
            row["dps_status"] = "ambiguous"
        if len(matches) == 1:
            dps, raw = matches[0].get("dps"), matches[0].get("raw_dps_x100")
            if not (numeric(dps) and numeric(raw) and dps >= 0 and math.isclose(dps * 100, raw)):
                row["dps_status"] = "invalid"
            elif row["native"].get("minion"):
                row["dps_status"] = "unknown_actor"
            else:
                row["dps_status"] = "api_proxy"
                labels["api_proxy"] = {"combined_dps": dps}
    else:
        matches = [d for skill in stats.get("skills", []) for d in skill.get("dps", [])
                   if item.get("main_skill") and d.get("name") == item["main_skill"]]
        if len(matches) != 1:
            row["dps_status"] = "ambiguous" if matches else "missing"
        elif matches[0].get("value_kind") != "dps":
            row["dps_status"] = "other_unit"
        elif not numeric(matches[0].get("dps")) or matches[0]["dps"] < 0:
            row["dps_status"] = "invalid"
        else:
            actor = row["pobr"].get("minion") if "pobr" in row else row.get("saved_minion")
            metric = "minion_dps" if actor else "combined_dps"
            labels["site_dps"] = {metric: matches[0]["dps"]}
            row["dps_status"] = metric if row.get("skill_name_match") else "name_mismatch"
        if row.get("saved_minion"):
            labels["saved_minion"] = {k: row["saved_minion"][v] for k, v in
                                      zip(MINION, ("TotalDPS", "Life")) if v in row["saved_minion"]}
    if not review:
        return
    if review.get("xml_sha256") != row.get("xml_sha256") or not row.get("xml_sha256"):
        raise ValueError("Review does not match the scenario XML")
    if set(review) - {"xml_sha256", "exclude", "game"}:
        raise ValueError("Unexpected review field")
    for group, metrics in review.get("exclude", {}).items():
        for key in metrics:
            del labels[group][key]
            row.setdefault("excluded_labels", []).append(group + "." + key)
    for key, interval in review.get("game", {}).items():
        if (key not in (*PANEL, *DAMAGE, *MINION) or not isinstance(interval, list)
                or len(interval) != 2 or not all(map(numeric, interval)) or interval[1] < interval[0]):
            raise ValueError("Invalid verified interval")
        labels.setdefault("game", {})[key] = interval


def comparable(row, group, metric):
    if row["match"] in ("missing", "level", "weapon") or row.get("failed"):
        return False
    if any(metric in row[k].get("unstable", {}) for k in ENGINES):
        return False
    if metric in PANEL:
        return True
    if metric == "combined_dps" and row["pob2"].get("combined_unit") == "average_damage":
        return False
    if group in ("site_dps", "site_hit_dps") and not row.get("skill_name_match"):
        return False
    if group == "api_proxy" and row["native"]["skill"] != row["pobr"]["skill"]:
        return False
    return row["match"] == "matched" and bool(row["pobr"].get("minion")) == (metric in MINION)


def value(row, engine, metric):
    result = row.get(engine, {})
    if metric not in result.get("unavailable", {}):
        return result.get("metrics", {}).get(metric)


def error(metric, predicted, target):
    if isinstance(target, list):
        low, high = target
        delta = predicted - min(high, max(low, predicted))
        return delta, delta == 0
    delta = predicted - target
    return delta, abs(delta) <= band(metric, target)


def percentile(values, p):
    return sorted(values)[math.ceil(len(values) * p) - 1]


def paired_rates(pairs):
    a, b = zip(*pairs)
    diff = [100 * (x - y) for x, y in pairs]
    out = dict(n=len(pairs), pobr_pct=100 * fmean(a), pob2_pct=100 * fmean(b), delta_pp=fmean(diff))
    if len(diff) >= 20:
        rng = random.Random(42)
        samples = sorted(fmean(rng.choices(diff, k=len(diff))) for _ in range(2000))
        out["ci95_pp"] = [samples[49], samples[1949]]
    return out


GROUPS = ("panel", "site_dps", "site_hit_dps", "api_proxy", "saved_minion", "game")


def targets(row, group):
    if group == "site_hit_dps":
        # A second interpretation of the same label, never pooled with combined DPS.
        site = row["labels"].get("site_dps", {})
        return {"hit_dps": site["combined_dps"]} if "combined_dps" in site else {}
    return row["labels"].get(group, {})


def agreement(rows, group):
    counts = defaultdict(Counter)
    paired = defaultdict(list)
    factors = defaultdict(list)
    by_build = []
    by_build_eligible = []
    eligible = defaultdict(list)
    for row in rows:
        hits = []
        eligible_hits = []
        labels = targets(row, group)
        for metric, target in labels.items():
            counts[metric]["labels"] += 1
            if metric == "combined_dps" and row.get("pob2", {}).get("combined_unit") == "average_damage":
                counts[metric]["pob2_average_damage"] += 1
            predictions = [value(row, engine, metric) for engine in ENGINES]
            for engine, prediction in zip(ENGINES, predictions):
                counts[metric][engine + "_available"] += numeric(prediction)
            if not comparable(row, group, metric):
                continue
            # Missing output cannot earn a hit, even for an observed zero or panel field.
            pair_hits = [numeric(p) and error(metric, p, target)[1] for p in predictions]
            eligible[metric].append(pair_hits)
            eligible_hits.append(pair_hits)
            for engine, prediction in zip(ENGINES, predictions):
                counts[metric][engine + "_unavailable"] += not numeric(prediction)
                if metric in DAMAGE:
                    counts[metric][engine + "_zero"] += numeric(prediction) and prediction == 0
            if not all(map(numeric, predictions)):
                continue
            errors = [error(metric, prediction, target) for prediction in predictions]
            paired[metric].append(errors)
            if metric in DAMAGE and numeric(target) and target > 0:
                # Zero predictions remain misses in the hit rate and have no finite fold error.
                factors[metric].append([max(p / target, target / p) if p > 0 else None for p in predictions])
            hits.append([hit for _, hit in errors])
        if hits:
            by_build.append(tuple(map(fmean, zip(*hits))))
        if eligible_hits:
            by_build_eligible.append(tuple(map(fmean, zip(*eligible_hits))))
    result = {"fields": {}}
    if by_build:
        result["build_mean"] = paired_rates(by_build)
    if by_build_eligible:
        result["all_eligible_build_mean"] = paired_rates(by_build_eligible)
    for metric, totals in counts.items():
        field = result["fields"][metric] = dict(totals, n=len(paired[metric]))
        if eligible[metric]:
            cohort = eligible[metric]
            rates = field["all_eligible"] = paired_rates(cohort)
            a, b = map(sum, zip(*cohort))
            rates.update(pobr_hits=a, pob2_hits=b, hits_to_tie=max(0, b - a),
                         pobr_only=sum(x and not y for x, y in cohort),
                         pob2_only=sum(y and not x for x, y in cohort))
        if not field["n"]:
            continue
        field.update(paired_rates([(a[1], b[1]) for a, b in paired[metric]]))
        for engine, errors in zip(ENGINES, zip(*paired[metric])):
            signed = [delta for delta, hit in errors]
            absolute = list(map(abs, signed))
            field[engine] = dict(median_signed=median(signed), median_abs=median(absolute),
                                 p90_abs=percentile(absolute, 0.9))
        for engine, ratios in zip(ENGINES, zip(*factors[metric])):
            positive = [v for v in ratios if v is not None]
            field[engine].update(nonpositive=len(ratios) - len(positive),
                                 median_fold=median(positive) if positive else None,
                                 within_2x_pct=100 * sum(v <= 2 for v in positive) / len(ratios))
    return result


def distribution(values):
    return dict(n=len(values), p50=median(values), p95=percentile(values, 0.95)) if values else {"n": 0}


def speed(rows):
    result = {}
    for key in ("first_ms", "warm_ms"):
        times = []
        for row in rows:
            if row["match"] != "matched" or row.get("failed"):
                continue
            pair = [row[engine][key] for engine in ENGINES]
            if key == "warm_ms":
                if not all(pair):
                    continue
                pair = list(map(median, pair))
            if all(numeric(t) and t > 0 for t in pair):
                times.append(pair)
        result[key] = {engine: distribution([t[i] for t in times]) for i, engine in enumerate(ENGINES)}
        result[key]["pob2_over_pobr"] = distribution([b / a for a, b in times])
        if times:
            data = result[key]
            data["pobr_leads"] = (data["pob2_over_pobr"]["p50"] > 1
                                  and data["pobr"]["p95"] < data["pob2"]["p95"])
    return result


def coverage(rows, engine):
    results = [row[engine] for row in rows if engine in row]
    totals = Counter()
    reasons = Counter()
    for result in results:
        totals.update(result["coverage"])
        reasons.update(result["reasons"].keys())
    return dict(evaluated=len(results), totals=totals, affected_builds=reasons,
                no_unsupported=sum(not (r["coverage"]["unsupported"] or r["coverage"]["ambiguous"])
                                   for r in results),
                clean_import=sum(not (r["coverage"]["unmatched"] or r["coverage"]["import_unsupported"])
                                 for r in results))


def native_summary(rows):
    results = [r for r in rows if "native" in r]
    summary = coverage(rows, "native")
    summary["first_ms"] = distribution([r["native"]["first_ms"] for r in results])
    summary["warm_ms"] = distribution([median(r["native"]["warm_ms"]) for r in results
                                       if r["native"].get("warm_ms")])
    changes = Counter()
    rates = []
    dps_hits = []
    changed = 0
    for row in results:
        hits = []
        drift = False
        for key in PANEL:
            a, b = (value(row, k, key) for k in ("native", "pobr"))
            if "pobr" in row and (numeric(a) != numeric(b) or (numeric(a) and numeric(b) and abs(a - b) > band(key, a))):
                changes[key] += 1
                drift = True
            target = row["labels"]["panel"].get(key)
            if numeric(a) and numeric(target):
                hits.append(error(key, a, target)[1])
        if hits:
            rates.append(fmean(hits))
        changed += drift
        dps = row["labels"].get("api_proxy", {}).get("combined_dps")
        prediction = value(row, "native", "combined_dps")
        if numeric(dps) and numeric(prediction):
            dps_hits.append(error("combined_dps", prediction, dps)[1])
    summary["bridge_changed_builds"] = changed
    summary["bridge_changes"] = changes
    summary["panel"] = dict(n=len(rates), pct=100 * fmean(rates) if rates else None)
    summary["api_proxy"] = dict(n=len(dps_hits), pct=100 * fmean(dps_hits) if dps_hits else None)
    return summary


def summarize(rows):
    summary = dict(builds=len(rows), failures=sum(bool(row.get("failed")) for row in rows),
                   unstable={k: sum(bool(r.get(k, {}).get("unstable")) for r in rows) for k in ENGINES},
                   alignment=Counter(row["match"] for row in rows),
                   dps_status=Counter(row["dps_status"] for row in rows),
                   squire_equipment_lists=sum(bool(row["squire_items"]) for row in rows),
                   squire_detected=sum(row.get("pobr", {}).get("squire", False) for row in rows),
                   non_ascii_items=sum(row.get("non_ascii_items", False) for row in rows),
                   excluded_labels=sum(len(row.get("excluded_labels", [])) for row in rows),
                   pobr=coverage(rows, "pobr"), pob2_evaluated=sum("pob2" in row for row in rows),
                   speed=speed(rows))
    for group in GROUPS:
        summary[group] = agreement(rows, group)
    # Keep label sources separate. The two site interpretations share observations.
    for key in ("build_mean", "all_eligible_build_mean"):
        panel = summary["panel"].get(key)
        if panel:
            panel["pp_to_tie"] = max(0., -panel["delta_pp"])
    if any("native" in row for row in rows):
        summary["native"] = native_summary(rows)
    return summary
