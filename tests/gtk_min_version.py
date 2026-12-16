#!/usr/bin/env python3
"""실행 파일이 실제로 부르는 GTK·GLib·Pango 함수의 도입 버전을 헤더 주석(GDK_AVAILABLE_IN_4_x 등)에서 찾아
라이브러리별 최소 버전을 보여 준다 (INS-5). GTK 요구가 src/install.rs의 MIN_GTK보다 높으면 1로 끝난다.

    cargo build --release && tests/gtk_min_version.py            # target/release/lmp
    tests/gtk_min_version.py path/to/lmp -v                      # 버전별 함수 목록

Rust는 BIND_NOW로 링크하므로 시스템 라이브러리에 함수 하나만 없어도 실행 파일이 아예 시작하지 않는다
("undefined symbol"). 그래서 이 값이 실행에 필요한 하한이다. 함수가 아닌 것(속성 이름, CSS, 동작 차이)은 보지 못한다.
"""
import glob
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
args = [a for a in sys.argv[1:] if not a.startswith("-")]
verbose = "-v" in sys.argv
binary = args[0] if args else os.path.join(ROOT, "target/release/lmp")

nm = subprocess.run(["nm", "-D", "--undefined-only", binary], capture_output=True, text=True, check=True)
syms = sorted({line.split()[-1].split("@")[0] for line in nm.stdout.splitlines() if line.strip()})
want = {s for s in syms if re.match(r"(gtk|gdk|gsk|g|pango)_", s)}

LIBS = {
    "gtk": ("/usr/include/gtk-4.0", r"^(gtk|gdk|gsk)_"),
    "glib": ("/usr/include/glib-2.0", r"^g_"),
    "pango": ("/usr/include/pango-1.0", r"^pango_"),
}
found = {}
for lib, (inc, _) in LIBS.items():
    for f in glob.glob(inc + "/**/*.h", recursive=True):
        text = re.sub(r"/\*.*?\*/", "", open(f, errors="replace").read(), flags=re.S)
        for stmt in text.split(";"):
            av = re.findall(r"_AVAILABLE_IN_(\d+)_(\d+)", stmt)
            base = "AVAILABLE_IN_ALL" in stmt
            if not av and not base:
                continue
            for name in re.findall(r"\b([a-z][a-z0-9_]*)\s*\(", stmt):
                if name in want and name not in found:
                    found[name] = tuple(map(int, av[0])) if av else (0, 0)

ok = True
min_gtk = None
src = open(os.path.join(ROOT, "src/install.rs")).read()
m = re.search(r"MIN_GTK: \(u32, u32, u32\) = \((\d+), (\d+), (\d+)\)", src)
if m:
    min_gtk = (int(m.group(1)), int(m.group(2)))

for lib, (_, pat) in LIBS.items():
    names = [s for s in want if re.match(pat, s) and not (lib == "glib" and re.match(r"^(gtk|gdk|gsk)_", s))]
    if lib == "glib":
        names = [s for s in names if s.startswith("g_")]
    vers = {}
    for s in names:
        vers.setdefault(found.get(s), []).append(s)
    known = [v for v in vers if v is not None]
    top = max(known) if known else None
    major = 4 if lib == "gtk" else (2 if lib == "glib" else 1)
    label = f"{top[0]}.{top[1]}" if top and top != (0, 0) else f"{major}.0"
    print(f"{lib:6} 함수 {len(names):4}개, 필요한 최소 버전 {label}")
    if top and top != (0, 0):
        print(f"       {label}에서 들어온 것: {' '.join(sorted(vers[top]))}")
    if verbose:
        for v in sorted(vers, key=lambda x: (x is None, x)):
            print(f"       {v}: {' '.join(sorted(vers[v]))}")
    if lib == "gtk" and top and min_gtk and top > min_gtk:
        print(f"오류: 실행 파일이 GTK {label} 함수를 쓰는데 src/install.rs MIN_GTK는 {min_gtk[0]}.{min_gtk[1]}")
        ok = False

if min_gtk:
    print(f"MIN_GTK (src/install.rs) = {min_gtk[0]}.{min_gtk[1]}")
sys.exit(0 if ok else 1)
