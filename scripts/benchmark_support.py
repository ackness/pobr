"""PoBR source evidence in one evaluated build. A traced source is not proof of correct math."""

from collections import Counter, defaultdict
from hashlib import sha256
import math
import re
from statistics import fmean

CATEGORIES = ("affix", "support", "skill", "jewel", "unique")
# Prefer explicit problems to positive evidence from a different part of a composite.
PRIORITY = ("decode_gap", "rule_gap", "ambiguous", "deferred", "missing_input", "projection_gap",
            "inapplicable", "partial", "untraced", "no_packet", "structural", "traced", "routed", "conditional")
ROUTED = {"equipment_defence", "displayed_defence", "equipment_effect", "equipment_slot", "reflected_ring",
          "sceptre_spirit", "gem_bonus", "buff_effect", "buff_link", "granted_buff", "banner_maximum",
          "jewel_sockets", "jewel_affinity", "jewel_radius", "jewel_anoint"}


def issue_state(reason):
    if reason.startswith("missing_scenario_input:"):
        return "missing_input"
    if reason == "inapplicable_support":
        return "inapplicable"
    if reason.startswith("ambiguous_"):
        return "ambiguous"
    if reason.startswith(("unknown_", "unmatched_")):
        return "decode_gap"
    return "rule_gap"


def signature(parts):
    # Avoid exposing character-controlled text or item names in reports.
    return sha256("\0".join(parts).encode()).hexdigest()[:24]


def equipped_items(doc):
    build, meta = doc["build"], doc["meta"]
    # Count one decoded modifier packet, even when it emits several native stats.
    items = defaultdict(list)
    packets = list(build.get("packets", []))
    for _, jewels in build.get("socketed_jewels", []):
        packets.extend(jewels)
    for packet in packets:
        instance = packet["instance_id"]
        match = re.fullmatch(r"import_item_(\d+)_\d+_\d+", instance)
        if match:
            items[match[1]].append(packet)
    unmatched = defaultdict(list)
    for issue in build.get("import_unsupported", []):
        if issue["reason"] in ("unmatched_item_line", "ambiguous_item_line"):
            match = re.fullmatch(r"import_item_(\d+)_\d+", issue["instance_id"])
            if match:
                unmatched[match[1]].append(issue)

    for slot, item in meta.get("slotItemIds", {}).items():
        if slot.startswith("Squire "):
            continue
        raw = meta.get("vaultItems", {}).get(item, "").strip().splitlines()
        jewel = slot.startswith("Jewel ") or " Jewel Socket " in slot
        unique = len(raw) >= 2 and raw[0].strip() == "Rarity: UNIQUE"
        kind = "jewel" if jewel else "unique" if unique else None
        name = signature(raw[1:3]) if unique else None
        equipped = True
        if slot.startswith("Weapon "):
            group = 2 if " Swap" in slot else 3 if " Set 3" in slot else 1
            equipped = group == meta["activeWeaponSet"]
        if slot.startswith("Jewel "):
            equipped = slot[6:].isdigit() and int(slot[6:]) in build.get("allocated_passives", [])
        yield slot, item, kind, name, equipped, items[item], unmatched[item]


def observe(doc, result, catalog, bridge=None):
    build, meta = doc["build"], doc["meta"]
    gate, sources = result["coverage_gate"], result.get("source_stats", {})
    routes = result.get("source_routes", {})
    problems = defaultdict(set)
    for entry in gate["unsupported"]:
        problems[entry["instance_id"]].add(issue_state(entry["reason"]))
    for entry in gate.get("excluded", []):
        problems[entry["instance_id"]].add("deferred")
    inactive = defaultdict(Counter)
    for entry in gate.get("inactive", []):
        instance = entry["instance_id"]
        inactive[instance][entry["stat_id"]] += 1
        problems[instance].add("conditional")
    for instance in gate["ambiguous"]:
        problems[instance].add("ambiguous")

    def evidence(instance):
        states = set(problems.get(instance, ()))
        if instance in inactive:
            # A surviving packet may contain only rolls without an eligible recipient.
            slots = Counter(s["stat_id"] for s in sources.get(instance, []))
            if slots - inactive[instance]:
                states.add("partial")
        elif sources.get(instance):
            states.add("traced")
        for route in routes.get(instance, ()):
            if route["kind"] in ("missing_spirit", "needs_input"):
                states.add("missing_input")
            elif route["kind"] in ("requires_grant", "outside_projection", "granted_only", "unplanted_banner"):
                states.add("conditional")
            elif route["kind"] in ROUTED:
                states.add("partial" if instance in inactive else "routed")
        return states

    observed = {k: [] for k in CATEGORIES}

    def record(kind, key, states):
        state = next((s for s in PRIORITY if s in states), "untraced")
        observed[kind].append([key, state])
        return state

    gem_states = defaultdict(set)
    for instance in sources.keys() | problems.keys() | routes.keys():
        parts = instance.split(":")
        if len(parts) < 2:
            continue
        if parts[0] in ("active_skill", "active_buff", "active_buff_q", "meta_link", "skill"):
            key = ("skill", parts[1])
        elif parts[0] == "buff_support" and len(parts) == 3:
            key = (parts[1], parts[2])
        elif parts[0] in ("linked_support", "support", "trigger_support", "linked_support_lv"):
            key = ("main", parts[-1])
        else:
            continue
        gem_states[key].update(evidence(instance))
    selected = (result.get("skill_level") or build.get("skill_level") or [None])[0]
    if selected and result.get("active_skill_stats"):
        gem_states["skill", selected].add("traced")
    for skill, stats in result.get("buff_stats", {}).items():
        if stats:
            gem_states["skill", skill].add("traced")

    weapon = meta["activeWeaponSet"]
    buffs = {skill for skill, _ in build.get("active_buffs", [])}
    buff_links = {tuple(link) for link in build.get("active_buff_supports", [])}
    for index, group in enumerate(meta["skillGroups"], 1):
        active = group["enabled"] and (not group.get("sets") or group["sets"][weapon - 1])
        main = index == meta["mainSocketGroup"]
        hosts = [g["skillId"] for g in group["gems"] if g["enabled"] and not g["isSupport"]]
        for gem in group["gems"]:
            skill = gem["skillId"]
            kind = "support" if gem["isSupport"] else "skill"
            known = catalog.get(skill) == kind
            key = skill if known else None
            if not active or not gem["enabled"]:
                observed[kind].append([key, "inactive"])
                continue
            if not known:
                record(kind, None, {"decode_gap"})
                continue
            if kind == "skill":
                examined = main and skill == selected or skill in buffs
                states = gem_states["skill", skill] if examined else set()
            else:
                states = set(gem_states["main", skill]) if main else set()
                examined = main or any((host, skill) in buff_links for host in hosts)
                for host in hosts:
                    states.update(gem_states[host, skill])
            if not examined and not states:
                observed[kind].append([key, "not_selected"])
            else:
                record(kind, key, states)

    for slot, item, kind, name, equipped, packets, issues in equipped_items(doc):
        if not equipped:
            if kind:
                observed[kind].append([name, "inactive"])
            continue
        states = set(problems.get("slot_base:" + item, ()))
        states.update(problems.get("slot_mismatch:" + item, ()))
        for suffix in ("corrupted", "augments", "spirit"):
            states.update(problems.get(f"import_item_{item}_{suffix}", ()))
        if slot.startswith("Jewel "):
            node = slot[6:]
            states.update(problems.get(f"socket_jewel_base:{node}:{item}", ()))
            states.update(problems.get(f"socket_jewel_item:{node}", ()))
            states.update(problems.get(f"socket_jewel_dup:{node}:{item}", ()))
            states.update(problems.get(f"socket_jewel_item_dup:{node}:{item}", ()))
            states.update(evidence(f"socket_jewel:{node}"))
            states.update(problems.get(f"radius_jewel:{node}", ()))
            for key, issues_here in problems.items():
                if key == f"socket_jewel_anoint:{node}" or key.startswith(f"socket_jewel_anoint:{node}:"):
                    states.update(issues_here)
            gap = (bridge or {}).get("jewelInputs", {}).get(node)
            if gap:
                states.add(gap)
            if not packets and not states:
                raw = meta.get("vaultItems", {}).get(item, "")
                if re.search(r"(?m)^Passives in Radius of .+ can be Allocated\s+without being connected to your tree\s*$", raw):
                    states.add("structural")
        for packet in packets:
            instance = packet["instance_id"]
            stats = sorted(s["stat_id"] for s in packet["slots"])
            states.add(record("affix", signature(stats) if stats else None, evidence(instance)))
        for issue in issues:
            states.add(record("affix", None, {issue_state(issue["reason"])}))
        if kind:
            if states & {"untraced", "conditional"} and states & {"traced", "routed"}:
                states.add("partial")
            # A composite needs every observed child to be direct for a direct trace.
            if "routed" in states:
                states.discard("traced")
            # Rare jewels lack a canonical unique identity. Do not equate random names.
            record(kind, name, states or {"no_packet"})
    return observed


HOST_METRICS = {
    "ProlongedDurationSupportPlayerTwo": "duration_seconds",
    "SupportMagnifiedAreaPlayerTwo": "area_mult",
    "SupportCooldownRecoveryPlayerTwo": "cooldown_recovery_mult",
}


def host_response(host, support, first, second):
    """Keep resolved gem parameters separate from numerical changes on the same actor."""
    def gem(report):
        matches = [r for key, routes in report.get("source_routes", {}).items()
                   if key.startswith(f"active_buff:{host}:") for r in routes if r["kind"] == "buff_gem"]
        return matches[0] if len(matches) == 1 else None

    start, end = gem(first), gem(second)
    if first.get("skill_level") != second.get("skill_level") or (
            start and end and start["target"] != end["target"]):
        return dict(status="unaligned")
    links = first.get("source_routes", {}).get(f"buff_support:{host}:{support}", [])
    for route in links:
        if route["kind"] in ("unplanted_banner", "outside_projection"):
            return dict(status=route["kind"])
    if not start or not end:
        return dict(status="unavailable")
    targets = {r["target"] for r in links if r["kind"] == "buff_link"}
    if len(targets) > 1:
        return dict(status="unaligned")
    target = next(iter(targets), start["target"])
    a, b = (report.get("buff_stats", {}).get(target, {}) for report in (first, second))
    changed = {k: [a[k], b[k]] for k in sorted(a.keys() & b.keys())
               if not math.isclose(a[k], b[k], abs_tol=1e-8)}
    params = {k: [start[k], end[k]] for k in ("level", "quality") if start[k] != end[k]}
    if changed:
        status = "output_changed"
    elif params:
        status = "gem_only"
    elif a.keys() != b.keys():
        status = "availability_only"
    else:
        status = "unchanged" if a else "unavailable"
    return dict(status=status, target=target, gem=params, changed=changed)


def probe_links(build, result, observed, evaluate, *, responses=None):
    """Isolate a single buff link while keeping global socket counts and gear fixed."""
    links = build.get("active_buff_supports", [])
    counts = Counter(key for key, _ in observed["support"])
    hosts = Counter(s for _, s in links)
    eligible = {key for key, state in observed["support"]
                if state in ("untraced", "routed", "missing_input", "conditional")
                and (key in HOST_METRICS or responses is not None)
                and counts[key] == hosts[key] == 1 and key not in build.get("linked_supports", [])}
    checks = []
    for i, (host, key) in enumerate(links):
        if key not in eligible:
            continue
        variant = dict(build, active_buff_supports=links[:i] + links[i+1:])
        other = evaluate(variant)
        if responses is not None:
            responses.append(dict(host=host, support=key, **host_response(host, key, result, other)))
        if key not in HOST_METRICS:
            continue
        metric = HOST_METRICS[key]
        a = result.get("buff_stats", {}).get(host, {}).get(metric)
        b = other.get("buff_stats", {}).get(host, {}).get(metric)
        if other.get("skill_level") != result.get("skill_level"):
            status = "unaligned"
        elif a is None or b is None:
            status = "unavailable"
        else:
            status = "unchanged" if math.isclose(a, b, abs_tol=1e-8) else "changed"
        checks.append(dict(host=host, support=key, metric=metric, with_link=a, without_link=b, status=status))
    return checks


def inventory_overlap(rows, cases):
    """Measure which observed identities have at least one test, independent of its outcome."""
    tested = defaultdict(set)
    for case in cases:
        kind = case.category
        if kind in ("support", "skill"):
            tested[kind].add(case.subject)
        elif kind == "affix":
            tested[kind].add(signature([case.subject]))
        else:
            for value in case.after.values():
                if isinstance(value, str) and value.startswith("Rarity: UNIQUE\n"):
                    tested[kind].add(signature(value.splitlines()[1:3]))
    overlap = {}
    for kind in CATEGORIES:
        observed = Counter(key for row in rows for key, state in row.get("support", {}).get(kind, [])
                           if key and state != "inactive")
        common = observed.keys() & tested[kind]
        overlap[kind] = dict(observed_types=len(observed), tested_types=len(common),
                             identified_occurrences=observed.total(),
                             tested_occurrences=sum(observed[key] for key in common))
    return overlap


def summary(rows):
    results = {}
    outside = ("inactive", "inapplicable", "not_selected")
    for kind in CATEGORIES:
        types = defaultdict(list)
        counts = Counter()
        for row in rows:
            for key, state in row.get("support", {}).get(kind, []):
                counts[state] += 1
                if key and state not in outside:
                    types[key].append(state)
        n = counts.total() - sum(counts[s] for s in outside)
        enabled = counts.total() - counts["inactive"]

        def type_mean(included):
            if types:
                return 100 * fmean(fmean(s in included for s in group) for group in types.values())

        results[kind] = dict(counts=counts, enabled=enabled, eligible=n,
                             scope_pct=100 * n / enabled if enabled else None,
                             traced_pct=100 * counts["traced"] / n if n else None,
                             located_pct=100 * (counts["traced"] + counts["routed"]) / n if n else None,
                             identified_types=len(types),
                             type_mean_pct=type_mean({"traced"}),
                             located_type_mean_pct=type_mean({"traced", "routed"}),
                             unidentified=n - sum(map(len, types.values())))
        if kind in ("affix", "support", "skill"):
            # Packet signatures and catalogue IDs prove decoding, not effect execution.
            identified = sum(bool(key) and state != "inactive" for row in rows
                             for key, state in row.get("support", {}).get(kind, []))
            results[kind].update(identified=identified,
                                 identified_pct=100 * identified / enabled if enabled else None)
    report = dict(evaluated=sum("support" in row for row in rows), categories=results)
    if any("route_counts" in row for row in rows):
        counts = Counter()
        for row in rows:
            counts.update(row.get("route_counts", {}))
        report["route_counts"] = counts
    if any("link_checks" in row for row in rows):
        report["link_checks"] = Counter(c["status"] for row in rows for c in row.get("link_checks", []))
    if any("link_responses" in row for row in rows):
        report["link_responses"] = Counter(c["status"] for row in rows for c in row.get("link_responses", []))
    return report
