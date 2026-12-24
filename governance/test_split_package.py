#!/usr/bin/env python3
"""Tests for .github/scripts/split-package.sh (#69). Run: python3 governance/test_split_package.py

Builds a throwaway monorepo with git and checks what the split of each new package contains and that the
split is a pure function of history (the push to a split repo is never forced).
"""
import os
import pathlib
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
SCRIPT = ROOT / ".github" / "scripts" / "split-package.sh"

GO_MOD_LG = """module github.com/sussurrante/whisper-laravel-go

go 1.27

require (
	github.com/sussurrante/whisper-go v0.0.0
	go.laravel.com v0.5.0
)

// The language package is built from the monorepo until it is released; the read-only split replaces
// this line with a version.
replace github.com/sussurrante/whisper-go => ../go
"""
CARGO = """[package]
name = "sussurrante-whisper-laravel-rust"

[dependencies]
sussurrante-whisper = { path = "../rust", default-features = false }
base64 = "0.22"
"""
PIN = '{"schema":1,"core_version":"1.0.0","tag":"core-v1.0.0","repository":"o/r","targets":{}}'


class Repo:
    made = []

    def __init__(self):
        Repo.made.append(self)
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = pathlib.Path(self.tmp.name)
        self.n = 0
        self.git("init", "-q", "-b", "main")
        self.git("config", "user.name", "T")
        self.git("config", "user.email", "t@example.com")

    def git(self, *args, check=True, env=None):
        e = dict(os.environ, **(env or {}))
        r = subprocess.run(["git", *args], cwd=self.dir, text=True, capture_output=True, env=e)
        if check and r.returncode:
            raise AssertionError(f"git {args}: {r.stderr}")
        return r

    def commit(self, files, msg="c", remove=()):
        for name, text in files.items():
            p = self.dir / name
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(text)
        for name in remove:
            (self.dir / name).unlink()
        self.n += 1
        date = f"2026-12-{10 + self.n:02d}T12:00:00+0000"
        self.git("add", "-A")
        self.git("commit", "-q", "-m", msg, env={"GIT_AUTHOR_DATE": date, "GIT_COMMITTER_DATE": date})

    def split(self, prefix, rev="HEAD"):
        r = subprocess.run([str(SCRIPT), prefix, rev], cwd=self.dir, text=True, capture_output=True)
        self.last = r
        return r.stdout.strip() if r.returncode == 0 else None

    def check(self, prefix, rev="HEAD"):
        return subprocess.run([str(SCRIPT), "--release-check", prefix, rev], cwd=self.dir, text=True, capture_output=True)

    def files(self, sha):
        return self.git("ls-tree", "-r", "--name-only", sha).stdout.split()

    def show(self, sha, path):
        return self.git("show", f"{sha}:{path}").stdout

    def is_ancestor(self, a, b):
        return self.git("merge-base", "--is-ancestor", a, b, check=False).returncode == 0


class SplitPackage(unittest.TestCase):
    def tearDown(self):
        for r in Repo.made:
            r.tmp.cleanup()
        Repo.made.clear()

    def go_repo(self):
        r = Repo()
        r.commit({"go/go.mod": "module github.com/sussurrante/whisper-go\n", "go/resources/README.md": "r\n", "php/a": "1"}, "first")
        r.commit({"go/conformance-driver/go.mod": "module d\n", "go/conformance-driver/main.go": "package main\n", "go/x.go": "package x\n"}, "driver")
        r.commit({"go/resources/core-pin.json": PIN}, "pin")
        return r

    def test_go_split_leaves_out_the_driver_and_keeps_resources_and_the_pin(self):
        r = self.go_repo()
        sha = r.split("go")
        self.assertIsNotNone(sha, r.last.stderr)
        files = r.files(sha)
        self.assertFalse([f for f in files if f.startswith("conformance-driver")], files)
        for want in ("go.mod", "x.go", "resources/README.md", "resources/core-pin.json"):
            self.assertIn(want, files)
        self.assertEqual(r.show(sha, "resources/core-pin.json"), PIN)
        # No commit of the history carries the driver.
        for c in r.git("rev-list", sha).stdout.split():
            self.assertFalse([f for f in r.files(c) if f.startswith("conformance-driver")])

    def test_the_split_is_deterministic_and_keeps_authors_dates_and_messages(self):
        r = self.go_repo()
        a, b = r.split("go"), r.split("go")
        self.assertEqual(a, b)
        sub = r.git("subtree", "split", "--prefix=go", "HEAD").stdout.strip()
        # The commit that needed no change keeps the subtree-split id; the one with the driver differs.
        self.assertEqual(r.git("rev-list", "--reverse", a).stdout.split()[0], r.git("rev-list", "--reverse", sub).stdout.split()[0])
        self.assertEqual(r.git("log", "-1", "--format=%an|%ae|%ad|%cd|%s", "--date=raw", a).stdout,
                         r.git("log", "-1", "--format=%an|%ae|%ad|%cd|%s", "--date=raw", sub).stdout)
        # A fresh clone of the same history gives the same commit.
        clone = Repo()
        clone.git("fetch", "-q", str(r.dir), "main")
        clone.git("reset", "-q", "--hard", "FETCH_HEAD")
        self.assertEqual(clone.split("go"), a)

    def test_a_later_commit_makes_the_push_a_fast_forward(self):
        r = self.go_repo()
        before = r.split("go")
        r.commit({"go/x.go": "package x // 2\n", "go/conformance-driver/main.go": "package main // 2\n"}, "later")
        after = r.split("go")
        self.assertNotEqual(before, after)
        self.assertTrue(r.is_ancestor(before, after))
        # Another package's commit does not move it.
        r.commit({"php/a": "2"}, "php only")
        self.assertEqual(r.split("go"), after)

    def test_laravel_go_drops_the_replace_and_its_comment_and_nothing_else(self):
        r = Repo()
        r.commit({"laravel-go/go.mod": GO_MOD_LG, "laravel-go/provider.go": "package p\n"})
        sha = r.split("laravel-go")
        mod = r.show(sha, "go.mod")
        self.assertNotIn("replace", mod)
        self.assertNotIn("built from the monorepo", mod)
        self.assertIn("go.laravel.com v0.5.0", mod)
        self.assertIn("github.com/sussurrante/whisper-go v0.0.0", mod)
        self.assertTrue(mod.endswith(")\n"), repr(mod[-20:]))
        self.assertEqual(r.show(sha, "provider.go"), "package p\n")

    def test_laravel_rust_drops_the_path_only_when_a_version_is_there(self):
        r = Repo()
        r.commit({"laravel-rust/Cargo.toml": CARGO})
        self.assertIn('path = "../rust"', r.show(r.split("laravel-rust"), "Cargo.toml"))
        r.commit({"laravel-rust/Cargo.toml": CARGO.replace('{ path', '{ version = "1.0.0", path')})
        cargo = r.show(r.split("laravel-rust"), "Cargo.toml")
        self.assertIn('sussurrante-whisper = { version = "1.0.0", default-features = false }', cargo)
        self.assertIn('base64 = "0.22"', cargo)

    def test_the_plain_splits_are_the_subtree_split(self):
        r = Repo()
        r.commit({"php/composer.json": "{}", "laravel/composer.json": "{}"})
        for p in ("php", "laravel"):
            self.assertEqual(r.split(p), r.git("subtree", "split", f"--prefix={p}", "HEAD").stdout.strip())

    def test_an_unknown_prefix_is_refused(self):
        r = Repo()
        r.commit({"x/a": "1"})
        self.assertIsNone(r.split("x"))
        self.assertEqual(r.last.returncode, 2)

    def test_release_check_go_needs_a_real_pin(self):
        r = self.go_repo()
        self.assertEqual(r.check("go").returncode, 0)
        r.commit({"go/resources/core-pin.json": PIN.replace("core-v1.0.0", "core-v1.0.0-dryrun")})
        self.assertEqual(r.check("go").returncode, 3)
        r.commit({}, remove=["go/resources/core-pin.json"])
        res = r.check("go")
        self.assertEqual(res.returncode, 3)
        self.assertIn("core-pin.json", res.stderr)

    def test_release_check_laravel_go_needs_a_released_whisper_go(self):
        r = Repo()
        r.commit({"laravel-go/go.mod": GO_MOD_LG})
        self.assertEqual(r.check("laravel-go").returncode, 3)
        r.commit({"laravel-go/go.mod": GO_MOD_LG.replace("whisper-go v0.0.0", "whisper-go v1.0.0")})
        self.assertEqual(r.check("laravel-go").returncode, 0)

    def test_release_check_laravel_rust_needs_a_version_on_the_dependency(self):
        r = Repo()
        r.commit({"laravel-rust/Cargo.toml": CARGO})
        self.assertEqual(r.check("laravel-rust").returncode, 3)
        r.commit({"laravel-rust/Cargo.toml": CARGO.replace('{ path', '{ version = "1.0.0", path')})
        self.assertEqual(r.check("laravel-rust").returncode, 0)


if __name__ == "__main__":
    unittest.main()
