#!/usr/bin/env python3
"""Install one verified PoBR runtime release. No client extraction or data transforms."""

import argparse
from contextlib import contextmanager
import hashlib
import json
from pathlib import Path
import re
import signal
import tempfile
from urllib.error import URLError
from urllib.request import urlopen
import zipfile

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / ".cache/data-import-downloads"
LOCK = ROOT / "pipeline/data.lock.json"
DEST = ROOT / "web/public/data"
STAMP = ROOT / "target/runtime.sha256"
REPO = "ackness/pobr-data"
MAX_ARCHIVE_BYTES = 64 * 1024**2
HEX = re.compile("[a-f0-9]{64}")
SHEET = re.compile(r"art/sheets/[a-zA-Z0-9._-]+\.webp")
FILES = {
    "game-pack.json", "ui-catalog.json", "craft-mods.json", "socketables.json", "art/manifest.json",
    "locale-en.json", "locale-zh-CN.json", "locale-zh-TW.json", "display-zh-CN.json", "display-zh-TW.json",
}
OPTIONAL_FILES = {"trade-catalog.json"}
ALLOWED_FILES = FILES | OPTIONAL_FILES


def version(tag):
    match = re.fullmatch(r"data/([0-9]+(?:\.[0-9]+){4})-([1-9][0-9]*)", tag)
    if not match:
        raise SystemExit("Expected data/<patch>-<revision>")
    return match[1], int(match[2])


def validate_lock(lock):
    if not isinstance(lock, dict) or set(lock) != {"tag", "sha256", "facts_sha256", "bytes"}:
        raise SystemExit("Invalid data lock format")
    tag = lock.get("tag")
    if not isinstance(tag, str):
        raise SystemExit("Expected data/<patch>-<revision>")
    version(tag)
    sha256 = lock.get("sha256")
    facts_sha256 = lock.get("facts_sha256")
    size = lock.get("bytes")
    if not isinstance(sha256, str) or not HEX.fullmatch(sha256):
        raise SystemExit("Invalid data lock sha256")
    if not isinstance(facts_sha256, str) or not HEX.fullmatch(facts_sha256):
        raise SystemExit("Invalid data lock facts_sha256")
    if not isinstance(size, int) or isinstance(size, bool) or not (1 <= size <= MAX_ARCHIVE_BYTES):
        raise SystemExit("Invalid data lock bytes")
    return tag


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
            if (entry.orig_filename != name or (name not in ALLOWED_FILES and not SHEET.fullmatch(name))
                    or entry.external_attr >> 28 not in (0, 8) or not 0 < entry.file_size <= 64 * 1024**2):
                raise SystemExit("Unsafe runtime member")
            path = out / name
            path.parent.mkdir(parents=True, exist_ok=True)
            with path.open("xb") as stream:
                stream.write(z.read(entry))
        art = json.loads((out / "art/manifest.json").read_bytes())
        expected = FILES | (names & OPTIONAL_FILES) | {"art/" + s["file"] for s in art["sheets"].values()}
        if art["game_patch"] != patch or art["realm"] != "international" or not art["sheets"] or names != expected:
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
        if "trade-catalog.json" in names:
            trade_meta = metadata("trade-catalog.json")
            if (
                not isinstance(trade_meta, dict)
                or trade_meta.get("schema_version") != 1
                or trade_meta.get("game_patch") != game["game_patch"]
                or trade_meta.get("realm") != game["realm"]
                or trade_meta.get("facts_sha256") != game["facts_sha256"]
                or not isinstance(trade_meta.get("trade_intl_sha256"), str)
                or not HEX.fullmatch(trade_meta["trade_intl_sha256"])
                or not isinstance(trade_meta.get("trade_cn_sha256"), str)
                or not HEX.fullmatch(trade_meta["trade_cn_sha256"])
            ):
                raise SystemExit("Trade catalog does not match the game pack")
        return game["facts_sha256"]


def installed_digest(root, pin, archive):
    # Bind the verified tree to both the release and the validation rules used to install it.
    digest = hashlib.sha256(Path(__file__).read_bytes())
    info = archive.stat()
    digest.update(json.dumps([pin, info.st_size, info.st_mtime_ns], sort_keys=True).encode())
    remaining = 160 * 1024**2
    for path in sorted(root.rglob("*")):
        rel = path.relative_to(root).as_posix()
        if path.is_symlink():
            raise SystemExit("Unexpected file in generated data directory")
        if path.is_dir() and rel in ("art", "art/sheets"):
            continue
        if not path.is_file() or (rel not in ALLOWED_FILES and not SHEET.fullmatch(rel)):
            raise SystemExit("Unexpected file in generated data directory")
        remaining -= path.stat().st_size
        if remaining < 0:
            raise SystemExit("Oversize generated data directory")
        digest.update(rel.encode() + b"\0")
        with path.open("rb") as stream:
            digest.update(hashlib.file_digest(stream, "sha256").digest())
    return digest.hexdigest().encode()


def _on_sigterm(_signum, _frame):
    raise SystemExit(143)


@contextmanager
def _defer_termination():
    """Defer SIGINT/SIGTERM during directory promotion so cancellation cannot wipe the previous tree."""
    deferred = []
    previous = {}

    def record(signum, _frame):
        deferred.append(signum)

    for sig in (signal.SIGINT, getattr(signal, "SIGTERM", None)):
        if sig is None:
            continue
        try:
            previous[sig] = signal.signal(sig, record)
        except ValueError:
            break
    try:
        yield
    finally:
        for sig, handler in previous.items():
            signal.signal(sig, handler)
    if deferred:
        raise SystemExit(128 + deferred[0])


def install(lock, offline=False, adopt=False, force=False):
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
            archive.write_bytes(download(tag, f"pobr-runtime-{patch}-{rev}.zip", MAX_ARCHIVE_BYTES))
        if archive.is_symlink() or not archive.is_file() or archive.stat().st_size > MAX_ARCHIVE_BYTES:
            raise SystemExit("Invalid runtime cache entry")
        with archive.open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != sha:
                raise SystemExit("Data checksum mismatch")
        if DEST.exists():
            current = installed_digest(DEST, lock, archive)
            if not (adopt or force) and archive == cached and STAMP.is_file() and STAMP.read_bytes() == current:
                print(f"Verified cached runtime {tag}")
                return
        out = stage / "data"
        facts = unpack(archive, out, patch)
        pin = {"tag": tag, "sha256": sha, "bytes": archive.stat().st_size, "facts_sha256": facts}
        if not adopt and pin != lock:
            raise SystemExit("Runtime lock mismatch")
        (stage / "stamp").write_bytes(installed_digest(out, pin, archive))
        STAMP.parent.mkdir(parents=True, exist_ok=True)
        if archive != cached:
            archive.replace(cached)
        # Keep the last working tree intact until the complete download has passed verification.
        with _defer_termination():
            if DEST.exists():
                DEST.rename(stage / "previous")
            try:
                out.rename(DEST)
                (stage / "stamp").replace(STAMP)
                if adopt:
                    (stage / "lock").write_text(json.dumps(pin, indent=2) + "\n")
                    (stage / "lock").replace(LOCK)
            except BaseException:
                if DEST.exists():
                    DEST.rename(out)
                if (stage / "previous").exists():
                    (stage / "previous").rename(DEST)
                raise
    print(f"Installed {tag} from {REPO} ({pin['bytes']} bytes)")


if __name__ == "__main__":
    if hasattr(signal, "SIGTERM"):
        signal.signal(signal.SIGTERM, _on_sigterm)
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--offline", action="store_true", help="use only a matching cached archive")
    modes.add_argument("--adopt", metavar="TAG", help="prepare a newer published data lock for review")
    parser.add_argument("--force", action="store_true", help="unpack and validate even a verified installation")
    args = parser.parse_args()
    live = json.loads(LOCK.read_bytes())
    if args.adopt and args.adopt != live["tag"]:
        install(published(args.adopt, live["tag"]), adopt=True)
    else:
        install(live, offline=args.offline, force=args.force or bool(args.adopt))
