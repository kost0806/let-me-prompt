홈페이지: https://kost0806.github.io/let-me-prompt/

# Let Me Prompt (`lmp`)

Claude Code, Codex CLI 같은 터미널 에이전트의 외부 에디터(`$VISUAL`)로 쓰는 작은 마크다운 편집 창입니다.
입력창에서 `Ctrl+G`를 누르면 마우스가 있는 모니터 가운데에 창이 뜨고, 마크다운을 렌더링된 모양으로 보면서
프롬프트를 쓸 수 있습니다. 창을 닫으면 저장되고 터미널 입력창으로 돌아갑니다.

파일에는 언제나 직접 친 마크다운 원문이 그대로 저장됩니다. 한국어·일본어·중국어·베트남어처럼 글자를 조합하는 입력기로도
글자가 빠지거나 두 번 들어가지 않게 만들었습니다. 리눅스(GNOME)를 기준으로 만들었고 macOS와 Windows는 베타입니다.

## 지원 환경

- **1순위: GNOME Wayland** (Mutter + ibus)
- 2순위: Linux X11
- 베타: **macOS**(Apple Silicon, Homebrew의 GTK), **Windows 10 이상**(x86_64, GTK가 함께 들어 있음)
- 리눅스는 **GTK 4.14 이상**: Ubuntu 24.04, Fedora 40, Debian 13 이상. libadwaita는 쓰지 않습니다.
- 리눅스 입력기: 한국어는 ibus-hangul과 fcitx5-hangul, 일본어·중국어·베트남어는 ibus의 kkc·libpinyin·Unikey로 확인했습니다
  (X11). 그 밖의 입력기도 GTK 4 입력기 모듈이 있으면 GTK가 이어 주지만 확인하지는 않았습니다.
- 앱 화면의 글은 한국어입니다.
- 화면이 없는 곳(SSH 등)에서는 편집 창 대신 다른 에디터로 넘깁니다 (아래 "화면이 없을 때").

## 설치

어떤 방법이든 마지막에 `lmp --install`을 실행합니다. 사용자 폴더에만 설치하므로 root가 필요 없습니다.
macOS와 Windows는 아래 [macOS](#macos), [Windows](#windows)를 보세요. 이 문서의 나머지는 리눅스를 기준으로 쓰고, 다른 점은
그 두 절에 모았습니다.

### 소스에서

Rust(1.85 이상)와 GTK 빌드용 헤더가 필요합니다.

```sh
sudo apt-get install -y libgtk-4-dev        # Fedora: sudo dnf install gtk4-devel
cargo install --git https://github.com/kost0806/let-me-prompt --locked
lmp --install                               # ~/.cargo/bin/lmp 를 ~/.local/bin/lmp 로 복사해 설치
```

### 미리 빌드한 실행 파일 (리눅스)

[Releases](https://github.com/kost0806/let-me-prompt/releases)에서 x86_64 실행 파일 `lmp-x86_64-linux`와
`lmp-x86_64-linux.sha256`을 받습니다.

```sh
gh attestation verify lmp-x86_64-linux --repo kost0806/let-me-prompt   # 이 저장소의 릴리스 워크플로가 빌드했는지
sha256sum -c lmp-x86_64-linux.sha256         # 받는 중 손상되지 않았는지
chmod +x lmp-x86_64-linux
./lmp-x86_64-linux --install                # ~/.local/bin/lmp 로 복사
```

`gh attestation verify`(GitHub CLI)는 실행 파일에 붙은 빌드 출처 증명을 확인합니다: 이 저장소의 태그에서
GitHub Actions가 빌드한 파일인지. sha256 파일은 같은 곳에서 함께 받으므로 전송 중 손상만 확인할 뿐,
파일이 바꿔치기됐는지는 알려 주지 못합니다.

받은 파일은 설치 뒤 지워도 됩니다. 시작하자마자 `undefined symbol: gtk_...` 오류가 나면 시스템 GTK가 너무 오래된 것입니다.

### macOS

베타입니다. Homebrew의 GTK가 필요합니다. 미리 빌드한 실행 파일은 Apple Silicon용입니다. Intel 맥에서는 소스로 설치하세요.

```sh
brew install gtk4
curl -fLO https://github.com/kost0806/let-me-prompt/releases/latest/download/lmp-aarch64-macos
curl -fLO https://github.com/kost0806/let-me-prompt/releases/latest/download/lmp-aarch64-macos.sha256
shasum -a 256 -c lmp-aarch64-macos.sha256
chmod +x lmp-aarch64-macos && ./lmp-aarch64-macos --install
```

소스로 설치하려면 `brew install gtk4 pkgconf` 뒤에 위 "소스에서"의 `cargo install …`과 `lmp --install`을 실행합니다.

- 실행 파일에 Apple 개발자 서명이 없습니다. 브라우저로 받아 "확인되지 않은 개발자" 경고로 막히면
  `xattr -d com.apple.quarantine lmp-aarch64-macos`를 한 번 실행하세요 (`curl`로 받으면 붙지 않습니다).
- **단축키는 `⌘`로 누릅니다**: 이 문서의 `Ctrl+Enter`는 `⌘+Enter`, `Ctrl+Alt+…`는 `⌘+⌥+…`입니다. `Ctrl`로 눌러도 됩니다.
  설정 파일에는 다른 OS와 같이 `Ctrl+…`로 적습니다. Claude Code에서 창을 띄우는 `Ctrl+G`는 그대로 `Ctrl+G`입니다.
- `lmp --install`은 `~/.local/bin/lmp`, `~/.local/bin/lmp-notepad`와 셸 설정의 `VISUAL` 줄만 다룹니다. 앱 목록 항목은 만들지 않으니
  설정 창은 `lmp --settings`로 엽니다. bash는 `~/.bash_profile`(또는 있는 `~/.bash_login`·`~/.profile`)에 넣습니다.
- 창은 macOS가 놓는 자리에 뜹니다 (마우스가 있는 모니터 가운데로 옮기지 않음).
- SSH로 들어온 세션(`SSH_CONNECTION`이 있음)은 화면이 없는 것으로 봅니다.

### Windows

베타입니다. [Releases](https://github.com/kost0806/let-me-prompt/releases)에서 `lmp-x86_64-windows.zip`을 받아 풀고, 푼 폴더에서
터미널을 열어 실행합니다. GTK가 함께 들어 있어 따로 설치할 것이 없고 관리자 권한도 필요 없습니다.

```powershell
curl.exe -fLO https://github.com/kost0806/let-me-prompt/releases/latest/download/lmp-x86_64-windows.zip
Expand-Archive lmp-x86_64-windows.zip lmp-windows
.\lmp-windows\bin\lmp.exe --install
```

- `%LOCALAPPDATA%\Programs\lmp`에 복사하고 시작 메뉴에 Let Me Prompt(설정 창)를 만듭니다. 푼 폴더는 지워도 됩니다.
- 물어본 뒤 사용자 환경 변수 `VISUAL`(`…/lmp-notepad.exe`)과 `PATH`(`…\lmp\cmd`)를 바꿉니다. 새로 여는 터미널부터 적용됩니다.
  Claude Code에서만 쓰려면 사용자 폴더의 `.claude\settings.json`에 넣으세요: `"env": { "VISUAL": "C:/…/lmp-notepad.exe" }`
  (`lmp --install`이 넣을 값을 보여 줍니다).
- 실행 파일에 코드 서명이 없어 SmartScreen이 경고할 수 있습니다.
- **업데이트**: `lmp update`는 새 버전이 있는지만 확인하고, 있으면 위와 같이 받아 다시 설치하라고 알려 줍니다.
  편집 창이 떠 있어도 다시 설치할 수 있습니다. `--rollback`은 없습니다.
- 설정은 `%APPDATA%\lmp\config.toml`, 기록과 이미지는 `%LOCALAPPDATA%\lmp`에 있습니다.
- SSH로 들어온 세션(`SSH_CONNECTION`이 있음)은 화면이 없는 것으로 보고 `LMP_FALLBACK_EDITOR`(없으면 `edit`)로 넘깁니다.
  Claude Code를 SSH로 쓰면 그 세션에서는 `VISUAL`을 `lmp.exe` 쪽으로 바꾸세요 (까닭은 아래 "에디터로 등록").
- 소스 빌드는 MSYS2 UCRT64의 GTK가 필요합니다: [`docs/DEV.md`](docs/DEV.md)

### `lmp --install`이 하는 일 (리눅스)

1. 실행 파일을 `~/.local/bin/lmp`에 복사합니다 (이미 그 자리에서 실행했으면 건너뜀).
   그 자리에 Let Me Prompt가 아닌 다른 프로그램(예: LAMMPS의 `lmp`)이 있으면 덮어쓰지 않고 멈춥니다.
2. 같은 폴더에 `lmp`를 가리키는 링크 `~/.local/bin/lmp-notepad`를 만듭니다. Claude Code가 GUI 에디터로 알아보는
   이름이라, 이 이름으로 띄우면 편집하는 동안 Claude Code 대화가 그대로 보입니다 (아래 "에디터로 등록").
   그 자리에 다른 파일이 있으면 두고, `VISUAL`은 `lmp` 그대로 씁니다.
3. 앱 목록 항목과 아이콘을 설치합니다:
   `~/.local/share/applications/lmp.desktop`, `~/.local/share/icons/hicolor/scalable/apps/lmp.svg`
   (`XDG_DATA_HOME`을 따름). 앱 목록의 Let Me Prompt 아이콘은 설정 창을 엽니다.
4. GTK 버전이 최소 요구보다 낮으면 알려 줍니다.
5. GNOME이면 `center-new-windows` 상태를 보여 주고, 꺼져 있으면 켤지 묻습니다 (기본 아니요).
6. 셸 설정에 넣을 `VISUAL` 줄을 보여 주고, 원하면 쓰는 셸(`$SHELL`) 설정에 추가합니다 (기본 아니요).
   bash는 `~/.bashrc`, zsh는 `~/.zshrc`(`ZDOTDIR`), fish는 `~/.config/fish/conf.d/lmp.fish`.
   추가한 줄은 `# >>> lmp (Let Me Prompt) >>>` 표식으로 감싸서 `lmp --uninstall`이 그 부분만 지웁니다.
   예전 버전이 넣은 줄(`lmp` 한 줄)이 있으면 같은 질문으로 그 자리에서 바꿉니다. 표식 사이를 직접 고쳤으면 건드리지 않습니다.

옵션:

| 옵션 | 뜻 |
|---|---|
| `-y`, `--yes` | 모든 질문에 '예' (center-new-windows 켜기, 셸 설정에 추가, `--purge` 확인) |
| `--no-shell` | 셸 설정 파일을 건드리지 않음 (넣을 줄만 보여 줌) |
| `--no-gnome` | `center-new-windows`를 확인하지 않음 |
| `--purge` | `--uninstall`과 함께: 기록·이미지·설정도 지움 |

표준 입력이 터미널이 아니면(스크립트, 파이프) 아무것도 묻지 않고 '아니요'로 처리하며 안내만 출력합니다.
화면이 없는 곳(SSH 등)에서도 설치할 수 있습니다. 이때는 GNOME `center-new-windows` 확인만 건너뛰고 켜는 명령을 알려 줍니다.

## 설정

### 에디터로 등록 (`VISUAL`)

Claude Code와 Codex는 `VISUAL` → `EDITOR` 순서로 에디터를 찾습니다. `lmp --install`이 넣는 줄은 이렇습니다.

```sh
# bash·zsh
export VISUAL="$HOME/.local/bin/lmp"
if [ -n "$WAYLAND_DISPLAY$DISPLAY" ]; then VISUAL="$HOME/.local/bin/lmp-notepad"; fi
```

```fish
# fish
set -gx VISUAL "$HOME/.local/bin/lmp"
if test -n "$WAYLAND_DISPLAY$DISPLAY"; set -gx VISUAL "$HOME/.local/bin/lmp-notepad"; end
```

- **화면이 있으면 `lmp-notepad`**: `lmp --install`이 만든, `lmp`를 가리키는 링크입니다. Claude Code는 에디터 이름을 보고
  GUI 에디터(`code`, `gedit`, `notepad` 등)인지 정합니다. `lmp` 이름 그대로면 터미널 에디터로 보고 창을 닫을 때까지
  대화 화면을 비웁니다. `lmp-notepad`로 띄우면 VS Code처럼 대화가 그대로 보이고 입력창 자리에
  `Save and close the editor to continue…`가 뜹니다. Codex와 git은 이름과 상관없이 똑같이 동작합니다.
- **화면이 없으면(SSH) `lmp`**: lmp가 `vi` 같은 대체 에디터로 넘기는데(아래 "화면이 없을 때"), Claude Code가 GUI 에디터로
  보면 터미널을 넘겨주지 않아 대체 에디터가 제대로 동작하지 않습니다. 화면 판단은 lmp와 같습니다
  (`WAYLAND_DISPLAY`·`DISPLAY` 중 하나라도 비어 있지 않음).
- `VISUAL`은 git 커밋 메시지 등 다른 프로그램도 씁니다. Claude Code·Codex에서만 쓰려면 `VISUAL` 대신 별칭을 넣으세요:

  ```sh
  if [ -n "$WAYLAND_DISPLAY$DISPLAY" ]; then alias claude='VISUAL="$HOME/.local/bin/lmp-notepad" claude'; else alias claude='VISUAL="$HOME/.local/bin/lmp" claude'; fi
  alias codex='VISUAL="$HOME/.local/bin/lmp" codex'
  ```

  fish:

  ```fish
  function claude; if test -n "$WAYLAND_DISPLAY$DISPLAY"; VISUAL=$HOME/.local/bin/lmp-notepad command claude $argv; else; VISUAL=$HOME/.local/bin/lmp command claude $argv; end; end
  function codex; VISUAL=$HOME/.local/bin/lmp command codex $argv; end
  ```

- 예전 버전에서 설치했으면 `lmp --install`을 한 번 더 실행하면 링크를 만들고 셸 설정의 줄을 바꿉니다
  (`lmp update`는 링크만 만들고 셸 설정은 안내만 합니다). 셸 설정을 직접 관리하면 위 줄로 바꾸세요.
  v0.1.1까지의 `lmp --install`은 링크를 만들지 않으므로, 그 버전에서 위 줄을 쓰려면 링크를 직접 만드세요:
  `ln -s lmp ~/.local/bin/lmp-notepad`
- 이 이름 판별은 Claude Code가 정한 것이라 바뀔 수 있습니다. 바뀌어도 `lmp-notepad`는 `lmp`와 똑같이 편집하고 저장합니다
  (그때는 다시 편집하는 동안 대화 화면이 가려질 수 있습니다).

### GNOME에서 창을 모니터 가운데에 (`center-new-windows`)

GNOME Wayland에서는 창 위치를 GNOME(Mutter)이 정합니다. 마우스가 있는 모니터 가운데에 뜨게 하려면 한 번 켜 둡니다.
모든 앱의 새 창에 적용되는 전역 설정입니다.

```sh
gsettings set org.gnome.mutter center-new-windows true     # 끄기: ... false
```

X11에서는 lmp가 직접 가운데에 놓으므로 필요 없습니다.

### 그 밖의 설정

`lmp --settings`(또는 앱 목록의 아이콘)로 설정 창을 엽니다. 테마, 글꼴, 창 크기, 단축키, 기록 보관 개수,
이미지 저장 위치·보관 기간, 파일 삽입 방식·크기 한도 등을 바꿀 수 있고, 값은 `~/.config/lmp/config.toml`에 바로 저장됩니다.

**이미지 저장 위치**: 붙여 넣거나 끌어다 놓은 이미지는 기본으로 `~/.cache/lmp/images/`에 저장합니다.
에이전트가 작업 폴더 밖 파일을 읽지 못하게 막아 두었다면(샌드박스, 읽기 거부 규칙, 컨테이너 안 실행 등)
설정 창 보관 › 이미지 › 저장 위치를 "프로젝트 폴더"로 바꾸세요 (`[images] location = "project"`).
그러면 lmp의 작업 폴더(보통 Claude Code·Codex를 실행한 프로젝트 폴더) 아래 `.lmp/images/`에 저장합니다.
`.lmp/`를 처음 만들 때 그 안에 `.gitignore`(`*`)를 같이 만들어 git이 무시합니다. 작업 폴더가 홈 폴더이거나 쓸 수 없으면
캐시 폴더에 저장하고 알림에 적습니다. `.lmp`나 `.lmp/images`가 심볼릭 링크이거나 남의 폴더일 때, 작업 폴더 이름이 UTF-8이 아닐 때도
캐시에 저장합니다 (링크는 다른 프로젝트 폴더를 가리킬 수 있어서 따라가지 않습니다. 다른 곳에 두려면 링크 대신 그 폴더에서 CLI를 실행하세요). 보관 기간이 지난 이미지는 그 프로젝트에서 lmp를 다시 띄울 때 지웁니다.
설정 창 [모두 지우기]와 `lmp --uninstall --purge`는 프로젝트 폴더의 `.lmp`를 지우지 않으니 필요하면 직접 지우세요.
저장 위치를 캐시 폴더로 되돌리면 프로젝트 폴더의 `.lmp/images`는 더 정리하지 않습니다.

### 화면이 없을 때

`WAYLAND_DISPLAY`와 `DISPLAY`가 둘 다 없으면(예: SSH 접속) lmp는 창을 띄우지 않고 `LMP_FALLBACK_EDITOR`
(없으면 `vi`)로 바로 바뀌어 실행됩니다. 그래서 `VISUAL`을 전역으로 걸어 둬도 SSH에서 `git commit`이 깨지지 않습니다.
값에 인자를 넣어도 됩니다.

```sh
export LMP_FALLBACK_EDITOR="nano -w"
```

## 사용법

```sh
lmp 파일.md                  # 편집 (보통은 Claude Code·Codex가 Ctrl+G로 실행)
lmp                          # 빈 창. 저장하고 닫으면 내용을 표준 출력으로
lmp --theme dark 파일.md     # 테마 강제 (light|dark|system)
lmp --settings               # 설정 창
lmp update                   # 새 버전으로 바꾸기 (아래 "업데이트")
lmp --help                   # 도움말
```

| 키 | 동작 |
|---|---|
| `Ctrl+Enter` | 저장하고 닫기 (창 닫기·✕ 버튼도 같음) |
| `Shift+Esc` | 바꾼 내용을 버리고 닫기 (버린 내용은 기록에 남음. 기록을 쓸 수 없을 때는 복구 초안으로 남아 다음 실행 때 기록에 복구) |
| `Esc` | 아무 동작 없음 (실수로 닫히지 않게) |
| `Ctrl+R` | 기록 열기: 예전에 쓴 프롬프트를 검색해 다시 넣기 |
| `Ctrl+F` | 찾기 (상단 바 돋보기 버튼도 같음). `Enter` 다음 · `Shift+Enter` 이전 |
| `Ctrl+H` | 찾아 바꾸기 (`Tab`으로 바꿀 내용 칸, `Enter` 바꾸고 다음, [모두 바꾸기]) |
| `Ctrl+V` | 클립보드의 이미지를 PNG로 저장하고 그 경로를 마크다운 링크로 넣기. 파일 관리자에서 복사한 파일이면 이미지는 링크, 텍스트 파일은 내용 |
| `Ctrl+O` | 파일 삽입: 고른 텍스트 파일의 경로 한 줄과 내용 코드 블록을 커서 자리에 |
| `Ctrl+Shift+O`, `Ctrl+Shift+V` | 파일을 반대 방식으로 넣기 (기본이면 `@/경로` 참조만) |
| `Tab` | 들여쓰기 (표 안에서는 다음 칸, 마지막 칸이면 새 행. `Shift+Tab`은 이전 칸) |
| `Enter` (표 안) | 커서 행 아래에 빈 행. 마지막 행이 비어 있으면 표를 끝내고 아래 줄로 |
| `←` `→` `↑` `↓` (표 안) | 칸 안에서 움직이고 칸 끝에서 옆 칸·위아래 행으로, 표 가장자리에서는 표 밖으로 |
| `@` + 글자 | 작업 폴더의 파일 경로 고르기: `↑`/`↓` 고르기, `Enter`·`Tab` 넣기, `Esc` 목록만 닫기 |

코드 블록은 펜스 언어(` ```rust `, ` ```py `, ` ```sh ` 등: Rust, Python, JavaScript·TypeScript, JSON, TOML, YAML, 셸, Go,
C·C++, Java, SQL, HTML·CSS, diff)에 따라 키워드·문자열·주석·숫자·타입·함수 이름을 색으로 구분합니다
(설정 창 일반 › 모양, 또는 `[appearance] syntax_highlight = false`로 끔).
내용이 30줄보다 긴 코드 블록은 커서가 밖에 있을 때 앞 5줄과 "⋯ N줄 더 보기" 막대로 접혀 보입니다. 커서가 블록에 들어가거나
막대를 누르면 펼쳐지고, 나가면 다시 접힙니다. 파일에 저장되는 내용은 그대로입니다
(설정 창 일반 › 모양 › 긴 코드 블록 접기, 또는 `[appearance] fold_code_lines = 30`. 0이면 끔).

**파일 삽입**: 상단 바 [파일 삽입] 버튼, `Ctrl+O`, 창에 끌어다 놓기, 복사한 파일 붙여넣기 모두 됩니다.
텍스트 파일은 `` `/절대/경로/main.rs` `` 한 줄 다음에 ` ```rust ` 코드 블록으로 들어가고(언어는 확장자로),
이미지 파일은 이미지 삽입과 같습니다. 설정 `[files] insert = "path"`로 바꾸면 내용 대신 Claude Code·Codex가 읽는
`@/절대/경로` 참조만 넣습니다. `Shift`를 누르고 넣으면(버튼·놓기·단축키) 반대 방식입니다. UTF-8 텍스트만,
기본 256KB 또는 5,000줄까지 넣고(`max_bytes`, `max_lines`), 넘으면 상태 표시줄의 [경로만 넣기]로 경로를 넣을 수 있습니다.
`Ctrl+Z` 한 번에 넣은 것 전체가 되돌아가고, 원본 파일은 읽기만 합니다.

**`@` 경로 자동 완성**: Claude Code·Codex 입력창처럼 `@`를 치고 글자를 이어 치면 커서 아래에 작업 폴더(lmp를 띄운
폴더, 보통 프로젝트 루트)의 파일·폴더 목록이 뜹니다. 파일 이름이 그 글자로 시작하는 것이 먼저이고, 대소문자는 가리지 않으며,
`src/ma`처럼 `/`를 넣으면 경로 전체로 찾습니다. 파일을 고르면 `@src/main.rs `(뒤에 공백)가 들어가고, 폴더를 고르면 `@src/`까지
넣고 그 안에서 이어 고릅니다. 낱말 가운데서 고르면 커서 뒤 글자는 고른 경로의 끝과 겹치는 부분(`@mai|n.rs`의 `n.rs`)만 바꾸고,
붙어 있는 조사·문장 부호·다른 글(`@ma|를`, `(@ma|.)`)은 그대로 둡니다. `Ctrl+Z` 한 번에 넣기만 되돌아갑니다. git 저장소면 `git ls-files`의 목록(무시한 파일 제외), 아니면 폴더를
직접 훑습니다(숨은 폴더·`node_modules`·`target` 제외, 숨은 파일은 넣음, 2만 개까지). 목록은 그 `@` 낱말을 칠 때만 뜨고, 이미 있던 `@경로`로 커서를 옮기기만 해서는 뜨지 않습니다. 이메일(`a@b`), 코드 블록·인라인 코드 안, git 커밋 메시지에서는
뜨지 않고, 작업 폴더가 `/`나 홈 폴더 그 자체일 때도 뜨지 않습니다. 설정 창 편집 › `@ 파일 경로 자동 완성` 또는
`[editing] path_complete = false`로 끕니다. 알려진 한계: 경로에 공백이 있으면 그대로 넣으므로 에이전트가 공백에서 경로를 끊을 수
있습니다. 목록은 창을 연 뒤 처음 `@`를 칠 때 한 번 모으므로, 그 뒤 새로 만든 파일은 다음 창부터 보입니다.

**표**: 표는 커서가 들어가도 격자 그대로 두고 칸 안에서 고칩니다. 고치는 칸만 기호까지 원문 글자(`**굵게**`)로 보이고,
화살표는 칸 끝에서 옆 칸·위아래 행으로, 표 가장자리에서는 표 밖으로 갑니다. 칸 처음의 `Backspace`·칸 끝의 `Delete`는 칸을
합치지 않고, 친 `|`는 `\|`로 들어갑니다. 두 번 누르면 낱말, 세 번 누르면 칸 전체를 고릅니다. 파일에는 친 글자만 바뀝니다.
새 표는 상단 바의 표 버튼을 누르고 칸 격자에서 크기를 골라(맨 윗줄이 머리글, 키보드로는 화살표와 `Enter`) 넣습니다.
커서 자리에 빈 표가 들어가고 커서는 첫 머리글 칸에 갑니다. 글이 있는 줄이면 그 줄 다음에 빈 줄을 두고 넣으므로 문장이 나뉘지 않습니다.
표 안에서는 `Tab`으로 칸을 옮기며 채우고, 마지막 칸에서 `Tab`이나 `Enter`로 행을 더합니다. 다 쓰면 빈 마지막 행에서 `Enter`를
한 번 더 누르면 표가 끝납니다. 커서가 표 안에 있으면 표 오른쪽에 작은 막대가 떠서 위·아래에 행 넣기, 왼쪽·오른쪽에 열 넣기,
행·열 지우기를 버튼 하나로 합니다 (누른 뒤 바로 이어 칠 수 있음). 모두 `Ctrl+Z`로 되돌아가고, 바뀐 칸 말고 다른 칸의 글자와
간격은 그대로입니다. 표 밖까지 걸쳐 고르면 표 전체가 원문으로 보입니다. 리스트 항목 안 표는 원문으로 고치고 표 키·막대는 없습니다.

**찾기·바꾸기**: 편집 영역 오른쪽 위에 상자가 뜹니다. 렌더링된 모양이 아니라 파일에 저장되는 마크다운 원문에서 찾고
(`**굵게**`의 `**`도 찾을 수 있음), 기본은 대소문자를 가리지 않습니다(`Aa`로 가림). 한 줄을 선택한 채 열면 그 글로 찾습니다.
결과는 노란 배경(표 격자 안에서도), 현재 결과는 선택 상태로 보입니다. [모두 바꾸기]는 `Ctrl+Z` 한 번에 되돌아가고,
같은 단축키를 한 번 더 누르면 닫힙니다 (`Esc`로는 닫히지 않음).

**글자 수**: 아래 상태 표시줄 왼쪽에 `마크다운 · 12줄 · 340자`처럼 줄 수와 글자 수가 보입니다. 글자 수는 공백을 세고
줄바꿈은 세지 않습니다(한글 한 글자 = 1자). 글을 선택하면 `(선택 25자)`가 붙습니다. 창이 좁으면 `마크다운 · `부터 줄여 보입니다.

저장·버리고 닫기·기록·파일 삽입 단축키는 설정 창에서 바꿀 수 있습니다. 편집 중에는 터미널에 아무것도 출력하지 않습니다
(에이전트 화면이 깨지지 않게). 디버그 로그가 필요하면 `LMP_LOG=/tmp/lmp.log`를 지정하세요.

## 업데이트

```sh
lmp update                   # 새 버전이 있으면 받아서 바꾼다 (묻고 바꿈, --yes면 묻지 않음)
lmp update --check           # 확인만
lmp update --rollback        # 바로 전 버전으로 되돌린다
lmp update --skip-attestation  # 빌드 출처 증명이 실패해도 바꾼다 (sha256은 늘 확인)
```

- 설치한 방식에 맞게 바꿉니다. 미리 빌드한 실행 파일로 설치했으면 GitHub Releases의 최신 공개 릴리스에서
  `lmp-x86_64-linux`를 받고, 소스로 설치했으면 `cargo install --git … --tag <최신 태그> --locked --force --quiet --root <폴더>`를
  실행합니다 (cargo의 진행 출력은 숨기고 오류만 보입니다). `<폴더>`는 lmp를 설치해 둔 cargo 폴더(`.crates.toml`로 찾음)이고,
  못 찾으면 `$CARGO_INSTALL_ROOT`·`$CARGO_HOME`·`~/.cargo` 순서입니다.
  `lmp --install`이 `~/.local/share/lmp/install.toml`에 설치 방식을 남겨 둡니다 (없으면 실행 파일 위치로 짐작합니다).
- 출력은 지금 버전, 진행 단계, 결과뿐입니다:

  ```
  Let Me Prompt 업데이트 (지금 0.3.2)
    최신 버전 확인 중… 0.3.3
    업데이트할까요? (0.3.2 → 0.3.3) [y/N] y
    받는 중…
    설치 중…
  업데이트 성공: 0.3.2 → 0.3.3
  되돌리려면: lmp update --rollback
  ```

  실패하면 `업데이트 실패:` 다음에 무엇이 왜 안 됐는지(물어본 주소와 응답, 받은 파일 주소), 할 일, 설치 방식과 그 근거를 쓰고
  지금 버전을 그대로 두었는지 알려 줍니다.
- `curl`(없으면 `wget`)이 필요합니다. 받는 곳은 `api.github.com`·`github.com`·GitHub 파일 서버뿐이고 HTTPS만 씁니다.
  GitHub API는 인증 없는 요청을 IP마다 시간당 60번까지 받아서, 프록시·회사망처럼 여럿이 한 IP를 쓰면 403으로 거절할 수 있습니다.
  그러면 API 대신 `https://github.com/kost0806/let-me-prompt/releases/latest`가 넘겨 주는 태그로 최신 버전을 확인합니다
  (토큰은 필요 없고 보내지도 않습니다). 그렇게 확인되면 따로 알리지 않고, 둘 다 안 되면 주소마다 응답과 짐작되는 까닭을 알려 줍니다.
  실행 파일 주소는 `https://github.com/kost0806/let-me-prompt/releases/download/<태그>/…`여야 하고, 릴리스가 알린 크기보다
  많이 오면 받는 도중에 끊습니다.
- 받은 파일은 같은 릴리스의 sha256(전송 중 손상 확인)과 맞춰 보고, `--version`으로 한 번 실행해 본 뒤에만 바꿉니다.
  `gh`(GitHub CLI) 2.49 이상이 있으면 빌드 출처 증명도 확인합니다: 이 저장소의 `release.yml`이 그 태그에서
  빌드했는지 (`gh attestation verify --repo … --cert-identity https://github.com/kost0806/let-me-prompt/.github/workflows/release.yml@refs/tags/<태그>`).
  확인에 실패하면 바꾸지 않습니다 (로그인이 만료됐으면 `gh auth login`). 그래도 바꾸려면 `lmp update --skip-attestation`.
  gh가 없거나 2.49보다 오래됐거나 로그인한 적이 없으면 따로 알리지 않고 건너뜁니다.
- 이전 실행 파일은 `~/.local/share/lmp/lmp.prev`에 남깁니다 (cargo로 바꿀 때도). 이미 떠 있는 창은 닫을 때까지 이전 버전으로 동작합니다.
- `~/.local/bin/lmp`가 다른 곳을 가리키는 링크면(stow·home-manager 등) 묻기 전에 안내만 하고 끝납니다 (`lmp --install`은 링크를 만들지 않음).
  그 도구로 업데이트하세요 (`--check`도 그렇게 알려 줍니다). cargo 설치를 가리키는 링크는 cargo로 바꾸고 `--rollback`도 되며, 링크는 그대로 둡니다.
  설정·기록·이미지는 그대로 씁니다. 셸 설정과 GNOME 설정은 건드리지 않습니다.
- 현재 폴더에 `update`라는 파일이 있으면 `lmp update`는 그 파일을 편집합니다. 이때는 `lmp --update`를 쓰세요.
- 저장소 이름이 `popup-editor`에서 `let-me-prompt`로 바뀌었습니다. 미리 빌드한 실행 파일로 설치한 v0.1.2 이하는
  옛 이름만 믿어서 `lmp update`가 "주소가 이 저장소·태그의 것이 아닙니다"로 멈춥니다. 한 번만 위
  "미리 빌드한 실행 파일"대로 새 버전을 받아 `--install`하면 그 뒤로는 `lmp update`가 됩니다 (설정·기록은 그대로).
- 화면이 없는 곳(SSH)에서도 됩니다.

### 새 버전 알림 끄기

편집 창은 다 뜬 뒤 3시간에 한 번 GitHub에 최신 버전을 물어보고, 새 버전이 있으면 아래 상태 표시줄에
"새 버전 x.y.z가 있어요 · `lmp update`"를 보여 줍니다 (같은 버전은 하루 한 번까지). `~/.local/bin/lmp`가 stow·home-manager
같은 도구가 만든 링크라 `lmp update`가 바꾸지 않는 설치면 "설치한 도구(stow 등)로 업데이트하세요"라고 알리고 [명령 복사]는 없습니다. 보내는 것은 HTTP 요청
(`User-Agent: lmp/버전`)뿐이고, 실패해도 화면에는 아무것도 나오지 않습니다. 끄려면:

- 설정 창 → 일반 → 업데이트 → "업데이트 확인" 끄기, 또는 `~/.config/lmp/config.toml`에

  ```toml
  [update]
  check = false
  ```

- 한때만 끄려면 환경 변수 `LMP_UPDATE_CHECK=0`.

## 삭제

```sh
lmp --uninstall              # 실행 파일, lmp-notepad 링크, 앱 목록 항목, 아이콘, 셸 설정에 넣은 줄, 설치 기록·업데이트 전 실행 파일
lmp --uninstall --purge      # 위 + 기록·이미지·설정·상태 폴더 (목록을 보여 주고 확인)
```

`--purge`가 지우는 폴더: `~/.local/share/lmp`(기록), `~/.cache/lmp`(이미지), `~/.config/lmp`(설정),
`~/.local/state/lmp`(창 크기 등). 각각 `XDG_*_HOME`을 따릅니다.
이미지 저장 위치를 프로젝트 폴더로 썼다면 각 프로젝트의 `.lmp/` 폴더는 지우지 않습니다.
`center-new-windows`는 되돌리지 않습니다 (다른 앱에도 걸린 설정이라서). 되돌리는 명령만 알려 줍니다.
`cargo install`로 설치했다면 `cargo uninstall lmp`도 실행하세요.

## 개발

- [`docs/DEV.md`](docs/DEV.md): 빌드, 테스트, 모듈 구조, 설계 결정
- [`docs/REQUIREMENTS.md`](docs/REQUIREMENTS.md): 요구사항
- [`docs/CHECKLIST.md`](docs/CHECKLIST.md): 실기기 확인 목록 (GNOME Wayland + ibus, macOS, Windows)
