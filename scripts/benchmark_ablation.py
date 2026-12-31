"""One-item-line counterfactuals for shared PoB XML. Never expose raw item text."""

import base64
from collections import defaultdict
from hashlib import sha256
import json
import re
from xml.etree import ElementTree as ET
import zlib

# Item-line ordinals and the global packet counter change when a line is removed.
ORDINAL = re.compile(rb'("instance_id":"import_(?:item|squire|named_legacy)_\d+)_\d+(?:_\d+)?(?="|_reflected")')
CARRIED = ("counts_corrupted_item", "augments")


def fingerprint(build):
    # Preserve the owner, order, rolls, provenance, item state, skill, scenario and diagnostics.
    packets = build.get("packets", [])
    positions = {p["instance_id"]: i for i, p in enumerate(packets)}
    normalized = []
    for packet in packets:
        meta = packet.get("provenance", {})
        if rolls := meta.get("rolls"):
            # Item bonuses update display previews. Compare original rolls and recompute the previews.
            slots = [dict(s, value=v) for s, v in zip(packet["slots"], rolls, strict=True)]
            meta = {k: v for k, v in meta.items() if k != "rolls"}
            packet = dict(packet, slots=slots, provenance=meta)
        if refs := meta.get("reflection"):
            # Keep the exact link to the original roll, even across renumbering.
            packet = dict(packet, provenance=dict(meta, reflection=[positions.get(k, k) for k in refs]))
        normalized.append(packet)
    data = json.dumps(dict(build, packets=normalized), sort_keys=True, separators=(",", ":"), allow_nan=False).encode()
    return sha256(ORDINAL.sub(rb"\1", data)).digest()


def without(build, target):
    """Remove exactly one occurrence. Keep item-level state attached to its owner."""
    if "reason" in target:
        issues = [i for i in build["import_unsupported"] if i is not target]
        return dict(build, import_unsupported=issues), "diagnostic"
    if any(p is target for p in build["packets"]):
        remaining = [p for p in build["packets"] if p is not target
                     and target["instance_id"] not in p.get("provenance", {}).get("reflection", [])]
        reflected = len(remaining) + 1 != len(build["packets"])
        meta = target.get("provenance", {})
        carried = {k: meta[k] for k in CARRIED if k in meta}
        variant = dict(build, packets=remaining)
        if not carried:
            return variant, "reflected" if reflected else "packet"
        owner = target["instance_id"].rsplit("_", 2)[0] + "_"
        for index, packet in enumerate(remaining):
            if packet["instance_id"].startswith(owner):
                remaining[index] = dict(packet, provenance=dict(packet["provenance"], **carried))
                for j, copy in enumerate(remaining):
                    refs = copy.get("provenance", {}).get("reflection")
                    if refs and refs[1] == packet["instance_id"]:
                        remaining[j] = dict(copy, provenance=dict(copy["provenance"], **carried))
                return variant, "carried"
        # Removing the last packet would also discard the item's augments or corruption.
        return variant, "coupled"
    jewels = [[node, [p for p in group if p is not target]] for node, group in build["socketed_jewels"]]
    return dict(build, socketed_jewels=jewels), "socket"


def candidate_edits(raw, used):
    lines = raw.splitlines()
    for pos, line in enumerate(lines):
        match = re.fullmatch(r"Implicits:\s*(\d+)", line.strip())
        if match:
            break
    else:
        return
    first = pos + 1
    count = int(match[1])
    boundary = first + count
    for width in range(1, 5):
        for start in range(first, len(lines) - width + 1):
            end = start + width
            if start < boundary < end or not lines[start].strip():
                continue
            positions = list(range(start, end))
            if not used.isdisjoint(positions):
                continue
            changed = lines[:start] + lines[end:]
            if start < boundary:
                changed[pos] = f"Implicits: {count - width}"
            yield positions, "\n".join(changed)

    # Exporters can sort fragments of one modifier around other tagged explicit rolls.
    fragments = [i for i in range(boundary, len(lines)) if i not in used
                 and lines[i].strip() and not lines[i].lstrip().startswith("{")]
    if 2 <= len(fragments) <= 4 and fragments[-1] - fragments[0] + 1 > len(fragments):
        yield fragments, "\n".join(line for i, line in enumerate(lines) if i not in fragments)


def inline_rolls(item):
    """Drop positional overrides only on a self-contained, editable item."""
    ranges = item.findall("ModRange")
    if not ranges:
        return True
    # A legacy-only range cannot be recovered from its ordinal after a deletion.
    for line in (item.text or "").splitlines():
        if re.search(r"\(-?\d+(?:\.\d+)?--?\d+(?:\.\d+)?\)", line):
            match = re.search(r"\{range:(\d+(?:\.\d+)?)\}", line)
            if not match or not 0 <= float(match[1]) <= 1:
                return False
    for child in ranges:
        item.remove(child)
    return True


def isolate(xml, expected, import_code):
    """Only accept raw edits that re-import as the precomputed single-deletion state."""
    root = ET.fromstring(xml)
    items = defaultdict(list)
    for item in root.findall("Items/Item"):
        items[item.get("id")].append(item)
    for owner, targets in expected.items():
        if len(items[owner]) != 1:
            continue
        item = items[owner][0]
        # Restrict normalization to the edited item. Other items keep their original XML.
        children = list(item)
        if not inline_rolls(item):
            continue
        original = item.text or ""
        used = set()
        for positions, text in candidate_edits(original, used):
            if not targets:
                break
            item.text = text
            data = ET.tostring(root, encoding="utf-8")
            item.text = original
            if len(data) > 4 * 1024**2:
                continue
            code = base64.urlsafe_b64encode(zlib.compress(data, 1)).decode()
            if len(code) > 512 * 1024:
                continue
            doc = import_code(code)
            if doc is None:
                continue
            key = fingerprint(doc["build"])
            if key not in targets:
                continue
            # Identically rolled duplicates share the same semantic deletion, once per line.
            index = targets[key].pop(0)
            if not targets[key]:
                del targets[key]
            used.update(positions)
            yield index, doc, data, positions
        item[:] = children
