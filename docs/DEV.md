# Let Me Prompt 개발 문서

요구사항은 [`REQUIREMENTS.md`](REQUIREMENTS.md)(v0.6)가 기준이다. 이 문서는 구현 방법과 설계 결정을 적는다.
다음 단계 개발자는 이 문서와 요구사항만 보고 이어서 작업할 수 있어야 한다.

## 현재 상태 (1단계 1a)

M1 MVP 중 **라이브 프리뷰 렌더링을 뺀 부분**이 들어 있다.

- 연동 계약 INT-1~10 (INT-11은 파일 이름 판별 함수만 있음)
- 창: 600×320, 직접 그린 상단 바(34px)와 안내 줄(28px), 라이트/다크, 시스템 테마 따라가기
- 종료: `Ctrl+Enter`·창 닫기·✕ = 저장 후 종료, `Shift+Esc` = 버리고 종료, `Esc` = 아무 동작 없음, 신호 저장 종료, 저장 실패 시 오류 안내 + [다시 시도]
- 기본 편집: GtkTextView 기본 기능 + 리스트 이어쓰기(EDIT-7) + Tab 들여쓰기(EDIT-6)
- 기록 남기기(HIST-1)와 기록 저장소(목록·읽기·고정·정리 API까지)

아직 없는 것: 라이브 프리뷰(MD-*, MD-R*, TBL-*), 설정 파일·설정 창, 기록 패널, 이미지, X11 배치(WIN-1 X11 쪽),
한글 글꼴 없음 경고(CFG-4 경고 상태), WIN-9/10/11. 상단 바의 이미지·기록·설정 버튼은 모양과 툴팁만 있고 누르면 아무 일도 없다.
`lmp --settings`는 지금 아무것도 띄우지 않고 바로 0으로 끝난다.

## 빌드

필요한 것 (Ubuntu 24.04 기준):

```sh
sudo apt-get install -y libgtk-4-dev          # GTK 4.14
# 통합 테스트용
sudo apt-get install -y xvfb xdotool imagemagick fonts-noto-cjk x11-utils
```

- Rust edition 2024 (rustc 1.85 이상; 개발은 1.97에서 했다).
- `gtk4` 크레이트 0.11, 기능 플래그 `v4_14`. 이보다 새 플래그는 켜지 않는다 (Ubuntu 24.04의 GTK가 4.14).
- libadwaita는 쓰지 않는다.

```sh
cargo build --release        # target/release/lmp (약 1MB, strip)
```

## 실행

```sh
export VISUAL=/절대/경로/lmp          # Claude Code·Codex는 VISUAL → EDITOR 순서로 본다
lmp 파일.md                           # 편집
lmp                                   # 파이프 모드: 저장 종료 시 내용을 stdout으로 (INT-10)
lmp --theme dark|light|system 파일.md # 테마 강제 (CFG-3)
```

- 디버그 로그: `LMP_LOG=/tmp/lmp.log lmp 파일.md`. 로그는 그 파일에만 쓴다. 첫 프레임까지 걸린 시간도 여기 찍힌다.
- 알 수 없는 옵션은 무시한다. 값을 받는 옵션은 `--theme`뿐이다 (모르는 `--foo bar`의 `bar`는 파일로 본다. `--foo=bar`는 무시).
  `--` 뒤는 모두 위치 인자다. `+12` 같은 vi식 줄 번호는 무시한다.

설치(선택):

```sh
install -m755 target/release/lmp ~/.local/bin/lmp
install -m644 data/lmp.desktop ~/.local/share/applications/lmp.desktop
install -m644 data/lmp.svg ~/.local/share/icons/hicolor/scalable/apps/lmp.svg
gsettings set org.gnome.mutter center-new-windows true   # WIN-1 (§6.2)
```

## 테스트

```sh
cargo test                          # 순수 로직 단위 테스트 (51개)
cargo clippy --all-targets          # 경고 0
cargo fmt --check

cargo build --release
tests/integration.sh                # 실제 실행 파일 + Xvfb + xdotool (27개)
tests/integration.sh crlf discard   # 일부만

cargo build --release --example fake_portal
tests/theme_portal.sh               # 시스템 테마 따라가기 (dbus-run-session + 가짜 포털)
```

- `tests/integration.sh`는 스스로 Xvfb를 띄우고 `GDK_BACKEND=x11`로 실행한다. 창 관리자가 없으므로 `xdotool windowfocus`로 포커스를 준다.
  기본 렌더러는 `GSK_RENDERER=cairo`(빠름)이고, 환경 변수로 바꿀 수 있다 (`GSK_RENDERER=ngl tests/integration.sh`).
- 저장 실패 테스트는 root로 돌리면 `setpriv`로 `nobody` 권한으로 실행해 쓰기 권한 없음을 만든다 (root는 0444 파일도 쓸 수 있으므로).
- 각 테스트는 `/tmp/lmp-it.*` 아래 별도 `HOME`·`XDG_DATA_HOME`을 쓰고 끝나면 지운다.
- IME(ibus-hangul)는 이 테스트로 검증되지 않는다. 조합 상태는 GTK 기본 입력기의 유니코드 입력(`Ctrl+Shift+U`)으로만 흉내 낸다 (아래 "조합 중 닫기").

## 모듈 구조

```
src/
  main.rs        진입점: lmp::run()의 값으로 process::exit
  lib.rs         run(): 표준 입출력 차단 → 인자 해석 → ui::run. 종료 코드 상수
  -- 순수 로직 (GTK 없음, 단위 테스트) --
  args.rs        명령줄 해석 (INT-1, INT-9)
  document.rs    파일 읽기·디코딩·인코딩·제자리 저장 (INT-4~7)
  session.rs     닫기 규칙과 종료 코드 결정, 저장 → 기록 순서 (INT-3, EXIT-*, HIST-1)
  history.rs     기록 저장소 (HIST-1/2/6/7)
  paths.rs       XDG 경로 (기록·설정·이미지)
  markdown.rs    pulldown-cmark 분석: 이미지 경로, 펜스 코드 판별, 줄 수, 파일 모드(INT-11)
  editing.rs     리스트 이어쓰기·내어쓰기 규칙 (EDIT-6/7)
  theme.rs       색 토큰(§4.7)과 GTK CSS 생성
  stdio.rs       fd 1·2를 /dev/null(또는 로그)로 (INT-8)
  logging.rs     LMP_LOG 로그
  timeutil.rs    UTC 시각 형식 (외부 크레이트 없이)
  -- GTK 계층 (얇게) --
  ui/mod.rs        Application·창·키 처리·신호·닫기 흐름
  ui/hintbar.rs    안내 줄 (기본/오류 상태)
  ui/behavior.rs   TextView 보조 동작 (리스트 이어쓰기, Tab), 조합 문자열 추적
  ui/appearance.rs CSS 적용, 포털 color-scheme 조회·구독
  ui/icons.rs      시안 SVG를 cairo로 옮긴 아이콘
examples/fake_portal.rs  테스트용 가짜 xdg-desktop-portal (제품 코드 아님)
tests/integration.sh     통합 테스트
tests/theme_portal.sh    테마 따라가기 테스트
data/lmp.desktop, data/lmp.svg   WIN-8
```

원칙: **결정은 순수 모듈, GTK 계층은 이벤트를 세션 호출로 바꾸기만 한다.**
예를 들어 "저장에 실패하면 창을 닫을지, 어떤 코드로 끝낼지, 무엇을 기록할지"는 모두 `session::Session::close`가 정하고
`ui`는 그 결과(`CloseOutcome::Exit(code)` / `Stay { message }`)대로 창을 닫거나 안내 줄을 바꾼다.

## 핵심 설계 결정

### 1. 텍스트 버퍼 = 원문 (INT-5, INT-6)

`GtkTextBuffer`에 들어 있는 문자열이 곧 파일 내용이다. 화면 표시를 위해 버퍼 문자열을 바꾸지 않는다.

- 읽을 때: 파일 바이트에서 **UTF-8 BOM만 떼어** 그대로 `set_text` 한다. 줄바꿈도 바꾸지 않는다.
  `GtkTextBuffer`는 `\n`, `\r\n`, `\r`을 줄 구분으로 인식하면서 문자열은 그대로 보존한다.
  `\r\n`은 커서 이동·백스페이스에서 한 덩어리로 다뤄진다 (통합 테스트 `crlf_backspace`).
- 저장할 때 (`document::encode`): BOM이 있었으면 다시 붙인다. 원본이 **CRLF만** 쓰던 파일이면, 단독 `\n`(사용자가 새로 친 줄)만 `\r\n`으로 바꾼다.
  원본의 `\r\n`은 이미 `\r\n`이므로 그대로다. LF 파일·줄바꿈 없는 파일·**LF와 CRLF가 섞인 파일**은 아무것도 바꾸지 않는다
  (섞인 파일에서 새 줄은 `\n`).
- 끝 줄바꿈 유무는 버퍼에 그대로 있으므로 저절로 유지된다.
- 내용이 처음 읽은 바이트와 같고 파일이 아직 있으면 **쓰지 않는다** (수정 시각도 안 바뀜). 파일이 그새 지워졌으면 다시 만든다 (INT-4).
- 읽지 못하는 경우 (INT-3 ①): UTF-8이 아님, NUL 바이트 포함(GtkTextBuffer에 넣을 수 없음), 폴더, 권한 없음.
  이때는 편집을 막고(읽기 전용, 커서 숨김) 안내 줄 오류 상태를 보여주며, 어떻게 닫아도 파일을 건드리지 않고 종료 코드 1.
- 버퍼 문자열은 항상 `buffer.text(start, end, include_hidden_chars = true)`로 읽는다.
  **라이브 프리뷰(1b)에서 `invisible` 태그로 기호를 숨겨도 저장되는 문자열은 변하지 않는다. 이 `true`를 바꾸면 안 된다.**

다음 단계 규칙: 라이브 프리뷰는 `GtkTextTag`(스타일·`invisible`)만 붙였다 뗐다 한다. 렌더링을 위해 텍스트를 넣거나 지우지 않는다.
표 격자·체크박스·썸네일처럼 텍스트가 아닌 것을 보여줘야 하면 child anchor/위젯 오버레이를 쓰되, anchor 문자(U+FFFC)가 저장 문자열에 섞이지 않게
`Session::close`에 넘기기 전에 걸러야 한다 (지금은 anchor를 쓰지 않으므로 처리 코드가 없다).

### 2. 저장 방식 (INT-4)

`document::write_in_place`: `open(O_WRONLY|O_CREAT)`(자르지 않음) → 앞에서부터 `write_all` → `set_len` → `fsync`.
새 파일을 만들어 `rename`하지 않으므로 inode·권한·소유자·하드 링크·심볼릭 링크가 유지된다.
권한 오류는 `open`에서 나므로 원본을 건드리기 전에 실패한다. 쓰다가 디스크가 차면 원본이 일부 덮인 채 남을 수 있는데,
그때도 내용은 기록(EXIT-10)에 남는다.

### 3. 종료 코드 (INT-3)

| 코드 | 경우 |
|---|---|
| 0 | 저장 종료, 버리고 종료, 신호 받고 저장 성공 |
| 1 | 시작할 때 파일을 읽지 못한 상태에서 닫음 (신호 포함) — 파일 그대로, 기록 없음 |
| 2 | 신호로 종료하는데 저장 실패 — 내용은 기록에 남김 |

사용자가 닫다가 저장에 실패하면 종료하지 않는다 (EXIT-10): 내용을 바로 기록에 남기고, 안내 줄을 빨간 오류 상태
("저장하지 못했어요 (쓰기 권한 없음). 내용은 기록에 남겨 두었어요." + [다시 시도])로 바꾼다. [다시 시도]와 `Ctrl+Enter`·✕는 같은 경로다.
`Shift+Esc`로 버리고 끝낼 수 있다.

### 4. 프로세스 모델 (INT-2, INT-8, WIN-8)

- **`gtk::Application`은 `NON_UNIQUE`이고 application id를 주지 않는다.** 오케스트레이터가 정한 id는 `io.github.kost0806.lmp`였지만,
  GTK는 application id가 있으면 그 값을 Wayland `xdg_toplevel` `app_id`로 쓰므로 WIN-8(고정 `app_id` `lmp`, `lmp.desktop`과 연결)을 지킬 수 없다.
  id가 없으면 GTK는 `g_get_prgname()`을 쓰고, `run()`이 처음에 `glib::set_prgname("lmp")`를 한다. X11 `WM_CLASS`는 `"lmp", "lmp"`로 확인했다.
  id가 없으니 D-Bus 이름도 잡지 않아 두 번째 실행이 첫 실행에 넘기고 끝나는 일이 없다 (통합 테스트 `two_instances`).
- GTK에는 인자를 넘기지 않는다 (`run_with_args(&["lmp"])`). 인자는 `args.rs`가 직접 해석한다.
- fork·데몬화 없음. 창이 닫히고 메인 루프가 끝나야 프로세스가 끝난다. 종료 코드는 `Rc<Cell<i32>>`에 담았다가 `process::exit`.
- **표준 출력·에러 차단**: `main` 첫 줄에서 fd 1을 복제해 두고(파이프 모드용), fd 1·2를 `/dev/null`(또는 `LMP_LOG` 파일)로 `dup2`한다.
  GTK·GLib·Mesa가 직접 쓰는 경고(`Gtk-WARNING`, `libEGL warning` 등)까지 막는다. 통합 테스트가 매번 stdout/stderr가 비었는지 본다.
- 참고: 세션 버스가 없는 X11에서 GtkApplication이 `dbus-launch`로 버스를 띄우려다 실패하는 경고를 남긴다 (로그에만 보임). GNOME에서는 해당 없음.

### 5. 닫기 흐름과 조합 중 글자 (EXIT-1~10)

- 키: 창에 **캡처 단계** `EventControllerKey`를 붙여 입력기보다 먼저 `Ctrl+Enter`(Return/KP_Enter/ISO_Enter)와 `Shift+Esc`를 받는다.
  `Esc` 단독은 받지 않고 그대로 흘려보낸다 (입력기가 쓸 수 있게, EXIT-3).
- 창 닫기(Alt+F4·창 관리자)와 ✕는 `close-request` → 저장 후 종료. 종료가 정해진 뒤에만 실제로 닫힌다.
- 신호: `glib_unix::unix_signal_add_local`로 SIGTERM/SIGINT/SIGHUP을 메인 루프에서 받아 저장 후 종료한다.
- **조합 중 닫기 (EXIT-9)**: `TextView::preedit-changed`로 지금 조합 문자열을 추적한다. 조합 중에 저장 종료하면
  `reset_im_context()`로 입력기에 확정을 요청하고, 최대 150ms 동안 버퍼에 확정이 들어오기를 기다린다. 입력기가 확정하지 않고 조합을 지우면
  (GTK 기본 입력기가 그렇다) 추적해 둔 조합 문자열을 커서 자리에 직접 넣는다. 신호 종료는 기다리지 않고 바로 같은 처리를 한다.
  `Shift+Esc`는 조합 중에도 바로 버리고 종료한다.
  ibus-hangul(GNOME Wayland는 text-input-v3)에서 reset이 확정인지 버림인지, 확정이 비동기로 늦게 오는지는 **이 컨테이너에서 확인하지 못했다.**
  확정이 150ms 안에 버퍼에 들어오면 직접 넣지 않는다 ("버퍼가 바뀌었으면 넣지 않음"). 150ms 뒤에 오는 확정은 이미 종료했으므로 반영되지 않는다.
  실제 기계에서 §6.2 시나리오 4로 확인할 것.
- 패닉(NFR-8): 패닉 훅이 버퍼 문자열로 `Session::close(Panic)`을 시도한다(원본 저장 + 기록). 검증하지 못했다.

### 6. 기록 형식 (HIST-1, HIST-2)

- 위치 `$XDG_DATA_HOME/lmp/history/` (기본 `~/.local/share/lmp/history/`). 폴더 0700(느슨하면 고침), 파일 0600.
- 항목 하나 = 파일 하나 `<id>.entry`:
  ```
  {"format":1,"id":"20261216T030405678Z-1a2b","closed_at":"2026-12-16T03:04:05.678Z","closed_at_ms":1797390245678,"file_name":"claude-prompt-1.md","file_path":"/tmp/claude-prompt-1.md","closed_by":"saved","trigger":"user","pinned":false,"images":["/home/u/.cache/lmp/images/a.png"],"bytes":42}
  <원문 바이트 그대로 (BOM·CRLF 포함, 저장했다면 파일에 쓴 바이트와 같음)>
  ```
  첫 줄이 메타데이터 JSON 한 줄, 그 뒤가 본문이다. `closed_by`: `saved` / `discarded` / `save_failed`. `trigger`: `user` / `signal` / `panic`.
  `images`는 pulldown-cmark로 뽑은 이미지 링크 경로 (IMG-7에서 고정 항목의 이미지를 남길 때 쓴다).
- `id`는 UTC 밀리초 시각 + 무작위 16진수 4자리. 파일 이름 사전순 = 시간순.
- 쓰기: `.<id>.tmp`(0600, `O_EXCL`)에 쓰고 `rename`. `saved`가 아닌 항목(버림·실패)은 기록이 유일한 사본이라 `fsync`한다.
- 생략: 빈 내용(BOM 뗀 뒤 공백뿐), 가장 최근 항목과 바이트가 같은 내용.
- 순서: 원본 저장 → 기록 (HIST-1). 저장 실패면 실패 직후 기록.
- 정리 (HIST-7): 기록을 남길 때마다 고정하지 않은 항목 중 최신 200개(`history::DEFAULT_LIMIT`)만 남긴다. 머리줄이 깨진 파일은 지우지 않고 건너뛴다.
  1시간 넘은 임시 파일은 지운다.
- 기록 패널(다음 단계)용 API: `HistoryStore::list()`(고정 먼저, 그다음 최신순, 머리줄만 읽음), `read(id)`, `set_pinned(id, bool)`, `remove(id)`, `prune()`.
- `HOME`을 못 정하면 기록 없이 저장만 한다.

### 7. 창과 테마 (WIN-3/6/7, CFG-3)

- `set_titlebar`에 `GtkWindowHandle`로 감싼 직접 만든 바를 넣는다. 드래그 이동·더블클릭 최대화는 WindowHandle이, 가장자리 크기 조절은 GTK CSD가 처리한다.
- Wayland에서 위치·부모 창을 지정하지 않는다 (§6.2, D7). X11 배치(WIN-1 X11)는 아직 없다.
- 색은 `theme.rs`의 토큰으로 CSS 문자열을 만들어 `CssProvider` 하나에 넣고, 테마가 바뀌면 그 provider를 다시 읽는다.
  다크 시안에 없는 오류 상태 색은 `theme::DARK`에서 정했다.
- 시스템 테마: `org.freedesktop.portal.Settings.ReadOne("org.freedesktop.appearance", "color-scheme")`(없으면 `Read`)을 비동기로 묻고,
  `SettingChanged`를 구독한다. 요청은 GTK 초기화보다 먼저 보내고, **창 표시는 응답이 올 때까지 최대 50ms 미룬다**
  (다크 시스템에서 흰 창이 한 번 번쩍이는 것을 막기 위해). 세션 버스가 없으면 묻지 않는다 (X11에서 `dbus-launch` 자동 실행 방지).
- 글꼴: CSS `font-family: "Noto Sans CJK KR", "Noto Sans KR", "Source Han Sans KR", "NanumGothic", ..., sans-serif`, 14px.
  고정폭은 `monospace`(fontconfig 기본). 한글 글꼴이 없을 때 경고(CFG-4)는 아직 없다.
- 줄 높이 1.55는 `pixels-above/below-lines`(1px)와 `pixels-inside-wrap`(2px)로 근사했다. 라이브 프리뷰에서 태그 `line-height`로 정확히 맞추면 된다.
- 아이콘은 시안 SVG 경로를 cairo로 옮겨 그린다 (`ui/icons.rs`). 선 색은 CSS `color`, 강조 부분은 테마 강조색.

### 8. 편집 보조 (EDIT-6, EDIT-7)

- 리스트 이어쓰기는 키 이벤트가 아니라 버퍼 `insert-text`의 **기본 처리 뒤(after)** 에서 한다. 입력기 처리 순서를 건드리지 않고,
  같은 사용자 동작 안에서 바꾸므로 실행 취소 한 번에 함께 되돌아간다. 펜스 코드 블록 안에서는 하지 않는다.
  `- `, `* `, `+ `, `1. `, `1) `, `- [ ] `를 안다. 번호는 +1, 체크박스는 빈 칸으로 이어간다. 빈 항목에서 Enter면 표지를 지우고 리스트를 끝낸다.
- Tab/Shift+Tab: TextView 캡처 단계에서 받는다 (조합 중이면 입력기에 넘김). 선택 영역이나 리스트 줄이면 줄 단위 들여쓰기/내어쓰기, 그 밖에는 커서 자리에 스페이스 2칸.
  단위는 `editing::DEFAULT_INDENT` (설정 SET-4에서 2칸/4칸/탭을 고르게 할 자리).
- 프로그램이 버퍼를 바꿀 때는 `EditState::suppress`를 켜서 보조 동작이 다시 걸리지 않게 한다. 처음 내용은 `begin_irreversible_action`으로 넣어 실행 취소로 지워지지 않는다.
- 붙여넣기: GTK4 TextView는 텍스트 형식만 받으므로 서식 없는 붙여넣기(EDIT-8)는 기본 동작이다. 이미지 붙여넣기(IMG-1)는 다음 단계.

## 시작 시간 (NFR-2, 참고치)

이 컨테이너(GPU 없음, Xvfb, llvmpipe)에서 release 빌드, 로그의 "첫 프레임" 값(`after-paint` 첫 번째까지, exec 기준은 /proc 10ms 단위):

| 렌더러 | main → 첫 프레임 | exec → 첫 프레임 |
|---|---|---|
| `GSK_RENDERER=cairo` | 약 103~130ms | 약 120~150ms |
| 기본(ngl, llvmpipe 소프트웨어 GL) | 약 205~330ms (첫 실행 930ms) | 약 220~360ms |
| 포털 다크 응답 대기 포함 (cairo) | 약 114~127ms | 약 129~140ms |

GPU가 있는 실제 기계의 값과는 다르다. 기준 장비에서 다시 재고, 기본 GL 렌더러가 느리면 `GSK_RENDERER` 기본값을 정하는 것을 검토할 것.

## 다음 단계가 알아야 할 것

- **라이브 프리뷰(1b)**: `markdown.rs`에 `pulldown_cmark::Parser::new_ext(text, parser_options()).into_offset_iter()`로 원문 범위를 얻어
  태그를 붙이는 분석을 넣는다. 버퍼 문자열은 절대 바꾸지 않는다 (위 1번). 조합 중인지는 `ui::behavior::EditState::composing()`(MD-R5),
  커서 줄 판별은 버퍼 `insert` 마크. 조합 중 글자 스타일(밑줄 + `#dbe7f8`)은 GTK 4.14에 CSS 노드가 없어 아직 손대지 않았다.
  `theme::Palette`에 `syntax`, `raw_line_bg`, `preedit_bg`, `code_bg`, `table_*` 토큰이 이미 있다.
- **기록 패널(HIST-3~6)**: `HistoryStore` API를 쓴다. 패널을 열 때 읽는다 (HIST-8). 기록 버튼은 `ui/mod.rs`의 `build_topbar`에 있다 (지금은 동작 없음).
  넣기(HIST-4)는 `buffer.begin_user_action()`으로 감싸 실행 취소 한 번에 되돌릴 수 있게.
- **설정(CFG-2, SET-*)**: `paths::config_file`. 기록 끄기(HIST-7)를 넣을 때 "꺼도 저장 실패·신호 종료는 기록" 규칙은 `Session::close`에 플래그로 넣으면 된다.
  설정 버튼(SET-2)은 `std::process::Command`로 `lmp --settings`를 별도 프로세스로 띄우되 stdin/stdout/stderr를 `/dev/null`로 둘 것
  (호출한 CLI의 터미널을 물려받지 않게).
- **이미지(IMG-*)**: `paths::image_dir`. 기록 메타데이터 `images`가 이미 채워진다.
- **X11 배치(WIN-1 X11, WIN-2)**: 아직 없다. Xvfb(창 관리자 없음)에서는 (0,0)에 뜬다.
- **CFG-4 경고, WIN-9/10/11, NFR-4 측정**: 아직 없다.
- 커밋 메시지는 한국어, 요구사항 ID를 제목에 적는 관례.
