Let Me Prompt(`lmp`) {{tag}}: macOS와 Windows에서도 쓸 수 있고(베타), 한국어 말고 다른 언어의 입력기와 자판에서도 글자와 단축키가 어긋나지 않는 버전입니다.

큰 버전 번호가 올라갔지만 리눅스에서 쓰던 분이 바꿀 것은 없습니다. 설정, 기록, 명령줄 옵션, 셸 설정 줄은 그대로입니다.
본문 글꼴을 직접 고르지 않았고 시스템 언어가 한국어가 아니면 기본 글꼴이 그 언어에 맞게 바뀝니다.

## 새 기능
- **macOS 지원, 베타** (Apple Silicon): `brew install gtk4` 뒤에 아래처럼 설치합니다. 단축키는 `Ctrl` 대신 `⌘`로 누르고 화면에도 `⌘`로 보입니다
  (`⌘+Enter`로 저장하고 닫기). Intel 맥은 소스로 설치할 수 있습니다.
- **Windows 지원, 베타** (Windows 10 이상, x86_64): GTK가 함께 든 zip을 풀고 `lmp.exe --install`을 실행하면 됩니다. 관리자 권한이 필요 없고,
  시작 메뉴 항목을 만들고, 물어본 뒤 사용자 환경 변수 `VISUAL`과 `PATH`를 바꿉니다. 창은 마우스가 있는 모니터 가운데에 뜹니다.
- **사용자 언어에 맞는 글꼴**: 본문 글꼴을 사용자 언어로 고릅니다. 전에는 늘 한국어 글꼴이 먼저라 일본어·중국어 한자가 한국어 모양으로 보였습니다.
- **라틴 글자가 없는 자판의 단축키**: 러시아어처럼 라틴 글자가 없는 자판에서도 `Ctrl+F` 같은 단축키가 같은 자리 글쇠로 동작합니다.

## 고친 것
- **조합하는 입력기에서 글자가 빠지거나 두 번 들어가던 것**: 일본어·중국어·베트남어 입력기로 표 칸, 찾기 상자, 기록 검색에서 치거나 조합한 채로
  저장하고 닫을 때 글자가 어긋날 수 있었습니다. 실제 입력기(한국어·일본어·중국어·베트남어)로 확인하는 시험을 더했습니다.

## 설치
리눅스 (v0.1.3 이상이면 `lmp update`로 올릴 수 있습니다):
```sh
curl -fLO https://github.com/kost0806/let-me-prompt/releases/download/{{tag}}/lmp-x86_64-linux
curl -fLO https://github.com/kost0806/let-me-prompt/releases/download/{{tag}}/lmp-x86_64-linux.sha256
gh attestation verify lmp-x86_64-linux --repo kost0806/let-me-prompt   # 빌드 출처 증명
sha256sum -c lmp-x86_64-linux.sha256
chmod +x lmp-x86_64-linux && ./lmp-x86_64-linux --install
```
macOS:
```sh
brew install gtk4
curl -fLO https://github.com/kost0806/let-me-prompt/releases/download/{{tag}}/lmp-aarch64-macos
chmod +x lmp-aarch64-macos && ./lmp-aarch64-macos --install
```
Windows (PowerShell):
```powershell
curl.exe -fLO https://github.com/kost0806/let-me-prompt/releases/download/{{tag}}/lmp-x86_64-windows.zip
Expand-Archive lmp-x86_64-windows.zip lmp-windows
.\lmp-windows\bin\lmp.exe --install
```
소스 설치: `cargo install --git https://github.com/kost0806/let-me-prompt --tag {{tag}} --locked && lmp --install`

요구 사항: 리눅스는 x86_64, 시스템 GTK 4.14 이상, glibc 2.34 이상. `lmp update`에는 `curl` 또는 `wget`이 필요합니다.

## 알려진 제한
- macOS·Windows의 실행 파일에는 개발자 서명이 없습니다. macOS에서 브라우저로 받아 막히면 `xattr -d com.apple.quarantine lmp-aarch64-macos`를
  실행하세요 (`curl`로 받으면 막히지 않습니다). Windows에서는 SmartScreen이 경고할 수 있습니다.
- Windows의 `lmp update`는 새 버전이 있는지만 확인합니다. 바꾸려면 새 zip을 받아 `--install`을 다시 실행하세요. 되돌리기(`--rollback`)는 없습니다.
- macOS에서는 창이 뜨는 자리를 macOS가 정합니다.
- 표 칸에서 글자를 조합하는 동안 캐럿은 늘 조합 글자 끝에 보이고, 일본어처럼 변환할 구간을 고르는 입력기의 구간 표시는 나오지 않습니다.
- 앱 화면의 글은 한국어뿐입니다.
- fcitx5는 입력 칸마다 한/영 상태를 따로 두는 것이 기본이라 찾기 칸·기록 검색 창은 영문으로 시작할 수 있습니다
  (fcitx5 설정의 입력 상태 공유 `ShareInputState`로 바꿀 수 있습니다). kime·uim 같은 다른 입력기는 확인하지 않았습니다.
- GNOME Wayland와 맥·윈도우의 입력기는 실기기 확인이 아직 끝나지 않았습니다 (자동 시험은 Xvfb/X11의 ibus·fcitx5로 함).
- 리스트 항목 안 표(`- | a |`)는 격자에서 고치지 않고, 표 안 키와 표 도구 막대도 동작하지 않습니다 (`Tab`은 들여쓰기).
  표 넣기 단축키는 아직 없습니다. 격자 칸 안 글자는 스크린 리더가 읽지 않습니다.
- `@` 경로 자동 완성은 경로에 공백이 있어도 그대로 넣으므로 에이전트가 공백에서 경로를 끊을 수 있습니다.
- 찾기는 글자 그대로만 찾습니다 (정규식·낱말 단위·선택 안에서만 찾기는 없음).
- 표가 있는 문서에서 `Ctrl+End` 뒤 첫 `PageUp`이 가끔 스크롤하지 않습니다 (한 번 더 누르면 됩니다).

---

Let Me Prompt (`lmp`) {{tag}} runs on macOS and Windows too (beta), and no longer trips over input methods and keyboard layouts other than Korean.

The major version goes up, but there is nothing to change if you already use it on Linux: settings, history, command-line options and shell setup stay
the same. If you never picked a text font and your system language is not Korean, the default font now follows your language.

## New
- **macOS, beta** (Apple Silicon): run `brew install gtk4`, then install as below. Shortcuts use `⌘` instead of `Ctrl` and are shown that way
  (`⌘+Enter` saves and closes). On an Intel Mac, install from source.
- **Windows, beta** (Windows 10 or newer, x86_64): unpack the zip, which includes GTK, and run `lmp.exe --install`. No administrator rights needed. It adds a
  Start menu entry and, after asking, sets your `VISUAL` and `PATH` user variables. The window opens in the middle of the monitor your mouse is on.
- **Fonts that match your language**: the text font now follows your locale. Korean fonts used to come first for everyone, so Japanese and Chinese
  characters appeared in their Korean forms.
- **Shortcuts on non-Latin layouts**: on layouts without Latin letters, such as Russian, `Ctrl+F` and the like work from the same physical key.

## Fixed
- **Lost or doubled characters with composing input methods**: with Japanese, Chinese or Vietnamese input methods, text could go wrong when typing in
  table cells, the find box or history search, or when saving mid-composition. New tests type through real Korean, Japanese, Chinese and Vietnamese
  input methods.

## Install
See the commands above. On Linux, v0.1.3 or newer can run `lmp update`.
From source: `cargo install --git https://github.com/kost0806/let-me-prompt --tag {{tag}} --locked && lmp --install`

Requirements on Linux: x86_64, system GTK 4.14 or newer, glibc 2.34 or newer. `lmp update` needs `curl` or `wget`.

## Known limitations
- The macOS and Windows builds are not signed. If macOS blocks a file downloaded with a browser, run
  `xattr -d com.apple.quarantine lmp-aarch64-macos` (files fetched with `curl` are not blocked). Windows SmartScreen may show a warning.
- On Windows, `lmp update` only checks for a new version. To upgrade, download the new zip and run `--install` again. There is no `--rollback`.
- On macOS the system decides where the window opens.
- While you compose text in a table cell, the caret always sits at the end of the composed text, and input methods that let you pick a segment to
  convert, such as Japanese, do not get segment highlighting.
- The app's own text is in Korean only.
- fcitx5 keeps the Hangul/Latin state per input field by default, so the find and history search fields may start in Latin
  (fcitx5's `ShareInputState` option). Other input methods such as kime or uim have not been checked.
- Input methods on GNOME Wayland, macOS and Windows have not been fully checked on real machines yet; the automated tests use ibus and fcitx5 on X11.
