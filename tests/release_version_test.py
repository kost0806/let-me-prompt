#!/usr/bin/env python3
"""tools/release_version.py 시험 (릴리스 만들기 워크플로 bump.yml, D48). 표준 라이브러리 unittest.

    python3 -I tests/release_version_test.py

마지막 시험은 저장소 사본(임시 폴더)의 진짜 Cargo.toml·Cargo.lock을 바꾸고 두 줄만 바뀌었는지,
`cargo metadata --locked --offline`이 잠금 파일을 고치지 않고 통과하는지 본다 (cargo가 없으면 건너뜀).
"""
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
spec = importlib.util.spec_from_file_location("release_version", os.path.join(ROOT, "tools", "release_version.py"))
rv = importlib.util.module_from_spec(spec)
spec.loader.exec_module(rv)


def read(path):
    with open(path, encoding="utf-8", newline="") as f:
        return f.read()


class NextVersion(unittest.TestCase):
    def test_no_tags(self):
        self.assertEqual(rv.next_version([], "patch", "0.0.0"), "0.0.1")
        self.assertEqual(rv.next_version([], "minor", "0.1.0"), "0.1.0")  # 첫 릴리스: Cargo.toml이 이미 0.1.0
        self.assertEqual(rv.next_version([], "major", "0.1.0"), "1.0.0")

    def test_semver_order(self):
        tags = ["v0.9.3", "v0.10.0", "v0.2.11"]
        self.assertEqual(rv.next_version(tags, "patch", "0.1.0"), "0.10.1")
        self.assertEqual(rv.next_version(list(reversed(tags)), "minor", "0.1.0"), "0.11.0")

    def test_ignores_other_tags(self):
        tags = ["v0.1.0", "v9.0.0-rc.1", "v2.0", "3.0.0", "v01.0.0", "release-5", "v4.0.0.1", " ", ""]
        self.assertEqual(rv.next_version(tags, "patch", "0.1.0"), "0.1.1")
        self.assertEqual(rv.next_version(["v9.0.0-rc.1"], "minor", "0.1.0"), "0.1.0")

    def test_bump_kinds(self):
        tags = ["v1.2.3"]
        self.assertEqual(rv.next_version(tags, "patch", "1.2.3"), "1.2.4")
        self.assertEqual(rv.next_version(tags, "minor", "1.2.3"), "1.3.0")
        self.assertEqual(rv.next_version(tags, "major", "1.2.3"), "2.0.0")
        with self.assertRaises(rv.Stop):
            rv.next_version(tags, "huge", "1.2.3")

    def test_existing_tag(self):
        # 가장 높은 vX.Y.Z를 올린 값이라 같은 vX.Y.Z 태그는 목록에 있을 수 없다. 그래도 따로 알려진 태그(원격 등)와
        # 겹치면 멈춘다. (실제로는 git push --atomic도 이미 있는 태그를 거절한다.)
        with self.assertRaisesRegex(rv.Stop, "태그 v0.2.0 가 이미 있습니다"):
            rv.next_version(["v0.1.0"], "minor", "0.1.0", existing=["v0.2.0"])
        self.assertEqual(rv.next_version(["v0.1.0"], "minor", "0.1.0", existing=["v0.2.0-rc.1"]), "0.2.0")

    def test_lower_than_cargo(self):
        with self.assertRaisesRegex(rv.Stop, "Cargo.toml 버전 0.2.0 보다 낮습니다"):
            rv.next_version([], "patch", "0.2.0")
        with self.assertRaisesRegex(rv.Stop, "낮습니다"):
            rv.next_version(["v0.1.0"], "patch", "1.0.0")
        self.assertEqual(rv.next_version(["v0.1.0"], "minor", "0.2.0"), "0.2.0")

    def test_release_commit(self):
        self.assertTrue(rv.is_release_commit("릴리스 v0.1.0", rv.BOT_EMAIL))
        self.assertFalse(rv.is_release_commit("릴리스 v0.1.0", "someone@example.com"))
        self.assertFalse(rv.is_release_commit("릴리스 준비", rv.BOT_EMAIL))


class SetVersion(unittest.TestCase):
    def test_toml_only_package_version(self):
        text = '[package]\nname = "lmp"\nversion = "0.1.0"\n\n[dependencies]\nfoo = { version = "0.1.0" }\n'
        out = rv.set_cargo_toml(text, "0.2.0")
        self.assertEqual(out, text.replace('version = "0.1.0"\n\n', 'version = "0.2.0"\n\n'))

    def test_lock_skips_external_same_name(self):
        text = (
            'version = 4\n\n[[package]]\nname = "lmp"\nversion = "0.1.0"\nsource = "registry+x"\n\n'
            '[[package]]\nname = "lmp"\nversion = "0.1.0"\ndependencies = [\n "a",\n]\n\n'
            '[[package]]\nname = "a"\nversion = "0.1.0"\nsource = "registry+x"\n'
        )
        out = rv.set_cargo_lock(text, "0.3.0")
        diff = [(a, b) for a, b in zip(text.splitlines(), out.splitlines()) if a != b]
        self.assertEqual(diff, [('version = "0.1.0"', 'version = "0.3.0"')])
        self.assertEqual(out.splitlines()[9], 'version = "0.3.0"')

    def test_real_files_in_repo_copy(self):
        tmp = tempfile.mkdtemp(prefix="lmp-relver.")
        self.addCleanup(shutil.rmtree, tmp)
        repo = os.path.join(tmp, "repo")
        os.mkdir(repo)
        for name in ("Cargo.toml", "Cargo.lock"):
            shutil.copy2(os.path.join(ROOT, name), repo)
        shutil.copytree(os.path.join(ROOT, "src"), os.path.join(repo, "src"))
        for extra in ("examples", "tests", "benches"):
            if os.path.isdir(os.path.join(ROOT, extra)):
                shutil.copytree(os.path.join(ROOT, extra), os.path.join(repo, extra))
        toml, lock = os.path.join(repo, "Cargo.toml"), os.path.join(repo, "Cargo.lock")
        old = {p: read(p) for p in (toml, lock)}
        cur = rv.cargo_toml_version(old[toml])
        self.assertEqual(rv.lock_package_version(old[lock]), cur)
        # 같은 버전이면 아무것도 바꾸지 않는다.
        self.assertFalse(rv.set_version(cur, toml, lock))
        self.assertEqual(read(toml), old[toml])
        self.assertEqual(read(lock), old[lock])
        target = rv.fmt(rv.bump(rv.parse_version(cur), "major"))
        self.assertTrue(rv.set_version(target, toml, lock))
        for p in (toml, lock):
            new = read(p)
            a, b = old[p].splitlines(), new.splitlines()
            self.assertEqual(len(a), len(b))
            diff = [(x, y) for x, y in zip(a, b) if x != y]
            self.assertEqual(diff, [(f'version = "{cur}"', f'version = "{target}"')], p)
        cargo = shutil.which("cargo")
        if not cargo:
            self.skipTest("cargo 없음: lockfile 확인 건너뜀")
        # --no-deps는 Cargo.lock을 맞춰 보지 않으므로(Cargo.toml만 바꿔도 통과) 의존성까지 푼다. 네트워크 없이
        # 내려받아 둔 레지스트리로만 (CI에서는 cargo clippy·test 뒤에 돈다). --locked: 잠금 파일을 고쳐야 하면 실패.
        r = subprocess.run(
            [cargo, "metadata", "--locked", "--offline", "--format-version", "1"],
            cwd=repo, capture_output=True, text=True,
        )
        self.assertEqual(r.returncode, 0, r.stderr)
        meta = json.loads(r.stdout)
        mine = [p["version"] for p in meta["packages"] if p["name"] == rv.PACKAGE and p["source"] is None]
        self.assertEqual(mine, [target])
        self.assertEqual(read(lock), rv.set_cargo_lock(old[lock], target))  # cargo가 잠금 파일을 고치지 않음
        # 거꾸로: Cargo.toml만 바꾸면 같은 명령이 실패해야 이 확인이 뜻이 있다.
        with open(toml, "w", encoding="utf-8") as f:
            f.write(rv.set_cargo_toml(old[toml], rv.fmt(rv.bump(rv.parse_version(target), "major"))))
        r = subprocess.run([cargo, "metadata", "--locked", "--offline", "--format-version", "1"],
                           cwd=repo, capture_output=True, text=True)
        self.assertNotEqual(r.returncode, 0)

    def test_cli(self):
        tool = os.path.join(ROOT, "tools", "release_version.py")
        tmp = tempfile.mkdtemp(prefix="lmp-relver.")
        self.addCleanup(shutil.rmtree, tmp)
        toml = os.path.join(tmp, "Cargo.toml")
        with open(toml, "w") as f:
            f.write('[package]\nname = "lmp"\nversion = "0.1.0"\n')
        r = subprocess.run([sys.executable, "-I", tool, "next", "--bump", "minor", "--cargo-toml", toml],
                           input="", capture_output=True, text=True)
        self.assertEqual((r.returncode, r.stdout), (0, "0.1.0\n"))
        r = subprocess.run([sys.executable, "-I", tool, "next", "--bump", "minor", "--cargo-toml", toml],
                           input="v0.0.5\nv0.1.0\n", capture_output=True, text=True)
        self.assertEqual((r.returncode, r.stdout), (0, "0.2.0\n"))
        r = subprocess.run([sys.executable, "-I", tool, "next", "--bump", "patch", "--cargo-toml", toml],
                           input="", capture_output=True, text=True)
        self.assertEqual(r.returncode, 1)
        self.assertIn("낮습니다", r.stderr)
        r = subprocess.run([sys.executable, "-I", tool, "is-release-commit", "--subject", "릴리스 v0.1.0",
                            "--author-email", rv.BOT_EMAIL])
        self.assertEqual(r.returncode, 0)


if __name__ == "__main__":
    unittest.main(verbosity=2)
