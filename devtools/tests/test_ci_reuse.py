"""Only equivalent, completed validations may replace a master build."""

import copy
from datetime import UTC, datetime
import subprocess
import unittest
from unittest.mock import patch

from devtools import ci_reuse as reuse


BASE, HEAD, MERGE, TREE = (letter * 40 for letter in "abcd")


def success(name, *steps):
    return {"name": name, "status": "completed", "conclusion": "success",
            "steps": [success(step) for step in steps]}


class ReuseTests(unittest.TestCase):
    def setUp(self):
        self.run_info = {"id": 13, "run_attempt": 2, "path": ".github/workflows/pr.yml",
                         "event": "pull_request", "status": "completed", "conclusion": "success",
                         "head_repository": {"full_name": reuse.REPO}, "head_sha": HEAD}
        self.jobs = [
            success("PR integration / Full gate", "Require every full check"),
            success("PR gate", "Require every planned check", f"Validated PR 7 tree {TREE} on {BASE} with {HEAD}"),
        ]

    def verify(self, revision=None, after=MERGE):
        with patch.object(reuse.subprocess, "check_output", side_effect=[revision or f"{TREE} {BASE} {HEAD}", after]), \
                patch.object(reuse, "api", side_effect=[
                    {"workflow_runs": [self.run_info]}, {"jobs": self.jobs}]) as api:
            result = reuse.validated_run(reuse.REPO, BASE, MERGE)
            if result:
                self.assertIn(f"head_sha={HEAD}", api.call_args_list[0].args[0])
                self.assertIn("/runs/13/attempts/2/jobs", api.call_args_list[1].args[0])
            return result

    def test_exact_merge_only(self):
        self.assertEqual(self.verify(), 13)
        for revision in [f"{TREE} {BASE}", f"{TREE} {HEAD} {BASE}", f"{HEAD} {BASE} {HEAD}",
                         f"{TREE} {BASE} {HEAD} {HEAD}", f"{TREE} {BASE} {TREE}"]:
            self.assertIsNone(self.verify(revision))
        self.assertIsNone(self.verify(after=HEAD))

    def test_pr_gate_alone_and_incomplete_steps_are_not_proof(self):
        jobs = self.jobs
        for index in range(2):
            for result in ["failure", "cancelled", "skipped"]:
                self.jobs = copy.deepcopy(jobs)
                self.jobs[index]["conclusion"] = result
                self.assertIsNone(self.verify())
            for step in range(len(jobs[index]["steps"])):
                self.jobs = copy.deepcopy(jobs)
                self.jobs[index]["steps"][step]["conclusion"] = "skipped"
                self.assertIsNone(self.verify())
        self.jobs = jobs[1:]
        self.assertIsNone(self.verify())

    def test_untrusted_or_superseded_work_falls_back_to_full(self):
        for change in [{"event": "push"}, {"status": "queued"}, {"conclusion": "failure"},
                       {"head_repository": {"full_name": "fork/pobr"}}, {"head_repository": None},
                       {"path": ".github/workflows/other.yml"}, {"head_sha": BASE}]:
            with patch.dict(self.run_info, change):
                self.assertIsNone(self.verify())
        with patch.object(reuse.subprocess, "check_output", side_effect=subprocess.TimeoutExpired("gh", 1)):
            self.assertIsNone(reuse.validated_run(reuse.REPO, BASE, MERGE))

    def test_dispatch_reuses_open_pr_or_matching_manual_run(self):
        ref = "fix/branch"
        pr = {"number": 7, "base": {"sha": BASE}, "updated_at": datetime.now(UTC).isoformat(),
              "head": {"ref": ref, "sha": HEAD, "repo": {"full_name": reuse.REPO}}, "html_url": "pr-url"}
        auto = dict(self.run_info, head_branch=ref, html_url="pr-run")
        for jobs, expected in [(self.jobs, "pr-run"), (self.jobs[1:], None)]:
            with patch.object(reuse, "api", side_effect=[
                    {"sha": HEAD}, [pr], {"workflow_runs": [auto]}, {"jobs": jobs}]):
                self.assertEqual(reuse.existing_ci(ref), expected)
        with patch.object(reuse, "api", side_effect=[{"sha": HEAD}, [pr], {"workflow_runs": []}]):
            with self.assertRaisesRegex(ValueError, "Wait for automatic"):
                reuse.existing_ci(ref)
        with patch.object(reuse, "api", side_effect=[{"sha": HEAD}, [dict(pr, updated_at="2025-01-01T00:00:00Z")],
                                                    {"workflow_runs": []}]):
            self.assertIsNone(reuse.existing_ci(ref))
        for stale in (dict(pr, number=8), dict(pr, base={"sha": TREE})):
            with patch.object(reuse, "api", side_effect=[{"sha": HEAD}, [stale],
                                                        {"workflow_runs": [auto]}, {"jobs": self.jobs}]):
                self.assertIsNone(reuse.existing_ci(ref))
        running = dict(auto, status="in_progress", conclusion=None, pull_requests=[pr])
        with patch.object(reuse, "api", side_effect=[{"sha": HEAD}, [pr], {"workflow_runs": [running]},
                                                    {"jobs": [success("plan checks")]}]):
            with self.assertRaisesRegex(ValueError, "selection in progress"):
                reuse.existing_ci(ref)
        for bad_conclusion in ("timed_out", "action_required", "startup_failure", "failure", "cancelled", "skipped"):
            with self.subTest(conclusion=bad_conclusion):
                bad_job = {"name": "PR integration / Rust", "status": "completed", "conclusion": bad_conclusion}
                with patch.object(reuse, "api", side_effect=[{"sha": HEAD}, [pr], {"workflow_runs": [running]},
                                                            {"jobs": [success("plan checks"), bad_job]}]):
                    with self.assertRaisesRegex(ValueError, "selection in progress"):
                        reuse.existing_ci(ref)
        for ok_conclusion in (None, "success"):
            with self.subTest(conclusion=ok_conclusion):
                ok_job = {"name": "PR integration / Rust", "status": "in_progress" if ok_conclusion is None else "completed",
                          "conclusion": ok_conclusion}
                with patch.object(reuse, "api", side_effect=[{"sha": HEAD}, [pr], {"workflow_runs": [running]},
                                                            {"jobs": [success("plan checks"), ok_job]}]):
                    self.assertEqual(reuse.existing_ci(ref), "pr-run")
        with patch.object(reuse, "api", side_effect=[{"sha": BASE}, [pr]]):
            with self.assertRaisesRegex(ValueError, "moved"):
                reuse.existing_ci(ref)
        manual = dict(self.run_info, path=".github/workflows/ci.yml", event="workflow_dispatch",
                      head_branch=ref, html_url="run-url")
        for changes, expected in [({}, "run-url"), ({"conclusion": "failure"}, None),
                                  ({"status": "in_progress", "conclusion": None}, "run-url"),
                                  ({"head_sha": TREE}, None), ({"head_branch": "other"}, None)]:
            with patch.object(reuse, "api", side_effect=[
                    {"sha": HEAD}, [], {"workflow_runs": [{**manual, **changes}]},
                    {"jobs": [success("Full gate", "Require every full check")]}]):
                self.assertEqual(reuse.existing_ci(ref), expected)

    def test_docs_only_master_run_is_not_full_ci(self):
        push = dict(self.run_info, head_branch="master", event="push", html_url="push-run")
        for jobs, expected in [
                (self.jobs[1:], None),
                (self.jobs[1:] + [success("plan checks", "Confirm validated PR tree")], "push-run"),
                ([success("master integration / Full gate", "Require every full check")], "push-run")]:
            with patch.object(reuse, "api", side_effect=[
                    {"sha": HEAD}, [], {"workflow_runs": [push]}, {"jobs": jobs}]):
                self.assertEqual(reuse.existing_ci("master"), expected)
