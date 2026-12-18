#!/usr/bin/env python3
"""Create or update a lock-only v3 review PR from published facts/locale Releases.

Verifies published ``facts/<patch>-<n>`` and ``locale/<patch>-<m>`` GitHub
Releases directly (never trusting event payloads alone), prevents downgrades
against ``master`` and open automation PRs, invokes ``patch:sync --prepare-pr``
(preferring ``mise run patch:sync`` for ``devtools`` integration compatibility),
applies ``data-lock.patch`` in an isolated detached worktree, enforces that ONLY
``pipeline/data.lock.v3.json`` changes (never touching ``pipeline/data.lock.json``),
and pushes/opens the PR with ``POBR_PATCH_PR_TOKEN`` so ``pr.yml`` actually runs.
"""

import argparse
import base64
from datetime import UTC, datetime
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import uuid

from . import ROOT
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from pipeline.imports.data_imports import REPOSITORY as REPOSITORY_RE, parse_sums, regular, require, sha
from pipeline.runtime import data_bundle as bundle
from pipeline.runtime import v3_lock


REPOSITORY = "ackness/pobr"
REVIEW_LOCK = "pipeline/data.lock.v3.json"
ACTIVE_LOCK = "pipeline/data.lock.json"
BRANCH_PREFIX = "automation/patch-sync/"
DEFAULT_BASE_BRANCH = "master"
DEFAULT_REMOTE = "origin"
DEFAULT_TOKEN_ENV = "POBR_PATCH_PR_TOKEN"
OPEN_PR_LIST_LIMIT = 200
BOT_NAME = "github-actions[bot]"
BOT_EMAIL = "41898282+github-actions[bot]@users.noreply.github.com"

OWNER_TAG_RES = {
    "facts": re.compile(r"facts/([0-9]+\.[0-9]+(?:\.[0-9]+(?:\.[0-9]+)*[a-z]?)?)-([1-9][0-9]*)"),
    "locale": re.compile(r"locale/([0-9]+\.[0-9]+(?:\.[0-9]+(?:\.[0-9]+)*[a-z]?)?)-([1-9][0-9]*)"),
}
OWNER_ASSET_TEMPLATES = {
    "facts": "repoe-facts-{patch}.zip",
    "locale": "pobr-locale-{patch}.zip",
}


def patch_tuple(patch):
    require(isinstance(patch, str) and bool(v3_lock.PATCH_RE.fullmatch(patch)), f"Invalid patch: {patch!r}")
    suffix = patch[-1] if patch[-1].isascii() and patch[-1].islower() else ""
    numeric = patch[:-1] if suffix else patch
    return (tuple(int(part) for part in numeric.split(".")), suffix)

def parse_owner_tag(kind, tag, *, expected_patch=None):
    require(kind in OWNER_TAG_RES, f"Unknown owner kind: {kind!r}")
    require(isinstance(tag, str), f"Invalid {kind} tag: {tag!r}")
    match = OWNER_TAG_RES[kind].fullmatch(tag)
    require(match is not None, f"Expected a published {kind}/<patch>-<n> tag, got {tag!r}")
    patch, seq = match.group(1), int(match.group(2))
    require(bool(v3_lock.PATCH_RE.fullmatch(patch)), f"Invalid patch in {kind} tag: {tag!r}")
    if expected_patch is not None:
        require(patch == expected_patch, f"{kind} tag {tag!r} disagrees with patch {expected_patch!r}")
    return patch, seq, OWNER_ASSET_TEMPLATES[kind].format(patch=patch)


def lock_order_from_doc(doc):
    """Return ``(patch_tuple, facts_seq, locale_seq, patch)`` for a formal v3 lock."""
    patch = v3_lock.validate(doc, allow_candidate=False)
    _, facts_seq, _ = parse_owner_tag("facts", doc["inputs"]["facts"]["tag"], expected_patch=patch)
    _, locale_seq, _ = parse_owner_tag("locale", doc["inputs"]["locale"]["tag"], expected_patch=patch)
    return patch_tuple(patch), facts_seq, locale_seq, patch


def compare_against_existing(target_patch, target_facts_seq, target_locale_seq, existing_doc, label):
    """Return a skip reason string if target would downgrade ``existing_doc``, else None."""
    old_patch_key, old_facts_seq, old_locale_seq, old_patch = lock_order_from_doc(existing_doc)
    new_patch_key = patch_tuple(target_patch)
    if new_patch_key < old_patch_key:
        return (
            f"skipped-older-than-{label}",
            f"skipping patch {target_patch}: {label} already tracks newer patch {old_patch}",
        )
    if new_patch_key == old_patch_key and (target_facts_seq < old_facts_seq or target_locale_seq < old_locale_seq):
        return (
            f"skipped-downgrade-vs-{label}",
            f"skipping ({target_patch}: facts-{target_facts_seq}, locale-{target_locale_seq}): "
            f"{label} already tracks newer sequence (facts-{old_facts_seq}, locale-{old_locale_seq})",
        )
    return None


def default_runner(root=ROOT):
    def run(command, *, cwd=None, env=None, input_bytes=None):
        return subprocess.run(
            command,
            cwd=root if cwd is None else cwd,
            env=env,
            input=input_bytes,
            capture_output=True,
            check=False,
        )

    return run


def resolve_patch_sync_command(root):
    """Prefer `mise run patch:sync`, falling back to `python3 -B -m devtools patch:sync`."""
    if shutil.which("mise"):
        return ["mise", "run", "patch:sync", "--"]
    return [sys.executable, "-B", "-m", "devtools", "patch:sync"]


def list_published_owner_releases(run, kind, patch, *, env=None):
    owner = v3_lock.OWNERS[kind]
    listed = run(
        [
            "gh",
            "api",
            "--paginate",
            f"repos/{owner}/releases",
            "--jq",
            ".[] | {tag_name,draft,prerelease,published_at,assets:[.assets[].name]}",
        ],
        env=env,
    )
    require(
        listed.returncode == 0,
        f"Cannot list Releases on {owner}: {listed.stderr.decode(errors='replace').strip()}",
    )
    text = listed.stdout.decode("utf-8").strip()
    matches = {}
    if not text:
        return matches
    pattern = OWNER_TAG_RES[kind]
    for line in text.splitlines():
        row = bundle.decode(line.encode("utf-8"))
        if (
            not isinstance(row, dict)
            or row.get("draft") is not False
            or row.get("prerelease") is not False
            or not isinstance(row.get("published_at"), str)
            or not row["published_at"]
        ):
            continue
        tag = row.get("tag_name")
        match = pattern.fullmatch(tag) if isinstance(tag, str) else None
        if not match or match.group(1) != patch:
            continue
        seq = int(match.group(2))
        require(seq not in matches, f"Duplicate published Release on {owner}: {tag}")
        matches[seq] = tag
    return matches


def verify_published_owner_release(run, kind, tag, patch, *, env=None):
    """Independently verify that an owner Release is published (non-draft, non-prerelease) with matching SHA256SUMS."""
    owner = v3_lock.OWNERS[kind]
    _, seq, expected_asset = parse_owner_tag(kind, tag, expected_patch=patch)
    view = run(
        [
            "gh",
            "release",
            "view",
            tag,
            "--repo",
            owner,
            "--json",
            "tagName,isDraft,isPrerelease,publishedAt,assets",
        ],
        env=env,
    )
    require(
        view.returncode == 0,
        f"Cannot verify Release {owner}@{tag}: {view.stderr.decode(errors='replace').strip()}",
    )
    meta = bundle.decode(view.stdout)
    require(isinstance(meta, dict) and meta.get("tagName") == tag, f"Invalid Release metadata for {owner}@{tag}")
    require(
        meta.get("isDraft") is False
        and meta.get("isPrerelease") is False
        and isinstance(meta.get("publishedAt"), str)
        and bool(meta["publishedAt"]),
        f"{owner}@{tag} is not a published non-draft, non-prerelease Release",
    )
    assets = meta.get("assets")
    require(isinstance(assets, list), f"Invalid assets list for {owner}@{tag}")
    by_name = {item["name"]: item for item in assets if isinstance(item, dict) and isinstance(item.get("name"), str)}
    asset_meta = by_name.get(expected_asset)
    sums_meta = by_name.get("SHA256SUMS")
    require(
        asset_meta is not None
        and asset_meta.get("state") == "uploaded"
        and type(asset_meta.get("size")) is int
        and asset_meta["size"] > 0,
        f"{owner}@{tag} is missing uploaded asset {expected_asset}",
    )
    require(
        sums_meta is not None
        and sums_meta.get("state") == "uploaded"
        and type(sums_meta.get("size")) is int
        and sums_meta["size"] > 0,
        f"{owner}@{tag} is missing uploaded SHA256SUMS",
    )

    sums_res = run(
        [
            "gh",
            "release",
            "download",
            tag,
            "--repo",
            owner,
            "--pattern",
            "SHA256SUMS",
            "--output",
            "-",
        ],
        env=env,
    )
    require(
        sums_res.returncode == 0,
        f"Cannot download SHA256SUMS for {owner}@{tag}: {sums_res.stderr.decode(errors='replace').strip()}",
    )
    sums = parse_sums(sums_res.stdout)
    asset_sha = sums.get(expected_asset)
    require(
        isinstance(asset_sha, str) and bool(v3_lock.HEX64_RE.fullmatch(asset_sha)),
        f"{owner}@{tag} SHA256SUMS does not list {expected_asset}",
    )
    digest = asset_meta.get("digest")
    require(
        not digest or digest == f"sha256:{asset_sha}",
        f"{owner}@{tag} {expected_asset} digest {digest!r} differs from SHA256SUMS {asset_sha}",
    )
    return {
        "kind": kind,
        "repository": owner,
        "tag": tag,
        "patch": patch,
        "sequence": seq,
        "asset": expected_asset,
        "bytes": asset_meta["size"],
        "sha256": asset_sha,
    }


def _git_out(run, root, *args, env=None, allow_fail=False):
    proc = run(["git", *args], cwd=root, env=env)
    if proc.returncode != 0:
        if allow_fail:
            return None
        raise ValueError(f"git {' '.join(args)} failed: {proc.stderr.decode(errors='replace').strip()}")
    return proc.stdout


def _read_lock_from_ref(run, root, ref, *, env=None):
    raw = _git_out(run, root, "show", f"{ref}:{REVIEW_LOCK}", env=env, allow_fail=True)
    if raw is None:
        return None, None
    doc = bundle.decode(raw)
    v3_lock.validate(doc, allow_candidate=False)
    return doc, raw


def _read_active_v3_lock_from_ref(run, root, ref, *, env=None):
    raw = _git_out(run, root, "show", f"{ref}:pipeline/data.lock.json", env=env, allow_fail=True)
    if raw is None:
        return None
    doc = bundle.decode(raw)
    if not isinstance(doc, dict) or doc.get("schema") != v3_lock.SCHEMA:
        return None
    v3_lock.validate_active(doc)
    return doc


def _resolve_base_commit(run, root, remote, base_branch, *, env=None):
    for ref in (f"refs/remotes/{remote}/{base_branch}", f"refs/heads/{base_branch}", "HEAD"):
        out = _git_out(run, root, "rev-parse", "--quiet", "--verify", f"{ref}^{{commit}}", env=env, allow_fail=True)
        if out:
            return ref, out.decode("utf-8").strip()
    raise ValueError(f"Cannot resolve base branch {base_branch!r} in {root}")


def _list_open_prs(run, repository, base_branch, *, env=None):
    proc = run(
        [
            "gh",
            "pr",
            "list",
            "--repo",
            repository,
            "--state",
            "open",
            "--base",
            base_branch,
            "--limit",
            str(OPEN_PR_LIST_LIMIT),
            "--json",
            "number,headRefName,url,title,isCrossRepository,headRepositoryOwner",
        ],
        env=env,
    )
    require(
        proc.returncode == 0,
        f"Cannot list open PRs on {repository}: {proc.stderr.decode(errors='replace').strip()}",
    )
    rows = bundle.decode(proc.stdout or b"[]")
    require(isinstance(rows, list), f"Invalid PR list response from {repository}")
    return rows


def _is_same_repo_pr(pr, repo_owner):
    """Return True only for a PR whose head branch belongs to ``repo_owner``'s repository."""
    if not isinstance(pr, dict) or pr.get("isCrossRepository") is not False:
        return False
    head_owner = pr.get("headRepositoryOwner")
    if not isinstance(head_owner, dict):
        return False
    login = head_owner.get("login")
    return isinstance(login, str) and bool(login) and login.casefold() == repo_owner.casefold()


def _remote_branch_sha(run, root, remote, branch, *, env=None):
    out = _git_out(run, root, "ls-remote", "--heads", remote, f"refs/heads/{branch}", env=env)
    text = out.decode("utf-8").strip()
    if not text:
        return None
    first = text.splitlines()[0].split()[0]
    require(bool(v3_lock.HEX40_RE.fullmatch(first)), f"Unexpected remote branch SHA: {first!r}")
    return first


def _git_push_env(run, root, remote, token, base_env):
    """Attach HTTP auth via env only for https://github.com/ remotes so tokens never hit argv or disk."""
    env = dict(base_env)
    url_raw = _git_out(run, root, "remote", "get-url", remote, env=base_env, allow_fail=True)
    url = url_raw.decode("utf-8").strip() if url_raw else ""
    if url.startswith("https://github.com/"):
        basic = base64.b64encode(f"x-access-token:{token}".encode("utf-8")).decode("ascii")
        env["GIT_CONFIG_COUNT"] = "1"
        env["GIT_CONFIG_KEY_0"] = "http.https://github.com/.extraheader"
        env["GIT_CONFIG_VALUE_0"] = f"AUTHORIZATION: basic {basic}"
    env["GIT_TERMINAL_PROMPT"] = "0"
    return env


def sync_pr(
    *,
    root=ROOT,
    patch,
    facts=None,
    locale=None,
    repository=REPOSITORY,
    remote=DEFAULT_REMOTE,
    base_branch=DEFAULT_BASE_BRANCH,
    branch=None,
    out=None,
    cache=None,
    pobr_pack=None,
    compat_seed=None,
    compat_seed_repo=None,
    offline=False,
    trusted_lock=None,
    dry_run=False,
    token_env=DEFAULT_TOKEN_ENV,
    patch_sync_cmd=None,
    runner=None,
    environ=None,
):
    root = v3_lock.safe_path(root)
    run = runner or default_runner(root)
    env_map = dict(os.environ if environ is None else environ)
    # Pop the write token immediately so read-only git/gh calls and patch:sync never inherit it.
    pr_token = env_map.pop(token_env, "").strip()
    require(isinstance(repository, str) and bool(REPOSITORY_RE.fullmatch(repository)), f"Invalid --repository: {repository!r}")
    repo_owner = repository.split("/", 1)[0]
    require(isinstance(patch, str) and bool(v3_lock.PATCH_RE.fullmatch(patch)), f"Invalid --patch: {patch!r}")

    target_branch = branch or f"{BRANCH_PREFIX}{patch}"
    require(
        re.fullmatch(r"[A-Za-z0-9._/-]+", target_branch) is not None
        and ".." not in target_branch
        and not target_branch.startswith("/")
        and not target_branch.endswith("/"),
        f"Invalid target branch name: {target_branch!r}",
    )

    # 1. Verify published owner Releases and guard against stale sequences.
    facts_releases = list_published_owner_releases(run, "facts", patch, env=env_map)
    require(facts_releases, f"No published non-draft facts/{patch}-<n> Release found on {v3_lock.OWNERS['facts']}")
    max_facts_seq = max(facts_releases)
    if facts is None:
        facts_tag = facts_releases[max_facts_seq]
        facts_seq = max_facts_seq
    else:
        _, facts_seq, _ = parse_owner_tag("facts", facts, expected_patch=patch)
        facts_tag = facts
        if max_facts_seq > facts_seq:
            return {
                "action": "skipped-stale-facts",
                "changed": False,
                "patch": patch,
                "facts": facts_tag,
                "latest_facts": facts_releases[max_facts_seq],
                "note": f"skipping stale {facts_tag}: newer published {facts_releases[max_facts_seq]} already exists",
            }
    verified_facts = verify_published_owner_release(run, "facts", facts_tag, patch, env=env_map)

    locale_releases = list_published_owner_releases(run, "locale", patch, env=env_map)
    require(locale_releases, f"No published non-draft locale/{patch}-<m> Release found on {v3_lock.OWNERS['locale']}")
    max_locale_seq = max(locale_releases)
    if locale is None:
        locale_tag = locale_releases[max_locale_seq]
        locale_seq = max_locale_seq
    else:
        _, locale_seq, _ = parse_owner_tag("locale", locale, expected_patch=patch)
        locale_tag = locale
        if max_locale_seq > locale_seq:
            return {
                "action": "skipped-stale-locale",
                "changed": False,
                "patch": patch,
                "facts": facts_tag,
                "locale": locale_tag,
                "latest_locale": locale_releases[max_locale_seq],
                "note": f"skipping stale {locale_tag}: newer published {locale_releases[max_locale_seq]} already exists",
            }
    verified_locale = verify_published_owner_release(run, "locale", locale_tag, patch, env=env_map)

    # 2. Prevent downgrades against base branch (review and adopted locks) and open automation PRs.
    base_ref, base_commit = _resolve_base_commit(run, root, remote, base_branch, env=env_map)
    base_lock_doc, _ = _read_lock_from_ref(run, root, base_commit, env=env_map)
    if base_lock_doc is not None:
        downgrade = compare_against_existing(patch, facts_seq, locale_seq, base_lock_doc, "base")
        if downgrade is not None:
            action, note = downgrade
            return {"action": action, "changed": False, "patch": patch, "facts": facts_tag, "locale": locale_tag, "note": note}
    active_lock_doc = _read_active_v3_lock_from_ref(run, root, base_commit, env=env_map)
    if active_lock_doc is not None:
        downgrade = compare_against_existing(patch, facts_seq, locale_seq, active_lock_doc, "active")
        if downgrade is not None:
            action, note = downgrade
            return {"action": action, "changed": False, "patch": patch, "facts": facts_tag, "locale": locale_tag, "note": note}

    open_prs = _list_open_prs(run, repository, base_branch, env=env_map)
    same_repo_prs = [pr for pr in open_prs if _is_same_repo_pr(pr, repo_owner)]
    matching_prs = [pr for pr in same_repo_prs if pr.get("headRefName") == target_branch]
    require(
        len(matching_prs) <= 1,
        f"Multiple open same-repo PRs match {target_branch!r}: {[pr.get('number') for pr in matching_prs]}",
    )
    matching_pr = matching_prs[0] if matching_prs else None
    if matching_pr is not None:
        require(
            type(matching_pr.get("number")) is int and matching_pr["number"] > 0,
            f"Invalid PR number for {target_branch!r}: {matching_pr.get('number')!r}",
        )
    for pr in same_repo_prs:
        head_ref = pr.get("headRefName")
        if not isinstance(head_ref, str):
            continue
        if not (head_ref.startswith(BRANCH_PREFIX) or head_ref == target_branch):
            continue
        remote_sha = _remote_branch_sha(run, root, remote, head_ref, env=env_map)
        if not remote_sha:
            continue
        _git_out(run, root, "fetch", "--no-tags", remote, f"refs/heads/{head_ref}", env=env_map)
        pr_lock_doc, _ = _read_lock_from_ref(run, root, "FETCH_HEAD", env=env_map)
        if pr_lock_doc is not None:
            downgrade = compare_against_existing(patch, facts_seq, locale_seq, pr_lock_doc, "open-pr")
            if downgrade is not None:
                action, note = downgrade
                return {
                    "action": action,
                    "changed": False,
                    "patch": patch,
                    "facts": facts_tag,
                    "locale": locale_tag,
                    "open_pr": pr.get("url"),
                    "note": note,
                }

    # 3. Require dedicated bot PR token for non-dry-run (GITHUB_TOKEN suppresses pull_request CI).
    if not dry_run and not pr_token:
        raise ValueError(
            f"{token_env} is not configured. Default GITHUB_TOKEN cannot open or push bot PRs because "
            "GitHub Actions suppresses recursive pull_request workflows (pr.yml candidate & PR gate would not run). "
            f"Configure {token_env} (fine-grained PAT or GitHub App token with {repository} "
            "contents:write and pull_requests:write only), or rerun with --dry-run to generate the lock patch offline."
        )

    # 4. Run patch:sync --formal --prepare-pr to produce data.lock.v3.json, data-lock.patch and pr-body.md.
    stamp = datetime.now(UTC).strftime("%Y%m%dT%H%M%SZ-") + uuid.uuid4().hex[:8]
    out_dir = v3_lock.safe_cache_path(
        root, out if out is not None else root / ".cache/patch-sync-pr" / f"{patch}-{stamp}", must_not_exist=True
    )
    cmd = list(patch_sync_cmd) if patch_sync_cmd is not None else resolve_patch_sync_command(root)
    cmd.extend([
        "--patch", patch,
        "--facts", verified_facts["tag"],
        "--locale", verified_locale["tag"],
        "--formal",
        "--prepare-pr",
        "--out", str(out_dir),
    ])
    if offline:
        cmd.append("--offline")
        if trusted_lock is not None:
            cmd.extend(["--trusted-lock", str(trusted_lock)])
    else:
        cmd.append("--fetch")
    if cache is not None:
        cmd.extend(["--cache", str(cache)])
    if pobr_pack is not None:
        cmd.extend(["--pobr-pack", str(pobr_pack)])
    if compat_seed is not None:
        cmd.extend(["--compat-seed", str(compat_seed)])
    if compat_seed_repo is not None:
        cmd.extend(["--compat-seed-repo", str(compat_seed_repo)])

    sync_proc = run(cmd, cwd=root, env=env_map)
    require(
        sync_proc.returncode == 0,
        f"patch:sync failed (exit {sync_proc.returncode}): "
        f"{(sync_proc.stderr or sync_proc.stdout).decode(errors='replace').strip()}",
    )

    receipt = bundle.decode(regular(out_dir / "build-receipt.json"))
    require(receipt.get("passed") is True and receipt.get("mode") == "formal", "patch:sync did not produce a passing formal receipt")
    lock_raw = regular(out_dir / "data.lock.v3.json")
    lock_doc = bundle.decode(lock_raw)
    v3_lock.validate(lock_doc, allow_candidate=False)
    require(lock_doc["target"]["game_patch"] == patch, "Generated v3 lock target patch differs from requested patch")
    for kind, verified in (("facts", verified_facts), ("locale", verified_locale)):
        entry = lock_doc["inputs"][kind]
        require(
            entry["repository"] == verified["repository"]
            and entry["tag"] == verified["tag"]
            and entry["asset"] == verified["asset"]
            and entry["bytes"] == verified["bytes"]
            and entry["sha256"] == verified["sha256"],
            f"Generated v3 lock '{kind}' pin does not match verified owner Release "
            f"({verified['repository']}@{verified['tag']} {verified['asset']})",
        )

    pr_info = receipt.get("pr") or {}
    body_path = Path(pr_info["body"])
    require(body_path.is_file(), f"Missing PR body from prepare_pr_files: {body_path}")
    if not pr_info.get("changed"):
        return {
            "action": "already-up-to-date",
            "changed": False,
            "patch": patch,
            "facts": verified_facts["tag"],
            "locale": verified_locale["tag"],
            "lock_sha256": sha(lock_raw),
            "out": str(out_dir),
            "note": f"{REVIEW_LOCK} on {base_ref} already matches {verified_facts['tag']} + {verified_locale['tag']}",
        }
    patch_path = Path(pr_info["patch"])
    require(patch_path.is_file(), f"Missing data-lock.patch from prepare_pr_files: {patch_path}")

    # 5. Apply data-lock.patch in an isolated detached worktree and enforce the single-file invariant.
    remote_branch_head = _remote_branch_sha(run, root, remote, target_branch, env=env_map)
    need_push = True
    if remote_branch_head:
        _git_out(run, root, "fetch", "--no-tags", remote, f"refs/heads/{target_branch}", env=env_map)
        existing_branch_lock, existing_branch_raw = _read_lock_from_ref(run, root, "FETCH_HEAD", env=env_map)
        diff_names = _git_out(
            run, root, "diff", "--no-renames", "--name-only", base_commit, "FETCH_HEAD", env=env_map
        ).decode("utf-8").splitlines()
        if existing_branch_lock is not None and existing_branch_raw == lock_raw and diff_names == [REVIEW_LOCK]:
            need_push = False
            if matching_pr is not None:
                return {
                    "action": "already-open",
                    "changed": False,
                    "patch": patch,
                    "facts": verified_facts["tag"],
                    "locale": verified_locale["tag"],
                    "branch": target_branch,
                    "pr_url": matching_pr.get("url"),
                    "pr_number": matching_pr.get("number"),
                    "lock_sha256": sha(lock_raw),
                    "out": str(out_dir),
                    "note": f"PR #{matching_pr.get('number')} on {target_branch} already carries identical {REVIEW_LOCK}",
                }

    pr_title = f"chore(data): review PoE 2 {patch} v3 lock"
    commit_msg = f"chore(data): review PoE 2 {patch} v3 lock ({verified_facts['tag']}, {verified_locale['tag']})"

    with tempfile.TemporaryDirectory(prefix=".patch-sync-wt-", dir=out_dir.parent) as wt_parent:
        wt_dir = Path(wt_parent) / "worktree"
        _git_out(run, root, "worktree", "add", "--detach", str(wt_dir), base_commit, env=env_map)
        try:
            _git_out(run, wt_dir, "apply", "--check", str(patch_path), env=env_map)
            _git_out(run, wt_dir, "apply", str(patch_path), env=env_map)

            status_lines = [
                line for line in _git_out(
                    run, wt_dir, "status", "--porcelain=v1", "--untracked-files=all", env=env_map
                ).decode("utf-8").splitlines() if line
            ]
            touched = [line[3:] for line in status_lines]
            require(
                touched == [REVIEW_LOCK],
                f"Review PR must modify ONLY {REVIEW_LOCK}; got {touched!r}",
            )
            require(
                ACTIVE_LOCK not in touched,
                f"Refusing to modify active production lock {ACTIVE_LOCK}",
            )
            applied_raw = regular(wt_dir / REVIEW_LOCK)
            require(applied_raw == lock_raw, f"Applied {REVIEW_LOCK} bytes differ from candidate v3 lock")

            if dry_run:
                return {
                    "action": "dry-run",
                    "changed": True,
                    "patch": patch,
                    "facts": verified_facts["tag"],
                    "locale": verified_locale["tag"],
                    "branch": target_branch,
                    "base_branch": base_branch,
                    "base_commit": base_commit,
                    "pr_title": pr_title,
                    "pr_mode": "edit" if matching_pr is not None else "create",
                    "lock_sha256": sha(lock_raw),
                    "patch_file": str(patch_path),
                    "body_file": str(body_path),
                    "out": str(out_dir),
                    "note": "dry run: verified Releases and single-file patch; nothing was committed, pushed, or opened",
                }

            commit_sha = remote_branch_head
            if need_push:
                _git_out(run, wt_dir, "add", "--", REVIEW_LOCK, env=env_map)
                staged_files = _git_out(run, wt_dir, "diff", "--cached", "--name-only", env=env_map).decode("utf-8").splitlines()
                require(staged_files == [REVIEW_LOCK], f"Refusing commit touching unexpected files: {staged_files!r}")
                _git_out(
                    run,
                    wt_dir,
                    "-c", f"user.name={BOT_NAME}",
                    "-c", f"user.email={BOT_EMAIL}",
                    "commit", "-m", commit_msg,
                    env=env_map,
                )
                commit_sha = _git_out(run, wt_dir, "rev-parse", "HEAD", env=env_map).decode("utf-8").strip()
                push_args = ["push", remote]
                if remote_branch_head:
                    push_args.append(f"--force-with-lease=refs/heads/{target_branch}:{remote_branch_head}")
                push_args.append(f"HEAD:refs/heads/{target_branch}")
                push_env = _git_push_env(run, root, remote, pr_token, env_map)
                _git_out(run, wt_dir, *push_args, env=push_env)
        finally:
            _git_out(run, root, "worktree", "remove", "--force", str(wt_dir), env=env_map, allow_fail=True)

    pr_env = dict(env_map)
    pr_env["GH_TOKEN"] = pr_token
    if matching_pr is not None:
        require(_is_same_repo_pr(matching_pr, repo_owner), f"Refusing to edit non-same-repo PR: {matching_pr!r}")
        number = str(matching_pr["number"])
        edit_proc = run(
            [
                "gh", "pr", "edit", number,
                "--repo", repository,
                "--title", pr_title,
                "--body-file", str(body_path),
            ],
            cwd=root,
            env=pr_env,
        )
        require(
            edit_proc.returncode == 0,
            f"gh pr edit #{number} failed: {edit_proc.stderr.decode(errors='replace').strip()}",
        )
        return {
            "action": "updated-pr",
            "changed": True,
            "patch": patch,
            "facts": verified_facts["tag"],
            "locale": verified_locale["tag"],
            "branch": target_branch,
            "commit": commit_sha,
            "pr_number": matching_pr["number"],
            "pr_url": matching_pr.get("url"),
            "lock_sha256": sha(lock_raw),
            "out": str(out_dir),
        }

    create_proc = run(
        [
            "gh", "pr", "create",
            "--repo", repository,
            "--base", base_branch,
            "--head", target_branch,
            "--title", pr_title,
            "--body-file", str(body_path),
        ],
        cwd=root,
        env=pr_env,
    )
    require(
        create_proc.returncode == 0,
        f"gh pr create failed: {create_proc.stderr.decode(errors='replace').strip()}",
    )
    pr_url = create_proc.stdout.decode("utf-8").strip().splitlines()[-1] if create_proc.stdout.strip() else ""
    return {
        "action": "created-pr",
        "changed": True,
        "patch": patch,
        "facts": verified_facts["tag"],
        "locale": verified_locale["tag"],
        "branch": target_branch,
        "commit": commit_sha,
        "pr_url": pr_url,
        "lock_sha256": sha(lock_raw),
        "out": str(out_dir),
    }


def build_parser():
    parser = argparse.ArgumentParser(prog="patch:sync:pr", description=__doc__)
    parser.add_argument("--patch", required=True, help="Target PoE2 patch (e.g. 0.5.5.10)")
    parser.add_argument("--facts", help="Published facts/<patch>-<n> tag (default: discover latest)")
    parser.add_argument("--locale", help="Published locale/<patch>-<m> tag (default: discover latest)")
    parser.add_argument("--repository", default=REPOSITORY, help=f"GitHub repository (default: {REPOSITORY})")
    parser.add_argument("--remote", default=DEFAULT_REMOTE, help=f"Git remote (default: {DEFAULT_REMOTE})")
    parser.add_argument("--base-branch", default=DEFAULT_BASE_BRANCH, help=f"PR base branch (default: {DEFAULT_BASE_BRANCH})")
    parser.add_argument("--branch", help="Target automation branch (default: automation/patch-sync/<patch>)")
    parser.add_argument("--out", type=Path, help="Fresh output directory under .cache/")
    parser.add_argument("--cache", type=Path, help="Content-addressed download cache under .cache/")
    parser.add_argument("--pobr-pack", type=Path, help="Path to pobr-pack binary")
    parser.add_argument("--compat-seed", type=Path, help="Local compat_seed ZIP override (pin still enforced)")
    parser.add_argument("--compat-seed-repo", type=Path, help="Local RePoE repo for compat_seed blob")
    parser.add_argument("--offline", action="store_true", help="Pass --offline to patch:sync (for offline fixtures)")
    parser.add_argument("--trusted-lock", type=Path, help="Trusted v3 lock for --offline replay")
    parser.add_argument("--dry-run", action="store_true", help="Verify and stage patch without pushing or opening a PR")
    parser.add_argument("--token-env", default=DEFAULT_TOKEN_ENV, help=f"Bot PR token env var (default: {DEFAULT_TOKEN_ENV})")
    parser.add_argument("--json", action="store_true", help="Print structured JSON summary")
    return parser


def main(argv=None, *, root=ROOT, runner=None, environ=None, patch_sync_cmd=None):
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        result = sync_pr(
            root=root,
            patch=args.patch,
            facts=args.facts or None,
            locale=args.locale or None,
            repository=args.repository,
            remote=args.remote,
            base_branch=args.base_branch,
            branch=args.branch or None,
            out=args.out,
            cache=args.cache,
            pobr_pack=args.pobr_pack,
            compat_seed=args.compat_seed,
            compat_seed_repo=args.compat_seed_repo,
            offline=args.offline,
            trusted_lock=args.trusted_lock,
            dry_run=args.dry_run,
            token_env=args.token_env,
            patch_sync_cmd=patch_sync_cmd,
            runner=runner,
            environ=environ,
        )
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        print(f"patch:sync:pr: error: {error}", file=sys.stderr)
        return 1

    if args.json:
        print(json.dumps(result, ensure_ascii=False, indent=2))
    else:
        print(f"patch:sync:pr: {result['action']} ({result['patch']})")
        if result.get("pr_url"):
            print(f"  pr:     {result['pr_url']}")
        if result.get("branch"):
            print(f"  branch: {result['branch']}")
        if result.get("lock_sha256"):
            print(f"  lock:   {result['lock_sha256']}")
        if result.get("note"):
            print(f"  note:   {result['note']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
