#!/usr/bin/env python3
"""Install one verified PoBR runtime release. No client extraction or data transforms."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import tempfile
from urllib.error import URLError
from urllib.request import urlopen
import zipfile

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / ".cache/data-import-downloads"
LOCK = ROOT / "pipeline/data.lock.json"
DEST = ROOT / "web/public/data"
REPO = "ackness/pobr-data"
HEX = re.compile("[a-f0-9]{64}")
SHEET = re.compile(r"art/sheets/[a-zA-Z0-9._-]+\.webp")
FILES = {
    "game-pack.json", "ui-catalog.json", "craft-mods.json", "socketables.json", "art/manifest.json",
    "locale-en.json", "locale-zh-CN.json", "locale-zh-TW.json", "display-zh-CN.json", "display-zh-TW.json",
}


def version(tag):
    match = re.fullmatch(r"data/([0-9]+(?:\.[0-9]+){4})-([1-9][0-9]*)", tag)
    if not match:
        raise SystemExit("Expected data/<patch>-<revision>")
    return match[1], int(match[2])


def download(tag, name, limit):
    url = f"https://github.com/{REPO}/releases/download/{tag}/{name}"
    try:
        with urlopen(url, timeout=90) as response:
            if response.status != 200 or response.headers.get("cf-mitigated"):
                raise SystemExit("Blocked data download")
            data = response.read(limit + 1)
    except (URLError, TimeoutError) as error:
        raise SystemExit(f"Data download failed ({getattr(error, 'code', 'network error')})") from None
    if len(data) > limit:
        raise SystemExit("Oversize download")
    return data


def published(tag, current):
    patch, seq = version(tag)
    old, rev = version(current)
    if (*map(int, patch.split(".")), seq) <= (*map(int, old.split(".")), rev):
        raise SystemExit("Expected a newer patch or revision")
    filename = f"pobr-runtime-{patch}-{seq}.zip"
    text = download(tag, "SHA256SUMS", 4096).decode("ascii")
    match = re.fullmatch(r"([a-f0-9]{64})  " + re.escape(filename) + r"\n?", text)
    if not match:
        raise SystemExit("Unexpected release checksum list")
    return {"tag": tag, "sha256": match[1]}


def unpack(archive, out, patch):
    with zipfile.ZipFile(archive) as z:
        names = set(z.namelist())
        if (len(names) != len(z.infolist()) or not FILES <= names or len(names) > 1024
                or sum(x.file_size for x in z.infolist()) > 160 * 1024**2):
            raise SystemExit("Invalid runtime archive directory")
        for entry in z.infolist():
            name = entry.filename
            if (entry.orig_filename != name or (name not in FILES and not SHEET.fullmatch(name))
                    or entry.external_attr >> 28 not in (0, 8) or not 0 < entry.file_size <= 64 * 1024**2):
                raise SystemExit("Unsafe runtime member")
            path = out / name
            path.parent.mkdir(parents=True, exist_ok=True)
            with path.open("xb") as stream:
                stream.write(z.read(entry))
        art = json.loads((out / "art/manifest.json").read_bytes())
        if (art["game_patch"] != patch or art["realm"] != "international" or not art["sheets"]
                or names != FILES | {"art/" + s["file"] for s in art["sheets"].values()}):
            raise SystemExit("Invalid atlas")
        def metadata(name):
            return json.loads((out / name).read_bytes())["meta"]

        game = metadata("game-pack.json")
        if (game["game_patch"] != patch or game["realm"] != "international" or game["schema_version"] != 18
                or not HEX.fullmatch(game["facts_sha256"]) or metadata("ui-catalog.json") != dict(game, schema_version=1)):
            raise SystemExit("Unexpected runtime identity")
        for lang in ("en", "zh-CN", "zh-TW"):
            if metadata(f"locale-{lang}.json") != dict(game, schema_version=2, lang=lang):
                raise SystemExit("Locale does not match the game pack")
        return game["facts_sha256"]


def install(lock, offline=False, adopt=False):
    tag, sha = lock["tag"], lock["sha256"]
    patch, rev = version(tag)
    if not HEX.fullmatch(sha):
        raise SystemExit("Invalid runtime digest")
    if DEST.is_symlink() or DEST.resolve() != DEST:
        raise SystemExit("Unexpected runtime directory link")
    CACHE.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=CACHE) as temp:
        stage = Path(temp)
        cached = CACHE / sha
        archive = cached
        if not cached.exists():
            if offline:
                raise SystemExit(f"Missing cached runtime for {tag}")
            archive = stage / "download.zip"
            archive.write_bytes(download(tag, f"pobr-runtime-{patch}-{rev}.zip", 64 * 1024**2))
        if archive.is_symlink() or not archive.is_file() or archive.stat().st_size > 64 * 1024**2:
            raise SystemExit("Invalid runtime cache entry")
        with archive.open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != sha:
                raise SystemExit("Data checksum mismatch")
        out = stage / "data"
        facts = unpack(archive, out, patch)
        pin = {"tag": tag, "sha256": sha, "bytes": archive.stat().st_size, "facts_sha256": facts}
        if not adopt and pin != lock:
            raise SystemExit("Runtime lock mismatch")
        if archive != cached:
            archive.replace(cached)
        # Keep the last working tree intact until the complete download has passed verification.
        if DEST.exists():
            for old in DEST.rglob("*"):
                rel = old.relative_to(DEST).as_posix()
                if old.is_symlink() or (old.is_file() and rel not in FILES and not SHEET.fullmatch(rel)):
                    raise SystemExit("Unexpected file in generated data directory")
            DEST.rename(stage / "previous")
        try:
            out.rename(DEST)
            if adopt:
                (stage / "lock").write_text(json.dumps(pin, indent=2) + "\n")
                (stage / "lock").replace(LOCK)
        except OSError:
            if DEST.exists():
                DEST.rename(out)
            if (stage / "previous").exists():
                (stage / "previous").rename(DEST)
            raise
    print(f"Installed {tag} from {REPO} ({pin['bytes']} bytes)")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--offline", action="store_true", help="use only a matching cached archive")
    modes.add_argument("--adopt", metavar="TAG", help="prepare a newer published data lock for review")
    args = parser.parse_args()
    live = json.loads(LOCK.read_bytes())
    if args.adopt and args.adopt != live["tag"]:
        install(published(args.adopt, live["tag"]), adopt=True)
    else:
        install(live, offline=args.offline)
