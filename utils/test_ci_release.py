"""Use real Git commits to exercise the incoming-history checks."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import ci_release as ci


class ReleasePolicyTest(unittest.TestCase):
    def setUp(self):
        repo = tempfile.TemporaryDirectory()
        self.addCleanup(repo.cleanup)
        self.root = Path(repo.name)
        self.enterContext(patch.object(ci, "ROOT", self.root))
        self.git("init", "-q", "-b", "main")
        self.version = self.root / ci.VERSION_FILE
        self.version.parent.mkdir()
        self.base = self.commit("1.9.0", 100)

    def git(self, *args, **env):
        return subprocess.check_output(
            ["git", *args], cwd=self.root, text=True, env=os.environ | env
        ).strip()

    def commit(self, version, code, author="+0000", committer="+0000"):
        self.version.write_text(f"versionName={version}\nversionCode={code}\n")
        self.git("add", ci.VERSION_FILE)
        self.git(
            "-c",
            "commit.gpgsign=false",
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "-qm",
            "fixture",
            "--allow-empty",
            GIT_AUTHOR_DATE="1700000000 " + author,
            GIT_COMMITTER_DATE="1700000000 " + committer,
        )
        return self.git("rev-parse", "HEAD")

    def test_numeric_increase(self):
        ci.check_commits(self.base, self.commit("1.10.0", 101))

    def test_both_version_fields_must_increase(self):
        for version, code in (("1.9.0", 101), ("1.8.0", 102), ("1.10.0", 100)):
            with (
                self.subTest(version=version, code=code),
                self.assertRaisesRegex(ValueError, "Increase"),
            ):
                ci.check_commits(self.base, self.commit(version, code))

    def test_non_utc_author_inside_range(self):
        self.commit("1.9.1", 101, author="+0530")
        with self.assertRaisesRegex(ValueError, "author .*0530"):
            ci.check_commits(self.base, self.commit("1.10.0", 102))

    def test_non_utc_committer(self):
        with self.assertRaisesRegex(ValueError, "committer -0600"):
            ci.check_commits(self.base, self.commit("2.0.0", 102, committer="-0600"))

    def test_invalid_versions(self):
        for text in (
            "versionName=01.0.0\nversionCode=123",
            "versionName=1.0.0\nversionCode=2100000001",
            "versionName=1.0.0\nversionCode=1\nextra=true",
        ):
            with self.assertRaises(ValueError):
                ci.parse_version(text)
