#!/usr/bin/env python3
"""릴리스 버전 계산과 Cargo.toml·Cargo.lock 버전 바꾸기 ("릴리스 만들기" 워크플로 bump.yml, D48·D51·D53·D54).

표준 라이브러리만 쓴다. 저장소의 다른 코드(빌드 스크립트·의존성)는 부르지 않는다.

    git tag -l | tools/release_version.py next --bump minor --cargo-toml Cargo.toml [--existing-tags-file 원격태그]
        → 새 버전(예: 0.1.0)을 한 줄로. 멈춰야 하면 오류 문구와 함께 1로 끝난다.
    tools/release_version.py set 0.1.0 --cargo-toml Cargo.toml --cargo-lock Cargo.lock
        → [package] version 줄과 Cargo.lock의 name = "lmp" 버전 줄만 바꾼다. "changed" 또는 "unchanged".
    tools/release_version.py is-release-commit --subject "릴리스 v0.1.0" --author-email <메일>
        → 이 워크플로가 만든 릴리스 커밋이면 0, 아니면 1.
    tools/release_version.py bump-from-prs --prs-file prs.json --base main --last-tag v0.1.2 [--commits-dir 폴더] [--summary-out 목록.md]
        → 합쳐진 PR들의 릴리스 라벨(release:major·minor·patch·none) 가운데 가장 큰 종류. PR이 없거나 모두
          release:none이면 "none" (릴리스하지 않음). 1.0 전(--last-tag가 v0.x이거나 비어 있음)에는 major 대신 minor.
          라벨이 없는 PR은 --commits-dir/<번호>.json(그 PR의 커밋, classify-commits와 같은 모양)의 커밋 메시지로 정한다 (D54).
          라벨이 여러 개이거나, 라벨이 없는데 커밋으로도 정하지 못하면 PR 번호와 함께 멈춘다. prs.json은 GitHub
          "커밋에 연결된 PR" 응답을 줄인 JSON 배열들 ({number, title, url, merged_at, base, labels}).
    tools/release_version.py unlabeled-prs --prs-file prs.json --base main
        → 합쳐진 PR 가운데 릴리스 라벨이 없는 PR 번호 (한 줄에 하나). 워크플로가 그 PR들의 커밋을 받아 둔다.
    tools/release_version.py mark-latest v0.1.2 --site site/index.html --requirements docs/REQUIREMENTS.md
        → 홍보 페이지와 요구사항 머리말의 "최신 릴리스" 표시만 바꾼다. "changed" 또는 "unchanged".
    tools/release_version.py release-notes v0.1.2 --dir docs/releases
        → next.md가 있으면 {{tag}}를 태그로 채워 v0.1.2.md로 옮긴다 ("renamed"). 없으면 "existing"(v0.1.2.md가 있음) 또는 "none".
    tools/release_version.py check-notes --dir docs/releases
        → next.md가 있으면 release-notes가 받아들이는지만 본다 (CI가 PR에서).
    tools/release_version.py classify-commits --commits-file commits.json [--summary-out 목록.md]
        → PR 커밋 메시지(Conventional Commits, AGENTS.md)로 릴리스 자리: 주요 변경(! 또는 BREAKING CHANGE:) major,
          feat minor, fix·perf·refactor·build·revert patch, docs·style·test·ci·chore none (COMMIT_TYPES).
          가장 큰 것을 낸다. 형식이 틀린 커밋이 있으면 그 커밋들과 함께 멈춘다.
          commits.json은 GitHub "PR의 커밋" 응답을 줄인 JSON 배열들 ({sha, message, parents: 부모 수}). 합치기 커밋은 뺀다.

규칙: 새 버전 = 정확히 vX.Y.Z 모양인 태그 가운데 가장 높은 것(숫자로 비교, 없으면 0.0.0)을 bump만큼 올린 값.
다른 모양의 태그(v1.0.0-rc.1, v1.0, 0.1.0 등)는 무시한다. 새 태그가 이미 있거나 새 버전이 Cargo.toml 버전보다
낮으면 멈춘다 (같으면 괜찮다: 첫 릴리스처럼 Cargo.toml이 이미 그 버전인 경우).
"""
import argparse
import json
import os
import re
import sys
import tomllib

PACKAGE = "lmp"
BOT_EMAIL = "41898282+github-actions[bot]@users.noreply.github.com"
# bump.yml·release.yml의 grep -E 정규식과 같아야 한다 (tests/release_version_test.py가 확인).
TAG_RE = re.compile(r"^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$")
VERSION_RE = re.compile(r"^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$")
# 릴리스 커밋 제목: 지금은 "chore(release): vX.Y.Z" (AGENTS.md 커밋 규칙), v0.1.1까지는 "릴리스 vX.Y.Z".
RELEASE_SUBJECT_RE = re.compile(r"^(?:릴리스|chore\(release\):) v[0-9]+\.[0-9]+\.[0-9]+$")
# PR 라벨 → 올릴 자리 (D51). none은 릴리스하지 않음 (D53).
# labeler.yml의 라벨 이름과 같아야 한다 (tests/release_version_test.py가 확인).
RELEASE_LABELS = {"release:major": "major", "release:minor": "minor", "release:patch": "patch", "release:none": "none"}
BUMP_ORDER = ("none", "patch", "minor", "major")


class Stop(Exception):
    """워크플로를 멈춰야 하는 이유 (사람이 읽을 한국어 문구)."""


def parse_version(text):
    m = VERSION_RE.match(text)
    if not m:
        raise Stop(f"버전 모양이 X.Y.Z가 아닙니다: {text!r}")
    return tuple(int(x) for x in m.groups())


def fmt(v):
    return "%d.%d.%d" % v


def release_tags(tags):
    """정확히 vX.Y.Z 모양인 태그의 버전들."""
    out = []
    for t in tags:
        m = TAG_RE.match(t.strip())
        if m:
            out.append(tuple(int(x) for x in m.groups()))
    return out


def bump(v, kind):
    major, minor, patch = v
    if kind == "major":
        return (major + 1, 0, 0)
    if kind == "minor":
        return (major, minor + 1, 0)
    if kind == "patch":
        return (major, minor, patch + 1)
    raise Stop(f"bump는 major·minor·patch 가운데 하나여야 합니다: {kind!r}")


def next_version(tags, kind, cargo_version, existing=()):
    """tags: checkout한 저장소의 모든 태그 이름 (여기서 가장 높은 vX.Y.Z를 찾는다).
    existing: 원격에서 따로 본 태그 이름 (checkout 뒤에 누가 만든 태그가 새 태그와 겹치면 멈춘다)."""
    tags = [t.strip() for t in tags if t.strip()]
    found = release_tags(tags)
    base = max(found) if found else (0, 0, 0)
    new = bump(base, kind)
    tag = "v" + fmt(new)
    if tag in tags or tag in {t.strip() for t in existing}:
        raise Stop(f"태그 {tag} 가 이미 있습니다.")
    cargo = parse_version(cargo_version)
    if new < cargo:
        raise Stop(
            f"새 버전 {fmt(new)} 이 Cargo.toml 버전 {fmt(cargo)} 보다 낮습니다 "
            f"(가장 높은 태그 {'v' + fmt(base) if found else '없음'} + {kind}). bump를 더 크게 고르세요."
        )
    return fmt(new)


def cargo_toml_version(text):
    data = tomllib.loads(text)
    v = data.get("package", {}).get("version")
    if not isinstance(v, str):
        raise Stop("Cargo.toml의 [package] version을 찾지 못했습니다.")
    return v


def lock_package_version(text):
    data = tomllib.loads(text)
    found = [p for p in data.get("package", []) if p.get("name") == PACKAGE and "source" not in p]
    if len(found) != 1:
        raise Stop(f"Cargo.lock에서 저장소 패키지 {PACKAGE}를 하나로 찾지 못했습니다 ({len(found)}개).")
    return found[0]["version"]


VERSION_LINE_RE = re.compile(r'^version = "([^"]*)"(\r?\n?)$')


def set_cargo_toml(text, version):
    """[package] 표의 version 줄 하나만 바꾼다."""
    lines = text.splitlines(keepends=True)
    section = None
    for i, line in enumerate(lines):
        s = line.strip()
        if s.startswith("["):
            section = s
            continue
        if section == "[package]":
            m = VERSION_LINE_RE.match(line)
            if m:
                lines[i] = f'version = "{version}"{m.group(2)}'
                return "".join(lines)
    raise Stop('Cargo.toml의 [package]에서 version = "…" 줄을 찾지 못했습니다.')


def set_cargo_lock(text, version):
    """[[package]] name = "lmp"(source 없음) 바로 다음 version 줄 하나만 바꾼다."""
    lines = text.splitlines(keepends=True)
    hits = []
    for i, line in enumerate(lines):
        if line.rstrip("\r\n") == f'name = "{PACKAGE}"' and i > 0 and lines[i - 1].strip() == "[[package]]":
            if i + 1 < len(lines) and VERSION_LINE_RE.match(lines[i + 1]):
                # 다음 [[package]]까지 source 줄이 있으면 같은 이름의 외부 크레이트다.
                j = i + 2
                external = False
                while j < len(lines) and lines[j].strip() != "[[package]]":
                    if lines[j].startswith("source = "):
                        external = True
                    j += 1
                if not external:
                    hits.append(i + 1)
    if len(hits) != 1:
        raise Stop(f'Cargo.lock에서 name = "{PACKAGE}" 다음 version 줄을 하나로 찾지 못했습니다 ({len(hits)}개).')
    i = hits[0]
    m = VERSION_LINE_RE.match(lines[i])
    lines[i] = f'version = "{version}"{m.group(2)}'
    return "".join(lines)


def check_only_version_changed(old, new, kind):
    """파싱한 결과를 비교해 우리 패키지 버전 말고는 달라진 것이 없는지 확인한다."""
    a, b = tomllib.loads(old), tomllib.loads(new)
    if kind == "toml":
        a["package"].pop("version", None)
        b["package"].pop("version", None)
    else:
        for d in (a, b):
            for p in d.get("package", []):
                if p.get("name") == PACKAGE and "source" not in p:
                    p.pop("version", None)
    if a != b:
        raise Stop("버전 줄 말고 다른 내용이 바뀌었습니다 (내부 오류).")
    changed = sum(1 for x, y in zip(old.splitlines(), new.splitlines()) if x != y)
    if len(old.splitlines()) != len(new.splitlines()) or changed > 1:
        raise Stop("두 줄 이상이 바뀌었습니다 (내부 오류).")


def set_version(version, toml_path, lock_path):
    parse_version(version)
    with open(toml_path, encoding="utf-8", newline="") as f:
        toml_old = f.read()
    with open(lock_path, encoding="utf-8", newline="") as f:
        lock_old = f.read()
    toml_new = set_cargo_toml(toml_old, version)
    lock_new = set_cargo_lock(lock_old, version)
    check_only_version_changed(toml_old, toml_new, "toml")
    check_only_version_changed(lock_old, lock_new, "lock")
    if cargo_toml_version(toml_new) != version or lock_package_version(lock_new) != version:
        raise Stop("바꾼 뒤 버전이 맞지 않습니다 (내부 오류).")
    changed = toml_new != toml_old or lock_new != lock_old
    if toml_new != toml_old:
        with open(toml_path, "w", encoding="utf-8", newline="") as f:
            f.write(toml_new)
    if lock_new != lock_old:
        with open(lock_path, "w", encoding="utf-8", newline="") as f:
            f.write(lock_new)
    return changed


def is_release_commit(subject, author_email):
    return author_email == BOT_EMAIL and bool(RELEASE_SUBJECT_RE.match(subject))


def read_json_values(text):
    """공백으로 이어 붙인 JSON 값들 (gh api --jq가 커밋마다 한 줄씩 낸 배열)."""
    dec = json.JSONDecoder()
    out, i = [], 0
    while True:
        while i < len(text) and text[i].isspace():
            i += 1
        if i >= len(text):
            return out
        try:
            value, i = dec.raw_decode(text, i)
        except json.JSONDecodeError as e:
            raise Stop(f"PR 목록 JSON을 읽지 못했습니다: {e}") from None
        out.append(value)


def merged_prs(values, base):
    """커밋마다 받은 PR 배열들에서 base 브랜치에 합쳐진 PR만, 번호 순서로 하나씩."""
    found = {}
    for value in values:
        if not isinstance(value, list):
            raise Stop("PR 목록이 JSON 배열이 아닙니다.")
        for pr in value:
            if not isinstance(pr, dict) or not isinstance(pr.get("number"), int):
                raise Stop("PR 목록의 항목에 number가 없습니다.")
            if pr.get("merged_at") and pr.get("base") == base:
                found[pr["number"]] = pr
    return [found[n] for n in sorted(found)]


def release_label_names(pr):
    return [n for n in pr.get("labels") or [] if n in RELEASE_LABELS]


def unlabeled_prs(prs):
    """릴리스 라벨이 하나도 없는 PR 번호들."""
    return [pr["number"] for pr in prs if not release_label_names(pr)]


def pr_kind(pr, commits=None):
    """PR의 릴리스 자리 → (자리, None, 출처) 또는 (None, 문제, None).
    릴리스 라벨이 정확히 하나면 그 라벨. 라벨이 없고 commits(그 PR의 커밋, pr_commits 결과)가 있으면 그 커밋 메시지로 (D54):
    라벨러가 돌지 못했거나(포크 PR의 읽기 전용 토큰 등) 라벨이 떼어진 PR도 합치면 릴리스되게."""
    names = release_label_names(pr)
    if len(names) == 1:
        return RELEASE_LABELS[names[0]], None, "라벨"
    if names:
        return None, "릴리스 라벨 여러 개: " + ", ".join(sorted(names)), None
    if commits is None:
        return None, "릴리스 라벨 없음", None
    kind, problems = commits_kind(commits)
    if problems:
        return None, "릴리스 라벨 없음, 커밋 메시지도 규칙에 맞지 않음: " + "; ".join(problems), None
    if kind is None:
        return None, "릴리스 라벨 없음, 합치기 커밋 말고는 커밋이 없음", None
    return kind, None, "라벨 없음: 커밋 메시지로 정함"


def bump_from_prs(prs, commits_by_pr=None):
    """합쳐진 PR들 → 가장 큰 자리 (PR이 없거나 모두 release:none이면 None). 자리를 정하지 못한 PR이 하나라도 있으면 멈춘다.
    commits_by_pr: PR 번호 → 그 PR의 커밋 (라벨 없는 PR을 커밋 메시지로 정할 때, D54)."""
    commits_by_pr = commits_by_pr or {}
    kinds, problems = [], []
    for pr in prs:
        kind, problem, _ = pr_kind(pr, commits_by_pr.get(pr["number"]))
        if problem:
            problems.append(f"#{pr['number']} ({problem})")
        else:
            kinds.append(kind)
    if problems:
        labels = "·".join(RELEASE_LABELS)
        raise Stop(
            "릴리스 자리를 정하지 못한 PR이 있어 릴리스하지 않습니다: "
            + ", ".join(problems)
            + ". 합쳐진 PR에는 라벨러가 다시 돌지 않으므로 그 PR의 릴리스 라벨(" + labels + ")을 커밋 메시지에 맞게"
            + " 하나만 남기거나 붙인 뒤 Actions → 릴리스 만들기 → Run workflow(bump: auto)로 다시 돌리세요."
        )
    kind = max(kinds, key=BUMP_ORDER.index) if kinds else "none"
    return None if kind == "none" else kind


def auto_bump(kind, last_tag):
    """라벨로 정한 자리 → 실제로 올릴 자리. 1.0 전(마지막 릴리스 태그가 v0.x이거나 아직 없음)에는
    주요 변경도 minor만큼 올린다 (D53). 1.0.0은 수동 실행에서 bump major를 골라 낸다 (next는 그대로 major)."""
    if last_tag and not TAG_RE.match(last_tag):
        raise Stop(f"마지막 릴리스 태그가 vX.Y.Z 모양이 아닙니다: {last_tag!r}")
    if kind == "major" and (not last_tag or release_tags([last_tag])[0][0] == 0):
        return "minor"
    return kind


def one_line(text, limit=120):
    """잡 요약에 넣을 PR 제목: 제어 문자를 공백으로, 길면 자름."""
    text = re.sub(r"[\x00-\x1f\x7f]+", " ", str(text)).strip()
    return text if len(text) <= limit else text[: limit - 1] + "…"


def summary_lines(prs, commits_by_pr=None):
    out = []
    for pr in prs:
        kind, problem, source = pr_kind(pr, (commits_by_pr or {}).get(pr["number"]))
        result = problem if problem else kind if source == "라벨" else f"{kind} ({source})"
        out.append(f"- #{pr['number']} {one_line(pr.get('title', ''))} → {result}")
    return out


# 커밋 메시지 규칙 (Conventional Commits 1.0.0, AGENTS.md, D52): type → 릴리스 자리.
# 주요 변경(type 뒤 ! 또는 꼬리말 "BREAKING CHANGE: …")은 type과 상관없이 major.
# none: 내려받는 프로그램이 바뀌지 않는 type. 이런 커밋만 있는 PR은 release:none이라 릴리스하지 않는다 (D53).
COMMIT_TYPES = {
    "feat": "minor",
    "fix": "patch",
    "perf": "patch",
    "refactor": "patch",
    "docs": "none",
    "style": "none",
    "test": "none",
    "build": "patch",
    "ci": "none",
    "chore": "none",
    "revert": "patch",
}
# <type>(<scope>)!: <설명>. type·scope는 영어 소문자, 설명은 비어 있지 않게.
COMMIT_HEADER_RE = re.compile(r"^(?P<type>[a-z]+)(?:\((?P<scope>[a-z0-9][a-z0-9._/-]*)\))?(?P<bang>!)?: (?P<desc>\S.*)$")
BREAKING_RE = re.compile(r"^BREAKING[ -]CHANGE: \S", re.M)
AUTOSQUASH_RE = re.compile(r"^(?:fixup|squash|amend)! ")
GIT_REVERT_RE = re.compile(r'^Revert "(?P<inner>.+)"$')  # git revert가 만드는 기본 제목


def commit_kind(message):
    """커밋 메시지 → (자리, None) 또는 (None, 문제)."""
    lines = str(message).replace("\r\n", "\n").split("\n")
    header = lines[0].rstrip()
    while AUTOSQUASH_RE.match(header):  # 합칠 때 없어질 fixup!·squash!는 뒤쪽 제목으로
        header = AUTOSQUASH_RE.sub("", header, count=1)
    if len(lines) > 1 and lines[1].strip():
        return None, "제목 다음 줄이 비어 있지 않음"
    r = GIT_REVERT_RE.match(header)
    if r:
        return revert_kind(r["inner"]), None
    m = COMMIT_HEADER_RE.match(header)
    if not m:
        return None, "제목이 <type>(<scope>)!: <설명> 모양이 아님"
    if m["type"] not in COMMIT_TYPES:
        return None, f"모르는 type {m['type']!r} (" + "·".join(COMMIT_TYPES) + ")"
    if m["bang"] or BREAKING_RE.search("\n".join(lines[1:])):
        return "major", None
    if m["type"] == "revert":
        return revert_kind(m["desc"]), None
    return COMMIT_TYPES[m["type"]], None


def revert_kind(reverted):
    """되돌린 커밋의 제목(revert: <제목> 또는 Revert "<제목>")이 none인 type이면 none, 아니면 patch.
    기능을 되돌리는 것도 사용자에게 보이는 변경이라 patch다 (주요 변경을 되돌려도 patch)."""
    m = COMMIT_HEADER_RE.match(reverted)
    if m and not m["bang"] and COMMIT_TYPES.get(m["type"]) == "none":
        return "none"
    return "patch"


def pr_commits(values):
    """PR 커밋 배열들 → 합치기 커밋(부모 둘 이상)을 뺀 커밋, 받은 순서대로 sha 하나씩."""
    out, seen = [], set()
    for value in values:
        if not isinstance(value, list):
            raise Stop("커밋 목록이 JSON 배열이 아닙니다.")
        for c in value:
            if not isinstance(c, dict) or not isinstance(c.get("sha"), str) or not isinstance(c.get("message"), str):
                raise Stop("커밋 목록의 항목에 sha·message가 없습니다.")
            if c["sha"] in seen or int(c.get("parents", 1)) > 1:
                continue
            seen.add(c["sha"])
            out.append(c)
    return out


def commits_kind(commits):
    """PR 커밋들 → (가장 큰 자리 또는 커밋이 없으면 None, 형식이 틀린 커밋 설명들)."""
    kinds, problems = [], []
    for c in commits:
        kind, problem = commit_kind(c["message"])
        if problem:
            problems.append(f'{c["sha"][:7]} "{one_line(c["message"].split(chr(10))[0], 80)}" ({problem})')
        else:
            kinds.append(kind)
    return (max(kinds, key=BUMP_ORDER.index) if kinds else None), problems


def classify_commits(commits):
    """PR 커밋들 → 가장 큰 자리. 형식이 틀린 커밋이 하나라도 있으면 멈춘다."""
    kind, problems = commits_kind(commits)
    if problems:
        raise Stop(
            "커밋 메시지가 규칙(Conventional Commits, AGENTS.md)에 맞지 않아 릴리스 자리를 정하지 못했습니다: "
            + "; ".join(problems)
            + ". 커밋 메시지를 고쳐(git commit --amend, git rebase) 다시 push하세요."
        )
    if kind is None:
        raise Stop("합치기 커밋 말고는 커밋이 없어 릴리스 자리를 정하지 못했습니다.")
    return kind


def commit_summary_lines(commits):
    out = []
    for c in commits:
        kind, problem = commit_kind(c["message"])
        out.append(f"- {c['sha'][:7]} {one_line(c['message'].split(chr(10))[0])} → {kind or problem}")
    return out


# 릴리스 커밋이 같이 바꾸는 "최신 릴리스" 표시 (D51): (파일 종류, 정규식, 맞아야 하는 개수).
# 정규식의 버전 자리는 TAG_RE와 같은 모양이다.
_V = r"v(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)"
LATEST_MARKS = {
    "site": [
        # 첫 화면 배지와 바닥글: <a class="ver" href=".../releases/tag/vX.Y.Z">vX.Y.Z</a>
        (re.compile(r'(<a class="ver" href="[^"]*/releases/tag/)' + _V + r'(">)' + _V + r"(</a>)"), r"\g<1>{tag}\g<2>{tag}\g<3>", 2),
        # 소스 설치: cargo install --git … --tag vX.Y.Z --locked
        (re.compile(r"(cargo install --git \S+ --tag )" + _V + r"( --locked)"), r"\g<1>{tag}\g<2>", 1),
    ],
    # 첫 줄(제목)의 "최신 vX.Y.Z)"
    "requirements": [(re.compile(r"\A(# [^\n]*최신 )" + _V + r"(\))"), r"\g<1>{tag}\g<2>", 1)],
}


NEXT_NOTES = "next.md"
NOTES_TAG = "{{tag}}"


def fill_notes(text, tag):
    """next.md의 {{tag}}를 태그로. 다른 {{…}}가 남으면 멈춘다 (오타가 공개 릴리스 본문에 나가지 않게)."""
    out = text.replace(NOTES_TAG, tag)
    if "{{" in out or "}}" in out:
        raise Stop(f"{NEXT_NOTES}에 {NOTES_TAG} 말고 다른 {{{{…}}}}가 있습니다. 버전 자리는 {NOTES_TAG}로만 씁니다.")
    if not out.strip():
        raise Stop(f"{NEXT_NOTES}가 비어 있습니다.")
    return out


def release_notes(tag, directory):
    if not TAG_RE.match(tag):
        raise Stop(f"태그 모양이 vX.Y.Z가 아닙니다: {tag!r}")
    nxt, dst = os.path.join(directory, NEXT_NOTES), os.path.join(directory, tag + ".md")
    if not os.path.exists(nxt):
        return "existing" if os.path.exists(dst) else "none"
    if os.path.exists(dst):
        raise Stop(f"{nxt}와 {dst}가 둘 다 있습니다. 하나만 남긴 뒤 다시 실행하세요.")
    with open(nxt, encoding="utf-8", newline="") as f:
        text = fill_notes(f.read(), tag)
    with open(dst, "x", encoding="utf-8", newline="") as f:
        f.write(text)
    os.remove(nxt)
    return "renamed"


def check_notes(directory):
    nxt = os.path.join(directory, NEXT_NOTES)
    if not os.path.exists(nxt):
        return "none"
    with open(nxt, encoding="utf-8", newline="") as f:
        fill_notes(f.read(), "v0.0.0")
    return "ok"


def mark_latest_text(text, tag, kind):
    if not TAG_RE.match(tag):
        raise Stop(f"태그 모양이 vX.Y.Z가 아닙니다: {tag!r}")
    for pattern, repl, want in LATEST_MARKS[kind]:
        text, n = pattern.subn(repl.format(tag=tag), text)
        if n != want:
            raise Stop(f"{kind}에서 최신 릴리스 표시({pattern.pattern})를 {want}개 찾아야 하는데 {n}개입니다.")
    return text


def mark_latest(tag, site_path, requirements_path):
    changed = False
    for path, kind in ((site_path, "site"), (requirements_path, "requirements")):
        with open(path, encoding="utf-8", newline="") as f:
            old = f.read()
        new = mark_latest_text(old, tag, kind)
        # 표시 말고는 바뀌지 않았는지: 줄 수가 같고, 바뀐 줄마다 태그 자리만 다르다.
        a, b = old.split("\n"), new.split("\n")
        if len(a) != len(b) or any(re.sub(_V, "v", x) != re.sub(_V, "v", y) for x, y in zip(a, b)):
            raise Stop(f"{path}: 버전 표시 말고 다른 내용이 바뀌었습니다 (내부 오류).")
        if new != old:
            with open(path, "w", encoding="utf-8", newline="") as f:
                f.write(new)
            changed = True
    return changed


def read_commits_dir(directory, prs):
    """라벨 없는 PR의 커밋 파일들(<번호>.json)을 PR 번호 → 커밋으로. 파일이 없는 PR은 빼고 (그 PR은 라벨 없음으로 멈춘다)."""
    out = {}
    for n in unlabeled_prs(prs):
        path = os.path.join(directory, f"{n}.json")
        if os.path.exists(path):
            with open(path, encoding="utf-8") as f:
                out[n] = pr_commits(read_json_values(f.read()))
    return out


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    n = sub.add_parser("next", help="새 버전 계산 (태그 목록은 표준 입력, 한 줄에 하나)")
    n.add_argument("--bump", required=True)
    n.add_argument("--cargo-toml", required=True)
    n.add_argument("--existing-tags-file", help="원격 태그 이름 목록 (한 줄에 하나)")
    s = sub.add_parser("set", help="Cargo.toml·Cargo.lock 버전 바꾸기")
    s.add_argument("version")
    s.add_argument("--cargo-toml", required=True)
    s.add_argument("--cargo-lock", required=True)
    r = sub.add_parser("is-release-commit", help="이 워크플로가 만든 릴리스 커밋인지")
    r.add_argument("--subject", required=True)
    r.add_argument("--author-email", required=True)
    b = sub.add_parser("bump-from-prs", help="합쳐진 PR들의 라벨로 올릴 자리 정하기")
    b.add_argument("--prs-file", required=True)
    b.add_argument("--base", required=True, help="PR이 합쳐진 브랜치 (기본 브랜치)")
    b.add_argument("--last-tag", required=True, help="마지막 릴리스 태그 vX.Y.Z (아직 없으면 빈 문자열). 1.0 전인지 본다")
    b.add_argument("--commits-dir", help="라벨 없는 PR의 커밋: <번호>.json (classify-commits의 --commits-file과 같은 모양)")
    b.add_argument("--summary-out", help="PR 목록(마크다운 줄)을 쓸 파일")
    u = sub.add_parser("unlabeled-prs", help="합쳐진 PR 가운데 릴리스 라벨이 없는 PR 번호")
    u.add_argument("--prs-file", required=True)
    u.add_argument("--base", required=True, help="PR이 합쳐진 브랜치 (기본 브랜치)")
    m = sub.add_parser("mark-latest", help="홍보 페이지·요구사항 머리말의 최신 릴리스 표시 바꾸기")
    m.add_argument("tag")
    m.add_argument("--site", required=True)
    m.add_argument("--requirements", required=True)
    rn = sub.add_parser("release-notes", help="next.md를 이 태그의 릴리스 노트로 옮기기")
    rn.add_argument("tag")
    rn.add_argument("--dir", required=True)
    cn = sub.add_parser("check-notes", help="next.md가 release-notes에 맞는지만 보기")
    cn.add_argument("--dir", required=True)
    cc = sub.add_parser("classify-commits", help="PR 커밋 메시지로 릴리스 자리 정하기")
    cc.add_argument("--commits-file", required=True)
    cc.add_argument("--summary-out", help="커밋 목록(마크다운 줄)을 쓸 파일")
    args = ap.parse_args(argv)
    try:
        if args.cmd == "next":
            with open(args.cargo_toml, encoding="utf-8") as f:
                cargo = cargo_toml_version(f.read())
            existing = []
            if args.existing_tags_file:
                with open(args.existing_tags_file, encoding="utf-8") as f:
                    existing = f.read().splitlines()
            print(next_version(sys.stdin.read().splitlines(), args.bump, cargo, existing))
        elif args.cmd == "set":
            print("changed" if set_version(args.version, args.cargo_toml, args.cargo_lock) else "unchanged")
        elif args.cmd == "bump-from-prs":
            with open(args.prs_file, encoding="utf-8") as f:
                prs = merged_prs(read_json_values(f.read()), args.base)
            commits_by_pr = read_commits_dir(args.commits_dir, prs) if args.commits_dir else {}
            if args.summary_out:
                with open(args.summary_out, "w", encoding="utf-8") as f:
                    f.write("".join(line + "\n" for line in summary_lines(prs, commits_by_pr)))
            kind = bump_from_prs(prs, commits_by_pr)
            bump_kind = auto_bump(kind, args.last_tag) if kind else None
            if bump_kind != kind and args.summary_out:
                with open(args.summary_out, "a", encoding="utf-8") as f:
                    f.write(f"- 주요 변경이 있지만 1.0 전(마지막 릴리스 {args.last_tag or '없음'})이라 major 대신 minor만큼 올림"
                            " (1.0.0은 수동 실행에서 bump major)\n")
            print(bump_kind or "none")
        elif args.cmd == "unlabeled-prs":
            with open(args.prs_file, encoding="utf-8") as f:
                prs = merged_prs(read_json_values(f.read()), args.base)
            print("".join(f"{n}\n" for n in unlabeled_prs(prs)), end="")
        elif args.cmd == "mark-latest":
            print("changed" if mark_latest(args.tag, args.site, args.requirements) else "unchanged")
        elif args.cmd == "release-notes":
            print(release_notes(args.tag, args.dir))
        elif args.cmd == "check-notes":
            print(check_notes(args.dir))
        elif args.cmd == "classify-commits":
            with open(args.commits_file, encoding="utf-8") as f:
                commits = pr_commits(read_json_values(f.read()))
            if args.summary_out:
                with open(args.summary_out, "w", encoding="utf-8") as f:
                    f.write("".join(line + "\n" for line in commit_summary_lines(commits)))
            print(classify_commits(commits))
        else:
            return 0 if is_release_commit(args.subject, args.author_email) else 1
    except Stop as e:
        print(e, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
