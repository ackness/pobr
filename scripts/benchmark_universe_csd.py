"""Full 3-locale CSD round-trip synthesis, grading, and cross-locale parity auditing."""

from collections import Counter, defaultdict
import math
import re

LOCALES = ("en", "zh-CN", "zh-TW")
PLACEHOLDER_RE = re.compile(r"\{(\d*)(?::([^}]*))?\}")
DEFENCE_KEYS = ("armour", "evasion", "energy_shield", "physical_damage_reduction", "block", "ward")
HISTORIC_OVERRIDE_STATS = frozenset({
    "local_historic_jewel_override_1_conquored_notable_to_passive_hash_1",
    "local_historic_jewel_override_1_conquored_notable_to_passive_hash_2",
})


def strip_poe_brackets(text):
    """Mirror PoBR's normalize_text bracket stripping, terminating unclosed `[` at newline or `[`."""
    text = text.replace("\\n", "\n")
    out, i, n = [], 0, len(text)
    while i < n:
        if text[i] == "[":
            i += 1
            buf = []
            while i < n and text[i] not in ("]", "\n", "["):
                buf.append(text[i])
                i += 1
            if i < n and text[i] == "]":
                i += 1
            out.append("".join(buf).rsplit("|", 1)[-1])
        else:
            out.append(text[i])
            i += 1
    return "".join(out)


def condition_matches(cond_str, value):
    """Mirror clipboard.rs condition_matches for validating quantized rendered values."""
    token = (cond_str or "#").strip()
    if token in ("#", ""):
        return True
    if token == "!0":
        return value != 0.0
    if "|" in token:
        lo_s, hi_s = token.split("|", 1)
        if lo_s not in ("", "#"):
            try:
                if value < float(lo_s):
                    return False
            except ValueError:
                pass
        if hi_s not in ("", "#"):
            try:
                if value > float(hi_s):
                    return False
            except ValueError:
                pass
        return True
    try:
        return abs(value - float(token)) <= 1e-9
    except ValueError:
        return True


def pick_condition_value(cond_str, unit=None):
    """Pick a deterministic finite native value satisfying cond_str, scale-aligned when unconstrained."""
    cond = (cond_str or "#").strip()
    scale, offset = unit if unit else (1.0, 0.0)
    if cond in ("#", "", "!0"):
        if scale < 0:
            return offset - 17.0 * abs(scale)
        return offset + 17.0 * abs(scale) if scale != 1.0 else 17.0
    if "|" in cond:
        lo_s, hi_s = cond.split("|", 1)
        lo = None if lo_s in ("", "#") else float(lo_s)
        hi = None if hi_s in ("", "#") else float(hi_s)
        target_pos = offset + 17.0 * abs(scale) if scale > 0 else offset - 17.0 * abs(scale)
        if lo is not None and hi is not None:
            for cand in (target_pos, 17.0, -17.0):
                if lo <= cand <= hi:
                    return cand
            return (lo + hi) / 2.0
        if lo is not None:
            return max(lo, target_pos if target_pos >= lo else 17.0)
        if hi is not None:
            return min(hi, target_pos if target_pos <= hi else -17.0)
        return target_pos
    try:
        return float(cond)
    except ValueError:
        return 17.0


def infer_csd_slot(expected, local_map):
    any_local = any(local_map.get(sid, False) for sid, _ in expected)
    if any("flask" in sid for sid, _ in expected):
        return "flask"
    if any("charm" in sid for sid, _ in expected):
        return "charm"
    if any("jewel" in sid for sid, _ in expected):
        return "jewel"
    if any_local and any(k in sid for sid, _ in expected for k in DEFENCE_KEYS):
        return "armour"
    return "weapon_main" if any_local else "jewellery"


def render_csd_branch(ids, branch, local_map, spec_gem, historic_notable=None):
    """Render one CSD branch to concrete clipboard text and expected (stat_id, native_value) pairs."""
    tpl = branch["template"]
    conds = branch.get("conditions", [])
    units = branch.get("units", [])
    spec_key, spec_name = spec_gem
    natives = []
    for i, sid in enumerate(ids):
        if sid == "unique_jewel_specific_skill_level_+_skill_id":
            natives.append(float(spec_key))
            continue
        if historic_notable is not None and sid in HISTORIC_OVERRIDE_STATS:
            natives.append(float(historic_notable[0]))
            continue
        cond = conds[i] if i < len(conds) else "#"
        unit = units[i] if i < len(units) else (1.0, 0.0)
        val = pick_condition_value(cond, unit)
        if val == 0.0 and cond not in ("0", "0|0"):
            val = 1.0
        natives.append(val)

    used, auto_idx, bad = set(), [0], [False]
    rendered_natives = list(natives)

    def replace(match):
        idx_s, fmt = match.group(1), match.group(2) or ""
        idx = int(idx_s) if idx_s else auto_idx[0]
        auto_idx[0] += 1
        if idx >= len(ids):
            bad[0] = True
            return "0"
        used.add(idx)
        if ids[idx] == "unique_jewel_specific_skill_level_+_skill_id":
            return spec_name
        if historic_notable is not None and ids[idx] in HISTORIC_OVERRIDE_STATS:
            return historic_notable[1]
        scale, offset = units[idx] if idx < len(units) else (1.0, 0.0)
        if scale == 0.0:
            bad[0] = True
            return "0"
        disp = (natives[idx] - offset) / scale
        sign = "+" if fmt.startswith("+") and disp >= 0 else ""
        if abs(disp - round(disp)) < 1e-9:
            num = f"{int(round(disp))}"
        else:
            num = f"{disp:.2f}".rstrip("0").rstrip(".")
        # Align expected native value to the rendered 2-decimal text when still inside the branch condition.
        quantized = float(num) * scale + offset
        cond = conds[idx] if idx < len(conds) else "#"
        if condition_matches(cond, quantized):
            rendered_natives[idx] = quantized
        return sign + num

    rendered = PLACEHOLDER_RE.sub(replace, tpl)
    if bad[0]:
        return None
    plain = strip_poe_brackets(rendered)
    expected = []
    for i, sid in enumerate(ids):
        if i in used:
            expected.append((sid, rendered_natives[i]))
            continue
        cond = conds[i] if i < len(conds) else None
        if cond in ("0", "0|0"):
            continue
        if cond is not None:
            try:
                expected.append((sid, float(cond)))
                continue
            except ValueError:
                pass
        if not used:
            expected.append((sid, 1.0))
    if not expected:
        return None
    return plain, expected, infer_csd_slot(expected, local_map)


def grade_csd_decode(expected, dec):
    status = dec.get("status")
    exp_ids = [sid for sid, _ in expected]
    exp_vals = [val for _, val in expected]
    if status == "unmatched":
        return "unmatched"
    if status == "ambiguous":
        cand_ids = [c["stat_ids"] for c in dec.get("candidates", [])]
        return "ambiguous_contains_expected" if exp_ids in cand_ids else "ambiguous_missing_expected"
    got_ids = dec.get("stat_ids", [])
    got_vals = [s["value"] for s in dec.get("slots", [])]
    if got_ids == exp_ids:
        if len(got_vals) == len(exp_vals) and all(
            math.isclose(a, b, abs_tol=0.05, rel_tol=1e-3) for a, b in zip(got_vals, exp_vals)
        ):
            return "exact"
        return "wrong_value"
    return "reordered_ids" if sorted(got_ids) == sorted(exp_ids) else "wrong_stat_id"


def audit_csd(cli, pack, locales, local_map, reachable_stats):
    """Full 3-locale CSD round-trip fuzzer separating DNT-UNUSED and player-reachable subsets."""
    spec_gem_key, spec_gem_id = next(iter(pack["specific_gems"].items()))
    base_name_fallback = next(b["name"] for b in pack["base_items"] if b["id"] == spec_gem_id)
    historic_passives = [
        p for p in pack.get("passives", [])
        if p.get("is_notable") and p.get("id", "").startswith("AbyssJewelHistoricOverrideNotable_") and p.get("name")
    ]
    per_locale = {}
    rec_outcomes_by_lang = {}

    for lang in LOCALES:
        lp = locales[lang]
        spec_name = lp.get("base_items", {}).get(spec_gem_id) or base_name_fallback
        lp_passives = lp.get("passives", {})
        name_counts = Counter(lp_passives.get(p["id"]) or p["name"] for p in historic_passives)
        historic_notable = next(
            ((p["graph_id"], lp_passives.get(p["id"]) or p["name"])
             for p in historic_passives if name_counts[lp_passives.get(p["id"]) or p["name"]] == 1),
            None,
        )
        counts_all, counts_player = Counter(), Counter()
        dnt_unused = unbalanced_brackets = 0
        double_newline_raw_ok = double_newline_compact_ok = double_newline_total = 0
        single_by_slot, multi = defaultdict(list), []
        occ_counter = Counter()
        rec_outcomes = defaultdict(list)
        rec_is_player = {}

        for rec in lp.get("csd", []):
            ids = rec["ids"]
            ids_t = tuple(ids)
            rec_key = (ids_t, occ_counter[ids_t])
            occ_counter[ids_t] += 1
            is_player = any(sid in reachable_stats for sid in ids)
            rec_is_player[rec_key] = is_player
            for br in rec.get("branches", []):
                tpl = br["template"]
                if "DNT-UNUSED" in tpl:
                    dnt_unused += 1
                    continue
                if tpl.count("[") != tpl.count("]"):
                    unbalanced_brackets += 1
                rendered = render_csd_branch(
                    ids, br, local_map, (spec_gem_key, spec_name), historic_notable=historic_notable
                )
                if rendered is None:
                    counts_all["skipped_render"] += 1
                    continue
                plain, expected, slot = rendered
                if not plain.strip() or plain.strip().startswith("--------"):
                    counts_all["skipped_empty"] += 1
                    continue
                has_nn = "\n\n" in plain
                if "\n" in plain:
                    multi.append((rec_key, plain, expected, slot, is_player, has_nn))
                else:
                    single_by_slot[slot].append((rec_key, plain.strip(), expected, slot, is_player))

        def record(rec_key, is_player, outcome):
            counts_all[outcome] += 1
            if is_player:
                counts_player[outcome] += 1
            rec_outcomes[rec_key].append(outcome)

        for slot, items in single_by_slot.items():
            for i in range(0, len(items), 120):
                chunk = items[i : i + 120]
                decs = cli("decode_item", text="\n--------\n".join(x[1] for x in chunk), locale=lang, slot=slot)
                if len(decs) == len(chunk):
                    for item, dec in zip(chunk, decs):
                        record(item[0], item[4], grade_csd_decode(item[2], dec))
                else:
                    for item in chunk:
                        dec = cli("decode_item", text=item[1], locale=lang, slot=slot)
                        outcome = grade_csd_decode(item[2], dec[0]) if len(dec) == 1 else "multiline_split"
                        record(item[0], item[4], outcome)

        for rec_key, plain, expected, slot, is_player, has_nn in multi:
            dec = cli("decode_item", text=plain, locale=lang, slot=slot)
            outcome = grade_csd_decode(expected, dec[0]) if len(dec) == 1 else "multiline_split"
            record(rec_key, is_player, outcome)
            if has_nn:
                double_newline_total += 1
                if outcome == "exact":
                    double_newline_raw_ok += 1
                compact_dec = cli("decode_item", text=plain.replace("\n\n", "\n"), locale=lang, slot=slot)
                if len(compact_dec) == 1 and grade_csd_decode(expected, compact_dec[0]) == "exact":
                    double_newline_compact_ok += 1

        tested_all = sum(v for k, v in counts_all.items() if not k.startswith("skipped_"))
        tested_player = sum(counts_player.values())
        per_locale[lang] = dict(
            tested=tested_all,
            dnt_unused=dnt_unused,
            exact=counts_all["exact"],
            exact_pct=round(100.0 * counts_all["exact"] / tested_all, 3) if tested_all else 0.0,
            counts=dict(sorted(counts_all.items())),
            player_reachable=dict(
                tested=tested_player,
                exact=counts_player["exact"],
                exact_pct=round(100.0 * counts_player["exact"] / tested_player, 3) if tested_player else 0.0,
                counts=dict(sorted(counts_player.items())),
            ),
            unbalanced_brackets_in_source=unbalanced_brackets,
            double_newline=dict(total=double_newline_total, raw_exact=double_newline_raw_ok,
                                compact_exact=double_newline_compact_ok),
        )
        rec_outcomes_by_lang[lang] = (rec_outcomes, rec_is_player)

    # Record-level cross-locale parity (preserving duplicate-ID records and avoiding EN pluralization noise).
    en_recs, en_player = rec_outcomes_by_lang["en"]
    severity = ("unmatched", "multiline_split", "wrong_stat_id", "wrong_value",
                "ambiguous_missing_expected", "ambiguous_contains_expected", "reordered_ids")
    parity = {}
    for lang in ("zh-CN", "zh-TW"):
        other_recs, _ = rec_outcomes_by_lang[lang]
        div_all, div_player = Counter(), Counter()
        for rec_key, outcomes in en_recs.items():
            if not outcomes or not all(o == "exact" for o in outcomes):
                continue
            is_player = en_player.get(rec_key, False)
            other = other_recs.get(rec_key)
            if not other:
                div_all["missing"] += 1
                if is_player:
                    div_player["missing"] += 1
                continue
            non_exact = [o for o in other if o != "exact"]
            if non_exact:
                worst = next((s for s in severity if s in non_exact), non_exact[0])
                div_all[worst] += 1
                if is_player:
                    div_player[worst] += 1
        parity[lang] = dict(all=dict(sorted(div_all.items())), player_reachable=dict(sorted(div_player.items())))
    return dict(locales=per_locale, en_exact_parity=parity)
