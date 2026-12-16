#!/usr/bin/env python3
"""릴리스 버전 계산과 Cargo.toml·Cargo.lock 버전 바꾸기 ("릴리스 만들기" 워크플로 bump.yml, D48).

표준 라이브러리만 쓴다. 저장소의 다른 코드(빌드 스크립트·의존성)는 부르지 않는다.

    git tag -l | tools/release_version.py next --bump minor --cargo-toml Cargo.toml [--existing-tags-file 원격태그]
        → 새 버전(예: 0.1.0)을 한 줄로. 멈춰야 하면 오류 문구와 함께 1로 끝난다.
    tools/release_version.py set 0.1.0 --cargo-toml Cargo.toml --cargo-lock Cargo.lock
        → [package] version 줄과 Cargo.lock의 name = "lmp" 버전 줄만 바꾼다. "changed" 또는 "unchanged".
    tools/release_version.py is-release-commit --subject "릴리스 v0.1.0" --author-email <메일>
        → 이 워크플로가 만든 릴리스 커밋이면 0, 아니면 1.

규칙: 새 버전 = 정확히 vX.Y.Z 모양인 태그 가운데 가장 높은 것(숫자로 비교, 없으면 0.0.0)을 bump만큼 올린 값.
다른 모양의 태그(v1.0.0-rc.1, v1.0, 0.1.0 등)는 무시한다. 새 태그가 이미 있거나 새 버전이 Cargo.toml 버전보다
낮으면 멈춘다 (같으면 괜찮다: 첫 릴리스처럼 Cargo.toml이 이미 그 버전인 경우).
"""
import argparse
import re
import sys
import tomllib

PACKAGE = "lmp"
BOT_EMAIL = "41898282+github-actions[bot]@users.noreply.github.com"
# bump.yml·release.yml의 grep -E 정규식과 같아야 한다 (tests/release_version_test.py가 확인).
TAG_RE = re.compile(r"^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$")
VERSION_RE = re.compile(r"^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$")
RELEASE_SUBJECT_RE = re.compile(r"^릴리스 v[0-9]+\.[0-9]+\.[0-9]+$")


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
        else:
            return 0 if is_release_commit(args.subject, args.author_email) else 1
    except Stop as e:
        print(e, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
