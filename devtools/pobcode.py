"""PoB2 build code decoding and XML metadata extraction.

URL-safe Base64(zlib(XML)) decoding matches pobr-build::decode_pob_code
(tolerant padding, zlib inflate).
"""
import base64
import re
import xml.etree.ElementTree as ET
import zlib


MAX_DECODED_BYTES = 16 * 1024 * 1024


def _decompress_limited(compressed: bytes, max_bytes: int, wbits: int) -> bytes:
    decompressor = zlib.decompressobj(wbits)
    data = decompressor.decompress(compressed, max_bytes + 1)
    if len(data) > max_bytes:
        raise ValueError(f"decoded PoB build exceeds {max_bytes} bytes")
    tail = decompressor.flush(max_bytes + 1 - len(data))
    if len(data) + len(tail) > max_bytes:
        raise ValueError(f"decoded PoB build exceeds {max_bytes} bytes")
    if not decompressor.eof or decompressor.unconsumed_tail:
        raise ValueError("decoded PoB build is truncated or exceeds maximum size")
    return data + tail


def decode_pob_code(code: str, *, max_bytes: int = MAX_DECODED_BYTES) -> bytes:
    """Decode a PoB build code (URL-safe or standard Base64 of zlib/raw-deflate XML)."""
    cleaned = "".join(code.split()).replace("+", "-").replace("/", "_").rstrip("=")
    compressed = base64.urlsafe_b64decode(cleaned + "=" * (-len(cleaned) % 4))
    try:
        return _decompress_limited(compressed, max_bytes, zlib.MAX_WBITS)
    except zlib.error:
        return _decompress_limited(compressed, max_bytes, -zlib.MAX_WBITS)


def decode_pob_xml(code: str, *, max_bytes: int = MAX_DECODED_BYTES) -> str:
    """Decode a PoB build code directly to UTF-8 XML text."""
    return decode_pob_code(code, max_bytes=max_bytes).decode("utf-8")


def encode_pob_code(xml: str | bytes) -> str:
    """Encode PoB XML to a URL-safe Base64(zlib(XML)) build code."""
    raw = xml.encode("utf-8") if isinstance(xml, str) else xml
    return base64.urlsafe_b64encode(zlib.compress(raw)).decode("ascii")


def export_tree_version(root):
    tree = root.find("Tree")
    specs = tree.findall("Spec") if tree is not None else []
    active = int(tree.get("activeSpec", "1")) - 1 if specs else -1
    version = specs[active].get("treeVersion", "") if 0 <= active < len(specs) else ""
    if not re.fullmatch(r"\d+(?:_\d+)+", version):
        raise ValueError("export has no usable game tree version")
    return version


def extract_meta(xml_bytes: bytes) -> dict:
    root = ET.fromstring(xml_bytes)
    build = root.find("Build")
    if build is None:
        raise ValueError("no <Build> element")

    meta = {
        "character": {
            "class": build.get("className"),
            "ascendancy": build.get("ascendClassName"),
            "level": int(build.get("level", "0")),
        },
        "pob": {
            "target_version": build.get("targetVersion"),
            "main_socket_group": int(build.get("mainSocketGroup", "0")),
        },
    }

    # Skill groups (Skill elements inside the active SkillSet)
    skills_el = root.find("Skills")
    groups = []
    main_skill = None
    if skills_el is not None:
        active_set_id = skills_el.get("activeSkillSet", "1")
        skill_set = None
        for ss in skills_el.findall("SkillSet"):
            if ss.get("id") == active_set_id:
                skill_set = ss
                break
        if skill_set is None:
            skill_set = skills_el.find("SkillSet")
        if skill_set is not None:
            for idx, sk in enumerate(skill_set.findall("Skill"), start=1):
                gems = [
                    {
                        "name": g.get("nameSpec"),
                        "skill_id": g.get("skillId"),
                        "level": int(g.get("level", "0")),
                        "quality": int(g.get("quality", "0")),
                        "enabled": g.get("enabled") == "true",
                    }
                    for g in sk.findall("Gem")
                ]
                group = {
                    "index": idx,
                    "enabled": sk.get("enabled") == "true",
                    "main_active_skill": sk.get("mainActiveSkill"),
                    "gems": gems,
                }
                groups.append(group)
            msg = meta["pob"]["main_socket_group"]
            if 1 <= msg <= len(groups):
                g = groups[msg - 1]
                try:
                    mas = int(g["main_active_skill"] or "1")
                except ValueError:
                    mas = 1
                # mainActiveSkill indexes non-support gems; poe.ninja exports put active gems
                # first, so take the mas-th non-SupportGem name as the main skill.
                actives = [
                    gem["name"]
                    for gem in g["gems"]
                    if gem["skill_id"] and not gem["skill_id"].startswith("Support")
                ]
                if actives:
                    main_skill = actives[min(max(1, mas), len(actives)) - 1]
    meta["character"]["main_skill"] = main_skill
    meta["skill_groups"] = groups

    # All PlayerStat entries (golden PoB values for test assertions)
    stats = {}
    for ps in build.findall("PlayerStat"):
        name, value = ps.get("stat"), ps.get("value")
        try:
            stats[name] = float(value)
        except (TypeError, ValueError):
            stats[name] = value
    meta["player_stats"] = stats

    # Item count (coarse sanity summary)
    items_el = root.find("Items")
    meta["item_count"] = len(items_el.findall("Item")) if items_el is not None else 0
    return meta
