"""Compare release scans against the original whole-payload searches."""

import runpy
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCANNER = Path(__file__).resolve().parents[1] / ".githooks" / "scan-hygiene.py"
scanner = runpy.run_path(str(SCANNER))
TOKEN = b"x" * 24
SAMPLES = {
    "home-path": [
        prefix + b"\xe2\x98\x83" + b"x" * 2048 + b"/" for prefix in (rb"\/home\/", b"/Users/", rb"C:\\Users\\")
    ],
    "github-token": [prefix + TOKEN for prefix in b"ghp_ gho_ ghu_ ghs_ ghr_ github_pat_".split()],
    "aws-key": [prefix + b"0" * 16 for prefix in (b"AKIA", b"ASIA")],
    "slack-token": [prefix + TOKEN for prefix in b"xoxb- xoxa- xoxp- xoxr- xoxs-".split()],
    "private-key": [b"-----BEGIN " + b"A" * 2048 + b"PRIVATE KEY-----"],
    "api-key": [prefix + TOKEN for prefix in b"sk- AIza glpat- npm_".split()],
    "inline-credential": [
        prefix + b'"' + b"\n" * 2048 + b' : "' + TOKEN
        for prefix in b"ApiKey API_TOKEN access-token ClientSecret PassWord secret_key".split()
    ],
    "authorization": [prefix + b"\t" * 2048 + TOKEN for prefix in (b"BeArEr", b"BASIC")],
    "url-credential": [rb"hTtPs:\/\/a:" + b"," * 2048 + b"@"],
}


def original(raw):
    raw = raw.replace(b"\\\\", b"\\").replace(b"\\/", b"/")
    return {
        rule: raw.count(b"\n", 0, hit.start()) + 1
        for rule, pattern in scanner["PATTERNS"]
        if (hit := pattern.search(raw))
    }


class Hygiene(unittest.TestCase):
    def test_prefilters(self):
        self.assertEqual(SAMPLES.keys(), scanner["RULES"].keys())
        aws = SAMPLES["aws-key"][0]
        for raw in (b"x" + aws, aws + b"x", b"\x00" + aws + b',"'):
            self.assertEqual(scanner["findings"](raw), original(raw))
        for rule, samples in SAMPLES.items():
            for sample in samples:
                with self.subTest(rule=rule):
                    self.assertEqual(original(sample), {rule: 1})
                    self.assertEqual(scanner["findings"](sample), original(sample))

    def test_duplicate_release_files(self):
        # Straddle each nominal cut, then provide a safe cut before the next rule.
        parts = []
        for samples in reversed(SAMPLES.values()):
            sample = samples[0]
            padding = scanner["CHUNK_SIZE"] - len(sample) // 2 - 2
            parts.append(b'"' + b"." * padding + b"\n" + sample + b"\n,")
        raw = b"".join(parts) + b'"\n' + SAMPLES["aws-key"][1]
        lines = original(raw)
        self.assertEqual(lines.keys(), SAMPLES.keys())
        self.assertEqual(len(list(scanner["chunks"](raw))), len(parts) + 1)

        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for name in ("data", "dist"):
                (root / name).mkdir()
                (root / name / "sample").write_bytes(raw)
            result = subprocess.run(
                [sys.executable, "-I", SCANNER, "files", "data", "missing", "dist"],
                cwd=root,
                capture_output=True,
                check=False,
                text=True,
            )

        def messages(name):
            return [f"[{rule}] {name}/sample:{line} (value redacted)" for rule, line in lines.items()]

        self.assertEqual(result.returncode, 1)
        self.assertEqual(result.stdout, "")
        self.assertEqual(
            result.stderr.splitlines(), messages("data") + ["missing or linked release input"] + messages("dist")
        )


if __name__ == "__main__":
    unittest.main()
