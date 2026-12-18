"""Offline unit tests for the bot-PR sync tool (`devtools/patch_sync_pr.py`).

Never touches the real network, GitHub, or a remote repository: `gh` calls are
faked through the injected `run` callable, Git operations run for real against
a throwaway local repo + local bare "origin", and the heavy `patch:sync`
pipeline itself is replaced by a tiny subprocess that reuses the real
`patch_sync.prepare_pr_files` so the single-file diff/PR-body contract stays
exercised faithfully without needing real snapshot/pack fixtures.
"""

import base64
import json
import os
from pathlib import Path
import subprocess
import sys
tempfile_import = __import__("tempfile")
import unittest
from unittest import mock
from string import Template

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from devtools import patch_sync_pr  # noqa: E402
from pipeline.runtime import v3_lock  # noqa: E402


PATCH = "0.5.5.8"
FACTS_SHA = "a" * 64
FACTS_BYTES = 1111
LOCALE_SHA = "b" * 64
LOCALE_BYTES = 2222
FACTS_OWNER = v3_lock.OWNERS["facts"]
LOCALE_OWNER = v3_lock.OWNERS["locale"]
FACTS_ASSET = f"repoe-facts-{PATCH}.zip"
LOCALE_ASSET = f"pobr-locale-{PATCH}.zip"

FAKE_SYNC_TEMPLATE = Template('''#!/usr/bin/env python3
import json
import argparse
import sys
from pathlib import Path

sys.path.insert(0, "$real_root")
from devtools import patch_sync  # noqa: E402
from pipeline.runtime import v3_lock  # noqa: E402

FACTS_SHA = "$facts_sha"
FACTS_BYTES = $facts_bytes
LOCALE_SHA = "$locale_sha"
LOCALE_BYTES = $locale_bytes

parser = argparse.ArgumentParser()
parser.add_argument("--patch", required=True)
parser.add_argument("--facts", required=True)
parser.add_argument("--locale", required=True)
parser.add_argument("--formal", action="store_true")
parser.add_argument("--prepare-pr", action="store_true")
parser.add_argument("--out", required=True)
parser.add_argument("--fetch", action="store_true")
parser.add_argument("--cache")
parser.add_argument("--pobr-pack")
parser.add_argument("--offline", action="store_true")
parser.add_argument("--trusted-lock")
args, _ = parser.parse_known_args()

root = Path.cwd()
out_dir = Path(args.out)
out_dir.mkdir(parents=True, exist_ok=True)

facts_asset = "repoe-facts-{0}.zip".format(args.patch)
locale_asset = "pobr-locale-{0}.zip".format(args.patch)
doc = {
    "schema": v3_lock.SCHEMA,
    "target": {"game": "poe2", "game_patch": args.patch, "realm": "international"},
    "locale": "zh-CN",
    "inputs": {
        "facts": {
            "repository": v3_lock.OWNERS["facts"], "tag": args.facts, "asset": facts_asset,
            "url": v3_lock.canonical_release_url(v3_lock.OWNERS["facts"], args.facts, facts_asset),
            "bytes": FACTS_BYTES, "sha256": FACTS_SHA,
        },
        "locale": {
            "repository": v3_lock.OWNERS["locale"], "tag": args.locale, "asset": locale_asset,
            "url": v3_lock.canonical_release_url(v3_lock.OWNERS["locale"], args.locale, locale_asset),
            "bytes": LOCALE_BYTES, "sha256": LOCALE_SHA,
        },
    },
    "compat_seed": dict(v3_lock.DEFAULT_COMPAT_SEED),
}
v3_lock.validate(doc, allow_candidate=False)

receipt = {
    "passed": True,
    "mode": "formal",
    "verifications": {
        "l2": {"ran": True, "report_valid": True, "l2_zero_diff": True},
        "display_audit": {"ran": True, "passed": True},
    },
    "strict_pack": True,
    "outputs": {
        "full_snapshot": {"manifest": {"sha256": "f" * 64}},
        "web_pack": {"release_id": "release-test"},
    },
}
pr_info = patch_sync.prepare_pr_files(root, out_dir, doc, receipt)
receipt["pr"] = pr_info

(out_dir / "data.lock.v3.json").write_bytes(v3_lock.encoded(doc))
(out_dir / "build-receipt.json").write_text(json.dumps(receipt, sort_keys=True), encoding="utf-8")
''')


def make_lock_doc(patch, facts_tag, locale_tag):
    return {
        "schema": v3_lock.SCHEMA,
        "target": {"game": "poe2", "game_patch": patch, "realm": "international"},
        "locale": "zh-CN",
        "inputs": {
            "facts": {
                "repository": FACTS_OWNER, "tag": facts_tag, "asset": FACTS_ASSET,
                "url": v3_lock.canonical_release_url(FACTS_OWNER, facts_tag, FACTS_ASSET),
                "bytes": FACTS_BYTES, "sha256": FACTS_SHA,
            },
            "locale": {
                "repository": LOCALE_OWNER, "tag": locale_tag, "asset": LOCALE_ASSET,
                "url": v3_lock.canonical_release_url(LOCALE_OWNER, locale_tag, LOCALE_ASSET),
                "bytes": LOCALE_BYTES, "sha256": LOCALE_SHA,
            },
        },
        "compat_seed": dict(v3_lock.DEFAULT_COMPAT_SEED),
    }


class OwnerVerificationTests(unittest.TestCase):
    """Unit-level coverage of tag parsing, Release listing and SHA256SUMS verification."""

    def test_parse_owner_tag_and_patch_tuple_reject_malformed_input(self):
        self.assertEqual(patch_sync_pr.parse_owner_tag("facts", f"facts/{PATCH}-5"),
                         (PATCH, 5, FACTS_ASSET))
        self.assertEqual(patch_sync_pr.parse_owner_tag("facts", "facts/1.0.0b-1"),
                         ("1.0.0b", 1, "repoe-facts-1.0.0b.zip"))
        self.assertEqual(patch_sync_pr.parse_owner_tag("locale", "locale/1.0.0b-2"),
                         ("1.0.0b", 2, "pobr-locale-1.0.0b.zip"))
        self.assertLess(patch_sync_pr.patch_tuple("1.0.0"), patch_sync_pr.patch_tuple("1.0.0b"))
        self.assertLess(patch_sync_pr.patch_tuple("1.0.0b"), patch_sync_pr.patch_tuple("1.0.0c"))
        self.assertLess(patch_sync_pr.patch_tuple("1.0.0b"), patch_sync_pr.patch_tuple("1.0.1"))
        with self.assertRaisesRegex(ValueError, "Expected a published"):
            patch_sync_pr.parse_owner_tag("facts", "facts/not-a-tag")
        with self.assertRaisesRegex(ValueError, "disagrees with patch"):
            patch_sync_pr.parse_owner_tag("facts", f"facts/{PATCH}-5", expected_patch="0.5.5.9")
        for bad in ("not-a-patch", "1.0a", "1.0.0B", "1.0.0ab"):
            with self.subTest(patch=bad), self.assertRaisesRegex(ValueError, "Invalid patch"):
                patch_sync_pr.patch_tuple(bad)
    def _gh_run(self, *, api_rows=None, view_meta=None, sums=None):
        def run(cmd, *, cwd=None, env=None, input_bytes=None):
            self.assertEqual(cmd[0], "gh")
            if cmd[1] == "api":
                lines = "\n".join(json.dumps(row) for row in (api_rows or []))
                return subprocess.CompletedProcess(cmd, 0, (lines + "\n" if lines else "").encode(), b"")
            if cmd[1] == "release" and cmd[2] == "view":
                tag = cmd[3]
                meta = (view_meta or {}).get(tag)
                if meta is None:
                    return subprocess.CompletedProcess(cmd, 1, b"", b"not found\n")
                return subprocess.CompletedProcess(cmd, 0, json.dumps(meta).encode(), b"")
            if cmd[1] == "release" and cmd[2] == "download":
                tag = cmd[3]
                raw = (sums or {}).get(tag)
                if raw is None:
                    return subprocess.CompletedProcess(cmd, 1, b"", b"missing\n")
                return subprocess.CompletedProcess(cmd, 0, raw, b"")
            raise AssertionError(f"Unexpected gh command: {cmd}")
        return run

    def test_list_published_owner_releases_filters_drafts_prereleases_and_rejects_duplicates(self):
        run = self._gh_run(api_rows=[
            {"tag_name": f"facts/{PATCH}-1", "draft": False, "prerelease": False,
             "published_at": "2026-11-01T00:00:00Z", "assets": []},
            {"tag_name": f"facts/{PATCH}-2", "draft": False, "prerelease": False,
             "published_at": "2026-11-02T00:00:00Z", "assets": []},
            {"tag_name": f"facts/{PATCH}-9", "draft": True, "prerelease": False,
             "published_at": "2026-11-03T00:00:00Z", "assets": []},
            {"tag_name": f"facts/{PATCH}-8", "draft": False, "prerelease": True,
             "published_at": "2026-11-03T00:00:00Z", "assets": []},
            {"tag_name": "facts/0.5.5.9-1", "draft": False, "prerelease": False,
             "published_at": "2026-11-04T00:00:00Z", "assets": []},
        ])
        found = patch_sync_pr.list_published_owner_releases(run, "facts", PATCH)
        self.assertEqual(found, {1: f"facts/{PATCH}-1", 2: f"facts/{PATCH}-2"})

        run_dupe = self._gh_run(api_rows=[
            {"tag_name": f"facts/{PATCH}-1", "draft": False, "prerelease": False,
             "published_at": "2026-11-01T00:00:00Z", "assets": []},
            {"tag_name": f"facts/{PATCH}-1", "draft": False, "prerelease": False,
             "published_at": "2026-11-05T00:00:00Z", "assets": []},
        ])
        with self.assertRaisesRegex(ValueError, "Duplicate published Release"):
            patch_sync_pr.list_published_owner_releases(run_dupe, "facts", PATCH)

    def test_verify_published_owner_release_happy_path_and_failure_modes(self):
        tag = f"facts/{PATCH}-1"
        good_meta = {
            "tagName": tag, "isDraft": False, "isPrerelease": False,
            "publishedAt": "2026-11-01T00:00:00Z",
            "assets": [
                {"name": FACTS_ASSET, "state": "uploaded", "size": FACTS_BYTES, "digest": f"sha256:{FACTS_SHA}"},
                {"name": "SHA256SUMS", "state": "uploaded", "size": 90},
            ],
        }
        good_sums = f"{FACTS_SHA}  {FACTS_ASSET}\n".encode()
        run = self._gh_run(view_meta={tag: good_meta}, sums={tag: good_sums})
        result = patch_sync_pr.verify_published_owner_release(run, "facts", tag, PATCH)
        self.assertEqual(result, {
            "kind": "facts", "repository": FACTS_OWNER, "tag": tag, "patch": PATCH,
            "sequence": 1, "asset": FACTS_ASSET, "bytes": FACTS_BYTES, "sha256": FACTS_SHA,
        })

        draft_meta = dict(good_meta, isDraft=True)
        run_draft = self._gh_run(view_meta={tag: draft_meta}, sums={tag: good_sums})
        with self.assertRaisesRegex(ValueError, "not a published non-draft"):
            patch_sync_pr.verify_published_owner_release(run_draft, "facts", tag, PATCH)

        missing_asset_meta = dict(good_meta, assets=[{"name": "SHA256SUMS", "state": "uploaded", "size": 90}])
        run_missing = self._gh_run(view_meta={tag: missing_asset_meta}, sums={tag: good_sums})
        with self.assertRaisesRegex(ValueError, "missing uploaded asset"):
            patch_sync_pr.verify_published_owner_release(run_missing, "facts", tag, PATCH)

        bad_sums = f"{'c' * 64}  {FACTS_ASSET}\n".encode()
        run_bad_sums = self._gh_run(view_meta={tag: good_meta}, sums={tag: bad_sums})
        with self.assertRaisesRegex(ValueError, "digest"):
            patch_sync_pr.verify_published_owner_release(run_bad_sums, "facts", tag, PATCH)


class DowngradeGuardTests(unittest.TestCase):
    """compare_against_existing / lock_order_from_doc must block any regression."""

    def test_older_patch_and_older_sequence_are_rejected_same_patch_is_allowed(self):
        existing = make_lock_doc(PATCH, f"facts/{PATCH}-5", f"locale/{PATCH}-3")

        older_patch = patch_sync_pr.compare_against_existing("0.5.5.7", 9, 9, existing, "base")
        self.assertIsNotNone(older_patch)
        self.assertEqual(older_patch[0], "skipped-older-than-base")

        older_facts_seq = patch_sync_pr.compare_against_existing(PATCH, 4, 3, existing, "base")
        self.assertEqual(older_facts_seq[0], "skipped-downgrade-vs-base")

        older_locale_seq = patch_sync_pr.compare_against_existing(PATCH, 5, 2, existing, "open-pr")
        self.assertEqual(older_locale_seq[0], "skipped-downgrade-vs-open-pr")

        self.assertIsNone(patch_sync_pr.compare_against_existing(PATCH, 5, 3, existing, "base"))
        self.assertIsNone(patch_sync_pr.compare_against_existing(PATCH, 6, 4, existing, "base"))
        self.assertIsNone(patch_sync_pr.compare_against_existing("0.5.5.9", 1, 1, existing, "base"))


class SyncPrIntegrationTests(unittest.TestCase):
    """End-to-end `sync_pr` behaviour against a real local Git repo + fake `gh`."""

    def setUp(self):
        self._tmp = tempfile_import.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        tmp = Path(self._tmp.name)
        self.root = tmp / "repo"
        self.root.mkdir()
        (self.root / "pipeline").mkdir()
        (self.root / "pipeline/data.lock.json").write_text('{"schema":"pobr-data-lock/v2"}\n', encoding="utf-8")
        (self.root / ".cache").mkdir()
        self._git("init", "-q", "-b", "master")
        self._git("-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "add", "-A")
        self._git("-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
                 "commit", "-qm", "init")
        self.remote_dir = tmp / "remote.git"
        subprocess.run(["git", "init", "-q", "--bare", "-b", "master", str(self.remote_dir)], check=True)
        self._git("remote", "add", "origin", str(self.remote_dir))
        self._git("push", "-u", "-q", "origin", "master")
        self.baseline_heads = self._remote_heads()

        script = FAKE_SYNC_TEMPLATE.substitute(
            real_root=str(ROOT),
            facts_sha=FACTS_SHA, facts_bytes=FACTS_BYTES,
            locale_sha=LOCALE_SHA, locale_bytes=LOCALE_BYTES,
        )
        self.script_path = tmp / "fake_patch_sync.py"
        self.script_path.write_text(script, encoding="utf-8")
        self.patch_sync_cmd = [sys.executable, str(self.script_path)]

    def _git(self, *args, cwd=None, check=True):
        return subprocess.run(["git", *args], cwd=cwd or self.root, check=check, capture_output=True)

    def _remote_heads(self):
        out = subprocess.run(["git", "ls-remote", "--heads", str(self.remote_dir)],
                             check=True, capture_output=True, text=True).stdout
        return {line.split()[1] for line in out.splitlines() if line.strip()}

    def _make_runner(self, *, releases, open_prs=None, pr_create_url=None, recorded=None, recorded_envs=None):
        """`releases`: {owner: [{tag_name, draft, prerelease, published_at}]}
        combined with per-tag Release metadata/SHA256SUMS derived from the
        module-level FACTS_*/LOCALE_* fixtures (single patch under test)."""
        open_prs = open_prs if open_prs is not None else []
        asset_by_owner = {FACTS_OWNER: (FACTS_ASSET, FACTS_SHA, FACTS_BYTES),
                          LOCALE_OWNER: (LOCALE_ASSET, LOCALE_SHA, LOCALE_BYTES)}

        def run(cmd, *, cwd=None, env=None, input_bytes=None):
            if recorded is not None:
                recorded.append(list(cmd))
            if recorded_envs is not None:
                recorded_envs.append((list(cmd), dict(env) if env is not None else None))
            if cmd[0] == "git":
                return subprocess.run(cmd, cwd=cwd, env=env, capture_output=True)
            if cmd[0] != "gh":
                return subprocess.run(cmd, cwd=cwd, env=env, capture_output=True)
            if cmd[1] == "api":
                owner = cmd[3][len("repos/"):-len("/releases")]
                rows = releases.get(owner, [])
                lines = "\n".join(json.dumps(dict(row, assets=[])) for row in rows)
                return subprocess.CompletedProcess(cmd, 0, (lines + "\n" if lines else "").encode(), b"")
            if cmd[1] == "release" and cmd[2] == "view":
                tag = cmd[3]
                owner = cmd[cmd.index("--repo") + 1]
                asset, sha_hex, size = asset_by_owner[owner]
                meta = {
                    "tagName": tag, "isDraft": False, "isPrerelease": False,
                    "publishedAt": "2026-11-01T00:00:00Z",
                    "assets": [
                        {"name": asset, "state": "uploaded", "size": size, "digest": f"sha256:{sha_hex}"},
                        {"name": "SHA256SUMS", "state": "uploaded", "size": 90},
                    ],
                }
                return subprocess.CompletedProcess(cmd, 0, json.dumps(meta).encode(), b"")
            if cmd[1] == "release" and cmd[2] == "download":
                tag = cmd[3]
                owner = cmd[cmd.index("--repo") + 1]
                asset, sha_hex, _ = asset_by_owner[owner]
                return subprocess.CompletedProcess(cmd, 0, f"{sha_hex}  {asset}\n".encode(), b"")
            if cmd[1] == "pr" and cmd[2] == "list":
                return subprocess.CompletedProcess(cmd, 0, json.dumps(open_prs).encode(), b"")
            if cmd[1] == "pr" and cmd[2] == "edit":
                return subprocess.CompletedProcess(cmd, 0, b"", b"")
            if cmd[1] == "pr" and cmd[2] == "create":
                url = pr_create_url or "https://github.com/ackness/pobr/pull/42"
                return subprocess.CompletedProcess(cmd, 0, (url + "\n").encode(), b"")
            raise AssertionError(f"Unexpected gh command: {cmd}")
        return run

    def _default_releases(self, facts_seq=5, locale_seq=3):
        return {
            FACTS_OWNER: [{"tag_name": f"facts/{PATCH}-{facts_seq}", "draft": False,
                          "prerelease": False, "published_at": "2026-11-20T00:00:00Z"}],
            LOCALE_OWNER: [{"tag_name": f"locale/{PATCH}-{locale_seq}", "draft": False,
                           "prerelease": False, "published_at": "2026-11-20T00:00:00Z"}],
        }

    def test_dry_run_verifies_and_stages_single_file_patch_without_pushing_or_opening_a_pr(self):
        recorded = []
        result = patch_sync_pr.sync_pr(
            root=self.root, patch=PATCH, out=self.root / ".cache/out-dry",
            dry_run=True, patch_sync_cmd=self.patch_sync_cmd,
            runner=self._make_runner(releases=self._default_releases(), recorded=recorded),
            environ=dict(os.environ),
        )
        self.assertEqual(result["action"], "dry-run")
        self.assertTrue(result["changed"])
        self.assertEqual(result["facts"], f"facts/{PATCH}-5")
        self.assertEqual(result["locale"], f"locale/{PATCH}-3")
        self.assertTrue(Path(result["patch_file"]).is_file())
        self.assertTrue(Path(result["body_file"]).is_file())
        # Nothing was pushed, committed, or sent to `gh pr *`.
        self.assertEqual(self._remote_heads(), self.baseline_heads)
        self.assertFalse(any(cmd[0] == "gh" and cmd[1] == "pr" and cmd[2] in ("create", "edit") for cmd in recorded))
        self.assertEqual((self.root / patch_sync_pr.REVIEW_LOCK).exists(), False)

    def test_non_dry_run_without_pr_token_raises_instead_of_using_default_github_token(self):
        with self.assertRaisesRegex(ValueError, "POBR_PATCH_PR_TOKEN is not configured"):
            patch_sync_pr.sync_pr(
                root=self.root, patch=PATCH, out=self.root / ".cache/out-no-token",
                dry_run=False, patch_sync_cmd=self.patch_sync_cmd,
                runner=self._make_runner(releases=self._default_releases()),
                environ={k: v for k, v in os.environ.items() if k != "POBR_PATCH_PR_TOKEN"},
            )

    def test_creating_pr_pushes_branch_and_calls_gh_pr_create_with_single_file_commit(self):
        recorded = []
        env = dict(os.environ, POBR_PATCH_PR_TOKEN="test-token")
        result = patch_sync_pr.sync_pr(
            root=self.root, patch=PATCH, out=self.root / ".cache/out-create",
            dry_run=False, patch_sync_cmd=self.patch_sync_cmd,
            runner=self._make_runner(releases=self._default_releases(), recorded=recorded),
            environ=env,
        )
        self.assertEqual(result["action"], "created-pr")
        self.assertEqual(result["pr_url"], "https://github.com/ackness/pobr/pull/42")
        branch = f"{patch_sync_pr.BRANCH_PREFIX}{PATCH}"
        self.assertIn(f"refs/heads/{branch}", self._remote_heads())
        create_cmd = next(cmd for cmd in recorded if cmd[0] == "gh" and cmd[1] == "pr" and cmd[2] == "create")
        self.assertIn(branch, create_cmd)
        self.assertNotIn("test-token", " ".join(create_cmd))
        # The pushed commit touches only the review lock, never the active production lock.
        touched = subprocess.run(
            ["git", "show", "--name-only", "--pretty=format:", f"origin/{branch}"],
            cwd=self.root, check=True, capture_output=True, text=True,
        ).stdout.split()
        self.assertEqual(touched, [patch_sync_pr.REVIEW_LOCK])

    def test_updated_pr_edits_the_matching_open_pr_instead_of_creating_a_new_one(self):
        branch = f"{patch_sync_pr.BRANCH_PREFIX}{PATCH}"
        recorded = []
        env = dict(os.environ, POBR_PATCH_PR_TOKEN="test-token")
        open_prs = [{
            "number": 7,
            "headRefName": branch,
            "url": "https://github.com/ackness/pobr/pull/7",
            "title": "old",
            "isCrossRepository": False,
            "headRepositoryOwner": {"login": "ackness"},
        }]
        result = patch_sync_pr.sync_pr(
            root=self.root, patch=PATCH, out=self.root / ".cache/out-update",
            dry_run=False, patch_sync_cmd=self.patch_sync_cmd,
            runner=self._make_runner(releases=self._default_releases(), open_prs=open_prs, recorded=recorded),
            environ=env,
        )
        self.assertEqual(result["action"], "updated-pr")
        self.assertEqual(result["pr_number"], 7)
        self.assertTrue(any(cmd[0] == "gh" and cmd[1] == "pr" and cmd[2] == "edit" and cmd[3] == "7"
                           for cmd in recorded))
        self.assertFalse(any(cmd[0] == "gh" and cmd[1] == "pr" and cmd[2] == "create" for cmd in recorded))

    def test_list_open_prs_requests_cross_repo_fields_and_explicit_limit(self):
        recorded = []
        rows = patch_sync_pr._list_open_prs(
            self._make_runner(releases=self._default_releases(), open_prs=[], recorded=recorded),
            "ackness/pobr",
            "master",
        )
        self.assertEqual(rows, [])
        self.assertEqual(len(recorded), 1)
        cmd = recorded[0]
        self.assertEqual(cmd[cmd.index("--limit") + 1], str(patch_sync_pr.OPEN_PR_LIST_LIMIT))
        self.assertGreaterEqual(patch_sync_pr.OPEN_PR_LIST_LIMIT, 200)
        json_fields = set(cmd[cmd.index("--json") + 1].split(","))
        self.assertTrue({"isCrossRepository", "headRepositoryOwner"} <= json_fields)

    def test_fork_prs_with_matching_branch_are_ignored_and_never_edited(self):
        branch = f"{patch_sync_pr.BRANCH_PREFIX}{PATCH}"
        # Seed a newer branch on origin so we also prove a fork PR with that name does not trigger downgrade checks.
        newer_branch = f"{patch_sync_pr.BRANCH_PREFIX}9.9.9"
        self._git("checkout", "-qb", newer_branch)
        newer_lock = make_lock_doc(PATCH, f"facts/{PATCH}-9", f"locale/{PATCH}-9")
        (self.root / patch_sync_pr.REVIEW_LOCK).write_bytes(v3_lock.encoded(newer_lock))
        self._git("add", "-A")
        self._git("-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
                  "commit", "-qm", "newer lock on separate branch")
        self._git("push", "-q", "origin", newer_branch)
        self._git("checkout", "-q", "master")
        self._git("branch", "-D", newer_branch)

        fork_prs = [
            {
                "number": 99,
                "headRefName": branch,
                "url": "https://github.com/ackness/pobr/pull/99",
                "title": "hijack from fork",
                "isCrossRepository": True,
                "headRepositoryOwner": {"login": "attacker"},
            },
            {
                "number": 100,
                "headRefName": branch,
                "url": "https://github.com/ackness/pobr/pull/100",
                "title": "mismatched owner even if flag forged",
                "isCrossRepository": False,
                "headRepositoryOwner": {"login": "attacker"},
            },
            {
                "number": 101,
                "headRefName": branch,
                "url": "https://github.com/ackness/pobr/pull/101",
                "title": "missing cross-repo metadata",
            },
            {
                "number": 102,
                "headRefName": newer_branch,
                "url": "https://github.com/ackness/pobr/pull/102",
                "title": "fork trying to trigger downgrade check",
                "isCrossRepository": True,
                "headRepositoryOwner": {"login": "attacker"},
            },
        ]
        recorded = []
        env = dict(os.environ, POBR_PATCH_PR_TOKEN="test-token")
        result = patch_sync_pr.sync_pr(
            root=self.root, patch=PATCH, out=self.root / ".cache/out-ignore-forks",
            dry_run=False, patch_sync_cmd=self.patch_sync_cmd,
            runner=self._make_runner(releases=self._default_releases(), open_prs=fork_prs, recorded=recorded),
            environ=env,
        )
        self.assertEqual(result["action"], "created-pr")
        self.assertFalse(any(cmd[0] == "gh" and cmd[1] == "pr" and cmd[2] == "edit" for cmd in recorded))
        self.assertTrue(any(cmd[0] == "gh" and cmd[1] == "pr" and cmd[2] == "create" for cmd in recorded))

        # When both a fork PR and a real same-repo PR share the branch name, only the same-repo PR is edited.
        recorded_mixed = []
        mixed_prs = [
            *fork_prs,
            {
                "number": 7,
                "headRefName": branch,
                "url": "https://github.com/ackness/pobr/pull/7",
                "title": "legitimate bot PR",
                "isCrossRepository": False,
                "headRepositoryOwner": {"login": "ackness"},
            },
        ]
        result_mixed = patch_sync_pr.sync_pr(
            root=self.root, patch=PATCH, out=self.root / ".cache/out-mixed-forks",
            dry_run=False, patch_sync_cmd=self.patch_sync_cmd,
            runner=self._make_runner(releases=self._default_releases(), open_prs=mixed_prs, recorded=recorded_mixed),
            environ=env,
        )
        self.assertEqual(result_mixed["action"], "already-open")
        self.assertEqual(result_mixed["pr_number"], 7)
        self.assertFalse(any(cmd[0] == "gh" and cmd[1] == "pr" and cmd[2] == "edit" for cmd in recorded_mixed))

    def test_multiple_same_repo_open_prs_matching_target_branch_fail_closed(self):
        branch = f"{patch_sync_pr.BRANCH_PREFIX}{PATCH}"
        duplicate_prs = [
            {
                "number": 7,
                "headRefName": branch,
                "url": "https://github.com/ackness/pobr/pull/7",
                "title": "first",
                "isCrossRepository": False,
                "headRepositoryOwner": {"login": "ackness"},
            },
            {
                "number": 8,
                "headRefName": branch,
                "url": "https://github.com/ackness/pobr/pull/8",
                "title": "second",
                "isCrossRepository": False,
                "headRepositoryOwner": {"login": "ackness"},
            },
        ]
        recorded = []
        env = dict(os.environ, POBR_PATCH_PR_TOKEN="test-token")
        with self.assertRaisesRegex(ValueError, "Multiple open same-repo PRs match"):
            patch_sync_pr.sync_pr(
                root=self.root, patch=PATCH, out=self.root / ".cache/out-dup-prs",
                dry_run=False, patch_sync_cmd=self.patch_sync_cmd,
                runner=self._make_runner(releases=self._default_releases(), open_prs=duplicate_prs, recorded=recorded),
                environ=env,
            )
        self.assertEqual(self._remote_heads(), self.baseline_heads)
        self.assertFalse(any(cmd[0] == "gh" and cmd[1] == "pr" and cmd[2] in ("create", "edit") for cmd in recorded))

    def test_write_token_is_isolated_from_patch_sync_and_read_only_subprocesses(self):
        secret = "secret-write-token-do-not-leak"
        read_only_gh = "read-only-github-token"
        # Assert inside the spawned patch:sync child itself that POBR_PATCH_PR_TOKEN is absent.
        checked_script = FAKE_SYNC_TEMPLATE.substitute(
            real_root=str(ROOT),
            facts_sha=FACTS_SHA, facts_bytes=FACTS_BYTES,
            locale_sha=LOCALE_SHA, locale_bytes=LOCALE_BYTES,
        ) + (
            "\nimport os\n"
            "assert 'POBR_PATCH_PR_TOKEN' not in os.environ, 'POBR_PATCH_PR_TOKEN leaked into patch:sync'\n"
            f"assert {secret!r} not in os.environ.values(), 'write token value leaked into patch:sync'\n"
        )
        checked_path = Path(self._tmp.name) / "checked_patch_sync.py"
        checked_path.write_text(checked_script, encoding="utf-8")

        recorded_envs = []
        env = dict(os.environ, GH_TOKEN=read_only_gh, POBR_PATCH_PR_TOKEN=secret)
        # Also set the secret in the parent process environment to catch any accidental env=None inheritance.
        with mock.patch.dict(os.environ, {"POBR_PATCH_PR_TOKEN": secret}):
            result = patch_sync_pr.sync_pr(
                root=self.root, patch=PATCH, out=self.root / ".cache/out-token-iso",
                dry_run=False, patch_sync_cmd=[sys.executable, str(checked_path)],
                runner=self._make_runner(releases=self._default_releases(), recorded_envs=recorded_envs),
                environ=env,
            )
        self.assertEqual(result["action"], "created-pr")
        saw_patch_sync = False
        saw_read_only_gh = False
        saw_pr_create = False
        for cmd, call_env in recorded_envs:
            self.assertIsNotNone(call_env, f"Subprocess inherited unsanitized os.environ: {cmd}")
            self.assertNotIn("POBR_PATCH_PR_TOKEN", call_env, f"POBR_PATCH_PR_TOKEN leaked to {cmd}")
            if cmd[0] == sys.executable and str(checked_path) in cmd:
                saw_patch_sync = True
                self.assertEqual(call_env.get("GH_TOKEN"), read_only_gh)
                self.assertNotIn(secret, call_env.values())
            elif cmd[0] == "gh" and cmd[1:3] in (["pr", "create"], ["pr", "edit"]):
                saw_pr_create = True
                self.assertEqual(call_env.get("GH_TOKEN"), secret)
            elif cmd[0] == "gh":
                saw_read_only_gh = True
                self.assertEqual(call_env.get("GH_TOKEN"), read_only_gh)
                self.assertNotIn(secret, call_env.values())
            elif cmd[0] == "git" and "push" not in cmd:
                self.assertNotIn(secret, call_env.values(), f"Write token leaked to non-push git: {cmd}")
        self.assertTrue(saw_patch_sync and saw_read_only_gh and saw_pr_create)

        # Verify _git_push_env injects auth ONLY for https://github.com/ remotes and keeps base_env clean.
        url_envs = []
        def fake_remote_run(cmd, *, cwd=None, env=None, input_bytes=None):
            url_envs.append((cmd, env))
            return subprocess.CompletedProcess(cmd, 0, b"https://github.com/ackness/pobr.git\n", b"")

        base_env = {"PATH": os.environ.get("PATH", ""), "GH_TOKEN": read_only_gh}
        push_env = patch_sync_pr._git_push_env(fake_remote_run, self.root, "origin", secret, base_env)
        self.assertEqual(len(url_envs), 1)
        self.assertEqual(url_envs[0][1], base_env)
        self.assertNotIn("POBR_PATCH_PR_TOKEN", push_env)
        expected_basic = base64.b64encode(f"x-access-token:{secret}".encode("utf-8")).decode("ascii")
        self.assertEqual(push_env["GIT_CONFIG_COUNT"], "1")
        self.assertEqual(push_env["GIT_CONFIG_KEY_0"], "http.https://github.com/.extraheader")
        self.assertEqual(push_env["GIT_CONFIG_VALUE_0"], f"AUTHORIZATION: basic {expected_basic}")

    def test_already_up_to_date_short_circuits_when_review_lock_already_matches(self):
        existing = make_lock_doc(PATCH, f"facts/{PATCH}-5", f"locale/{PATCH}-3")
        review_lock = self.root / patch_sync_pr.REVIEW_LOCK
        review_lock.write_bytes(v3_lock.encoded(existing))
        result = patch_sync_pr.sync_pr(
            root=self.root, patch=PATCH, out=self.root / ".cache/out-uptodate",
            dry_run=True, patch_sync_cmd=self.patch_sync_cmd,
            runner=self._make_runner(releases=self._default_releases()),
            environ=dict(os.environ),
        )
        self.assertEqual(result["action"], "already-up-to-date")
        self.assertFalse(result["changed"])

    def test_stale_facts_sequence_is_skipped_without_touching_anything(self):
        result = patch_sync_pr.sync_pr(
            root=self.root, patch=PATCH, facts=f"facts/{PATCH}-3",
            out=self.root / ".cache/out-stale",
            dry_run=True, patch_sync_cmd=self.patch_sync_cmd,
            runner=self._make_runner(releases=self._default_releases(facts_seq=5)),
            environ=dict(os.environ),
        )
        self.assertEqual(result["action"], "skipped-stale-facts")
        self.assertFalse(result["changed"])
        self.assertEqual(self._remote_heads(), self.baseline_heads)

    def test_downgrade_against_base_branch_lock_is_skipped(self):
        newer = make_lock_doc(PATCH, f"facts/{PATCH}-9", f"locale/{PATCH}-9")
        review_lock = self.root / patch_sync_pr.REVIEW_LOCK
        review_lock.write_bytes(v3_lock.encoded(newer))
        self._git("add", "-A")
        self._git("-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
                 "commit", "-qm", "newer lock already on base")
        self._git("push", "-q", "origin", "master")
        result = patch_sync_pr.sync_pr(
            root=self.root, patch=PATCH, out=self.root / ".cache/out-downgrade",
            dry_run=True, patch_sync_cmd=self.patch_sync_cmd,
            runner=self._make_runner(releases=self._default_releases(facts_seq=5, locale_seq=3)),
            environ=dict(os.environ),
        )
        self.assertEqual(result["action"], "skipped-downgrade-vs-base")
        self.assertFalse(result["changed"])

    def test_downgrade_against_active_v3_lock_on_base_branch_is_skipped(self):
        active_newer = make_lock_doc(PATCH, f"facts/{PATCH}-9", f"locale/{PATCH}-9")
        active_lock = self.root / "pipeline/data.lock.json"
        active_lock.write_bytes(v3_lock.encoded(active_newer))
        self._git("add", "-A")
        self._git("-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
                  "commit", "-qm", "newer active v3 lock on base")
        self._git("push", "-q", "origin", "master")
        result = patch_sync_pr.sync_pr(
            root=self.root, patch=PATCH, out=self.root / ".cache/out-downgrade-active",
            dry_run=True, patch_sync_cmd=self.patch_sync_cmd,
            runner=self._make_runner(releases=self._default_releases(facts_seq=5, locale_seq=3)),
            environ=dict(os.environ),
        )
        self.assertEqual(result["action"], "skipped-downgrade-vs-active")
        self.assertFalse(result["changed"])

    def test_single_file_invariant_rejects_a_patch_that_also_touches_the_active_lock(self):
        """A corrupted/attacker-tampered data-lock.patch touching the active production lock must abort, not push."""
        tainted_template = Template(FAKE_SYNC_TEMPLATE.template + '''
patch_text = Path(pr_info["patch"]).read_text(encoding="utf-8")
patch_text += (
    "diff --git a/pipeline/data.lock.json b/pipeline/data.lock.json\\n"
    "index 0000000..1111111 100644\\n"
    "--- a/pipeline/data.lock.json\\n"
    "+++ b/pipeline/data.lock.json\\n"
    "@@ -1 +1 @@\\n"
    "-{\\"schema\\":\\"pobr-data-lock/v2\\"}\\n"
    "+{\\"schema\\":\\"pobr-data-lock/v2-tampered\\"}\\n"
)
Path(pr_info["patch"]).write_text(patch_text, encoding="utf-8")
''')
        script = tainted_template.substitute(
            real_root=str(ROOT),
            facts_sha=FACTS_SHA, facts_bytes=FACTS_BYTES,
            locale_sha=LOCALE_SHA, locale_bytes=LOCALE_BYTES,
        )
        tainted_path = Path(self._tmp.name) / "tainted_patch_sync.py"
        tainted_path.write_text(script, encoding="utf-8")
        env = dict(os.environ, POBR_PATCH_PR_TOKEN="test-token")
        with self.assertRaisesRegex(ValueError, "Review PR must modify ONLY"):
            patch_sync_pr.sync_pr(
                root=self.root, patch=PATCH, out=self.root / ".cache/out-tainted",
                dry_run=False, patch_sync_cmd=[sys.executable, str(tainted_path)],
                runner=self._make_runner(releases=self._default_releases()),
                environ=env,
            )
        # The tampering attempt must never reach the remote.
        self.assertEqual(self._remote_heads(), self.baseline_heads)

    def test_generated_lock_pin_mismatch_aborts_before_push(self):
        """A TOCTOU asset/bytes/sha256 drift between release verification and patch:sync must fail closed."""
        cases = (
            ("sha256", {"facts_sha": "c" * 64, "facts_bytes": FACTS_BYTES, "asset_override": None}),
            ("bytes", {"facts_sha": FACTS_SHA, "facts_bytes": FACTS_BYTES + 1, "asset_override": None}),
            ("asset", {"facts_sha": FACTS_SHA, "facts_bytes": FACTS_BYTES, "asset_override": f"repoe-facts-{PATCH}-alt.zip"}),
        )
        env = dict(os.environ, POBR_PATCH_PR_TOKEN="test-token")
        for label, cfg in cases:
            with self.subTest(mismatch=label):
                source = FAKE_SYNC_TEMPLATE.substitute(
                    real_root=str(ROOT),
                    facts_sha=cfg["facts_sha"],
                    facts_bytes=cfg["facts_bytes"],
                    locale_sha=LOCALE_SHA,
                    locale_bytes=LOCALE_BYTES,
                )
                if cfg["asset_override"]:
                    source = source.replace(
                        'facts_asset = "repoe-facts-{0}.zip".format(args.patch)',
                        f'facts_asset = {cfg["asset_override"]!r}',
                    )
                script_path = Path(self._tmp.name) / f"drift_{label}_sync.py"
                script_path.write_text(source, encoding="utf-8")
                with self.assertRaisesRegex(ValueError, "does not match verified owner Release"):
                    patch_sync_pr.sync_pr(
                        root=self.root, patch=PATCH, out=self.root / f".cache/out-drift-{label}",
                        dry_run=False, patch_sync_cmd=[sys.executable, str(script_path)],
                        runner=self._make_runner(releases=self._default_releases()),
                        environ=env,
                    )
                self.assertEqual(self._remote_heads(), self.baseline_heads)


if __name__ == "__main__":
    unittest.main()
