#!/usr/bin/env python3
"""윈도우 묶음(zip)을 만든다: lmp.exe, GTK와 그 DLL, GTK가 읽는 데이터, 라이선스, 파일 목록 (D69).

    python3 -I tools/package_windows.py --exe target/release/lmp.exe --prefix C:/msys64/ucrt64 --out lmp-x86_64-windows.zip

- DLL은 실행 파일부터 시작해 PE 가져오기 표를 따라가며 --prefix의 bin에 있는 것을 모은다. 거기 없는 것은 윈도우의 것으로 본다
  (SYSTEM에 없는 이름이면 빠뜨린 것이므로 실패).
- lmp-files.txt는 `lmp --install`이 복사할 목록이다 (src/install/windows.rs). 묶음을 푼 폴더에 다른 파일이 있어도 섞이지 않는다.
- --run은 --prefix의 윈도우 도구를 실행할 앞 명령이다 (리눅스에서 wine으로 시험할 때만).
"""

import argparse
import io
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

LOADERS = "lib/gdk-pixbuf-2.0/2.10.0"
SCHEMAS = "share/glib-2.0/schemas"
MANIFEST = "lmp-files.txt"
# 실행 중에 이름으로 불러오는 것: 가져오기 표에 나오지 않는다.
#   gdk-pixbuf 로더(PNG·JPEG·GIF)와 libwebp는 이미지 읽기(src/ui/image_decode.rs), gspawn-*는 GLib이 프로그램을 띄울 때.
LOADER_DLLS = ["libpixbufloader-png.dll", "libpixbufloader-jpeg.dll", "libpixbufloader-gif.dll"]
EXTRA_BIN = ["libwebp-7.dll", "gspawn-win64-helper.exe", "gspawn-win64-helper-console.exe"]
# 윈도우에 들어 있는 DLL (소문자). api-ms-win-*·ext-ms-*는 따로 본다.
SYSTEM = set(
    """advapi32 bcrypt bcryptprimitives cfgmgr32 comctl32 comdlg32 crypt32 d2d1 d3d11 d3d12 d3d9 dcomp dnsapi dwmapi dwrite dxgi
    gdi32 gdiplus hid imm32 iphlpapi kernel32 mf mfplat mfreadwrite msimg32 msvcrt ncrypt ntdll ole32 oleaut32 opengl32
    psapi rpcrt4 secur32 setupapi shcore shell32 shlwapi synchronization ucrtbase user32 userenv usp10 uxtheme version
    windowscodecs winmm winspool.drv ws2_32""".split()
)

README = """Let Me Prompt (lmp) {version} - Windows x86_64

설치 (관리자 권한 필요 없음). 이 폴더에서 터미널을 열고:
    .\\bin\\lmp.exe --install
지우기:
    lmp --uninstall

Install (no administrator rights needed). Open a terminal in this folder:
    .\\bin\\lmp.exe --install
Uninstall:
    lmp --uninstall

https://github.com/kost0806/let-me-prompt

GTK와 함께 든 라이브러리는 MSYS2(https://packages.msys2.org)의 것이고 고치지 않았습니다. 이름과 버전은
licenses\\packages.txt, 라이선스는 licenses 폴더에 있습니다. 소스는 https://github.com/msys2/MINGW-packages 참고.
GTK and the other bundled libraries are unmodified MSYS2 packages; see the licenses folder.
"""


class PE:
    """가져오기 표와 리소스가 있는지만 읽는다 (64비트 PE)."""

    def __init__(self, path):
        self.data = d = Path(path).read_bytes()
        pe = struct.unpack_from("<I", d, 0x3C)[0]
        if d[:2] != b"MZ" or d[pe : pe + 4] != b"PE\0\0":
            sys.exit(f"{path}: PE 파일이 아님")
        sections, opt_size = struct.unpack_from("<H12xH", d, pe + 6)
        opt = pe + 24
        if struct.unpack_from("<H", d, opt)[0] != 0x20B:
            sys.exit(f"{path}: 64비트 실행 파일이 아님")
        self.dirs = [struct.unpack_from("<II", d, opt + 112 + 8 * i) for i in range(16)]
        self.sections = [
            struct.unpack_from("<IIII", d, opt + opt_size + 40 * i + 8) for i in range(sections)
        ]

    def offset(self, rva):
        for vsize, va, raw_size, raw in self.sections:
            if va <= rva < va + max(vsize, raw_size):
                return rva - va + raw
        sys.exit(f"PE 주소 {rva:#x}를 찾지 못함")

    def imports(self):
        """바로 가져오는 DLL과 늦게 가져오는(delay-load) DLL의 이름."""
        for index, size, name_at in ((1, 20, 12), (13, 32, 4)):
            rva, _ = self.dirs[index]
            at = self.offset(rva) if rva else None
            while at is not None:
                name = struct.unpack_from("<I", self.data, at + name_at)[0]
                if name == 0:
                    break
                o = self.offset(name)
                yield self.data[o : self.data.index(b"\0", o)].decode("ascii")
                at += size

    def has_resources(self):
        return self.dirs[2][1] > 0


def is_system(name):
    n = name.lower()
    return n.startswith(("api-ms-win-", "ext-ms-")) or n.removesuffix(".dll") in SYSTEM


def dll_closure(roots, bin_dir):
    """roots가 (거쳐서라도) 가져오는 DLL 가운데 bin_dir에 있는 것."""
    have = {p.name.lower(): p for p in bin_dir.glob("*.dll")}
    found, missing, todo = {}, {}, list(roots)
    while todo:
        f = todo.pop()
        for name in PE(f).imports():
            p = have.get(name.lower())
            if p is None:
                if not is_system(name):
                    missing.setdefault(name, f.name)
            elif p.name not in found:
                found[p.name] = p
                todo.append(p)
    if missing:
        sys.exit("찾지 못한 DLL: " + ", ".join(f"{k} ({v}이 씀)" for k, v in sorted(missing.items())))
    return found


def owners(prefix, files):
    """files(prefix에서 본 경로)를 설치한 MSYS2 패키지의 (이름, 버전) 목록. 패키지 기록이 없으면 None."""
    db = prefix.parent / "var/lib/pacman/local"
    if not db.is_dir():
        return None
    want = {f"{prefix.name}/{f}" for f in files}
    out = []
    for d in sorted(db.iterdir()):
        listing = d / "files"
        if not listing.is_file():
            continue
        hit = want.intersection(listing.read_text("utf-8").splitlines())
        if hit:
            want -= hit
            name, version, _ = d.name.rsplit("-", 2)
            out.append((name, d.name[len(name) + 1 :]))
    if want:
        sys.exit("패키지를 알 수 없는 파일: " + ", ".join(sorted(want)))
    return out


def main():
    a = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    a.add_argument("--exe", type=Path, required=True)
    a.add_argument("--prefix", type=Path, required=True, help="MSYS2 환경 폴더 (예: C:/msys64/ucrt64)")
    a.add_argument("--out", type=Path, required=True)
    a.add_argument("--run", default="", help="윈도우 도구 앞에 붙일 명령 (리눅스에서 wine)")
    a = a.parse_args()
    for s in (sys.stdout, sys.stderr):
        s.reconfigure(encoding="utf-8")  # 윈도우 콘솔 코드 페이지에는 한글이 없을 수 있다
    prefix = a.prefix.resolve()
    bin_dir = prefix / "bin"

    def tool(name, *args):
        cmd = a.run.split() + [str(bin_dir / f"{name}.exe"), *map(str, args)]
        r = subprocess.run(cmd, stdout=subprocess.PIPE, check=True, timeout=120)
        return r.stdout.decode("utf-8").replace("\r\n", "\n")

    exe = PE(a.exe)
    if not exe.has_resources():
        sys.exit(f"{a.exe}: 아이콘이 없음 (build.rs가 windres를 실행하지 못했나?)")
    version = re.search(r'^version = "(.+)"', Path("Cargo.toml").read_text("utf-8"), re.M)[1]

    files = {}  # 묶음 안의 경로 → Path 또는 bytes
    from_prefix = []

    def add(rel):
        files[rel] = prefix / rel
        from_prefix.append(rel)

    loaders = [f"{LOADERS}/loaders/{n}" for n in LOADER_DLLS]
    extra = [f"bin/{n}" for n in EXTRA_BIN]
    for rel in loaders + extra:
        add(rel)
    for name in dll_closure([a.exe] + [prefix / r for r in loaders + extra], bin_dir):
        if f"bin/{name}" not in files:
            add(f"bin/{name}")
    files["bin/lmp.exe"] = a.exe

    # 로더 목록: 경로는 묶음에서 본 상대 경로로 (gdk-pixbuf가 자기 DLL이 있는 bin의 위 폴더에 붙인다).
    cache = tool("gdk-pixbuf-query-loaders", *(str(prefix / r) for r in loaders))
    lines = [x for x in cache.splitlines() if not x.startswith("#")]
    names = 0
    for i, line in enumerate(lines):
        m = re.fullmatch(r'"[^"]*?(libpixbufloader-[a-z]+\.dll)"', line)
        if m:
            names += 1
            lines[i] = f'"{LOADERS}/loaders/{m[1]}"'
    if names != len(loaders):
        sys.exit(f"이미지 로더 목록이 이상함 ({names}개):\n{cache}")
    files[f"{LOADERS}/loaders.cache"] = ("\n".join(lines) + "\n").encode()

    # GTK 설정 스키마 (파일 고르기 창 등이 없으면 프로그램이 멈춘다)
    with tempfile.TemporaryDirectory() as t:
        for x in (prefix / SCHEMAS).glob("org.gtk.gtk4.Settings.*.gschema.xml"):
            shutil.copy(x, t)
        dest = Path(t)
        arg = "Z:" + t if a.run else t
        tool("glib-compile-schemas", arg)
        files[f"{SCHEMAS}/gschemas.compiled"] = (dest / "gschemas.compiled").read_bytes()

    add("share/icons/hicolor/index.theme")
    # GTK가 보여 주는 글 (오른쪽 클릭 메뉴 등). 없는 언어는 영어로 나온다.
    for f in sorted((prefix / "share/locale").glob("*/LC_MESSAGES/gtk40.mo")):
        add(f.relative_to(prefix).as_posix())

    packages = owners(prefix, from_prefix)
    if packages is None:
        print("참고: 패키지 기록이 없어 라이선스를 모두 넣습니다", file=sys.stderr)
        dirs = sorted(p.name for p in (prefix / "share/licenses").iterdir())
        listing = ""
    else:
        dirs = [re.sub(r"^mingw-w64-(ucrt|clang)-(x86_64|aarch64)-", "", n) for n, _ in packages]
        listing = "".join(f"{n} {v}\n" for n, v in packages)
    for d in dirs:
        base = prefix / "share/licenses" / d
        for p in sorted(base.rglob("*")) if base.is_dir() else []:
            if p.is_file():
                files[f"licenses/{d}/{p.relative_to(base).as_posix()}"] = p
    files["licenses/packages.txt"] = listing.encode()
    files["README.txt"] = README.format(version=version).replace("\n", "\r\n").encode("utf-8-sig")
    names = sorted(files)
    # 설치하면 README는 필요 없다. 목록 자신은 `lmp --install`이 따로 챙긴다.
    files[MANIFEST] = "".join(f"{n}\n" for n in names if n != "README.txt").encode()

    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for name in [MANIFEST, *names]:
            src = files[name]
            data = src if isinstance(src, bytes) else src.read_bytes()
            z.writestr(zipfile.ZipInfo(name, (2020, 1, 1, 0, 0, 0)), data, zipfile.ZIP_DEFLATED)
    a.out.write_bytes(buf.getvalue())
    print(f"{a.out}: 파일 {len(files)}개, {a.out.stat().st_size / 1e6:.1f} MB")


if __name__ == "__main__":
    main()
