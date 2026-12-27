#!/usr/bin/env python3
"""Verify the three published inputs before handing them to the pack compiler."""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys
import tempfile
from urllib.error import URLError
from urllib.request import urlopen
import zipfile

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / ".cache/data-import-downloads"
LIVE = ROOT / "pipeline/data.lock.json"
REVIEW = ROOT / "pipeline/data.lock.v3.json"
ART = ROOT / "web/art.lock.json"


def download(url, limit):
    try:
        with urlopen(url, timeout=90) as response:
            if response.status != 200 or response.headers.get("cf-mitigated") == "challenge":
                raise SystemExit("Blocked input download")
            data = response.read(limit + 1)
    except (URLError, TimeoutError) as error:
        raise SystemExit(f"Input download failed ({getattr(error, 'code', 'network error')})") from None
    if len(data) > limit:
        raise SystemExit("Oversize download")
    return data


def identity(kind, patch, tag):
    if not re.fullmatch(r"[0-9]+(?:\.[0-9]+)+[a-z]?", patch) or not re.fullmatch(
            re.escape(f"{kind}/{patch}-") + r"[1-9][0-9]*", tag):
        raise SystemExit(f"Invalid {kind} patch or tag")
    repo = "ackness/poe2-zh-cn-stats" if kind == "locale" else "ackness/repoe"
    name = f"pobr-locale-{patch}.zip" if kind == "locale" else f"repoe-{kind}-{patch}.zip"
    url = f"https://github.com/{repo}/releases/download/{tag}/{name}"
    return dict(repository=repo, tag=tag, asset=name, url=url)


def published(kind, patch, tag):
    source = identity(kind, patch, tag)
    api = f"https://api.github.com/repos/{source['repository']}/releases/tags/{tag.replace('/', '%2F')}"
    release = json.loads(download(api, 4 * 1024**2))
    if release["draft"] or release["prerelease"] or not release["published_at"] or release["tag_name"] != tag:
        raise SystemExit("Expected a published owner release")
    asset = next(a for a in release["assets"] if a["name"] == source["asset"] and a["state"] == "uploaded")
    sums = download(source["url"].rsplit("/", 1)[0] + "/SHA256SUMS", 256 * 1024).decode()
    digest, = re.findall(r"^([a-f0-9]{64}) [ *]" + re.escape(source["asset"]) + "$", sums, re.M)
    if asset.get("digest") and asset["digest"] != "sha256:" + digest:
        raise SystemExit("Release digest differs from SHA256SUMS")
    return dict(source, bytes=asset["size"], sha256=digest)


def load(kind, source, target, offline):
    expected = identity(kind, target["game_patch"], source["tag"])
    digest, size = source["sha256"], source["bytes"]
    if (source != dict(expected, sha256=digest, bytes=size)
            or not re.fullmatch("[a-f0-9]{64}", digest) or not 0 < size <= 256 * 1024**2):
        raise SystemExit(f"Invalid {kind} lock")

    def verify(path):
        if path.is_symlink() or path.stat().st_size != size:
            raise SystemExit(f"Invalid {kind} archive size or link")
        with path.open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != digest:
                raise SystemExit(f"Invalid {kind} checksum")

    archive = CACHE / digest
    if not archive.exists():
        if offline:
            raise SystemExit(f"Missing cached {kind} input for {tag}")
        CACHE.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=CACHE) as tmp:
            path = Path(tmp) / source["asset"]
            path.write_bytes(download(source["url"], size))
            verify(path)
            path.replace(archive)
    else:
        verify(archive)

    with zipfile.ZipFile(archive) as z:
        if sum(x.file_size for x in z.infolist()) > 2 * 1024**3:
            raise SystemExit(f"Oversize {kind} archive")
        for entry in z.infolist():
            rel = PurePosixPath(entry.filename)
            if (rel.is_absolute() or ".." in rel.parts or "\\" in entry.filename or ":" in entry.filename
                    or entry.external_attr >> 28 not in (0, 8) or entry.file_size > 256 * 1024**2):
                raise SystemExit(f"Unsafe {kind} member")
        name = "art-manifest.json" if kind == "art" else "manifest.json"
        if len(set(z.namelist())) != len(z.infolist()) or z.getinfo(name).file_size > 16 * 1024**2:
            raise SystemExit(f"Invalid {kind} directory")
        doc = json.loads(z.read(name))
        if any(doc.get("target", doc).get(k) != v for k, v in target.items()):
            raise SystemExit(f"Wrong {kind} game, patch or realm")
    return archive, doc


def unpack_art(archive, manifest, out):
    (out / "sheets").mkdir(parents=True)
    with zipfile.ZipFile(archive) as z:
        for sheet in manifest["sheets"].values():
            name = sheet["file"]
            if not re.fullmatch(r"sheets/[a-zA-Z0-9._-]+\.webp", name):
                raise SystemExit("Unexpected atlas path")
            data = z.read(name)
            if len(data) != sheet["bytes"] or hashlib.sha256(data).hexdigest() != sheet["sha256"]:
                raise SystemExit("Invalid atlas sheet")
            (out / name).write_bytes(data)
            sheet["url"] = "/data/art/" + name
    (out / "manifest.json").write_text(json.dumps(manifest, separators=(",", ":")), encoding="utf-8")


def check_order(old, new):
    def patch(lock):
        value = lock["target"]["game_patch"]
        return tuple(map(int, re.findall(r"[0-9]+", value))), value.lstrip("0123456789.")

    if patch(new) < patch(old):
        raise SystemExit("Cannot downgrade the game patch")
    if patch(new) == patch(old):
        for kind, before in old["inputs"].items():
            after = new["inputs"][kind]
            if before != after and int(after["tag"].split("-")[-1]) <= int(before["tag"].split("-")[-1]):
                raise SystemExit(f"Cannot move or downgrade {kind}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--offline", action="store_true", help="use only the verified download cache")
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--review", nargs=3, metavar=("PATCH", "FACTS_TAG", "LOCALE_TAG"))
    modes.add_argument("--check-review", action="store_true")
    modes.add_argument("--adopt", metavar="ART_TAG")
    opts = parser.parse_args()
    if opts.offline and (opts.review or opts.adopt):
        parser.error("Resolving published releases needs network access")
    live = lock = json.loads(LIVE.read_bytes())
    art = json.loads(ART.read_bytes())
    if opts.review:
        patch, facts, locale = opts.review
        lock = dict(live, target=dict(live["target"], game_patch=patch), inputs={
            "facts": published("facts", patch, facts), "locale": published("locale", patch, locale)})
        if REVIEW.exists():
            check_order(json.loads(REVIEW.read_bytes()), lock)
    elif opts.adopt or opts.check_review:
        lock = json.loads(REVIEW.read_bytes())
    target = lock["target"]
    patch = target["game_patch"]
    if (lock["schema"] != "pobr-data-lock/v3" or lock["locale"] != "zh-CN"
            or target != dict(game="poe2", realm="international", game_patch=patch)
            or set(lock["inputs"]) != {"facts", "locale"}):
        raise SystemExit("Expected an international PoE 2 facts and locale pair")
    check_order(live, lock)
    inputs = lock["inputs"]
    facts, _ = load("facts", inputs["facts"], target, opts.offline)
    locale, doc = load("locale", inputs["locale"], target, opts.offline)
    if doc["source"]["facts"]["sha256"] != inputs["facts"]["sha256"]:
        raise SystemExit("Locale built from different facts")
    review = opts.review or opts.check_review
    if not review:
        if opts.adopt:
            art = dict(art, target=target, release=published("art", patch, opts.adopt))
        if art["schema"] != "pobr-art-lock/v1" or art["target"] != target:
            raise SystemExit("Data and art locks must target the same patch")
        atlas, manifest = load("art", art["release"], target, opts.offline)
    dest = ROOT / "web/public/data"
    with tempfile.TemporaryDirectory(dir=CACHE) as tmp:
        out = Path(tmp)
        args = [ROOT / "target/release/pobr-pack", "--facts", facts, "--sha256", inputs["facts"]["sha256"],
                "--out", out / "game-pack.json", "--ui-catalog", out / "ui-catalog.json"]
        for lang in ("en", "zh-CN", "zh-TW"):
            args.extend(["--locale", f"{lang}:{out}/locale-{lang}.json"])
        subprocess.run(args, cwd=ROOT, check=True)
        subprocess.run([sys.executable, "-I", "web/scripts/build-catalogs.py", facts, locale, out],
                       cwd=ROOT, check=True)
        if review:
            if opts.review and live != lock:
                REVIEW.write_text(json.dumps(lock, indent=2) + "\n")
            return
        unpack_art(atlas, manifest, out / "art")
        # Promote only after all inputs and derived files have been verified.
        for path in out.rglob("*"):
            target = dest / path.relative_to(out)
            if target.is_symlink() or not target.resolve().is_relative_to(ROOT / "web/public"):
                raise SystemExit("Unexpected output link")
            if path.is_file():
                target.parent.mkdir(parents=True, exist_ok=True)
                path.replace(target)
    if opts.adopt:
        ART.write_text(json.dumps(art, indent=2) + "\n")
        REVIEW.replace(LIVE)


if __name__ == "__main__":
    main()
