#!/usr/bin/env python3
"""tools/release_version.py 시험 (릴리스 만들기 워크플로 bump.yml, D48·D51). 표준 라이브러리 unittest.

    python3 -I tests/release_version_test.py

마지막 시험은 저장소 사본(임시 폴더)의 진짜 Cargo.toml·Cargo.lock을 바꾸고 두 줄만 바뀌었는지,
`cargo metadata --locked --offline`이 잠금 파일을 고치지 않고 통과하는지 본다 (cargo가 없으면 건너뜀).
"""
import importlib.util
import json
import re
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

LINUX = "x86_64-unknown-linux-gnu"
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
        self.assertTrue(rv.is_release_commit("chore(release): v0.1.2", rv.BOT_EMAIL))
        self.assertFalse(rv.is_release_commit("chore(release): v0.1.2", "someone@example.com"))
        self.assertFalse(rv.is_release_commit("chore(release): 준비", rv.BOT_EMAIL))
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
        # 내려받아 둔 레지스트리로만: --filter-platform으로 리눅스 crate만 (cargo build·clippy·test가 받는 것. 없으면
        # windows-sys 같은 다른 플랫폼 crate까지 필요해 캐시가 빈 CI에서 실패). --locked: 잠금 파일을 고쳐야 하면 실패.
        r = subprocess.run(
            [cargo, "metadata", "--locked", "--offline", "--filter-platform", LINUX, "--format-version", "1"],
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
        r = subprocess.run([cargo, "metadata", "--locked", "--offline", "--filter-platform", LINUX, "--format-version", "1"],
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
        remote = os.path.join(tmp, "remote-tags")
        with open(remote, "w") as f:
            f.write("v0.1.0\nv0.2.0\n")
        r = subprocess.run([sys.executable, "-I", tool, "next", "--bump", "minor", "--cargo-toml", toml,
                            "--existing-tags-file", remote], input="v0.1.0\n", capture_output=True, text=True)
        self.assertEqual(r.returncode, 1)
        self.assertIn("태그 v0.2.0 가 이미 있습니다", r.stderr)
        r = subprocess.run([sys.executable, "-I", tool, "is-release-commit", "--subject", "릴리스 v0.1.0",
                            "--author-email", rv.BOT_EMAIL])
        self.assertEqual(r.returncode, 0)


class SetCli(unittest.TestCase):
    """bump.yml이 비교하는 set의 출력 문자열 ("changed"/"unchanged")."""

    def test_outputs(self):
        tool = os.path.join(ROOT, "tools", "release_version.py")
        tmp = tempfile.mkdtemp(prefix="lmp-relver.")
        self.addCleanup(shutil.rmtree, tmp)
        for name in ("Cargo.toml", "Cargo.lock"):
            shutil.copy2(os.path.join(ROOT, name), tmp)
        toml, lock = os.path.join(tmp, "Cargo.toml"), os.path.join(tmp, "Cargo.lock")
        cur = rv.cargo_toml_version(read(toml))

        def run(v):
            return subprocess.run([sys.executable, "-I", tool, "set", v, "--cargo-toml", toml, "--cargo-lock", lock],
                                  capture_output=True, text=True)

        r = run(cur)
        self.assertEqual((r.returncode, r.stdout), (0, "unchanged\n"))
        r = run("9.8.7")
        self.assertEqual((r.returncode, r.stdout), (0, "changed\n"))
        self.assertEqual(rv.cargo_toml_version(read(toml)), "9.8.7")
        r = run("9.8.7")
        self.assertEqual((r.returncode, r.stdout), (0, "unchanged\n"))
        r = run("9.8")
        self.assertEqual(r.returncode, 1)
        # bump.yml은 이 두 문자열만 받는다 (set과 mark-latest).
        with open(os.path.join(ROOT, ".github", "workflows", "bump.yml"), encoding="utf-8") as f:
            wf = f.read()
        self.assertIn('case "$result" in changed|unchanged)', wf)
        self.assertIn('case "$marks" in changed|unchanged)', wf)


def pr(number, labels=(), merged=True, base="main", title="제목"):
    return {"number": number, "title": title, "url": f"https://example.invalid/pull/{number}",
            "merged_at": "2026-12-17T00:00:00Z" if merged else None, "base": base, "labels": list(labels)}


class BumpFromPrs(unittest.TestCase):
    def test_largest_kind(self):
        self.assertEqual(rv.bump_from_prs([pr(1, ["release:patch"])]), "patch")
        self.assertEqual(rv.bump_from_prs([pr(1, ["release:patch"]), pr(2, ["bug", "release:minor"])]), "minor")
        self.assertEqual(rv.bump_from_prs([pr(3, ["release:major"]), pr(1, ["release:patch"])]), "major")
        self.assertIsNone(rv.bump_from_prs([]))
        # release:none: 그 PR만으로는 릴리스하지 않고, 다른 PR과 함께면 그 PR의 자리 (D53).
        self.assertIsNone(rv.bump_from_prs([pr(1, ["release:none"]), pr(2, ["release:none"])]))
        self.assertEqual(rv.bump_from_prs([pr(1, ["release:none"]), pr(2, ["release:patch"])]), "patch")
        with self.assertRaisesRegex(rv.Stop, r"#6 \(릴리스 라벨 여러 개: release:none, release:patch\)"):
            rv.bump_from_prs([pr(6, ["release:none", "release:patch"])])

    def test_auto_bump_before_1_0(self):
        # 1.0 전에는 주요 변경도 minor (D53). 1.0 뒤에는 그대로.
        self.assertEqual(rv.auto_bump("major", "v0.1.2"), "minor")
        self.assertEqual(rv.auto_bump("major", ""), "minor")  # 아직 릴리스 없음 (0.0.0)
        self.assertEqual(rv.auto_bump("major", "v1.0.0"), "major")
        self.assertEqual(rv.auto_bump("major", "v2.3.4"), "major")
        for kind in ("minor", "patch"):
            self.assertEqual(rv.auto_bump(kind, "v0.1.2"), kind)
            self.assertEqual(rv.auto_bump(kind, "v1.2.0"), kind)
        with self.assertRaises(rv.Stop):
            rv.auto_bump("major", "0.1.2")
        # 수동 실행의 major는 next가 그대로 올린다: 0.x → 1.0.0.
        self.assertEqual(rv.next_version(["v0.1.2"], "major", "0.1.2"), "1.0.0")

    def test_label_problems(self):
        with self.assertRaisesRegex(rv.Stop, r"#2 \(릴리스 라벨 없음\)"):
            rv.bump_from_prs([pr(1, ["release:patch"]), pr(2, ["bug"])])
        with self.assertRaisesRegex(rv.Stop, r"#4 \(릴리스 라벨 여러 개: release:major, release:patch\)"):
            rv.bump_from_prs([pr(4, ["release:patch", "release:major"])])
        # 비슷한 이름은 릴리스 라벨이 아니다.
        with self.assertRaisesRegex(rv.Stop, "라벨 없음"):
            rv.bump_from_prs([pr(5, ["release: patch", "Release:patch", "release:Patch", "patch"])])

    def test_merged_prs_filter_and_dedupe(self):
        values = [
            [pr(2, ["release:minor"]), pr(9, ["release:major"], merged=False)],  # 열린 PR은 빼기
            [],
            [pr(2, ["release:minor"]), pr(7, ["release:major"], base="other")],  # 다른 브랜치로 합친 PR은 빼기
            [pr(1, ["release:patch"])],
        ]
        got = rv.merged_prs(values, "main")
        self.assertEqual([p["number"] for p in got], [1, 2])
        self.assertEqual(rv.bump_from_prs(got), "minor")
        with self.assertRaises(rv.Stop):
            rv.merged_prs([{"number": 1}], "main")
        with self.assertRaises(rv.Stop):
            rv.merged_prs([[{"title": "번호 없음"}]], "main")

    def test_read_json_values(self):
        self.assertEqual(rv.read_json_values('[1]\n[]\n  [{"a": 2}]\n'), [[1], [], [{"a": 2}]])
        self.assertEqual(rv.read_json_values(""), [])
        self.assertEqual(rv.read_json_values("[1][2]"), [[1], [2]])
        with self.assertRaises(rv.Stop):
            rv.read_json_values("[1]\n[")

    def test_summary_lines(self):
        lines = rv.summary_lines([pr(1, ["release:patch"], title="줄\n바꿈"), pr(2, [], title="x" * 300)])
        self.assertEqual(lines[0], "- #1 줄 바꿈 → patch")
        self.assertTrue(lines[1].startswith("- #2 xxx") and lines[1].endswith("… → 릴리스 라벨 없음"), lines[1])
        self.assertLess(len(lines[1]), 160)

    def test_cli(self):
        tool = os.path.join(ROOT, "tools", "release_version.py")
        tmp = tempfile.mkdtemp(prefix="lmp-relver.")
        self.addCleanup(shutil.rmtree, tmp)
        prs, summary = os.path.join(tmp, "prs.json"), os.path.join(tmp, "summary.md")

        def run(*values):
            return run_tag("v0.1.2", *values)

        def run_tag(tag, *values):
            with open(prs, "w", encoding="utf-8") as f:
                f.write("".join(json.dumps(v, ensure_ascii=False) + "\n" for v in values))
            return subprocess.run([sys.executable, "-I", tool, "bump-from-prs", "--prs-file", prs, "--base", "main",
                                   "--last-tag", tag, "--summary-out", summary], capture_output=True, text=True)

        r = run([pr(1, ["release:patch"])], [pr(2, ["release:minor"], title="둘째")])
        self.assertEqual((r.returncode, r.stdout), (0, "minor\n"))
        self.assertEqual(read(summary), "- #1 제목 → patch\n- #2 둘째 → minor\n")
        r = run([], [pr(3, ["release:major"], merged=False)])
        self.assertEqual((r.returncode, r.stdout), (0, "none\n"))
        self.assertEqual(read(summary), "")
        r = run([pr(1, ["release:patch"])], [pr(2)])
        self.assertEqual(r.returncode, 1)
        self.assertIn("#2 (릴리스 라벨 없음)", r.stderr)
        self.assertIn("- #2 제목 → 릴리스 라벨 없음", read(summary))  # 멈출 때도 요약은 남긴다
        r = run([pr(1, ["release:none"])], [pr(2, ["release:none"], title="CI")])
        self.assertEqual((r.returncode, r.stdout), (0, "none\n"))
        self.assertEqual(read(summary), "- #1 제목 → none\n- #2 CI → none\n")
        r = run([pr(1, ["release:major"])], [pr(2, ["release:patch"])])
        self.assertEqual((r.returncode, r.stdout), (0, "minor\n"))
        self.assertIn("1.0 전(마지막 릴리스 v0.1.2)이라 major 대신 minor", read(summary))
        r = run_tag("", [pr(1, ["release:major"])])
        self.assertEqual((r.returncode, r.stdout), (0, "minor\n"))
        r = run_tag("v1.2.3", [pr(1, ["release:major"])])
        self.assertEqual((r.returncode, r.stdout), (0, "major\n"))
        self.assertNotIn("1.0 전", read(summary))


class MarkLatest(unittest.TestCase):
    def copy(self):
        tmp = tempfile.mkdtemp(prefix="lmp-relver.")
        self.addCleanup(shutil.rmtree, tmp)
        site, req = os.path.join(tmp, "index.html"), os.path.join(tmp, "REQUIREMENTS.md")
        shutil.copy2(os.path.join(ROOT, "site", "index.html"), site)
        shutil.copy2(os.path.join(ROOT, "docs", "REQUIREMENTS.md"), req)
        return site, req

    def test_real_files(self):
        site, req = self.copy()
        old = {p: read(p) for p in (site, req)}
        self.assertTrue(rv.mark_latest("v9.8.7", site, req))
        for p, want in ((site, 3), (req, 1)):
            a, b = old[p].splitlines(), read(p).splitlines()
            diff = [(x, y) for x, y in zip(a, b) if x != y]
            self.assertEqual(len(a), len(b))
            self.assertEqual(len(diff), want, diff)
            for x, y in diff:
                self.assertIn("v9.8.7", y)
                self.assertNotIn("v9.8.7", x)
        self.assertEqual(read(site).count("v9.8.7"), 5)  # 배지·바닥글은 주소와 글자에 하나씩
        self.assertIn('href="https://github.com/kost0806/let-me-prompt/releases/tag/v9.8.7">v9.8.7</a>', read(site))
        self.assertIn("--tag v9.8.7 --locked", read(site))
        self.assertTrue(read(req).splitlines()[0].endswith("최신 v9.8.7)"))
        # 두 번째는 바꿀 것이 없다.
        self.assertFalse(rv.mark_latest("v9.8.7", site, req))

    def test_missing_or_bad(self):
        with self.assertRaisesRegex(rv.Stop, "2개 찾아야 하는데 0개"):
            rv.mark_latest_text("<p>없음</p>", "v1.0.0", "site")
        # 제목 줄이 아닌 곳의 "최신 v…)"는 보지 않는다.
        with self.assertRaisesRegex(rv.Stop, "1개 찾아야 하는데 0개"):
            rv.mark_latest_text("# 제목\n본문 최신 v0.1.0)\n", "v1.0.0", "requirements")
        with self.assertRaisesRegex(rv.Stop, "태그 모양"):
            rv.mark_latest_text("", "1.0.0", "site")

    def test_cli(self):
        tool = os.path.join(ROOT, "tools", "release_version.py")
        site, req = self.copy()
        cur = re.search(r"최신 (v[0-9.]+)\)", read(req).splitlines()[0]).group(1)

        def run(tag):
            return subprocess.run([sys.executable, "-I", tool, "mark-latest", tag, "--site", site, "--requirements", req],
                                  capture_output=True, text=True)

        self.assertEqual((run(cur).returncode, run(cur).stdout), (0, "unchanged\n"))
        self.assertEqual(run("v9.0.0").stdout, "changed\n")
        r = run("9.0.0")
        self.assertEqual(r.returncode, 1)


class ReleaseNotes(unittest.TestCase):
    def dir(self, files):
        tmp = tempfile.mkdtemp(prefix="lmp-relver.")
        self.addCleanup(shutil.rmtree, tmp)
        for name, text in files.items():
            with open(os.path.join(tmp, name), "w", encoding="utf-8") as f:
                f.write(text)
        return tmp

    def test_rename_and_fill(self):
        d = self.dir({"next.md": "Let Me Prompt {{tag}}: 고침\n`--tag {{tag}}`\n", "v0.1.1.md": "옛 노트\n"})
        self.assertEqual(rv.release_notes("v0.1.2", d), "renamed")
        self.assertEqual(sorted(os.listdir(d)), ["v0.1.1.md", "v0.1.2.md"])
        self.assertEqual(read(os.path.join(d, "v0.1.2.md")), "Let Me Prompt v0.1.2: 고침\n`--tag v0.1.2`\n")
        self.assertEqual(rv.release_notes("v0.1.2", d), "existing")
        self.assertEqual(rv.release_notes("v0.1.3", d), "none")

    def test_stops(self):
        d = self.dir({"next.md": "새 노트\n", "v0.1.2.md": "이미 있음\n"})
        with self.assertRaisesRegex(rv.Stop, "둘 다 있습니다"):
            rv.release_notes("v0.1.2", d)
        self.assertEqual(sorted(os.listdir(d)), ["next.md", "v0.1.2.md"])  # 아무것도 바꾸지 않음
        for bad in ("버전 {{ tag }}\n", "버전 {{version}}\n", "닫기만 }}\n", "  \n"):
            d = self.dir({"next.md": bad})
            with self.assertRaises(rv.Stop, msg=bad):
                rv.release_notes("v1.0.0", d)
            self.assertEqual(os.listdir(d), ["next.md"])
            with self.assertRaises(rv.Stop, msg=bad):
                rv.check_notes(d)
        with self.assertRaisesRegex(rv.Stop, "태그 모양"):
            rv.release_notes("1.0.0", self.dir({}))

    def test_repo_notes(self):
        # CI도 같은 확인을 한다: 저장소의 next.md(있으면)를 릴리스 커밋이 받아들인다.
        self.assertIn(rv.check_notes(os.path.join(ROOT, "docs", "releases")), ("ok", "none"))

    def test_cli(self):
        tool = os.path.join(ROOT, "tools", "release_version.py")
        d = self.dir({"next.md": "{{tag}}\n"})
        r = subprocess.run([sys.executable, "-I", tool, "check-notes", "--dir", d], capture_output=True, text=True)
        self.assertEqual((r.returncode, r.stdout), (0, "ok\n"))
        r = subprocess.run([sys.executable, "-I", tool, "release-notes", "v2.0.0", "--dir", d], capture_output=True, text=True)
        self.assertEqual((r.returncode, r.stdout), (0, "renamed\n"))
        self.assertEqual(read(os.path.join(d, "v2.0.0.md")), "v2.0.0\n")
        r = subprocess.run([sys.executable, "-I", tool, "check-notes", "--dir", d], capture_output=True, text=True)
        self.assertEqual((r.returncode, r.stdout), (0, "none\n"))


def commit(sha, message, parents=1):
    return {"sha": sha * 40 if len(sha) == 1 else sha, "message": message, "parents": parents}


class ClassifyCommits(unittest.TestCase):
    def test_kinds(self):
        ok = {
            "feat: 새 기능": "minor",
            "feat(install): lmp-notepad 링크": "minor",
            "fix: 고침": "patch",
            "fix(ui)!: 단축키 바꿈": "major",
            "refactor!: 설정 파일 모양 바꿈\n\n본문": "major",
            "docs: 설명\n\nBREAKING CHANGE: 옵션 이름이 바뀜": "major",
            "chore: x\n\nBREAKING-CHANGE: y": "major",
            "perf: 빠르게": "patch",
            "refactor(editor): 나눔": "patch",
            "build(deps): gtk4 0.10": "patch",
            # 내려받는 프로그램이 그대로인 type은 none (D53).
            "docs(site): 설치 설명": "none",
            "ci(release): 라벨러": "none",
            "chore(release): v0.1.2": "none",
            "test: x\r\n\r\n본문": "none",
            "style(site/index.html): 들여쓰기": "none",
            "squash! fixup! ci: x": "none",
            # 되돌리기: 되돌린 커밋이 none인 type이면 none, 그 밖(모르는 모양 포함)은 patch.
            "revert: feat: 되돌림": "patch",
            'Revert "feat: 새 기능"': "patch",
            'Revert "docs: 설명"': "none",
            "revert: ci(release): 라벨러": "none",
            'Revert "ci!: 주요 변경"': "patch",
            "revert: 지난 커밋": "patch",
            'Revert "Revert "docs: x""': "patch",
            "revert!: docs: x": "major",
            "fixup! feat: 새 기능": "minor",
            "squash! fixup! fix: x": "patch",
        }
        for msg, kind in ok.items():
            self.assertEqual(rv.commit_kind(msg), (kind, None), msg)

    def test_problems(self):
        bad = [
            "Claude Code에서 lmp를 띄우는 동안",  # 예전 모양
            "Feat: 대문자 type",
            "feat:붙여 씀",
            "feat: ",
            "feat(): 빈 scope",
            "feat(UI): 대문자 scope",
            "feat(설치): 한글 scope",
            "release: 모르는 type",
            "fix: 제목\n본문이 바로 붙음",
            "wip",
            "",
            "fix: x\n\nbreaking change: 소문자는 주요 변경 아님",  # 형식은 맞음 → patch (아래에서 따로)
        ]
        for msg in bad[:-1]:
            kind, problem = rv.commit_kind(msg)
            self.assertIsNone(kind, msg)
            self.assertTrue(problem, msg)
        self.assertEqual(rv.commit_kind(bad[-1]), ("patch", None))

    def test_classify(self):
        cs = [commit("b", "docs: 둘"), commit("c", "Merge branch 'main' into x", parents=2)]
        self.assertEqual(rv.classify_commits(rv.pr_commits([cs])), "none")
        cs.insert(0, commit("a", "fix: 하나"))
        self.assertEqual(rv.classify_commits(rv.pr_commits([cs])), "patch")
        cs.append(commit("d", "feat: 셋"))
        self.assertEqual(rv.classify_commits(rv.pr_commits([cs])), "minor")
        cs.append(commit("e", "fix!: 넷"))
        self.assertEqual(rv.classify_commits(rv.pr_commits([cs[:2], cs[2:]])), "major")
        with self.assertRaisesRegex(rv.Stop, r'ffffff\w "엉터리 제목" \(제목이'):
            rv.classify_commits(rv.pr_commits([cs + [commit("f", "엉터리 제목\n\n본문")]]))
        with self.assertRaisesRegex(rv.Stop, "합치기 커밋 말고는"):
            rv.classify_commits(rv.pr_commits([[commit("c", "Merge x", parents=2)]]))
        # 같은 sha는 한 번만, 합치기 커밋은 형식을 보지 않는다.
        self.assertEqual(len(rv.pr_commits([[commit("a", "fix: x")], [commit("a", "fix: x")]])), 1)
        with self.assertRaises(rv.Stop):
            rv.pr_commits([[{"sha": "x"}]])

    def test_summary_no_control_chars(self):
        lines = rv.commit_summary_lines([commit("a", "fix: 제목\x1b[31m\n\n본문"), commit("b", "엉터리")])
        self.assertEqual(lines[0], "- aaaaaaa fix: 제목 [31m → patch")
        self.assertTrue(lines[1].startswith("- bbbbbbb 엉터리 → 제목이"), lines[1])

    def test_cli(self):
        tool = os.path.join(ROOT, "tools", "release_version.py")
        tmp = tempfile.mkdtemp(prefix="lmp-relver.")
        self.addCleanup(shutil.rmtree, tmp)
        path, summary = os.path.join(tmp, "commits.json"), os.path.join(tmp, "commits.md")

        def run(*pages):
            with open(path, "w", encoding="utf-8") as f:
                f.write("".join(json.dumps(p, ensure_ascii=False) + "\n" for p in pages))
            return subprocess.run([sys.executable, "-I", tool, "classify-commits", "--commits-file", path,
                                   "--summary-out", summary], capture_output=True, text=True)

        r = run([commit("a", "fix(install): 링크"), commit("b", "ci: 라벨러")], [], [])
        self.assertEqual((r.returncode, r.stdout), (0, "patch\n"))
        self.assertEqual(read(summary), "- aaaaaaa fix(install): 링크 → patch\n- bbbbbbb ci: 라벨러 → none\n")
        r = run([commit("a", "docs: 설명"), commit("b", "ci: 라벨러")])
        self.assertEqual((r.returncode, r.stdout), (0, "none\n"))
        r = run([commit("a", "feat: 기능"), commit("b", "옛 모양 커밋")])
        self.assertEqual(r.returncode, 1)
        self.assertIn('bbbbbbb "옛 모양 커밋"', r.stderr)
        self.assertIn("- bbbbbbb 옛 모양 커밋 → 제목이", read(summary))  # 멈출 때도 목록은 남긴다

    def test_agents_md_lists_same_types(self):
        with open(os.path.join(ROOT, "AGENTS.md"), encoding="utf-8") as f:
            doc = f.read()
        for t, kind in rv.COMMIT_TYPES.items():
            self.assertRegex(doc, rf"\| `{t}` \|[^\n]*\| `release:{kind}` \|", t)
        self.assertIn("BREAKING CHANGE:", doc)


class UnlabeledFallback(unittest.TestCase):
    """라벨 없이 합쳐진 PR은 커밋 메시지로 자리를 정한다 (D54, 라벨러가 돌지 못한 PR #2 같은 경우)."""

    def test_pr_kind(self):
        fix = [commit("a", "fix(update): 저장소 이름"), commit("b", "docs: 주소")]
        self.assertEqual(rv.pr_kind(pr(2), rv.pr_commits([fix])), ("patch", None, "라벨 없음: 커밋 메시지로 정함"))
        # 라벨이 있으면 라벨이 먼저 (커밋은 보지 않음).
        self.assertEqual(rv.pr_kind(pr(2, ["release:minor"]), rv.pr_commits([fix])), ("minor", None, "라벨"))
        self.assertEqual(rv.pr_kind(pr(2, ["release:none"]), rv.pr_commits([fix]))[0], "none")
        # 라벨이 여러 개면 커밋이 있어도 멈춘다.
        kind, problem, _ = rv.pr_kind(pr(2, ["release:patch", "release:minor"]), rv.pr_commits([fix]))
        self.assertIsNone(kind)
        self.assertIn("여러 개", problem)
        # 커밋이 규칙에 맞지 않거나 합치기 커밋뿐이면 멈춘다.
        kind, problem, _ = rv.pr_kind(pr(2), rv.pr_commits([[commit("c", "옛 모양 커밋")]]))
        self.assertIsNone(kind)
        self.assertIn("커밋 메시지도 규칙에 맞지 않음", problem)
        self.assertIn('ccccccc "옛 모양 커밋"', problem)
        kind, problem, _ = rv.pr_kind(pr(2), rv.pr_commits([[commit("m", "Merge x", parents=2)]]))
        self.assertIn("합치기 커밋 말고는", problem)
        self.assertEqual(rv.pr_kind(pr(2))[1], "릴리스 라벨 없음")  # 커밋을 받지 않았으면

    def test_bump(self):
        prs = [pr(1, ["release:none"]), pr(2), pr(3, ["release:patch"])]
        commits = {2: rv.pr_commits([[commit("a", "feat: 기능")]])}
        self.assertEqual(rv.unlabeled_prs(prs), [2])
        self.assertEqual(rv.bump_from_prs(prs, commits), "minor")
        with self.assertRaisesRegex(rv.Stop, r"#2 \(릴리스 라벨 없음\)"):
            rv.bump_from_prs(prs)
        self.assertIsNone(rv.bump_from_prs([pr(1), pr(2)], {1: rv.pr_commits([[commit("a", "ci: x")]]),
                                                            2: rv.pr_commits([[commit("b", "docs: y")]])}))
        self.assertEqual(rv.summary_lines(prs, commits),
                         ["- #1 제목 → none", "- #2 제목 → minor (라벨 없음: 커밋 메시지로 정함)", "- #3 제목 → patch"])

    def test_cli(self):
        tool = os.path.join(ROOT, "tools", "release_version.py")
        tmp = tempfile.mkdtemp(prefix="lmp-relver.")
        self.addCleanup(shutil.rmtree, tmp)
        prs, summary, cdir = os.path.join(tmp, "prs.json"), os.path.join(tmp, "summary.md"), os.path.join(tmp, "commits")
        os.mkdir(cdir)
        values = [[pr(1, ["release:none"])], [pr(2), pr(9, merged=False)], [pr(3, ["release:patch"]), pr(4)]]
        with open(prs, "w", encoding="utf-8") as f:
            f.write("".join(json.dumps(v, ensure_ascii=False) + "\n" for v in values))
        r = subprocess.run([sys.executable, "-I", tool, "unlabeled-prs", "--prs-file", prs, "--base", "main"],
                           capture_output=True, text=True)
        self.assertEqual((r.returncode, r.stdout), (0, "2\n4\n"))

        def write(n, *pages):
            with open(os.path.join(cdir, f"{n}.json"), "w", encoding="utf-8") as f:
                f.write("".join(json.dumps(p, ensure_ascii=False) + "\n" for p in pages))

        def bump():
            return subprocess.run([sys.executable, "-I", tool, "bump-from-prs", "--prs-file", prs, "--base", "main",
                                   "--last-tag", "v0.1.3", "--commits-dir", cdir, "--summary-out", summary],
                                  capture_output=True, text=True)

        write(2, [commit("a", "fix: 고침")], [], [])
        r = bump()  # #4의 커밋 파일이 없음 → 멈춤
        self.assertEqual(r.returncode, 1)
        self.assertIn("#4 (릴리스 라벨 없음)", r.stderr)
        write(4, [commit("b", "feat!: 주요 변경")])
        r = bump()
        self.assertEqual((r.returncode, r.stdout), (0, "minor\n"))  # 1.0 전 major → minor
        self.assertEqual(read(summary).splitlines()[:4], [
            "- #1 제목 → none", "- #2 제목 → patch (라벨 없음: 커밋 메시지로 정함)", "- #3 제목 → patch",
            "- #4 제목 → major (라벨 없음: 커밋 메시지로 정함)"])
        write(4, [commit("b", "wip")])
        r = bump()
        self.assertEqual(r.returncode, 1)
        self.assertIn("#4 (릴리스 라벨 없음, 커밋 메시지도 규칙에 맞지 않음", r.stderr)


class WorkflowLabels(unittest.TestCase):
    """labeler.yml(PR 라벨러)과 bump.yml이 RELEASE_LABELS와 같은 이름·명령을 쓰는지."""

    def wf(self, name):
        with open(os.path.join(ROOT, ".github", "workflows", name), encoding="utf-8") as f:
            return f.read()

    def test_label_check_uses_same_names(self):
        wf = self.wf("labeler.yml")
        m = re.search(r"grep -xE '\^release:\(([a-z|]+)\)\$'", wf)
        self.assertIsNotNone(m, "labeler.yml의 라벨 정규식")
        self.assertEqual(sorted(set(rv.COMMIT_TYPES.values()) | {"major"}), sorted(k.split(":")[1] for k in rv.RELEASE_LABELS))
        for needle in ("classify-commits", 'labels[]=$want', "persist-credentials: false",
                       "FORK: ${{ github.event.pull_request.head.repo.full_name != github.repository }}",
                       'if [ "$FORK" = true ]; then'):
            self.assertIn(needle, wf)
        # pull_request로 돈다: GitHub이 2026-12-02부터 공개 저장소의 pull_request_target을 기본으로 막는다 (D54).
        self.assertRegex(wf, r"(?m)^on:\n  pull_request:\n")
        self.assertNotRegex(wf, r"(?m)^  pull_request_target:")
        self.assertNotIn("ref:", wf)  # PR의 병합 커밋 그대로 (기본 checkout)
        self.assertEqual(sorted("release:" + k for k in m.group(1).split("|")), sorted(rv.RELEASE_LABELS))
        for name in rv.RELEASE_LABELS:
            self.assertIn(name, wf)

    def test_bump_uses_subcommands(self):
        wf = self.wf("bump.yml")
        for needle in ("bump-from-prs", "mark-latest", "release-notes", "--base", '"$DEFAULT_BRANCH"', "docs/releases/next.md",
                       'case "$notes" in', '--last-tag "$prev"', "gh workflow run pages.yml --ref \"$DEFAULT_BRANCH\"",
                       "needs.plan.outputs.site == 'true'", "unlabeled-prs", '--commits-dir "$RUNNER_TEMP/pr-commits"'):
            self.assertIn(needle, wf)
        # 라벨 없는 PR의 커밋은 라벨러와 같은 모양으로 받는다 (D54).
        jq = "--jq '[.[] | {sha, message: .commit.message, parents: (.parents | length)}]'"
        self.assertIn(jq, wf)
        self.assertIn(jq, self.wf("labeler.yml"))
        # site 잡(릴리스 없이 페이지 배포)은 pages.yml 실행 권한만, 저장소 코드를 받지 않는다 (D53).
        site = wf[wf.index("\n  site:\n"):wf.index("\n  release:\n")]
        self.assertIn("actions: write", site)
        self.assertNotIn("contents: write", site)
        self.assertNotIn("actions/checkout", site)


class WorkflowRegex(unittest.TestCase):
    """bump.yml·release.yml의 grep -E 태그 정규식이 TAG_RE와 같고, sort -V가 같은 순서를 내는지."""

    def test_same_regex(self):
        found = []
        for name in ("bump.yml", "release.yml", "pages.yml"):
            with open(os.path.join(ROOT, ".github", "workflows", name), encoding="utf-8") as f:
                found += re.findall(r"grep -[a-zA-Z]*E[a-zA-Z]* '(\^v[^']*)'", f.read())
        self.assertGreaterEqual(len(found), 5, found)
        for pat in found:
            self.assertEqual(pat, rv.TAG_RE.pattern)

    def test_grep_and_sort_agree(self):
        if not shutil.which("grep") or not shutil.which("sort"):
            self.skipTest("grep·sort 없음")
        tags = ["v0.9.3", "v0.10.0", "v0.2.11", "v1.0.0-rc.1", "v01.0.0", "v2.0", "v0.10.0.1", "x1.0.0", "v0.10.1", "v0.1.99"]
        r = subprocess.run(f"grep -E '{rv.TAG_RE.pattern}' | sort -V | tail -n1", shell=True,
                           input="\n".join(tags) + "\n", capture_output=True, text=True)
        best = "v" + rv.fmt(max(rv.release_tags(tags)))
        self.assertEqual(r.stdout.strip(), best)
        r = subprocess.run(f"grep -E '{rv.TAG_RE.pattern}'", shell=True,
                           input="\n".join(tags) + "\n", capture_output=True, text=True)
        self.assertEqual(r.stdout.split(), [t for t in tags if rv.TAG_RE.match(t)])


if __name__ == "__main__":
    unittest.main(verbosity=2)
