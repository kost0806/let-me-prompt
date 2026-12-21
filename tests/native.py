#!/usr/bin/env python3
"""맥·윈도우의 실제 화면에서 하는 시험: 창, 키, 클립보드, 표준 출력, 설치·삭제 (D69). CI의 "macOS"·"Windows" 잡이 돌린다.

    python3 -I tests/native.py window  --lmp <lmp 실행 파일> [--shots <폴더>] [이름…]
    python3 -I tests/native.py install --lmp <묶음을 푼 폴더의 bin/lmp.exe 또는 맥 실행 파일>

키보드·마우스를 진짜로 움직이고 클립보드를 바꾼다. install은 홈의 셸 설정(맥)이나 사용자 환경 변수(윈도우)를 바꿨다가
되돌린다. 쓰던 컴퓨터보다 CI에서 돌린다. 리눅스는 tests/integration.sh·tests/install.sh가 훨씬 자세히 본다.
"""

import argparse
import ctypes
import os
import re
import struct
import subprocess
import sys
import tempfile
import time
import zlib
from pathlib import Path

MAC = sys.platform == "darwin"
WIN = os.name == "nt"


# --- 키·마우스·클립보드·화면 -------------------------------------------------------------

if WIN:
    user32 = ctypes.WinDLL("user32", use_last_error=True)
    VK = {"Enter": 0x0D, "Tab": 0x09, "Esc": 0x1B, "BackSpace": 0x08, "End": 0x23, "Home": 0x24, "Up": 0x26, "Down": 0x28,
          "F4": 0x73}
    CLOSE = ["Alt+F4"]
    MOD = {"Ctrl": 0x11, "Shift": 0x10, "Alt": 0x12}
    EXTENDED = {0x23, 0x24, 0x26, 0x28}

    def _key(vk, up):
        flags = (2 if up else 0) | (1 if vk in EXTENDED else 0)
        user32.keybd_event(vk, user32.MapVirtualKeyW(vk, 0), flags, 0)

    def press(combo):
        *mods, key = combo.split("+")
        vk = VK.get(key) or ord(key.upper())
        for m in mods:
            _key(MOD[m], False)
        _key(vk, False)
        _key(vk, True)
        for m in reversed(mods):
            _key(MOD[m], True)

    def click_center():
        user32.SetCursorPos(user32.GetSystemMetrics(0) // 2, user32.GetSystemMetrics(1) // 2)
        user32.mouse_event(2, 0, 0, 0, 0)
        user32.mouse_event(4, 0, 0, 0, 0)

    def powershell(script, **env):
        subprocess.run(
            ["powershell.exe", "-NoProfile", "-STA", "-Command", "$ErrorActionPreference='Stop';" + script],
            env={**os.environ, **env}, check=True, timeout=60,
        )

    def screenshot(path):
        powershell(
            "Add-Type -AssemblyName System.Windows.Forms,System.Drawing;"
            "$b=[Windows.Forms.SystemInformation]::VirtualScreen;"
            "$i=New-Object Drawing.Bitmap $b.Width,$b.Height;"
            "[Drawing.Graphics]::FromImage($i).CopyFromScreen($b.Location,[Drawing.Point]::Empty,$b.Size);"
            "$i.Save($env:SHOT)", SHOT=str(path))

    def copy_text(text):
        powershell("Set-Clipboard -Value $env:TEXT", TEXT=text)

    def paste_text():
        out = subprocess.run(["powershell.exe", "-NoProfile", "-STA", "-Command",
                              "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-Clipboard -Raw"],
                             stdout=subprocess.PIPE, check=True, timeout=60).stdout.decode("utf-8")
        return out.replace("\r\n", "\n").rstrip("\n")

    def copy_image(png):
        powershell("Add-Type -AssemblyName System.Windows.Forms,System.Drawing;"
                   "[Windows.Forms.Clipboard]::SetImage([Drawing.Image]::FromFile($env:PNG))", PNG=str(png))

elif MAC:
    cg = ctypes.CDLL("/System/Library/Frameworks/ApplicationServices.framework/ApplicationServices")

    class Point(ctypes.Structure):
        _fields_ = [("x", ctypes.c_double), ("y", ctypes.c_double)]

    class Rect(ctypes.Structure):
        _fields_ = [("x", ctypes.c_double), ("y", ctypes.c_double), ("w", ctypes.c_double), ("h", ctypes.c_double)]

    cg.CGEventCreateKeyboardEvent.restype = ctypes.c_void_p
    cg.CGEventCreateKeyboardEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint16, ctypes.c_bool]
    cg.CGEventCreateMouseEvent.restype = ctypes.c_void_p
    cg.CGEventCreateMouseEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint32, Point, ctypes.c_uint32]
    cg.CGEventSetFlags.argtypes = [ctypes.c_void_p, ctypes.c_uint64]
    cg.CGEventPost.argtypes = [ctypes.c_uint32, ctypes.c_void_p]
    cg.CGDisplayBounds.restype = Rect
    cg.CGDisplayBounds.argtypes = [ctypes.c_uint32]
    CLOSE = ["Ctrl+w", "Ctrl+q"]  # ⌘W, ⌘Q
    # US 자판의 글쇠 번호
    CODE = {**dict(zip("asdfhgzxcv", range(10))), "b": 11, "q": 12, "w": 13, "e": 14, "r": 15, "y": 16, "t": 17, "o": 31,
            "u": 32, "i": 34, "p": 35, "l": 37, "j": 38, "k": 40, "n": 45, "m": 46, " ": 49, "Enter": 36, "Tab": 48,
            "Esc": 53, "BackSpace": 51, "End": 119, "Home": 115, "Up": 126, "Down": 125}
    # "Ctrl"은 맥에서 ⌘ (lmp가 그렇게 본다)
    MOD = {"Ctrl": (55, 0x100000), "Shift": (56, 0x20000), "Alt": (58, 0x80000)}

    def _key(code, down, flags):
        e = cg.CGEventCreateKeyboardEvent(None, code, down)
        cg.CGEventSetFlags(e, flags)
        cg.CGEventPost(0, e)
        time.sleep(0.02)

    def press(combo):
        *mods, key = combo.split("+")
        code = CODE[key] if key in CODE else CODE[key.lower()]
        flags = 0
        for m in mods:
            flags |= MOD[m][1]
            _key(MOD[m][0], True, flags)
        _key(code, True, flags)
        _key(code, False, flags)
        for m in reversed(mods):
            flags &= ~MOD[m][1]
            _key(MOD[m][0], False, flags)

    def click_center():
        b = cg.CGDisplayBounds(cg.CGMainDisplayID())
        for kind in (5, 1, 2):  # 옮기기, 누르기, 떼기
            cg.CGEventPost(0, cg.CGEventCreateMouseEvent(None, kind, Point(b.w / 2, b.h / 2), 0))
            time.sleep(0.05)

    def screenshot(path):
        subprocess.run(["screencapture", "-x", str(path)], check=True, timeout=60)

    def copy_text(text):
        subprocess.run(["pbcopy"], input=text.encode(), env={**os.environ, "LC_CTYPE": "UTF-8"}, check=True, timeout=60)

    def paste_text():
        return subprocess.run(["pbpaste"], stdout=subprocess.PIPE, env={**os.environ, "LC_CTYPE": "UTF-8"}, check=True,
                              timeout=60).stdout.decode()

    def copy_image(png):
        subprocess.run(["osascript", "-e", f'set the clipboard to (read (POSIX file "{png}") as «class PNGf»)'],
                       check=True, timeout=60)


def send(*keys):
    """`t:글자`는 하나씩 치기, 그 밖은 `Ctrl+Shift+x` 모양의 글쇠."""
    for k in keys:
        for one in k[2:] if k.startswith("t:") else [k]:
            press(one)
            time.sleep(0.04)
        time.sleep(0.2)


def make_png(path, w=40, h=30):
    rows = b"".join(b"\0" + b"".join(bytes((x * 6, y * 8, 128)) for x in range(w)) for y in range(h))

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
                     + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


# --- 창 하나 -------------------------------------------------------------------------------


class Fail(Exception):
    pass


def wait_for(what, cond, timeout):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        v = cond()
        if v:
            return v
        time.sleep(0.05)
    raise Fail(f"{what}: {timeout}초 안에 되지 않음")


class Editor:
    def __init__(self, t, doc=None, args=(), env=None, stdin=None):
        self.t, self.log = t, t.dir / "lmp.log"
        self.log.unlink(missing_ok=True)
        self.file = t.dir / "프롬 프트.md"
        cmd = [str(t.lmp), *args]
        if doc is not None:
            self.file.write_text(doc, "utf-8", newline="\n")
            cmd.append(str(self.file))
        e = {**os.environ, "LMP_LOG": str(self.log), "LMP_UPDATE_CHECK": "0", **(env or {})}
        self.p = subprocess.Popen(cmd, env=e, stdin=stdin, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, cwd=t.dir)
        t.editors.append(self)

    def text(self):
        return self.log.read_text("utf-8", "replace") if self.log.exists() else ""

    def wait_log(self, s, timeout=20):
        wait_for(f"로그 '{s}'", lambda: s in self.text(), timeout)

    def ready(self):
        """첫 프레임이 그려지고 창이 키를 받을 때까지. 화면 가운데를 눌러 앞으로 가져온다."""
        self.wait_log("첫 프레임", 60)
        time.sleep(1.0)
        click_center()
        time.sleep(0.4)
        return self

    def shot(self, name):
        if self.t.shots:
            time.sleep(0.4)
            screenshot(self.t.shots / f"{name}.png")

    def end(self, code=0, timeout=15):
        try:
            out, _ = self.p.communicate(timeout=timeout)
        except subprocess.TimeoutExpired:
            raise Fail("창이 닫히지 않음") from None
        if self.p.returncode != code:
            raise Fail(f"종료 코드 {self.p.returncode} (기대 {code}), 출력 {out!r}")
        return out

    def content(self):
        return self.file.read_bytes().decode("utf-8")


def same(got, want):
    if got != want:
        raise Fail(f"\n    기대 {want!r}\n    실제 {got!r}")


SAMPLE = """# Let Me Prompt

**굵게**, *기울임*, `코드`, ~~취소~~, [링크](https://example.com)

- 日本語 中文 Tiếng Việt Русский
- [ ] 할 일

| 이름 | 값 |
|---|---|
| 가 | 1 |

```rust
fn main() {}
```
"""


def w_save(t):
    e = Editor(t, "").ready()
    send("t:hello world")
    e.shot("save")
    send("Ctrl+Enter")
    e.end()
    same(e.content(), "hello world")


def w_discard(t):
    e = Editor(t, "keep").ready()
    send("Ctrl+End", "t:gone", "Shift+Esc")
    e.end()
    same(e.content(), "keep")


def w_undo(t):
    e = Editor(t, "word").ready()
    send("Ctrl+a", "t:new", "Ctrl+Enter")
    e.end()
    same(e.content(), "new")
    e = Editor(t, "word").ready()
    send("Ctrl+End", "t:x", "Ctrl+z", "Ctrl+Enter")
    e.end()
    same(e.content(), "word")


def w_close(t):
    """OS의 창 닫기·종료 글쇠도 저장하고 닫는다 (EXIT-1)."""
    for keys in CLOSE:
        e = Editor(t, "").ready()
        send("t:bye", keys)
        e.end()
        same(e.content(), "bye")


def w_sample(t):
    e = Editor(t, SAMPLE).ready()
    e.shot("sample")
    send("Ctrl+f")
    e.shot("find")
    send("Esc", "Ctrl+Enter")
    e.end()
    same(e.content(), SAMPLE)
    e = Editor(t, SAMPLE, ["--theme", "dark"]).ready()
    e.shot("dark")
    send("Ctrl+Enter")
    e.end()


def w_clipboard(t):
    copy_text("붙인 글 ✓")
    e = Editor(t, "").ready()
    send("Ctrl+v")
    time.sleep(0.5)
    send("Ctrl+a", "Ctrl+c")
    time.sleep(0.5)
    send("Ctrl+Enter")
    e.end()
    same(e.content(), "붙인 글 ✓")
    same(paste_text(), "붙인 글 ✓")


def w_image(t):
    png = t.dir / "clip.png"
    make_png(png)
    copy_image(png)
    e = Editor(t, "").ready()
    send("Ctrl+v")
    e.wait_log("이미지 링크 넣음")
    time.sleep(0.5)
    e.shot("image")
    send("Ctrl+Enter")
    e.end()
    m = re.fullmatch(r"!\[[^\]]*\]\(<?(.+?\.png)>?\)\s*", e.content())
    if not m:
        raise Fail(f"이미지 링크가 아님: {e.content()!r}")
    if not Path(m[1]).is_file():
        raise Fail(f"그림 파일이 없음: {m[1]}")


def w_stdout(t):
    """파일 없이 부르면 저장한 글을 표준 출력으로 낸다. 그 밖의 것은 섞이지 않는다 (INT-8, INT-10)."""
    e = Editor(t, None, stdin=subprocess.DEVNULL).ready()
    send("t:piped", "Ctrl+Enter")
    same(e.end().decode("utf-8"), "piped")


def w_settings(t):
    e = Editor(t, None, ["--settings"], stdin=subprocess.DEVNULL)
    time.sleep(4)
    e.shot("settings")
    log = t.dir / "second.log"
    p = subprocess.run([str(t.lmp), "--settings"], env={**os.environ, "LMP_LOG": str(log)}, timeout=30)
    same(p.returncode, 0)
    if "이미 떠 있음" not in log.read_text("utf-8", "replace"):
        raise Fail("설정 창이 둘 떴음")
    click_center()
    send(CLOSE[0])
    e.end()


def w_renderers(t):
    """렌더러마다 글자가 잘리지 않는지 볼 화면과 시작 시간 (D24, D69). 빈 값은 GTK가 고르게 둔 것."""
    for name in ("cairo", "gl", ""):
        ms = []
        for i in range(4):
            e = Editor(t, SAMPLE, env={"GSK_RENDERER": name, "GSK_DEBUG": "renderer"})
            e.wait_log("첫 프레임", 60)
            ms.append(float(re.search(r"첫 프레임: main 이후 ([0-9.]+)ms", e.text())[1]))
            if i == 0:
                e.ready().shot(f"renderer-{name or 'default'}")
                used = re.findall(r"Using renderer '(\w+)'", e.text())
            e.p.terminate()
            e.p.wait(15)
        print(f"  렌더러 {name or '(GTK 기본)'} → {used}: 첫 프레임 {ms}ms", flush=True)


def w_no_screen(t):
    """SSH로 들어온 세션이면 대체 에디터를 부르고 그 종료 코드로 끝난다 (INS-6)."""
    script = t.dir / "fake_editor.py"
    script.write_text("import sys\nopen(sys.argv[-1], 'a').write('+fallback')\nsys.exit(3)\n")
    e = Editor(t, "x", env={"SSH_CONNECTION": "1 2 3 4", "LMP_FALLBACK_EDITOR": f'"{sys.executable}" "{script}"'})
    e.end(3)
    same(e.content(), "x+fallback")


WINDOW = [w_save, w_discard, w_undo, w_close, w_sample, w_clipboard, w_image, w_stdout, w_settings, w_no_screen,
          w_renderers]


# --- 설치·삭제 --------------------------------------------------------------------------------


def run(cmd, code=0, **kw):
    r = subprocess.run([str(c) for c in cmd], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                       timeout=120, **kw)
    out = r.stdout.decode("utf-8", "replace")
    print("    " + out.replace("\n", "\n    ").rstrip())
    if r.returncode != code:
        raise Fail(f"{cmd}: 종료 코드 {r.returncode} (기대 {code})")
    return out


def check(ok, what):
    if not ok:
        raise Fail(what)


def install_mac(t):
    home = t.dir / "home"
    home.mkdir()
    (home / ".zshrc").write_text("# 내 설정\n")
    env = {k: v for k, v in os.environ.items() if not k.startswith(("XDG_", "SSH_", "ZDOTDIR"))}
    env.update(HOME=str(home), SHELL="/bin/zsh", PATH="/opt/homebrew/bin:/usr/bin:/bin")
    run([t.lmp, "--install", "--yes"], env=env)
    b = home / ".local/bin"
    run([b / "lmp-notepad", "--version"], env=env)
    out = subprocess.run(["/bin/zsh", "-ic", 'print -r -- "$VISUAL"; SSH_CONNECTION=1 zsh -ic \'print -r -- "$VISUAL"\''],
                         env=env, stdout=subprocess.PIPE, timeout=60).stdout.decode().split()
    same(out, [str(b / "lmp-notepad"), str(b / "lmp")])
    check(not (home / ".local/share/applications").exists(), ".desktop 폴더를 만들었음")
    run([b / "lmp", "--uninstall"], env=env)
    same((home / ".zshrc").read_text(), "# 내 설정\n")
    check(not (b / "lmp").exists() and not (b / "lmp-notepad").is_symlink(), "실행 파일이 남음")


def install_win(t):
    import winreg

    def user_env(name):
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, "Environment") as k:
            try:
                return winreg.QueryValueEx(k, name)
            except FileNotFoundError:
                return None

    app = Path(os.environ["LOCALAPPDATA"]) / "Programs/lmp"
    lnk = Path(os.environ["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs/Let Me Prompt.lnk"
    check(not app.exists(), f"이미 설치돼 있음: {app}")
    before = user_env("PATH"), user_env("VISUAL")
    # MSYS2의 DLL이 아니라 묶음의 것만으로 떠야 한다.
    env = {**os.environ, "PATH": os.path.expandvars(r"%SystemRoot%\System32;%SystemRoot%;%SystemRoot%\System32\WindowsPowerShell\v1.0")}
    out = run([t.lmp, "--install", "--yes"], env=env)
    check("오류" not in out and "못했습니다" not in out, "설치 중 오류")
    visual, _ = user_env("VISUAL")
    check(visual.endswith("/lmp-notepad.exe") and " " not in visual and "\\" not in visual, f"VISUAL {visual}")
    run([visual, "--version"], env=env)
    run([app / "cmd/lmp.cmd", "--version"], env=env)
    check(str(app / "cmd") in user_env("PATH")[0], "PATH에 없음")
    check(lnk.is_file(), "시작 메뉴 항목이 없음")
    # 편집 창이 떠 있어도 다시 설치된다.
    installed = Test(t.dir, Path(visual), t.shots)
    installed.editors = t.editors
    e = Editor(installed, "x", env={"PATH": env["PATH"]}).ready()
    e.shot("installed")
    with open(t.lmp.parent / "libgtk-4-1.dll", "ab") as f:
        f.write(b"x")
    run([t.lmp, "--install", "--yes"], env=env)
    same((app / "bin/libgtk-4-1.dll").read_bytes()[-1:], b"x")
    send("Ctrl+End", "t:y", "Ctrl+Enter")
    e.end()
    same(e.content(), "xy")
    run([app / "bin/lmp.exe", "--uninstall"], env=env)
    same((user_env("PATH"), user_env("VISUAL")), before)
    check(not lnk.exists(), "시작 메뉴 항목이 남음")
    wait_for("설치 폴더 지우기", lambda: not app.exists(), 20)


# --- 돌리기 ----------------------------------------------------------------------------------


class Test:
    def __init__(self, folder, lmp, shots):
        self.dir, self.lmp, self.shots, self.editors = folder, lmp, shots, []


def main():
    a = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    a.add_argument("what", choices=["window", "install"])
    a.add_argument("names", nargs="*")
    a.add_argument("--lmp", type=Path, required=True)
    a.add_argument("--shots", type=Path)
    a = a.parse_args()
    for s in (sys.stdout, sys.stderr):
        s.reconfigure(encoding="utf-8")
    if a.shots:
        a.shots.mkdir(parents=True, exist_ok=True)
        a.shots = a.shots.resolve()
    tests = WINDOW if a.what == "window" else [install_win if WIN else install_mac]
    failed = 0
    for f in tests:
        name = f.__name__.removeprefix("w_")
        if a.names and name not in a.names:
            continue
        with tempfile.TemporaryDirectory(prefix="lmp-", ignore_cleanup_errors=True) as d:
            t = Test(Path(d).resolve(), a.lmp.resolve(), a.shots)
            start = time.monotonic()
            try:
                f(t)
                print(f"ok   {name} ({time.monotonic() - start:.1f}초)", flush=True)
            except (Fail, subprocess.SubprocessError, OSError) as e:
                failed += 1
                print(f"FAIL {name}: {e}", flush=True)
                if a.shots:
                    try:
                        screenshot(a.shots / f"FAIL-{name}.png")
                    except (subprocess.SubprocessError, OSError) as e2:
                        print(f"  화면을 찍지 못함: {e2}")
                for e in t.editors:
                    print("  | " + "\n  | ".join(e.text().splitlines()[-40:]))
            finally:
                for e in t.editors:
                    if e.p.poll() is None:
                        e.p.kill()
                        e.p.wait()
    print(f"실패 {failed}")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    if not (MAC or WIN):
        sys.exit("맥·윈도우에서만 돕니다 (리눅스는 tests/integration.sh)")
    main()
