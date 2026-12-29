#!/usr/bin/env python3
"""eno-rs-keys.py with a stand-in for docker:  python3 -B infra/vn-node/rs/test_keys.py"""
import json
import os
import stat
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent / "eno-rs-keys.py"
PEPPER = "test-pepper-value-that-is-long-enough"
# In src/lib/auth/handoff.test.ts too.
FROM_PEPPER = "7823aab738d04d20a1b0c35a4bfc6a9894934e7def2ac96ede17799f61dd545c"
FROM_SECRET = "5141f310119eee3fbdc51c4dbe94d699a6c7d888fba4cb4e680782afda465d7a"


class Keys(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.dir = Path(folder.name)
        self.env = self.dir / "eno-rs.env"
        self.env.write_text("EDGE_SECRET=a\nENO_RS_HANDOFF_PAIR_KEY=old\nLAST=b=c\n")
        docker = self.dir / "docker"
        docker.write_text(f'#!/bin/sh\n[ "$4" = eno-vn-app ] && cat "{self.dir}/site"\n')
        docker.chmod(0o755)

    def run_it(self, site, *args):
        (self.dir / "site").write_text(json.dumps([f"{k}={v}" for k, v in site.items()]))
        env = {**os.environ, "PATH": f"{self.dir}:{os.environ['PATH']}", "ENO_RS_ENV_FILE": str(self.env), "ENO_DEPLOY_LOCK": str(self.dir / "lock")}
        done = subprocess.run([sys.executable, "-B", str(SCRIPT), *args], capture_output=True, text=True, env=env)
        for secret in (*site.values(), FROM_PEPPER, FROM_SECRET):
            self.assertFalse(secret and secret in done.stdout + done.stderr, "a secret was shown")
        return done

    def test_the_key_of_typescript_and_nothing_else_changes(self):
        site = {"IDENTITY_HASH_PEPPER": PEPPER, "SUPABASE_SECRET_KEY": "another-secret", "CRON_SECRET": "a-third-secret"}
        before = self.env.read_text()
        self.assertIn("ENO_RS_HANDOFF_PAIR_KEY: changes", self.run_it(site, "--look").stdout)
        self.assertEqual(self.env.read_text(), before)
        self.assertEqual(self.run_it(site).returncode, 0)
        wanted = f"EDGE_SECRET=a\nLAST=b=c\nENO_RS_HANDOFF_PAIR_KEY={FROM_PEPPER}\n"
        self.assertEqual(self.env.read_text(), wanted)
        self.assertEqual(stat.S_IMODE(self.env.stat().st_mode), 0o600)
        self.assertIn("nothing was changed", self.run_it(site).stdout)
        self.assertEqual(self.env.read_text(), wanted)
        self.run_it({**site, "IDENTITY_HASH_PEPPER": ""})
        self.assertIn(f"ENO_RS_HANDOFF_PAIR_KEY={FROM_SECRET}\n", self.env.read_text())

    def test_without_a_secret_nothing_is_written(self):
        before = self.env.read_text()
        self.assertEqual(self.run_it({"IDENTITY_HASH_PEPPER": "", "SUPABASE_SECRET_KEY": ""}).returncode, 1)
        self.env.write_text(before.rstrip("\n"))
        self.assertEqual(self.run_it({"SUPABASE_SECRET_KEY": "another-secret"}).returncode, 1)
        self.assertEqual(self.env.read_text(), before.rstrip("\n"))


if __name__ == "__main__":
    unittest.main()
