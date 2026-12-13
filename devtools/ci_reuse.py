"""Verify a green PR merge tree before reusing its checks on a protected push."""

from datetime import UTC, datetime, timedelta
import json
import re
import subprocess
from urllib.parse import quote


REPO = "ackness/pobr"


def api(path):
    result = subprocess.run(["gh", "api", path], capture_output=True, text=True,
                            timeout=20, check=True)
    return json.loads(result.stdout)


def run_jobs(repository, run):
    run_id, attempt = int(run["id"]), int(run["run_attempt"])
    return api(f"repos/{repository}/actions/runs/{run_id}/attempts/{attempt}/jobs?per_page=100")["jobs"]


def existing_ci(ref):
    """Reuse only an active or successful full run for this exact ref and SHA."""
    sha = api(f"repos/{REPO}/commits/{quote(ref, safe='')}")["sha"]
    if not re.fullmatch(r"[a-f0-9]{40}", sha):
        raise ValueError("Invalid remote commit")
    prs = api(f"repos/{REPO}/pulls?state=open&base=master&head=ackness:{quote(ref, safe='')}")
    current_pr = None
    for pr in prs:
        head = pr["head"]
        if head["ref"] == ref and head["repo"]["full_name"] == REPO:
            if head["sha"] != sha:
                raise ValueError("Branch moved during CI lookup; retry")
            current_pr = pr
    recent = api(f"repos/{REPO}/actions/runs?head_sha={sha}&per_page=100")
    seen = set()
    for run in recent["workflow_runs"]:
        if (run["head_sha"] != sha or run["head_branch"] != ref
                or (run.get("head_repository") or {}).get("full_name") != REPO):
            continue
        key = (run["path"], run["event"])
        if key in seen:
            continue
        seen.add(key)
        if key == (".github/workflows/pr.yml", "pull_request") and current_pr:
            prefix = "PR integration / "
        elif key == (".github/workflows/pr.yml", "push") and ref == "master":
            prefix = "master integration / "
        elif key == (".github/workflows/release.yml", "push"):
            prefix = "release validation / "
        elif run["path"] == ".github/workflows/ci.yml" and run["event"] in ("schedule", "workflow_dispatch"):
            prefix = ""
        else:
            continue

        if run["status"] != "completed":
            if not prefix or prefix == "release validation / ":
                return run["html_url"]
            jobs = run_jobs(REPO, run)
            if run["event"] == "pull_request" and not any(
                pr["number"] == current_pr["number"] and pr["base"]["sha"] == current_pr["base"]["sha"]
                and pr["head"]["sha"] == sha for pr in run.get("pull_requests", [])
            ):
                raise ValueError(f"PR validation is still running; check the base at {run['html_url']}")
            if any(j["name"].startswith(prefix) and j["conclusion"] not in ("skipped", "failure", "cancelled")
                   for j in jobs):
                return run["html_url"]
            # The runner can publish plan success before the called workflow's
            # first job appears. Never queue another build in this interval.
            raise ValueError(f"CI selection in progress; see {run['html_url']}")
        elif run["conclusion"] == "success":
            jobs = run_jobs(REPO, run)
            if run["event"] == "pull_request":
                if pr_proof(jobs, current_pr["base"]["sha"], sha, number=current_pr["number"]):
                    return run["html_url"]
                continue
            gate = succeeded(jobs, prefix + "Full gate")
            if gate and succeeded(gate["steps"], "Require every full check"):
                return run["html_url"]
            if prefix == "master integration / " and verified_push(jobs):
                return run["html_url"]
    # Allow Actions to register a new PR run. A skipped trigger must not prevent
    # an explicit manual check indefinitely.
    if (current_pr and (".github/workflows/pr.yml", "pull_request") not in seen
            and datetime.now(UTC) - datetime.fromisoformat(current_pr["updated_at"]) < timedelta(seconds=90)):
        raise ValueError(f"Wait for automatic PR checks to start: {current_pr['html_url']}")
    return None


def verified_push(jobs):
    plan = succeeded(jobs, "plan checks")
    gate = succeeded(jobs, "PR gate")
    return (plan and gate and succeeded(plan["steps"], "Confirm validated PR tree")
            and succeeded(gate["steps"], "Require every planned check"))


def succeeded(items, name):
    matches = [item for item in items if item["name"] == name]
    if len(matches) == 1 and matches[0]["status"] == "completed" and matches[0]["conclusion"] == "success":
        return matches[0]
    return None


def pr_proof(jobs, base, head, *, tree=None, number=None):
    full = succeeded(jobs, "PR integration / Full gate")
    gate = succeeded(jobs, "PR gate")
    if not (full and gate and succeeded(full["steps"], "Require every full check")
            and succeeded(gate["steps"], "Require every planned check")):
        return False
    for step in gate["steps"]:
        match = re.fullmatch(r"Validated PR ([1-9][0-9]*) tree ([a-f0-9]{40}) on ([a-f0-9]{40}) with ([a-f0-9]{40})",
                             step["name"])
        if (match and match[3] == base and match[4] == head
                and (tree is None or match[2] == tree)
                and (number is None or int(match[1]) == number)
                and succeeded(gate["steps"], step["name"])):
            return True
    return False


def validated_run(repository, before, after):
    """Return only a run ID. No PR files or artifacts enter a push or release."""
    if not all(re.fullmatch(r"[a-f0-9]{40}", sha or "") for sha in (before, after)):
        return None
    try:
        # A direct push, conflict resolution or a batch of merges needs fresh CI.
        revision = subprocess.check_output(
            ["git", "show", "-s", "--format=%T %P", "HEAD"], text=True).split()
        if len(revision) != 3 or revision[1] != before:
            return None
        tree, base, head = revision
        if subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip() != after:
            return None
        prefix = f"repos/{repository}/actions"
        runs = api(f"{prefix}/workflows/pr.yml/runs?event=pull_request&head_sha={head}&per_page=1")
        run = runs["workflow_runs"][0]
        if (run["event"] != "pull_request" or run["path"] != ".github/workflows/pr.yml"
                or run["head_sha"] != head or run["head_repository"]["full_name"] != repository
                or run["status"] != "completed" or run["conclusion"] != "success"):
            return None
        jobs = run_jobs(repository, run)
        if pr_proof(jobs, base, head, tree=tree):
            return int(run["id"])
    except (OSError, ValueError, IndexError, KeyError, TypeError, subprocess.SubprocessError) as error:
        print(f"Cannot confirm previous PR checks ({type(error).__name__}); running full validation.")
    return None
