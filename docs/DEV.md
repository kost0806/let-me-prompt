# Let Me Prompt 개발 문서

요구사항은 [`REQUIREMENTS.md`](REQUIREMENTS.md)(v0.7)가 기준이다. 이 문서는 구현 방법과 설계 결정을 적는다.
다음 단계 개발자는 이 문서와 요구사항만 보고 이어서 작업할 수 있어야 한다.

## 현재 상태 (4a·4b·5단계까지 + 수정 단계 F1·F2)

M1 MVP 중 1a(창·종료·저장·기록)와 1b(라이브 프리뷰, 이미지 제외), 2단계(설정 파일·설정 창·안내 줄 상태·X11 배치),
3단계(표 격자·원문 칸 맞춤, 1b 남은 결함, 설정 창 하나만), 4a단계(기록 패널), 4b단계(이미지), 5단계(설치·배포)가 들어 있다.
4a와 4b는 따로 개발해 합쳤다 (합칠 때 정한 것은 12절 안내 줄 우선순위, 15절 끝 "기록 패널과 합친 부분").

- 연동 계약 INT-1~10 (INT-11은 파일 이름 판별 함수만 있음)
- 창: 600×320, 직접 그린 상단 바(34px)와 안내 줄(28px), 라이트/다크, 시스템 테마 따라가기
- 종료: `Ctrl+Enter`·창 닫기·✕ = 저장 후 종료, `Shift+Esc` = 버리고 종료, `Esc` = 아무 동작 없음, 신호 저장 종료, 저장 실패 시 오류 안내 + [다시 시도]
- 기본 편집: GtkTextView 기본 기능 + 리스트 이어쓰기(EDIT-7) + Tab 들여쓰기(EDIT-6)
- 기록 남기기(HIST-1)와 기록 저장소(목록·읽기·고정·정리 API까지)
- 수정 단계 F1 (저장·프로세스 견고성): 쓰는 도중 실패 대비(D31, 2절), 복구 초안(D30, 6a절), 견고성 세부(D32: 기록 정리·이름 겹침·폴더 fsync,
  지워진 원본 다시 만들기, 닫힌 fd, `--theme` 값, 유니코드 입력 문자열), 파이프 모드 다시 시도·확정 대기 중 신호·설정 창 소켓(리뷰 1), 화면 없는 설치(D29)
- 라이브 프리뷰 (1b): MD-1~7, MD-9, MD-10, MD-R1~R6, git 메시지 주석 줄(INT-11 표시 부분). 아래 "라이브 프리뷰" 절.
- 설정 (2단계): `config.toml`(CFG-1/2), 설정 창 `lmp --settings`(SET-1~8), 한글 글꼴 없음 경고(CFG-4), `center-new-windows` 안내(WIN-11),
  X11 배치(WIN-1 X11, WIN-2), 마지막 크기 기억(WIN-9). 아래 10~13절.
- 표 (3단계): MD-8, TBL-1·2(커서 밖 격자 / 안이면 표 전체 원문), TBL-3(원문 칸 화면 정렬), 격자 클릭 → 그 셀 글자의 원문 위치(MD-R6).
  창보다 넓은 표는 열을 줄이고 셀 글자를 줄바꿈한다 (가로 스크롤 없음, EDIT-5). 9절 "표 격자"·"블록 대체".
- 1b 결함 (3단계): 굵게+취소선, 문서 맨 위 클릭 밀림, 펜스 입력 지연(NFR-3), 원문 `- [ ]` 간격. 9절.
- 설정 창은 하나만 뜬다 (3단계, 11절).
- 기록 패널 (4a단계): HIST-3~6, HIST-8, HIST-9(`Alt+↑↓`, 초성 검색은 안 함), 이미지 폴더 경로 메타데이터(HIST-2),
  다시 시도 성공 시 "저장"으로(D20), 기본 렌더러 cairo(D24). 14절.
- 이미지 (4b단계): IMG-1~7, MD-12 (붙여넣기·끌어다 놓기·이미지 버튼, 썸네일, 정리). 15절.
- 설치·배포 (5단계): INS-1~6. "설치·배포" 절.
- F2 수정: 표 캐시 열쇠에 줄 앞 접두, 큰 표(200행·셀 4,000개 초과)는 원문(D32), X11 Alt+Meta(D32), 상단 바 34px,
  기록 검색 조합 중 Enter, 이미지 링크 추출 하나로, 패널이 열린 동안 Ctrl+V, 이미지 시안 색, CI 글꼴에서 표 클릭 밀림. 각 절에 "F2"로 적었다.
- 최종 리뷰 수정 G2 (D33·D36): 닫을 때 진행 중인 이미지 저장 기다리기, 기록 패널·문서 통째 바꾸기와 이미지 작업(세대 번호),
  정리가 복구 초안 이미지 보호, 안내 줄 우선순위(잠깐 알림 > 오류), 조합 확정 판정을 입력기 확정 횟수로, 클립보드 파일 FIFO·비ASCII 이름. 5·12·15절.
- M4-A 코드 블록 문법 강조 (MD-11, SYN-1~5): 직접 만든 토크나이저, 16개 언어, 6색, `[appearance] syntax_highlight`. 16절.
- M4-B 파일 내용 불러오기: FILE-1~5 (파일 넣기 버튼·`Ctrl+O`·끌어다 놓기·붙여넣기, 경로 줄 + 코드 블록, `@/경로`, 크기 한도, 되돌리기). 17절.
- 업데이트 (M4-C): `lmp update`·`--check`·`--rollback`, 편집 창 3시간에 한 번 새 버전 알림 (UPD-1~6, D37·D38·D63). 리뷰 보강 D42. "업데이트" 절.
- M4 리뷰 수정, 문법 강조 쪽 (D43 ①②): 커밋 메시지 모드 코드 블록 패닉(16절), 한 번에 동기로 칠하는 줄 수 상한과 줄 태그 떼기의 제곱 비용(9절),
  첫 칠하기 맨 위 강조, 훑기 끝 캐시 정리, 설정 창 파일 넣기 한도 상한 512KB·20,000줄(17절).
- 찾기·바꾸기 (EDIT-9, D55): 편집 영역 오른쪽 위 상자, `Ctrl+F`·`Ctrl+H`·상단 바 찾기 버튼, 원문에서 찾기, 결과 칠하기(표 격자 칸 포함),
  모두 바꾸기 알림. 18절.
- 편의 기능 넷 (D57~D60): `@` 파일 경로 자동 완성(EDIT-10, 19절), 이미지를 프로젝트 폴더에 저장(IMG-9, 15절),
  긴 코드 블록 접기(MD-14, 20절), 안내 줄 글자 수(WIN-7, 12절).
- 여러 언어의 입력기·글꼴·자판 (D68), macOS·Windows (D69: "빌드"의 맥·윈도우, "설치·배포"의 맥·윈도우 설치).
- 표 넣기·편집 (TBL-5~8, D65·D66): 표는 커서가 들어가도 격자 그대로 칸 안에서 편집(TBL-5, TBL-2 바꿈), 상단 바 표 버튼의 칸 격자 선택기로 빈 표,
  표 안 `Tab`·`Shift+Tab`·`Enter`, 행·열 넣기·지우기 막대. 21절.

아직 없는 것: TBL-4(표 정렬 명령, P2), IMG-8(P2),
강조색 따라가기(CFG-5), 초성 검색(HIST-9 일부, P2).

## 빌드

필요한 것 (Ubuntu 24.04 기준):

```sh
sudo apt-get install -y libgtk-4-dev          # GTK 4.14
# 통합 테스트용
sudo apt-get install -y xvfb xdotool imagemagick fonts-noto-cjk x11-utils
sudo apt-get install -y xsettingsd             # 있으면: 창이 뜬 뒤 화면 배율 바꾸기 (table_grid_scale_live, 없으면 건너뜀)
# 있으면: 실제 입력기 시험 ime_* (없으면 건너뜀). dbus-x11은 넣지 않는다 (GLib이 세션 버스를 스스로 띄워 모든 시험에 GTK 경고가 남)
# (ibus-kkc·ibus-libpinyin·ibus-unikey는 tests/ime.sh의 일본어·중국어·베트남어)
sudo apt-get install -y --no-install-recommends ibus ibus-hangul ibus-gtk4 ibus-kkc ibus-libpinyin ibus-unikey fcitx5 fcitx5-hangul fcitx5-frontend-gtk4 \
  dbus-daemon dconf-service dconf-gsettings-backend libglib2.0-bin
```

- Rust edition 2024 (rustc 1.85 이상; 개발은 1.97에서 했다).
- `gtk4` 크레이트 0.11, 기능 플래그 `v4_14`. 이보다 새 플래그는 켜지 않는다 (Ubuntu 24.04의 GTK가 4.14).
- libadwaita는 쓰지 않는다.

```sh
cargo build --release        # target/release/lmp (약 1MB, strip)
```

### 맥

```sh
brew install gtk4 pkgconf
cargo build --release
python3 -I tests/native.py window --lmp target/release/lmp --shots /tmp/shots   # 키보드·마우스·클립보드를 진짜로 쓴다
```

실행 파일은 Homebrew의 GTK(`/opt/homebrew/opt/gtk4/lib`)에 붙는다.

### 윈도우

[MSYS2](https://www.msys2.org)의 UCRT64 셸에서 빌드한다. Rust 툴체인은 `x86_64-pc-windows-gnu`여야 한다 (MSVC용 GTK는 쓰지 않는다).

```sh
pacman -S mingw-w64-ucrt-x86_64-{gcc,gtk4,libwebp,pkgconf}
export RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnu
cargo build --release
python -I tools/package_windows.py --exe target/release/lmp.exe --prefix "$(cygpath -m /ucrt64)" --out lmp-x86_64-windows.zip
```

- 셸 밖에서 돌리려면 GTK DLL이 PATH에 있거나 묶음을 푼 폴더에서 실행해야 한다.
- 리눅스에서 교차 검사: `rustup target add aarch64-apple-darwin x86_64-pc-windows-gnu`. 맥은 `PKG_CONFIG_ALLOW_CROSS=1 cargo clippy --target
  aarch64-apple-darwin --all-targets`까지 되고(링크는 안 됨), 윈도우는 mingw-w64와 MSYS2 패키지를 푼 폴더를 `PKG_CONFIG_LIBDIR`로 주면
  링크와 wine 실행까지 된다. 다만 **wine의 화면은 믿지 않는다**: GTK만 쓴 창에서도 글자가 잘리고 뭉개져 보인다. 모양은 CI의 "Windows" 잡이 남기는 화면으로 본다.
- `data/lmp.ico`는 `data/lmp.svg`에서 만들었다 (16·20·24·32·48·64·256px PNG를 `rsvg-convert`로 뽑아 ICO로 묶음). SVG를 고치면 다시 만든다.

## 실행

```sh
export VISUAL=/절대/경로/lmp          # Claude Code·Codex는 VISUAL → EDITOR 순서로 본다
lmp 파일.md                           # 편집
lmp                                   # 파이프 모드: 저장 종료 시 내용을 stdout으로 (INT-10)
lmp --theme dark|light|system 파일.md # 테마 강제 (CFG-3)
lmp --settings                        # 설정 창 (SET-1)
```

- 디버그 로그: `LMP_LOG=/tmp/lmp.log lmp 파일.md`. 로그는 그 파일에만 쓴다. 첫 프레임까지 걸린 시간도 여기 찍힌다.
- 알 수 없는 옵션은 무시한다. 값을 받는 옵션은 `--theme`뿐이다 (모르는 `--foo bar`의 `bar`는 파일로 본다. `--foo=bar`는 무시).
  `--theme` 뒤가 올바른 값(light·dark·system)이 아니면 다음 인자를 먹지 않는다 (D32: `lmp --theme /tmp/p.md`는 그 파일을 편집. `cli::mode`도 같게).
  `--` 뒤는 모두 위치 인자다. `+12` 같은 vi식 줄 번호는 무시한다.
- 디버그 스위치(테스트·문서용): `LMP_CHECK_CENTER=1`(GNOME Wayland가 아니어도 center-new-windows 확인),
  `LMP_SETTINGS_PAGE=edit|storage`(설정 창 첫 페이지).

설치(선택):

```sh
install -m755 target/release/lmp ~/.local/bin/lmp
install -m644 data/lmp.desktop ~/.local/share/applications/lmp.desktop
install -m644 data/lmp.svg ~/.local/share/icons/hicolor/scalable/apps/lmp.svg
gsettings set org.gnome.mutter center-new-windows true   # WIN-1 (§6.2)
```

## 테스트

```sh
cargo test                          # 단위 테스트 (리눅스 395개, 그중 성능 참고 2개는 #[ignore]; ui/blocks.rs는 pangocairo로 실제 글꼴 측정)
cargo clippy --all-targets          # 경고 0
cargo fmt --check
python3 -I tests/release_version_test.py   # 릴리스 버전 계산(tools/release_version.py, D48·D51). cargo 빌드·시험 뒤에 (오프라인 cargo metadata, 리눅스 crate만: --filter-platform)

cargo build --release
tests/integration.sh                # 실제 실행 파일 + Xvfb + xdotool (226개, 라이브 프리뷰 9개·2단계 13개·3단계 10개·4a단계 19개·결함 수정 6개·4b단계 9개·F1 8개·F2 수정 6개·G1 1개·G2 수정 4개·M4-A 문법 강조 4개·M4-B 파일 넣기 11개·M4-C 업데이트 5개·M4 합치기 1개·M4 리뷰 파일 넣기 수정 7개·M4 리뷰 문법 강조 수정 4개·M4 재리뷰 파일 넣기 수정 2개·표 격자 아래 빈칸 7개·찾기·바꾸기 7개·이미지 프로젝트 폴더 4개·글자 수 10개·경로 자동 완성 14개·긴 코드 블록 접기 9개·설정 창 ✕ 테마 1개·설정 바로 반영 2개·표 넣기·편집 8개·표 안 인라인 코드 1개·실제 입력기 9개 포함. 끝에 "통과 N, 실패 N, 건너뜀 N")
KEEP=1 tests/integration.sh draft_crash_recover   # 임시 폴더(/tmp/lmp-it.*)를 남김
SHOT_DIR=/tmp/shots tests/integration.sh settings_window   # 화면을 찍어 남김 (shot 호출이 있는 테스트)
tests/integration.sh crlf discard   # 일부만

cargo build --release --example fake_portal
tests/theme_portal.sh               # 시스템 테마 따라가기 (dbus-run-session + 가짜 포털)

cargo build --release --example bench_doc
tests/perf.sh                       # NFR-3 입력 지연 측정 (2,000줄 / 106KB)
PERF_TABLES=50 tests/perf.sh        # 표 50개를 섞은 문서 (2,400줄) + "표 드나들기" 단계
PERF_BIGTABLE=1 tests/perf.sh       # 아주 큰 표(300행×6열)를 붙여 넣고 그 뒤 입력 (D32)
PERF_HISTORY=1000 tests/perf.sh     # 기록 1,000개를 만들어 두고 기록 패널 열기·검색 입력·↑↓도 잰다 (HIST-8)
PERF_CODE=1 tests/perf.sh           # 2,000줄 rust 코드 블록 하나, 블록 안에서 입력 (SYN-4, 16절). PERF_CODE=40은 블록 40개
PERF_CODE=1 PERF_SYNTAX=off tests/perf.sh   # 비교: 문법 강조 끔
LMP_PREVIEW=off tests/perf.sh       # 비교: 라이브 프리뷰 없이
cargo test --release -- --ignored --nocapture bench   # 분석 모듈만 (순수)
```

- `tests/integration.sh`는 스스로 Xvfb를 띄우고 `GDK_BACKEND=x11`로 실행한다. 창 관리자가 없으므로 `xdotool windowfocus`로 포커스를 준다.
  기본 렌더러는 `GSK_RENDERER=cairo`(빠름)이고, 환경 변수로 바꿀 수 있다 (`GSK_RENDERER=ngl tests/integration.sh`).
- Xvfb는 `tests/xvfb.sh`(`integration.sh`·`perf.sh`·`theme_portal.sh` 공통)가 `Xvfb -displayfd`로 빈 디스플레이 번호에 띄운다.
  그래서 여러 실행을 한 기계에서 동시에 돌려도 된다. 띄운 Xvfb가 죽었거나 그 번호의 X 소켓이 다른 프로세스 것이면
  `[환경 오류]`를 찍고 종료 코드 3으로 끝난다 (테스트 실패는 1). `site/tools/shots.sh`는 아직 예전처럼 무작위 번호를 쓴다.
- 저장 실패 테스트는 root로 돌리면 `setpriv`로 `nobody` 권한으로 실행해 쓰기 권한 없음을 만든다 (root는 0444 파일도 쓸 수 있으므로).
- 각 테스트는 `/tmp/lmp-it.*` 아래 별도 `HOME`·`XDG_DATA_HOME`을 쓰고 끝나면 지운다.
- **F1 테스트** (D30~D32): `draft_*`는 2초 무입력 뒤 `drafts/`에 초안이 생기는지(그래서 `sleep 2.8~3`), `kill -KILL` 뒤 다음 실행이
  기록(`closed_by` `crashed`)으로 옮기고 안내 줄이 경고 상태인지, 두 창이 서로의 초안을 가져가지 않는지 본다.
  `write_fail_rollback`은 `ulimit -f 64` + `trap "" XFSZ` 래퍼로 실행해 64KB를 넘는 쓰기를 EFBIG로 만들고(70KB 문서는 Alt+↑로 넣음),
  덮는 도중 실패 → 원본 바이트로 되돌림을 확인한다 (root 불필요). `diskfull_untouched`는 root일 때만 16KB tmpfs를 마운트해
  공간 확보(fallocate) 실패 → 원본을 건드리지 않음을 본다 (끝나면 umount). `signal_diskfull_draft`(D34)는 64KB tmpfs에 대상 파일과
  `XDG_DATA_HOME`을 두고 4KB 넘는 글을 붙여 넣은 뒤 디스크를 채우고 SIGTERM → 종료 코드 2, 기록 없음, 초안은 마지막 내용 그대로 남음,
  공간을 비운 다음 실행이 "비정상 종료"로 복구하는지 본다 (리뷰 3 `signal_diskfull_draft.sh` 재현. 고치기 전에는 초안까지 지워 글이 어디에도 없었다).
- **건너뜀**: 테스트 함수가 77을 돌려주면 통과로 세지 않고 `skip`으로 따로 세어 요약에 "건너뜀 N"과 이름을 보인다
  (root가 아님·tmpfs 마운트 실패·xclip 없음 등: `diskfull_untouched`, `signal_diskfull_draft`. `tests/install.sh`의 `interactive`는 `script`가 없을 때).
  `std_fds_closed`는 `0<&- 1>&- 2>&-`로 띄우고 `/proc/<pid>/fd/0~2`가 `/dev/null`(또는 로그)인지 본다.
  `preedit_signal_during_wait`는 쓰기 권한 없는 파일에서 조합 중 `Ctrl+Enter` 직후 SIGTERM → 종료 코드 2.
- **입력기**: 다른 테스트는 GTK 기본 입력기로 고정하고(`GTK_IM_MODULE=gtk-im-context-simple`) 조합 상태를 데드 키·유니코드 입력(`Ctrl+Shift+U`)으로
  흉내 낸다 (아래 "조합 중 닫기"). 실제 입력기 테스트 `ime_ibus_*`·`ime_fcitx_*`(5a절)는 ibus + ibus-hangul + ibus-gtk4, fcitx5 + fcitx5-hangul +
  fcitx5-frontend-gtk4, dbus-daemon(ibus는 dconf도)이 깔려 있을 때만 돌고 없으면 건너뛴다. 테스트마다 따로 세션 버스와 입력기 프로그램을 띄워
  한글 모드로 두고(ibus `off-keys=''`, fcitx5 `ShareInputState=All`), 두벌식 `g k s`로 "한"을 조합한 채 ✕·`Ctrl+Enter`·기록 버튼·찾기 칸을 지나
  확정이 reset 안에서 들어와 직접 넣지 않는지 본다. `ime_fcitx_unicode`는 `U+ac00`을 넣지 않는지 본다 (D71, 고치기 전 빌드에서 실패).
  다른 언어의 입력기(ibus)는 `tests/ime.sh`가 친다 (D68). GNOME Wayland text-input은 여기서 돌릴 수 없다 (CHECKLIST).
- **통합 테스트 좌표** (라이브 프리뷰 클릭 테스트): 창 기준(`xdotool mousemove --window`)으로 본문 글자는 x=26부터,
  14px 줄의 세로 가운데는 y ≈ 65 + 23.5 × 줄 번호 (Xvfb, 창 관리자 없음, Noto Sans CJK KR). 글꼴·여백·줄 높이를 바꾸면 다시 잴 것.
- 디버그 스위치: `LMP_LOG_TAGS=1`(로그를 켰을 때 다시 칠할 때마다 버퍼 태그 상태를 남김, `preview_raw_line` 테스트가 씀.
  나머지 줄 칠하기(`sweep_step`)는 끝나는 걸음에서 칠한 줄이 없어도 남긴다: 예산에 걸려 끊긴 앞 걸음들이 칠한 것을 기록하려고.
  태그가 바뀌는 자리만 `[줄:바이트 '글자' [태그…]]`로 적는다), `LMP_PREVIEW=off`(라이브 프리뷰를 붙이지 않음, 성능 비교용),
  `LMP_LOG_LINE_Y=0,3`(그릴 때마다 그 줄들의 화면 y를 "줄 위치 0=18 3=72"로 남김. 보이는 영역 위 기준, 표 안 줄은 격자 행의 y).
- **3단계 테스트 좌표**: 창 y = 39 + `LMP_LOG_LINE_Y` 값, 창 x = 5 + 버퍼 x. 문서 맨 위 표의 왼쪽 세로 테두리는 창 x=25,
  셀 글자는 테두리 + 1 + 12(셀 안쪽 여백). 열 너비는 로그 "표 격자: 줄 N 열 너비 [..] 높이 H (너비 제한 ..)"에서 읽는다.
  굵게+취소선 테스트는 `import -window`로 찍어 첫 줄 가운데 띠의 가장 긴 가로 어두운 선 길이를 비교한다 (python3 + PIL 필요).
- **4a단계 테스트 좌표** (`tests/integration.sh`의 `HIST_BTN` 등, 창 기준): 기록 버튼 (504, 21), [☆ 고정] (286, 255),
  [전체 바꾸기] (419, 255), [커서 위치에 넣기] (517, 255), 기록 꺼짐 빈 상태의 [설정 열기] (315, 214), ✕ (576, 21).
  상단 바 버튼은 `BAR_Y`·`*_BTN_X` 상수(F2에서 바를 34px로 맞추며 다시 잼: 이미지 468, 기록 504, 설정 540, ✕ 576, y 21.
  M4-B의 파일 넣기 버튼은 이미지 버튼 **왼쪽**에 넣어 `FILE_BTN_X` 432, 나머지 좌표는 그대로.
  표 버튼(TBL-6)은 찾기 버튼과 파일 버튼 사이라 `TABLE_BTN_X` 396, 찾기 버튼 `FIND_BTN_X`는 396에서 360으로 옮김).
  아래쪽에 붙은 것(안내 줄, 기록 미리 보기 버튼)은 바 높이와 상관없다.
  기록 항목은 `seed_entry`로 직접 만든다 (6절 형식). 패널 상태는 로그 "기록 패널 열기: N개", "기록 고름: id \"제목\"",
  "기록 검색 \"검색어\": 맞음/전체개", "기록 패널 닫기", "기록 넣기 AtCursor|ReplaceAll"로 확인한다.
- D24 확인(`renderer_default`): `GSK_RENDERER`를 지운 채 `GSK_DEBUG=renderer`로 띄우면 GTK가 쓰는 렌더러 이름(`GskCairoRenderer`)이
  표준 에러 = 로그 파일에 찍힌다.

## 모듈 구조

```
src/
  main.rs        진입점: lmp::run()의 값으로 process::exit
  lib.rs         run(): 표준 입출력 차단 → 인자 해석 → 설정 읽기 → ui::run 또는 ui::settings::run. 종료 코드 상수
  -- 순수 로직 (GTK 없음, 단위 테스트) --
  args.rs        명령줄 해석 (INT-1, INT-9)
  document.rs    파일 읽기·디코딩·인코딩·제자리 저장, 공간 확보·되돌리기 (INT-4~7, D31)
  session.rs     닫기 규칙과 종료 코드 결정, 저장 → 기록 순서 (INT-3, EXIT-*, HIST-1)
  history.rs     기록 저장소 (HIST-1/2/6/7, D20, D32)
  draft.rs       비정상 종료 대비 복구 초안: 쓰기·주인 확인(프로세스 시작 시각·부팅 id)·다음 실행에서 기록으로 옮기기 (D30)
  history_index.rs 기록 패널 순수 로직: 제목·정렬·검색·시각 문구·메타 줄 (HIST-3)
  paths.rs       XDG 경로 (기록·설정·이미지·상태)
  config.rs      config.toml 읽기(기본값·경고)와 주석 보존 쓰기 (CFG-1/2)
  shortcut.rs    단축키 표기·겹침·금지 조합 (SET-5)
  storage.rs     창 크기 기억 파일, 사용량, 모두 지우기 (WIN-9, SET-4)
  markdown.rs    pulldown-cmark 분석: 이미지 경로, 펜스 코드 판별, 줄 수, 파일 모드(INT-11)
  counts.rs      안내 줄 글자 수: 세는 규칙(줄바꿈 뺌), 천 단위 쉼표·만 단위 짧은 수, 칸 문구 단계 (WIN-7, D60, 12절)
  preview.rs     라이브 프리뷰 분석: 원문 → 줄별 스타일 구간 목록 (MD-*, MD-R2·R4)
  images.rs      이미지 순수 로직: 파일 이름·링크·넣을 글·경로 풀기·저장·정리, 저장 위치 고르기 (IMG-1~7·9, 15절)
  files.rs       파일 넣기 순수 로직: 읽기·제한·UTF-8 판정, 경로 줄·펜스·`@/경로`, 줄 끝, 조각 잇기 (FILE-1~5, 17절)
  mention.rs     `@` 경로 자동 완성 순수 로직: 질의 뽑기·코드 안 판단, 목록 모으기(git ls-files·직접 훑기), 맞추기·순위, 넣을 글 (EDIT-10, 19절)
  find.rs        찾기 순수 로직: 원문에서 찾기(대소문자 접기), 다음·이전, 개수 문구, 선택으로 검색어, 상자에 가린 만큼 (EDIT-9, 18절)
  lang.rs        코드 블록 언어 표 (확장자·펜스 이름. 지금은 파일 넣기용 최소판, SYN-* 때 바뀜)
  table.rs       표 모델(셀 글자·원문 위치·정렬), 열 너비 맞추기, 격자 기하·클릭 판정, 원문 칸 맞춤 계산 (TBL-1~3)
  table_edit.rs  표 넣기·편집 규칙: 빈 표 원문과 넣을 자리, 격자 선택기 크기, 행 칸 나누기, Tab·Enter, 행·열 넣기·지우기의 바꾸기 목록,
                 격자 칸 편집(칸 안 범위·커서 맞추기·화살표·지우기 경계·`|` 이스케이프·마우스 고르기) (TBL-5~8, 21절)
  single.rs      설정 창 하나만: 잠금 파일 + unix 소켓 (SET-1)
  editing.rs     리스트 이어쓰기·내어쓰기 규칙 (EDIT-6/7)
  ime.rs         입력기마다 다른 규칙 InputMethod: 확정 대기 시간, 입력 과정인 조합 문자열(D32). GTK 모듈 이름 → 구현 (5a절)
  lang.rs        코드 언어 목록과 이름 매핑: 펜스 정보 문자열·파일 경로 → Lang, 펜스 이름 (SYN-2, FILE-2)
  syntax.rs      코드 블록 문법 강조 토크나이저(줄 단위, 줄을 넘는 상태)와 블록 캐시 (MD-11, SYN-1~4, 16절)
  theme.rs       색 토큰(§4.7), 글꼴(설정값), GTK CSS 생성 (편집 창 + 설정 창)
  logging.rs     LMP_LOG 로그
  timeutil.rs    UTC 시각 형식 (외부 크레이트 없이)
  update.rs      업데이트 공통: semver, 릴리스 응답, 받는 곳 검사, 설치 기록·확인 상태, curl/wget 실행 (UPD-1~6)
  update_cli.rs  lmp update / --check / --rollback (UPD-1~4)
  sha256.rs      SHA-256 (받은 실행 파일 확인)
  -- OS 계층 (GTK 없음). platform/unix와 platform/windows가 같은 이름의 함수를 낸다 (D69) --
  platform/mod.rs     원칙과 지키기 시험 (아래), 이 OS의 쪽을 골라 다시 내보냄
  platform/*/fs.rs      권한 비트·소유자·링크 수·같은 파일, 링크를 따라가지 않는 열기, 잠금(flock / LockFileEx), 공간 확보,
                        같은 이름이 없을 때만 옮기기, 바이트 → 경로
  platform/*/process.rs pid 확인, 시작 시각·부팅 id, exec(윈도우는 자식을 기다림), 떨어진 자식, 부모와 함께 끝나는 자식, 자식 출력 기다리기
  platform/*/stdio.rs   닫힌 fd 채우기(D32), 표준 출력·오류를 버리는 곳(또는 로그)으로 (INT-8). 윈도우는 Win32 핸들과 C 런타임의
                        파일 번호를 함께 바꾸고, 시작 메뉴에서 열린 빈 콘솔을 닫는다
  platform/*/ipc.rs     설정 창 하나만 띄우기의 연결 (unix 소켓 / 루프백 소켓)
  platform/*/{time,random,dylib,locale,theme}.rs  지역 시각, 무작위 바이트, 공유 라이브러리 불러오기, 사용자 언어, 시스템 어두운 테마
  platform/unix/mac_prefs.rs      맥 전역 설정 읽기 (언어·어두운 테마)
  platform/windows/user_env.rs    사용자 환경 변수(HKCU\Environment), 짧은 경로, 올라온 DLL의 위치 (설치용)
  install.rs            설치·삭제 공통 (선택지·묻기·기록·GTK 버전). install/unix.rs, install/windows.rs가 OS별 내용
  -- GTK 계층 (얇게) --
  ui/mod.rs        Application·창·키 처리·신호·닫기 흐름
  ui/hintbar.rs    안내 줄 (기본/오류/잠깐 알림/기록 패널/경고/정보 상태)
  ui/settings.rs   설정 창 (lmp --settings)
  ui/checks.rs     시작 뒤 확인: 한글 글꼴, center-new-windows
  ui/launch.rs     설정 창 띄우기(떼어 낸 프로세스), 폴더·파일 열기
  ui/keys.rs       키 이벤트 → Shortcut
  ui/placement.rs  창 크기 맞추기와 가운데 놓기 (WIN-1·2). 자리 옮기기는 ui/x11.rs(X11, 최소 Xlib)와 ui/win32.rs(윈도우), 맥·Wayland는 안 함
  ui/platform.rs   메인 루프에 붙는 OS 기능: 종료 신호(유닉스 신호 / 콘솔 이벤트), 소켓 지켜보기, Wayland인지
  ui/behavior.rs   TextView 보조 동작 (리스트 이어쓰기, Tab), 편집 상태(EditState)
  ui/ime.rs        입력기 연동: GTK가 고른 모듈 읽기, 위젯마다 조합 상태(Composition), 확정 요청(Settle·settle_then) (5a절)
  ui/history_panel.rs 기록 패널 (HIST-3~6): 검색 창·목록(GtkListView)·읽기 전용 미리 보기·버튼
  ui/path_complete.rs `@` 경로 자동 완성 목록 (EDIT-10): 겹친 상자, 키·클릭으로 넣기, 작업 스레드 모으기 (19절)
  ui/find.rs       찾기·바꾸기 상자 (EDIT-9): 칸·버튼·키, 지금 결과 고르기, 바꾸기, 가린 결과 밀기 (18절)
  ui/table_tools.rs 표 넣기 격자 선택기(상단 바 표 버튼), 표 안 키(Tab·Enter, 격자 화살표·지우기·`|`·붙여넣기), 표 도구 막대 (TBL-5~8, 21절)
  ui/preview.rs    라이브 프리뷰 GTK 계층: 바뀐 줄만 태그 다시 칠하기, 장식·블록 그리기, 체크박스·블록 클릭, 화면 튐 보정
  ui/blocks.rs     블록 대체 표시물(BlockView)과 캐시, 표 격자(Pango 측정·그리기·클릭 → 원문 위치, 격자 편집 활성 칸·캐럿·선택·조합 글자), 코드 접기 막대(FoldBar, 20절)
  ui/textview.rs   GtkTextView 하위 클래스 (snapshot_layer로 장식을 그림)
  ui/appearance.rs CSS 적용, 포털 color-scheme 조회·구독
  ui/icons.rs      시안 SVG를 cairo로 옮긴 아이콘
  ui/image_input.rs  첨부 넣기: 이미지·파일 붙여넣기·끌어다 놓기·파일 선택 (IMG-1·3·4·6, FILE-1~5)
  ui/image_thumbs.rs 썸네일 상태·디코딩 대기열·ImageBlock (IMG-5)
  ui/image_decode.rs 이미지 디코딩 (작업 스레드)
examples/fake_portal.rs  테스트용 가짜 xdg-desktop-portal (제품 코드 아님)
examples/bench_doc.rs    성능 측정 문서 생성 (제품 코드 아님)
examples/clip_offer.rs, drag_source.rs  이미지 통합 테스트용 (제품 코드 아님)
tests/integration.sh     통합 테스트
tests/ime.sh             ibus의 실제 입력기로 치는 테스트 (D68)
tests/native.py          맥·윈도우의 실제 화면에서 하는 테스트 (D69)
tools/package_windows.py 윈도우 묶음(zip) 만들기
build.rs, data/lmp.ico   윈도우 실행 파일의 아이콘과 버전 정보
tests/theme_portal.sh    테마 따라가기 테스트
tests/perf.sh            입력 지연 측정 (NFR-3)
data/lmp.desktop, data/lmp.svg   WIN-8
```

원칙: **결정은 순수 모듈, GTK 계층은 이벤트를 세션 호출로 바꾸기만 한다.**
예를 들어 "저장에 실패하면 창을 닫을지, 어떤 코드로 끝낼지, 무엇을 기록할지"는 모두 `session::Session::close`가 정하고
`ui`는 그 결과(`CloseOutcome::Exit(code)` / `Stay { message }`)대로 창을 닫거나 안내 줄을 바꾼다.

원칙 2: **OS 호출은 `platform/`(GTK 없음)과 `ui/platform.rs`·`ui/x11.rs`·`ui/win32.rs`(메인 루프·디스플레이)에만 둔다.** `libc`, `std::os::*`,
`glib_unix`, `windows_sys`, `/proc`·`/dev/null` 경로, GDK 디스플레이 형식 이름을 다른 제품 코드에서 쓰지 않는다.
단위 시험 `platform::tests::os_calls_stay_in_platform`이 `src/` 전체를 훑어 지킨다 (시험 코드 `mod tests`와 주석은 뺌).
권한은 유닉스 모드 숫자로 주고받고(`create_mode(0o600)`, `platform::fs::mode`), 호출하는 쪽의 규칙(0700·0600, 원래 권한 유지)은 그대로 둔다.
윈도우에는 유닉스 권한이 없어 이 숫자를 무시한다 (사용자 폴더의 권한을 물려받는다). 글꼴 이름·문구처럼 호출이 아닌 차이는 그 모듈 안에서 `cfg!`로 고르고,
시험할 수 있게 OS를 인자로 받는 함수로 나눈다 (`theme::Fonts::for_script`, `shortcut::shown_on`).

원칙 3: **입력기에 닿는 코드는 `ime.rs`(규칙, GTK 없음)와 `ui/ime.rs`(위젯)에만 둔다.** `preedit-changed`, `reset_im_context`,
`IMContext`·`IMMulticontext`, `GTK_IM_MODULE`을 다른 제품 코드에서 쓰지 않고 `ui::ime::Composition`을 거친다.
단위 시험 `ui::ime::tests::ime_calls_stay_in_ime`가 지킨다 (두 경계 시험이 쓰는 소스 훑기는 `testutil.rs`, 시험에서만 컴파일). 5a절.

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
  라이브 프리뷰는 접은 코드 블록 가운데 줄(MD-14, 20절)에만 `invisible`을 쓴다. 이 `true`가 없으면 저장 문자열에서 그 줄이 빠지므로 바꾸면 안 된다.

규칙: 라이브 프리뷰는 `GtkTextTag`만 붙였다 뗐다 한다. 렌더링을 위해 텍스트를 넣거나 지우지 않는다 (1b 그대로 지킴).
유일한 텍스트 변경은 사용자가 체크박스를 눌렀을 때의 `[ ]`↔`[x]`이고, 이건 실행 취소되는 사용자 편집이다.
텍스트가 아닌 표시물(체크박스·글머리표·배경·구분선)은 `snapshot_layer`에 그린다. 표 격자·썸네일을 붙이는 방법은
아래 9절 "블록 대체". child anchor(U+FFFC)는 쓰지 않는다.

### 2. 저장 방식 (INT-4, D31, D32)

`document::write_in_place`: `open(O_WRONLY)`(자르지 않음, 심볼릭 링크는 따라감) → **공간 확보** → 앞에서부터 `pwrite` → `set_len` → `fsync`.
새 파일을 만들어 `rename`하지 않으므로 inode·권한·소유자·하드 링크·심볼릭 링크가 유지된다.
권한 오류는 `open`에서 나므로 원본을 건드리기 전에 실패한다.

- **공간 확보 (D31)**: `fallocate(fd, FALLOC_FL_KEEP_SIZE, 0, 새 길이)`. 크기(= 원본 내용)는 그대로 두고 블록만 잡는다.
  실패하면(ENOSPC·EDQUOT 등) 원본을 건드리지 않고 저장 실패(`FileState::Untouched`). `posix_fallocate`가 아니라 `fallocate(2)`를
  바로 부르는 이유: glibc의 `posix_fallocate`는 파일 시스템이 지원하지 않으면 블록마다 바이트를 써서 흉내 내는데, 그러면 원본을 건드린다.
  `EOPNOTSUPP`·`ENOSYS`·`EINVAL`·`ESPIPE`·`ENODEV`(지원하지 않는 파일 시스템·파일 종류)는 확보 없이 진행한다 (로그 "공간 확보를 지원하지 않음").
- **덮는 도중 실패 (D31)**: write·set_len·fsync 중 하나가 실패하면 **시작할 때 읽은 원본 바이트**(`Document::original`)를 같은 fd에
  다시 쓰고 길이·fsync까지 한다 (`RolledBack`). 되돌리기에도 실패하면 `Damaged`. 실패 경로는 `Overwrite` trait의 가짜 구현으로 단위 테스트한다.
  - `Session::original_damaged`: `Damaged`면 참, 저장 성공·되돌리기 성공이면 거짓, `Untouched`면 그 전 값 그대로.
  - 손상 상태에서: 안내 줄 오류 문장에 "원본 파일이 손상됐을 수 있어요."가 들어가고, 경고(`session::DAMAGED_WARNING`)도 걸어 둔다
    (오류가 우선이라 보이는 것은 오류 문장). 기록 항목 메타에 `"original_damaged":true`.
  - 손상 상태에서 `Shift+Esc`: 원본 바이트로 한 번 더 되돌려 보고(`Document::restore_original`), 되면 0, 안 되면 **종료 코드 2**
    (`exit_code::ORIGINAL_DAMAGED`). 손상 상태의 저장은 "내용이 처음과 같으면 쓰지 않음"을 건너뛰고 늘 쓴다.
  - 원본 바이트는 시작 때 읽은 것이다. 편집 중 다른 프로그램이 파일을 바꿨다면 되돌리기는 시작 때 내용으로 돌아간다 (어차피 저장으로 덮을 참이었음).
  - 한계: 복사 시 쓰기(btrfs 등) 파일 시스템에서는 확보한 블록이 덮어쓰기 공간을 보장하지 않는다 (이때는 되돌리기 경로에 기댄다).
- **파일이 없을 때 (D32)**: 시작 때 없던 새 파일(INT-7)이거나 편집 중 지워졌으면 `O_CREAT|O_EXCL|O_NOFOLLOW`(`create_new`)로 만든다.
  편집 중 지워진 파일을 다시 만들 때는 0600, 새 파일은 0666(umask 적용). 그 자리에 끊긴 심볼릭 링크가 있으면 만들지 않고 실패한다
  (안내 줄 이유는 "끊긴 심볼릭 링크라 저장하지 않음: 링크가 가리키는 파일이 없음", `document::DanglingSymlink`. 예전에는 "폴더를 찾을 수 없음"으로 보였다).
  그사이 누가 만들었으면(EEXIST) 그 파일을 연다. 새로 만든 파일에 쓰다 실패하면 지운다 (= 되돌리기).
- 확인: 통합 테스트 `write_fail_rollback`(파일 크기 한도로 덮는 도중 실패 → 원본 그대로), `diskfull_untouched`(root, 작은 tmpfs:
  리뷰 2 `diskfull_discard.sh` 재현. 고치기 전에는 원본 앞부분이 `NEWTEXT123`으로 덮인 채 `Shift+Esc`가 0으로 끝났다).

### 3. 종료 코드 (INT-3)

| 코드 | 경우 |
|---|---|
| 0 | 저장 종료, 버리고 종료, 신호 받고 저장 성공 |
| 1 | 시작할 때 파일을 읽지 못한 상태에서 닫음 (신호 포함) — 파일 그대로, 기록 없음 |
| 2 | 신호·패닉으로 종료하는데 원본 저장 실패 — 내용은 기록에 남김. 기록도 못 쓰면(디스크 가득 등) 복구 초안을 지우지 않고 마지막 내용으로 갱신해 둠 (D34): 다음 실행이 "비정상 종료"로 기록에 옮김 |
| 2 | 덮다가 실패하고 되돌리기도 실패한 뒤 버리고 닫음 (D31) — 원본이 손상됐을 수 있음, 내용은 기록에 (기록 메타 `original_damaged`) |
| 1 | **예외 (D34)**: 디스플레이 연결이 끊겨 GTK가 프로세스를 끝냄 (Xvfb·Wayland 컴포지터 종료 등). GTK가 `exit(1)`을 부르므로 앱이 가로챌 수 없고, 읽기 실패의 1과 겹친다. 글은 복구 초안(최대 2초 늦음)으로 다음 실행 때 "비정상 종료"로 복구된다 |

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
- **닫힌 표준 fd (D32)**: `main` 맨 앞의 `platform::stdio::ensure_std_fds`가 fd 0·1·2 중 닫힌 것을 `/dev/null`(O_RDWR)로 채운다.
  닫힌 채면 나중에 여는 파일(원본·기록·로그)이 그 번호를 받아 라이브러리 경고가 그 안에 들어갈 수 있다. 참고: Rust 표준 라이브러리도
  리눅스에서 시작할 때 같은 일을 하므로(`sanitize_standard_fds`) 지금은 이중 장치다 (구현 세부에 기대지 않으려고 둠). 통합 테스트 `std_fds_closed`.
- **파이프 모드 출력 (INT-10)**: `session::StdoutSink`가 실제로 내보낸 바이트를 기억한다. 쓰다가 실패하면 [다시 시도]는 같은 내용이면
  남은 부분부터 **실제로 다시 쓴다** (예전에는 출력 파일을 버려서 다시 시도가 아무것도 쓰지 않고 성공으로 보고했다). 내보낸 앞부분과
  다른 내용이면 이어 쓸 수 없으므로 오류로 둔다 (뒤에 덧붙이기만 했으면 이어 씀).
- **표준 출력·에러 차단**: `main` 첫 줄에서 fd 1을 복제해 두고(파이프 모드용), fd 1·2를 `/dev/null`(또는 `LMP_LOG` 파일)로 `dup2`한다.
  `/dev/null`도 못 열면 읽는 쪽을 닫은 파이프로 채운다(쓰기는 EPIPE, Rust 런타임이 SIGPIPE를 무시). 파이프도 못 만들면 그대로 둔다:
  fd 1·2를 닫지 않는다 (닫으면 나중에 여는 파일이 그 번호를 받는다).
  GTK·GLib·Mesa가 직접 쓰는 경고(`Gtk-WARNING`, `libEGL warning` 등)까지 막는다. 통합 테스트가 매번 stdout/stderr가 비었는지 본다.
- 참고: 세션 버스가 없는 X11에서 GtkApplication이 `dbus-launch`로 버스를 띄우려다 실패하는 경고를 남긴다 (로그에만 보임). GNOME에서는 해당 없음.

### 5. 닫기 흐름과 조합 중 글자 (EXIT-1~10)

- 키: 창에 **캡처 단계** `EventControllerKey`를 붙여 입력기보다 먼저 `Ctrl+Enter`(Return/KP_Enter/ISO_Enter)와 `Shift+Esc`를 받는다.
  `Esc` 단독은 받지 않고 그대로 흘려보낸다 (입력기가 쓸 수 있게, EXIT-3).
- 창 닫기(Alt+F4·창 관리자)와 ✕는 `close-request` → 저장 후 종료. 종료가 정해진 뒤에만 실제로 닫힌다.
- 신호: `glib_unix::unix_signal_add_local`로 SIGTERM/SIGINT/SIGHUP을 메인 루프에서 받아 저장 후 종료한다.
- **조합 중 닫기 (EXIT-9)**: `ui::ime::Composition`이 `preedit-changed`로 지금 조합 문자열을 추적한다 (5a절). 조합 중에 저장 종료하면
  `Composition::begin_settle`이 `reset_im_context()`로 입력기에 확정을 요청하고, 최대 150ms(`InputMethod::commit_wait`) 동안 버퍼에 확정이 들어오기를 기다린다. 입력기가 확정하지 않고 조합을 지우면
  (GTK 기본 입력기가 그렇다) 추적해 둔 조합 문자열을 커서 자리에 직접 넣는다. 신호 종료는 기다리지 않고 바로 같은 처리를 한다.
  `Shift+Esc`는 조합 중에도 바로 버리고 종료한다.
  X11의 ibus·fcitx5 GTK 모듈(한글 엔진)은 reset 안에서 확정한다 (Xvfb에서 확인, 5a절). GNOME Wayland(text-input-v3)에서 확정이 비동기로
  늦게 오는지는 **이 컨테이너에서 확인하지 못했다.** 확정이 150ms 안에 버퍼에 들어오면 직접 넣지 않는다. 150ms 뒤에 오는 확정은 이미 종료했으므로 반영되지 않는다.
  확정 판정은 글 전체 비교가 아니라 **입력기가 확정해 넣은 횟수**(`Composition`의 확정 횟수, `Settle::committed`)로 한다 (G2, L6): GtkTextView는 입력기 commit 신호를 받으면
  커서 자리에 넣으므로 버퍼 `insert-text` 중 프로그램이 넣은 것(`suppress` — 기록 넣기·처음 내용·보조 동작, `programmatic` — 이미지 링크)을 뺀 것을 센다.
  예전에는 `글 != 전` 비교라 기다리는 동안 이미지 링크가 들어오면 확정으로 잘못 보고 조합 글자를 잃을 수 있었다.
  실제 기계에서 §6.2 시나리오 4로 확인할 것.
- **유니코드 입력 문자열 (D32, D71)**: GTK 기본 입력기(GtkIMContextSimple)의 `Ctrl+Shift+U` 중 조합 문자열 `u` + 16진수(`^u[0-9a-fA-F]*$`)와
  fcitx5의 `U+` + 16진수(`^U\+[0-9a-fA-F]*$`)는 글자가 아니라 입력 과정이라 닫을 때(기록 패널을 열 때도) 직접 넣지 않는다
  (`InputMethod::is_entry_sequence`, 로그 "유니코드 입력 중 문자열 …은 넣지 않음"). fcitx5는 reset 때 이 문자열을 확정하지 않고 지우므로,
  고치기 전에는 `U+ac00`이 문서에 들어갔다.
  그래서 통합 테스트로는 "조합 문자열을 직접 넣는" 대체 경로를 더 확인할 수 없다 (`preedit_on_close`는 이제 넣지 않음을 확인). 다른 입력기가
  `u`+16진수 모양의 조합 문자열을 보이는 경우(로마자 그대로 보이는 입력기에서 `ua`, `u1` 등)도 넣지 않게 되는 것이 남은 위험이다.
- **확정 대기 중 신호 (INT-3 ②)**: 150ms 기다리는 동안(`busy`) 온 SIGTERM/SIGINT/SIGHUP은 버리지 않고 `signal_pending`에 표시한다.
  기다림 타이머(10ms 간격)가 다음 차례에 기다림을 끝내고 **신호 종료**로 처리한다 (저장 실패면 창을 남기지 않고 코드 2). 통합 테스트 `preedit_signal_during_wait`.
- **진행 중인 이미지 저장 (D33, G2)**: `request_close`는 `ImageInput::pending()`(요청 ~ 링크 넣기 전, 클립보드 읽기 포함)이 0이 될 때까지
  최대 2초(`IMAGE_SAVE_WAIT`) 기다린다 (조합 확정 대기와 같은 10ms 타이머, `busy`). 그사이 끝나면 링크를 넣고 닫는다.
  2초를 넘으면 저장 닫기(`Ctrl+Enter`·창 닫기·✕·[다시 시도])는 **닫지 않고** 잠깐 알림 "이미지·파일을 넣는 중이에요. 잠시 뒤 다시 닫아 주세요."
  (`IMAGE_SAVING_NOTICE`, 파일 넣기도 같은 장치라 M4-B에서 문구를 넓힘), 신호 종료는 그대로 저장하고 로그 "신호 종료: 이미지 N개 저장이 2초 안에 끝나지 않아 그 링크 없이 저장".
  버리고 닫기는 기다리지 않는다 (기다리는 중에 눌러도 바로 끝냄. 만들던 파일은 링크가 없으므로 IMG-7 정리 규칙에 맡긴다).
  기록 패널이 열린 채 닫으면 패널 때문에 쌓아 둔 링크(`ImageInput::flush`)를 넣고 저장한다. 패닉 비상 저장은 기다리지 않는다.
  통합 테스트 `image_close_wait`(약 10MB 1920×1080 그림을 붙이고 바로 `Ctrl+Enter`/SIGTERM → 링크·파일·기록 메타데이터, `Shift+Esc`는 원본 그대로).
  2초를 넘는 경우(머무름)는 M4-B에서 시험용 장치 `LMP_TEST_ATTACH_DELAY_MS`(작업 스레드를 그만큼 늦춤, 없으면 아무 일 없음)로
  `file_close_wait`가 확인한다.
- 패닉(NFR-8): 패닉 훅이 버퍼 문자열로 `Session::close(Panic)`을 시도하고(원본 저장 + 기록), 끝나면 훅 안에서 바로
  `process::exit`한다. 패닉은 대개 GTK 콜백(C 경계) 안에서 나서 풀려 나가지 못하고 abort(134)되기 때문이다.
  종료 코드는 신호 종료와 같은 규칙(INT-3 ②): 원본 저장 성공 0, 실패 2(내용은 기록에), 파일을 못 읽은 상태 1.
  편집기가 아직 없거나 이미 종료 중이거나 상태를 빌릴 수 없으면 저장하지 못하고 기본 동작(abort)대로다.
  시험용 장치: 환경 변수 `LMP_TEST_PANIC`이 있을 때만 `F12`가 패닉을 일으킨다 (없으면 아무 일도 없음, 릴리스 포함).
  통합 테스트 `panic_save`(0, 저장 + 기록 trigger `panic`), `panic_save_failed`(2), `panic_key_off`.
- C 수준 abort(예: GTK에 글자 가운데 바이트 위치를 넘김)는 패닉 훅이 돌지 않아 아무것도 남지 않는다. 그래서 GTK에 줄 안
  바이트를 넘기는 곳은 모두 안전장치를 거친다 (9절 "줄 경계와 GTK 위치 안전장치").

### 5a. 입력기 연동 (EDIT-1, EXIT-9, D43 ⑪)

앱은 입력기를 직접 부르지 않는다. GTK가 고른 입력기 모듈(`GtkIMMulticontext`)이 키를 받아 위젯에 조합 문자열(`preedit-changed`)과
확정(commit: GtkTextView·GtkText가 커서 자리에 넣는다)을 보낸다. GNOME Wayland는 `wayland` 모듈(text-input-v3. 그 뒤의 ibus는 Mutter가 잇는다),
X11은 `ibus`·`fcitx`(`fcitx5`) 모듈, 입력기 프로그램이 없으면 `gtk-im-context-simple`(GTK 기본 입력기)이다. GTK는 `GTK_IM_MODULE` →
GTK 설정 `gtk-im-module` → 깔린 모듈 차례로 고른다 (ibus-gtk4가 깔린 X11 기계는 ibus 데몬이 없어도 `ibus`. 그래서 통합 시험은 모듈을 고정한다).

두 층으로 나눈다.

- `ime.rs` (GTK 없음, 단위 시험): 입력기마다 다른 규칙 `InputMethod`.
  - `commit_wait()`: reset 뒤 확정을 기다리는 최대 시간 (기본 `COMMIT_WAIT` 150ms. 확정이 들어오면 그때 끝나므로 reset 안에서 확정하는 입력기는 기다리지 않는다).
  - `is_entry_sequence()`: 글자가 아니라 입력 과정인 조합 문자열 (D32, D71). 확정되지 않고 지워져도 직접 넣지 않고, 찾기·기록 검색어에도 끼우지 않는다
    (`Composition::typed_preedit`). GTK 기본 입력기·ibus는 `u` + 16진수, fcitx5는 그것과 `U+` + 16진수(unicode 애드온), Wayland·모르는 모듈은 둘 다.
  - `takes_keys()`: 조합 중에 표 키(`Enter`·`Tab`·화살표)를 입력기에 먼저 보일 것인가 (D68). GTK 기본 입력기는 아니다 (모르는 키를 삼킨다).
  - 구현 `GtkSimple`·`IBus`·`Fcitx`·`WaylandTextInput`·`Quartz`(macOS)·`WindowsIme`·`Other`. `for_module(GTK 모듈 이름)`으로 고르고, 모르는 모듈(kime·uim 등)은 `Other`(아는 규칙을 모두 씀).
- `ui/ime.rs` (GTK):
  - `current()`: 처음 조합이 시작될 때 그 위젯의 키 컨트롤러에 붙은 입력기 문맥(`EventControllerKey::im_context`, GtkTextView·GtkText가 붙여 둔다)에서
    GTK가 고른 모듈 이름을 한 번 읽어 규칙을 정한다. 로그 "입력기: fcitx5 (GTK 모듈 fcitx)". 그 전에는 `Other`.
  - `Composition`: 위젯 하나(편집 영역, 찾기 칸 둘, 기록 검색 창)의 조합 문자열과 확정 횟수. 편집 영역은 버퍼 넣기 가운데 프로그램이 넣은 것
    (`EditState::suppress`·`programmatic`)을 빼고, 칸은 칸에 들어온 글자(`insert-text`)를 센다. 다른 모듈은 `connect_changed(|바뀌기 전 조합 중, 지금 문자열|)`로 듣는다
    (라이브 프리뷰의 조합 중 다시 칠하기 멈춤·조합 배경, 경로 자동 완성, 찾기·기록 검색어).
    위젯에 들어가려는 글자를 먼저 보고(`inserting`) 두 번 온 확정을 막는다 (D68): 확정한 뒤 조합 글자를 지우라고 알리지 않는 입력기
    (ibus의 libpinyin·Unikey)는 그 글자가 화면에 남고, 다음 reset 때 ibus 모듈이 한 번 더 확정한다. 그래서 확정한 글자를 기억했다가 같은 것이
    또 오면 버리고, 60ms 뒤에도 남아 있으면 지운다. `composing()`은 화면에 조합 글자가 있는가(다시 칠하기), `uncommitted()`·`pending()`은
    아직 확정하지 않은 것이 있는가(닫기·키 처리)다. 이 처리기는 다른 `insert-text` 처리기보다 먼저 붙인다 (`behavior::attach_ime`).
    `offer_key`는 조합 중 표 키를 입력기에 먼저 보이고, `picking_candidate`는 한글이 아닌 조합 중(후보 고르기에 `Tab`·↑·↓를 쓸 수 있음)인지 알린다.
  - `Settle`(`begin_settle` → `committed`·`expired` → `finish`)과 그것을 타이머로 돌리는 `settle_then`: reset → `commit_wait`까지 10ms마다 확정을 기다림 →
    안 오면 조합 문자열을 직접 넣기. 편집 영역(넣기·기록 패널·경로 넣기 D43 ③·⑪), 찾기 칸(18절), 닫기(5절, 이미지 저장 기다리기와 같은 타이머)가 같은 절차를 쓴다.
    편집 영역은 기다림이 끝나도 조합이 남아 있으면 그래도 넣고(EXIT-9), 칸은 넣지 않고 넘어간다. 시험용 장치 `LMP_TEST_LATE_COMMIT_MS`도 여기 있다 (편집 영역 reset 뒤 늦은 확정 흉내).

입력기에 따라 다른 점은 `ime.rs`에 구현을 더하고 `for_module`에 잇는다. 입력기를 잇는 방식 자체를 바꾸려면(예: GTK 모듈 대신 D-Bus로 입력기와 직접 이야기하기)
`ui/ime.rs`만 바꾼다. 원칙 3(모듈 구조)과 단위 시험 `ime_calls_stay_in_ime`가 경계를 지킨다.

**실제 입력기에서 잰 것** (Xvfb + X11 + GTK 모듈, 2026-12. ibus 1.5.29 + ibus-hangul 1.5.5, fcitx5 5.1.7 + fcitx5-hangul 5.1.1):

| | ibus-hangul | fcitx5-hangul | GTK 기본 입력기 |
|---|---|---|---|
| reset (✕·상단 바 버튼·목록 클릭으로 닫기·패널·넣기) | reset 안에서 확정 | reset 안에서 확정 | 조합을 지움 (확정 없음) |
| 확정과 조합 지우기 차례 | 지우기 → 확정 | 확정 → 지우기 (다음 음절이면 바로 다음 조합) | 없음 |
| `Ctrl`을 누르는 순간 | 확정 (단축키보다 먼저) | 확정 | 없음 |
| `Enter`·`Space`·방향키·클릭 | 확정한 뒤 키 처리 | 같음 | 없음 |
| 찾기 칸 reset (입력기 문맥에 바로) | 확정 | 확정 | 지움 |
| 유니코드 입력 중 문자열 (`Ctrl+Shift+U`) | 조합 문자열로 오지 않음 (ibus 유니코드 입력은 패널·이모지 확장이 맡는데 끄고 재서 확인하지 못함) | `U+ac00` (reset 때 지움) | `uac00` |

- macOS(`quartz`)는 reset 안에서 확정 → 조합 지우기, Windows(`ime`, IMM32)는 조합을 취소만 하고 확정하지 않는다 (GTK 4.24 소스에서 확인.
  실제 입력기로는 CHECKLIST M3·W4). Windows에서는 `commit_wait`를 기다린 뒤 조합 문자열을 직접 넣는다.
- ibus의 다른 엔진(kkc·libpinyin·Unikey)은 `tests/ime.sh`로 친다: libpinyin·Unikey는 확정한 뒤 조합 글자를 지우라고 알리지 않는다.
- 확정 판정(`Settle::committed`)은 "확정 횟수가 늘었고 확정하지 않은 조합이 없음"이라 차례에 기대지 않는다. 다만 찾기·기록 검색어는 그사이 잠깐 틀린 값으로 한 번 더 걸러진다
  (ibus는 빈 조합 + 확정 전 칸 글, fcitx5는 확정한 칸 글 + 지우기 전 조합. 바로 다음 신호에서 맞는 값으로 다시 거른다).
- ibus-hangul·fcitx5-hangul은 `Ctrl`을 누르는 순간 확정하므로 `Ctrl+Enter`·`Ctrl+R`·`Ctrl+O` 같은 단축키는 조합 중 상태를 보지 않는다.
  확정 절차가 실제로 도는 것은 마우스(✕·상단 바 버튼·목록 클릭)와, 수식키에 확정하지 않는 입력기에서다.
- ibus-hangul은 기본 설정에서 `Esc`로 영문 모드로 바뀐다 (`off-keys`). EXIT-3대로 `Esc`는 입력기 몫이다.
- fcitx5는 입력 상태를 입력 칸(입력기 문맥)마다 따로 두는 것이 기본이라(`ShareInputState=No`) 찾기 칸·기록 검색 창은 영문으로 시작할 수 있다.
- GNOME Wayland text-input의 늦은 확정(D43 ⑪)은 여기서 재지 못했다 (시험용 장치로 흉내, 실기기 CHECKLIST 4절).

### 6. 기록 형식 (HIST-1, HIST-2)

- 위치 `$XDG_DATA_HOME/lmp/history/` (기본 `~/.local/share/lmp/history/`). 폴더 0700(느슨하면 고침), 파일 0600.
- 항목 하나 = 파일 하나 `<id>.entry`:
  ```
  {"format":1,"id":"20261216T030405678Z-1a2b","closed_at":"2026-12-16T03:04:05.678Z","closed_at_ms":1797390245678,"file_name":"claude-prompt-1.md","file_path":"/tmp/claude-prompt-1.md","closed_by":"saved","trigger":"user","pinned":false,"images":["/home/u/.cache/lmp/images/a.png"],"bytes":42}
  <원문 바이트 그대로 (BOM·CRLF 포함, 저장했다면 파일에 쓴 바이트와 같음)>
  ```
  첫 줄이 메타데이터 JSON 한 줄, 그 뒤가 본문이다. `closed_by`: `saved` / `discarded` / `save_failed`. `trigger`: `user` / `signal` / `panic`.
  `images`는 pulldown-cmark로 뽑은 이미지 링크 중 **이미지 폴더(`$XDG_CACHE_HOME/lmp/images/`) 아래를 가리키는 경로**만이다
  (`markdown::image_refs` → `images::image_dir_refs`, 4a단계부터. 폴더 **바로 아래** 파일만, 구성 요소 단위 비교라 `images-old/`는 아님, `..`가 든 경로·상대 경로는 뺌,
  `file://` 주소는 경로로 풀어 담음 — F2에서 이미지 정리와 같은 함수로 합침: 링크 뽑기 `images::referenced_files`, 폴더 안 판정 `images::name_in_dir`).
  IMG-7이 "고정한 기록이 참조하는 이미지는 남긴다"에 쓰고, 기록 목록의 "이미지 N"도 이 개수다. 3단계까지 남긴 항목은 모든 이미지 링크를 담고 있을 수 있다.
- `id`는 UTC 밀리초 시각 + 16진수 4자리. 파일 이름 사전순 = 시간순. 뒷자리는 보통 무작위(0~7fff)지만, 가장 최근 항목이 같은 밀리초이면
  그 뒷자리 + 1을 쓴다 (D34, `history::new_id`): 같은 밀리초에 생긴 기록도 생긴 순서대로 정렬된다 (예전에는 무작위라 순서가 뒤바뀔 수 있어
  단위 테스트 `retry_with_changed_text_keeps_failed_entry`가 가끔 실패했다). ffff를 넘으면 다음 밀리초로.
- 쓰기: `.<id>.tmp`(0600, `O_EXCL`)에 쓰고 `rename`. `saved`가 아닌 항목(버림·실패)은 기록이 유일한 사본이라 `fsync`한다.
- 생략: 빈 내용(BOM 뗀 뒤 공백뿐), 가장 최근 항목과 바이트가 같은 내용. 단 원본이 손상됐을 수 있는 상태(D31)의 기록은 같은 내용이어도
  남긴다 (메타 `original_damaged`가 남아야 함). [다시 시도] 성공(D20)은 그 항목을 `HistoryStore::mark_saved`로 "저장" + 손상 표시 내림.
- 메타만 다시 쓸 때(고정, D20): `.<id>.meta.tmp`를 `O_EXCL|O_NOFOLLOW`, 0600으로 새로 만든다 (남은 것이 있으면 지우고 다시, D36).
- 순서: 원본 저장 → 기록 (HIST-1). 저장 실패면 실패 직후 기록.
- 정리 (HIST-7): 기록을 남길 때마다 고정하지 않은 항목 중 최신 200개(`history::DEFAULT_LIMIT`)만 남긴다. 머리줄이 깨진 파일은 지우지 않고 건너뛴다.
  1시간 넘은 임시 파일은 지운다. **방금 쓴 항목은 지우지 않는다** (D32, `prune_keeping`): 시계가 뒤로 가서(또는 복구 초안처럼 지난 시각으로 남겨서)
  새 항목 id가 가장 오래된 것이 돼도 남기고, 한도 안의 한 자리로 세어 나머지에서 오래된 것부터 지운다.
- 이름 겹침·내구성 (D32): 임시 파일(`O_EXCL|O_NOFOLLOW`)을 쓴 뒤 `renameat2(RENAME_NOREPLACE)`(syscall 직접, 지원하지 않으면 `link`+`unlink`)로
  옮겨 같은 이름이 있으면 덮지 않고 새 무작위 id로 다시 쓴다. 옮긴 뒤(메타만 다시 쓸 때도) 폴더를 fsync한다.
- `closed_by`에 `crashed`(화면 "비정상 종료", D30), `trigger`에 `recovered`가 더해졌다. 메타 `original_damaged`(D31)는 참일 때만 쓴다
  (`#[serde(default)]`라 예전 항목도 읽힘. 이 값들을 모르는 예전 실행 파일은 그 항목을 건너뛴다).
- API: `HistoryStore::list()`(고정 먼저, 그다음 최신순, 머리줄만 읽음), `read(id)`, `read_all()`(패널용, 본문까지), `set_pinned(id, bool)`,
  `set_closed_by(id, ClosedBy)`, `remove(id)`, `prune()`. 메타데이터만 바꿀 때는 `.<id>.meta.tmp`(0600)에 써서 `rename`하고 `fsync`한다.
- **D20**: 저장에 실패해 남긴 항목은 `Session::failed_record`(id, 그때 바이트)로 기억한다. 그 뒤 [다시 시도]·`Ctrl+Enter`로 저장에 성공했고
  저장한 바이트가 같으면 새 항목을 남기지 않고 그 항목의 `closed_by`를 `saved`로 고친다. 그사이 글을 고쳤으면 실패 항목은 그대로 두고
  새 항목을 `saved`로 남긴다 (실패 항목의 내용은 실제로 저장되지 않았으므로). 기록을 꺼 두었어도 같다 (실패는 D11로 남아 있으므로).
- `HOME`을 못 정하면 기록 없이 저장만 한다.

### 6a. 복구 초안 (D30)

- `draft.rs`. 위치 `<기록 폴더>/drafts/`(0700), 창마다 파일 하나 `<pid>-<시작 시각>.draft`(0600). 형식은 기록 항목과 같은 모양:
  첫 줄 JSON `{"format":1,"owner":{"pid":..,"start_ticks":..,"boot_id":".."},"file_path":"..","updated_ms":..,"bytes":..}`, 그 뒤 저장할 바이트 그대로
  (BOM·CRLF 변환 뒤, 즉 저장했다면 파일에 쓸 바이트).
- 쓰기: 버퍼 `changed`마다 2초 타이머를 다시 맞추고(`ui::Editor::schedule_draft`), 끝나면 `Session::update_draft`. 마지막 초안과 바이트가 같고
  파일이 있으면 건너뛴다. 공백뿐이면 초안을 지운다. `.<이름>.tmp`에 쓰고 `rename`. **fsync는 하지 않는다** (대비 대상이 프로세스가 죽는 경우라
  커널 캐시로 충분하고, 편집 중 디스크를 기다리지 않게. 전원이 나가면 마지막 초안이 없을 수 있음).
  기록 설정이 꺼져 있으면 쓰지 않는다 (`set_history_enabled(false)`가 초안 쓰기를 없앰). 파일을 못 읽어 편집을 막은 상태도 쓰지 않는다.
- 지우기: `Session::close`가 종료(`Exit`)를 정하고 **글이 원본이나 기록에 남았으면** 지운다 = 원본 저장 성공, 또는 기록이
  `Written`·`SkippedDuplicate`(그 밖에 빈 내용·기록 꺼짐), 읽기 실패 닫기. 저장 실패로 창이 남는 동안(EXIT-10)은 둔다.
  **원본 저장(또는 버림)과 기록이 모두 실패하면 (D34)** 지우지 않고 마지막 내용으로 한 번 더 갱신해 둔다(`Session::exit_keeping`):
  신호·패닉 종료(코드 2), 저장 실패 뒤 `Shift+Esc`. 갱신마저 실패하면(디스크 가득) 그 전 초안(최대 2초 늦음)이 남는다.
  다음 실행이 주인 없는 초안으로 보고 "비정상 종료"로 기록에 옮긴다. 닫은 뒤에는 다시 쓰지 않는다.
- 주인 확인: `/proc/<pid>/stat`의 상태와 22번째 값(프로세스 시작 시각, 부팅 뒤 클록 틱)이 초안과 같고 좀비(`Z`)가 아니며, 부팅 id
  (`/proc/sys/kernel/random/boot_id`)도 같아야 살아 있는 주인이다 (pid 재사용·재부팅 대비). `/proc`가 없으면 `kill(pid, 0)`로만 본다.
- 복구: 첫 프레임 뒤 확인(`run_checks`, 12절)에서 `draft::recover`. 주인이 없는 초안을 `.<이름>.claim-<내 pid>`로 이름을 바꿔 차지한 뒤
  (동시에 뜬 다른 창과 겹치지 않게) 기록 항목으로 남긴다: `closed_by` `crashed`, `trigger` `recovered`, 닫은 시각 = 초안의 `updated_ms`.
  기록이 꺼져 있어도 옮긴다 (D11과 같은 취지). 빈 내용·바로 앞 기록과 같은 내용이면 기록은 생략하고 초안만 지운다. 기록에 실패하면 원래 이름으로 돌려 둔다.
  옮기다 죽은 프로세스의 차지 파일은 다음 실행이 원래 이름으로 돌리고, 1시간 넘은 임시 파일은 지운다.
- 안내: 하나라도 옮겼으면 안내 줄 경고 상태에 "비정상 종료된 글을 기록에 복구했어요 (Ctrl+R)"(설정 단축키). 기록 패널을 열면 내린다
  (`HintBar::remove_warning`). 초안은 옮기며 지웠으므로 다음 실행에서는 다시 뜨지 않는다. 우선순위는 12절 그대로 (잠깐 알림 > 오류 > 기록 패널 > 경고 > …).
- 이미지 정리(15절)는 복구 **뒤에** 시작하고, 복구 전에 `draft::read_all`(읽기만)로 읽어 둔 초안 전부(= 방금 복구한 기록 포함)가 참조하는 이미지를 지우지 않는다 (D33).
- 설정 창 "모두 지우기"는 `drafts/`도 지운다 (다음 갱신 때 다시 만들어짐).

### 7. 창과 테마 (WIN-3/6/7, CFG-3)

- `set_titlebar`에 `GtkWindowHandle`로 감싼 직접 만든 바를 넣는다. 드래그 이동·더블클릭 최대화는 WindowHandle이, 가장자리 크기 조절은 GTK CSD가 처리한다.
- Wayland에서 위치·부모 창을 지정하지 않는다 (§6.2, D7). X11 배치는 13절.
- 색은 `theme.rs`의 토큰으로 CSS 문자열을 만들어 `CssProvider` 하나에 넣고, 테마가 바뀌면 그 provider를 다시 읽는다.
  다크 시안에 없는 오류 상태 색은 `theme::DARK`에서 정했다.
- 시스템 테마: `org.freedesktop.portal.Settings.ReadOne("org.freedesktop.appearance", "color-scheme")`(없으면 `Read`)을 비동기로 묻고,
  `SettingChanged`를 구독한다. 요청은 GTK 초기화보다 먼저 보내고, **창 표시는 응답이 올 때까지 최대 50ms 미룬다**
  (다크 시스템에서 흰 창이 한 번 번쩍이는 것을 막기 위해). 세션 버스가 없으면 묻지 않는다 (X11에서 `dbus-launch` 자동 실행 방지).
- 글꼴: CSS `font-family: "Noto Sans CJK KR", "Noto Sans KR", "Source Han Sans KR", "NanumGothic", ..., sans-serif`, 14px (설정으로 바꿈, 10절).
  설정에 글꼴을 주면 그 글꼴을 목록 맨 앞에 둔다. 고정폭은 `monospace`(fontconfig 기본). 한글 글꼴 없음 경고는 12절.
- 줄 높이 1.55는 `pixels-above/below-lines`(1px)와 `pixels-inside-wrap`(2px)로 근사했다. 1b에서도 그대로 두었다 (태그 `line-height`는 쓰지 않음).
- 아이콘은 시안 SVG 경로를 cairo로 옮겨 그린다 (`ui/icons.rs`). 선 색은 CSS `color`, 강조 부분은 테마 강조색.

### 8. 편집 보조 (EDIT-6, EDIT-7)

- 리스트 이어쓰기는 키 이벤트가 아니라 버퍼 `insert-text`의 **기본 처리 뒤(after)** 에서 한다. 입력기 처리 순서를 건드리지 않고,
  같은 사용자 동작 안에서 바꾸므로 실행 취소 한 번에 함께 되돌아간다. 펜스 코드 블록 안에서는 하지 않는다.
  `- `, `* `, `+ `, `1. `, `1) `, `- [ ] `를 안다. 번호는 +1, 체크박스는 빈 칸으로 이어간다. 빈 항목에서 Enter면 표지를 지우고 리스트를 끝낸다.
- Tab/Shift+Tab: TextView 캡처 단계에서 받는다 (조합 중이면 입력기에 넘김). 선택 영역이나 리스트 줄이면 줄 단위 들여쓰기/내어쓰기, 그 밖에는 커서 자리에 스페이스 2칸.
  단위는 설정 `[editing] indent` (2칸/4칸/탭). 리스트 이어쓰기를 끄면 그 처리기를 붙이지 않는다.
- 프로그램이 버퍼를 바꿀 때는 `EditState::suppress`를 켜서 보조 동작이 다시 걸리지 않게 한다. 처음 내용은 `begin_irreversible_action`으로 넣어 실행 취소로 지워지지 않는다.
- 붙여넣기: GTK4 TextView는 텍스트 형식만 받으므로 서식 없는 붙여넣기(EDIT-8)는 기본 동작이다. 이미지 붙여넣기(IMG-1)는 15절.

### 9. 라이브 프리뷰 (1b: MD-1~10, MD-R1~R6)

#### 계층

```
버퍼 원문 ──(편집·커서 이동)──▶ ui/preview.rs Preview
                                  │ 1. 다시 칠하기 예약 (idle, HIGH_IDLE: 이벤트 처리 뒤·그리기 전, 한 번으로 합침)
                                  │ 2. 원문이 바뀌었으면 preview::analyze(원문) → Analysis (문서 전체, 약 1.8ms/100KB)
                                  │ 3. raw = Analysis::raw_lines(커서·선택 줄)           (MD-R2)
                                  │ 4. 줄마다 Analysis::resolve(줄, raw에 드는가) → LineRender
                                  │    지금 칠해진 상태(applied[줄])와 다르면 그 줄만 태그를 지우고 다시 붙인다
                                  │ 5. 장식은 LmpTextView::snapshot_layer(BelowText)에서 applied를 보고 그린다
```

- **순수 모듈 `preview.rs`**: `(원문, 줄 경계, 원문으로 보일 줄) → 줄별 스타일 구간 목록`. GTK 없이 단위 테스트한다 (24개).
  줄 경계는 **GTK 버퍼에서 받는다** (아래 "줄 경계와 GTK 위치 안전장치"). 구간은 **줄 시작 기준 바이트**라서 GTK에서는
  `iter_at_line_index`로 옮긴다 (안전장치를 거쳐). `analyze`는 분석 단계 표시(Mark: 기호/굵게/글머리표/체크박스 …)와 줄 단위 블록
  (제목·코드·표·인용 깊이)을 만들고, `resolve(줄, raw)`가 원문/렌더링에 따라 최종 `Style`과 `Deco`(장식)로 바꾼다.
- 원문 줄(커서 줄, 선택이 걸친 줄, 그 줄이 속한 여러 줄 블록 전체)은 기호를 `Syntax`(보조 색)로 보이고, 나머지는 기호를 `Hidden`으로 숨긴다.
  **원문 줄에서도 굵게·제목 크기 같은 스타일은 그대로 둔다** (시안 Main: `**`만 보조 색). 그래서 전환 때 가로로만 조금 움직인다.
  예외: setext 제목(`제목\n===`)은 원문 상태에서 일반 글로 둔다. 문단 아래에 `-`를 치는 순간 윗줄이 제목으로 커졌다 작아지는 흔들림을 막으려고.
- 여러 줄 단위(`Unit`): 코드 블록, 표, setext 제목. 단위 안 한 줄이라도 원문이면 단위 전체가 원문이다.
- 요소별 표시 (커서 밖):
  | 요소 | 표시 |
  |---|---|
  | 제목 1~6 | 크기 20 / 15.5 / 14.5 / 14 / 14 / 14px(제목 3~6은 시안에 없어 정함), 굵게, `#` 숨김. 내용이 빈 `#`은 숨기지 않음 (MD-R4) |
  | 굵게·기울임·취소선 | 태그. 기울임은 한글 글꼴에 기울임 꼴이 없어 Pango가 기울여 그린다 |
  | 인라인 코드 | 고정폭 12.5px + 배경 (태그 배경이라 둥근 모서리·안쪽 여백은 없음), 백틱 숨김 |
  | 코드 블록 | 고정폭 12.5px, 왼쪽 여백 +8, 둥근 배경(장식). 펜스 줄은 흐리게 보이고 숨기지 않음. 안쪽은 해석 안 함 |
  | 글머리표 | `-`·`*`·`+`를 투명하게 두고 그 자리에 점을 그림. 앞 들여쓰기 공백은 넓혀 단계가 보이게. 번호 `1.`은 글자 그대로 |
  | 체크박스 | `- ` 숨김, `[ ]`/`[x]` 자리를 같은 너비(작은 고정폭)로 투명하게 두고 상자를 그림. 체크된 항목 글자는 보조 색. 상자 클릭 = 토글. 원문 줄에서는 `- [ ]`를 고정폭(`RawMarker`)으로 보여 간격이 좁아 보이지 않게 함 (바이트 그대로) |
  | 인용 | `>` 숨김, 왼쪽 여백 + 세로줄(깊이 3까지), 흐린 글자 |
  | 구분선 | `---`를 투명하게 두고 가로선 |
  | 링크 | 텍스트만 강조색 + 밑줄, `[`·`](url)` 숨김. 클릭해도 열지 않음(편집 위치로 커서만 감) |
  | 표 | 격자 (아래 "표 격자"). 커서가 들어가도 격자 그대로 칸 안에서 편집 (21절 "격자 편집"). 표 밖까지 걸친 선택·리스트 항목 안 표·아주 큰 표: 단위 전체가 고정폭 13px 원문, 파이프는 보조 색, 칸 맞춤 (TBL-3) |
  | 이미지 | 이미지만 있는 줄은 썸네일 (MD-12, 15절). 글 가운데 이미지는 원문 그대로. 설명 안의 강조는 해석하지 않음 |
  | git 메시지 | `COMMIT_EDITMSG` 등에서 `#` 줄은 주석(보조 색), 제목 아님 (INT-11). 같은 길이 공백으로 가린 사본을 파싱해 위치 유지 |
- 강조 규칙은 pulldown-cmark(CommonMark) 그대로다. `**결과(예시)**를`처럼 닫는 `**` 앞이 문장 부호이고 뒤에 글자가 붙으면 굵게가 아니다
  (단위 테스트 `korean_punctuation_flanking`). 고치지 않았다.
- 역슬래시 이스케이프(`\*`)의 `\`는 숨기지 않는다.

#### 줄 경계와 GTK 위치 안전장치 (NFR-8, INT-6)

- **줄 경계는 문자열로 추정하지 않는다.** GtkTextBuffer는 글을 넣는 순간 넣은 글 안의 `\n`·`\r`·`\r\n`·U+2029로
  줄을 끊고, 나중에 붙은 글자끼리는 다시 합치지 않는다. 그래서 단독 `\r` 바로 뒤에 `\n`이 들어오면(Enter, 사이 글자 삭제,
  `\r`로 끝나는 붙여넣기) 문자열은 `\r\n`이어도 GTK에서는 두 줄이다 (GTK 4.14 실측: `"가\r나다"`의 둘째 줄 처음에 `\n`
  → 줄 바이트 4, 1, 6). 예전에는 문자열 규칙(`split_lines`)으로 나눠 뒤 줄 번호가 하나씩 밀렸고, 다른 줄의 바이트 위치를
  넘겨 GTK가 abort했다.
- 그래서 `render`가 원문을 다시 분석할 때 `buffer_lines`가 줄마다 `bytes_in_line`(줄 끝 문자 포함)을 모아
  `preview::lines_from_lengths`로 줄 목록을 만들고 `analyze_with_lines`에 넘긴다. 내용 끝은 GTK `ends_line`과 같게
  "줄 안 처음 나오는 `\r`·`\n`·U+2029 앞". 합이 원문 길이와 다르면(있어서는 안 됨) 로그를 남기고 `split_lines`로 대신한다.
  비용은 줄마다 iter 하나 옮기기다 (`tests/perf.sh` 2,000줄: 글자 입력 다시 칠하기 p95 3.6ms, Enter 4.3ms — 위 표와 비슷). `split_lines`·`analyze`는 한 번에 넣은 글(처음 열 때, 단위 테스트)의 규칙으로 남겨 두었다.
  원문 바이트(`\r`, `\r\n`)는 바꾸지 않는다 (INT-6, D19).
- **위치 안전장치**: GTK는 줄 안 바이트 위치가 글자 가운데면 경고 뒤 `gtk_text_byte_begins_utf8_char` 단언으로 abort한다
  (C 수준이라 패닉 훅도 돌지 않아 쓰던 글이 사라진다). 그래서 `ui/preview.rs`에서 줄 안 바이트를 GTK에 넘기는 곳은 모두
  `LineText::get(버퍼, 줄)` → `LineText::iter(버퍼, 바이트, 최대, 이유)`를 거친다. 그 줄의 실제 원문을 버퍼에서 읽어
  `preview::fit_offset`으로 줄 길이(또는 내용 끝)를 넘지 않게 자르고 글자 가운데면 앞쪽 글자 경계로 내린다. 보정하면
  로그 "줄 안 위치 보정 (이유): 줄 L 바이트 a → b"를 남긴다 (보정이 생기면 위치 계산 버그다; 통합 테스트는 이 로그가 없어야 통과).
  쓰는 곳: `apply_line`(칠하기), `char_runs`(취소선), `glyph_rect`(글머리표·체크박스 자리, 체크박스 누름 판정), 블록 클릭 → `place_cursor`
  (내용 끝까지만: `\r`과 `\n` 사이에 커서를 두지 않음), `toggle_checkbox`(그 자리가 `[ ]`·`[x]`가 아니면 아무것도 바꾸지 않음).
  줄 번호만 받는 `iter_at_line`은 범위를 넘어도 `None`일 뿐 abort하지 않는다.
- 표 셀 인라인 코드 (결함): GFM은 표 안 코드의 `\|`를 `|`로 바꿔 보이는 글자가 원문보다 짧다. `table::code_pieces`가
  `\|`와 앞뒤 공백 떼기를 반영해 원문 ↔ 표시를 조각으로 맞추고(보이는 `|`는 원문 `\`를 가리킴), 맞추지 못하면 1:1이 아닌
  조각 하나(누르면 코드 시작)로 둔다. 통합 테스트 `table_code_pipe`, `lone_cr_enter`, `lone_cr_delete`,
  `lone_cr_paste`(순수 LF 문서의 줄 끝에 클립보드 `x\r`을 붙여넣기 — 버퍼 줄 경계를 쓰기 전 빌드는 여기서 abort(134), F2에서 확인).

#### 숨김 방식: `invisible`을 쓰지 않는다 (예외: 접은 코드 블록 가운데 줄, 20절)

GTK 4.14.5에서 `invisible` 태그로 글자를 숨기면 그 글자는 Pango 레이아웃에서 빠지는데, **클릭 위치 → 버퍼 위치**(`iter_at_location`, 마우스 클릭)와
**버퍼 위치 → 화면 위치**(`iter_location`) 변환은 숨긴 글자를 빼지 않은 원문 줄 바이트 위치를 그대로 레이아웃에 넘긴다.
그래서 `**굵게**`의 `굵`을 클릭하면 커서가 `*` 사이로 갔다 (실측, MD-R6 위반). 그래서 `Hidden`은
**아주 작은 글자(크기 ×0.02 ≈ 0.3px) + 투명 글자색**이다. 글자가 레이아웃에 남아 있어 두 변환이 맞고, 화면에서는 너비가 사실상 0이다.
줄 전체가 숨긴 글자뿐이면(setext 밑줄) 그 줄은 약 2px 높이로 접힌다. 글머리표·체크박스·구분선처럼 그 자리에 무엇을 그려야 하는 곳은
`Conceal`(크기 그대로, 투명)을 쓴다.

예외는 접은 코드 블록(MD-14)의 가운데 줄 하나뿐이다. 줄 전체를 숨겨 클릭할 자리가 없고(막대를 누르면 받침 줄로 감), 줄마다 2px이 남으면
긴 블록이 수천 px가 되기 때문이다. 대가: GTK의 "보이는 글자" API(낱말 이동, 클립보드 text/plain, 스크린 리더)에서 그 줄이 빠진다.
20절 "invisible의 대가"에서 낱말 이동과 복사는 고쳤고, 스크린 리더는 한계로 남았다.

#### GTK 레이아웃 스타일 캐시 우회: 줄마다 바탕 태그

GTK 4.14 `GtkTextLayout`은 줄 표시를 만들며 "직전 스타일"을 캐시하고, 검증 루프 안에서는 그 캐시가 줄을 넘어 이어진다.
장식을 그리려고 `iter_location`을 부르면 일부 줄 표시가 먼저 만들어지고, 그 결과 태그가 하나도 없는 줄(`1. 번호`)이 앞의 제목 줄 스타일로
그려지는 일이 실제로 있었다 (태그 상태는 정상). 우회: 줄마다 속성 없는 바탕 태그 3개(`lmp-base-0..2`) 중 이웃 줄과 다른 것을 붙여
모든 줄 시작에 태그 경계를 만든다. 경계를 만나면 GTK가 캐시를 버린다. 이후 재현되지 않았다.

#### 편집 추적과 성능 (NFR-3)

- `insert-text`/`delete-range`의 앞(줄 번호·줄 수)과 뒤(줄 수)를 재서 `applied`(줄별 칠한 상태)를 버퍼 줄에 맞춰 늘이고 줄인다.
  바뀐 줄과 그 위아래 한 줄은 "모름"으로 두고, 나머지는 새 결과와 비교해 **다른 줄만** 다시 칠한다. 줄 문자열이 같아도 글자 단위 태그가
  어긋날 일은 없다 (편집되지 않은 글자는 태그를 그대로 갖고 있다).
- 이 처리기는 behavior(리스트 이어쓰기)보다 **먼저** 붙여야 한다. 리스트 이어쓰기가 `insert-text` 뒤에서 또 글을 넣기 때문에,
  순서가 바뀌면 줄 추적이 꼬인다. 꼬여도 줄 수가 안 맞으면 전체를 다시 칠하는 안전장치가 있다.
- 커서만 움직였으면 분석을 다시 하지 않고 이전·새 원문 줄만 비교한다 (약 0.2ms).
- **보이는 곳 먼저, 나머지는 유휴 시간에 (3단계, NFR-3)**: 원문이 바뀐 다시 칠하기는 보이는 줄 위아래 60줄(`NEAR_LINES`)과
  원문 줄(이전·새)만 바로 칠하고, 나머지는 `DEFAULT_IDLE` 유휴 작업(`sweep_step`)이 한 번에 4ms(`SWEEP_BUDGET_MS`)까지 나눠 칠한다
  (로그 "프리뷰 나머지: …"). 입력·그리기·GTK 레이아웃 검증보다 뒤라 키 입력을 늦추지 않는다. 그 사이 새 편집이 오면 다음 render가
  처음부터 다시 예약한다. 조합 중에는 멈춘다. 화면 밖 줄이 잠깐 이전 모양인 것은 보이지 않는다
  (스크롤로 그 줄에 가기 전에 대개 끝난다: 2,000줄 전체가 약 40ms). 줄 수가 바뀌어 `applied`를 버린 경우와 창이 아직 안 뜬 경우는 전체를 바로 칠한다.
- **한 번에 동기로 칠하는 줄 수 상한 (D43 ②, M4 리뷰 2)**: 원문이 바뀐 다시 칠하기가 바로 칠하는 것은 보이는 줄 위아래 `NEAR_LINES`와
  커서(선택) 줄 위아래 `NEAR_LINES`뿐이다. 큰 삽입 뒤에는 화면이 넣은 끝(커서)으로 스크롤되므로 커서 근처도 지금 칠한다.
  보이는 범위의 아래 끝은 `line_at_y`로 찾되 화면 높이 ÷ `MIN_LINE_PX`(8px) 단위를 넘지 않게 묶는다 (`near_lines`). 격자로 접은 표
  (`block_unit_of`, 지금 원문이 아닌 것)는 받침 줄과 접힌 줄을 합쳐 한 단위로 센다.
  원인: 방금 넣은 줄은 GTK가 높이를 재기(검증) 전이라 높이가 0이어서, 검증 유휴보다 우리 다시 칠하기가 먼저 돌면 `line_at_y(아래 끝)`이
  넣은 줄을 모두 건너뛴 문서 끝 줄을 돌려줬다 (로그로 확인: 보이는 영역 y −12..235에서 위 줄 0, 아래 줄 4006 = y 72. 4,000줄 넣기의 약 40%).
  그러면 범위가 `0..n`이 되어 문서 전체를 동기로 칠했다 (리뷰의 280~323ms). 본문 줄은 약 23px, 작은 글꼴 줄도 10px을 넘는다. 표 격자는
  줄로 세지 않는다: 그때는 받침 줄의 `pixels-above`에 통째로 그리고 나머지 접힌 줄은 줄마다 2px 안팎이라, "접은 줄도 격자 행 높이만큼
  차지한다"고 가정해 줄로 센 첫 구현은 화면 위 끝이 200행 격자 안일 때 화면에 보이는 줄을 상한 밖으로 빠뜨렸다 (D45 ①). 지금은 자리를
  줄마다 행 높이로 나누지만(9절 "표 격자" 자리 나누기) 줄 하나가 격자 행보다 낮을 수 있는 것(구분 줄 2px)은 같으므로 한 단위로 센다.
  격자를 한 단위로 세면 큰 삽입 쪽 상한은 그대로다 (`syntax_big_insert`: 넣은 직후 154줄).
- **커서만 움직일 때 커서 줄과 그 위 원문 줄은 지금 (D45 ①)**: 커서만 움직인 다시 칠하기가 유휴 시간으로 미루는 원문 줄은 보이는 곳 아래이면서
  커서 줄보다도 아래인 줄뿐이다 (`below = near_lines.end.max(커서 줄 + 1)`). 커서 줄보다 위 줄을 미루면, 이번 프레임에 한 번 맞춘 커서 줄 위치
  (G3 `restore_anchor`)가 나중에 그 줄들이 격자 → 원문(줄마다 약 19px)으로 바뀔 때 밀린다. 재현: 200행 표의 끝을 화면 위쪽에 두고 마지막 행을 누르면
  누른 행이 y 33 → 1665 (고치기 전 상한 이전 빌드도 180행에서 32 → 338, 상한이 넓혔음). 고친 뒤 33 → 33 (통합 `table_click_big`: 세 번 띄워 매번
  ±2px. 고치기 전 빌드는 실행 6번 중 4~5번 실패해서 세 번 반복).
  유휴 작업(`sweep_step`)은 먼저 지금 보이는 곳(이때는 높이가 검증돼 범위가 맞다)의 아직 칠하지 않은 줄을 칠하고 이어서 위에서부터 훑으며,
  시간 예산(4ms)을 **줄마다** 본다 (전에는 32줄마다라 16,000줄 문서에서 한 번에 16~20ms). 창이 뜨기 전 첫 칠하기는 그대로 전체를 칠한다
  (화면에 보이기 전이고, 아래 고침으로 줄 수에 비례: 40,000줄 약 0.5초).
- **줄 태그 떼기가 줄 수의 제곱이던 것 (M4 리뷰 2, 첫 칠하기 초선형)**: `apply_line`이 쓰던 `gtk_text_buffer_remove_all_tags`는 범위 안 태그 경계를
  `gtk_text_iter_forward_to_tag_toggle(NULL)`로 찾는다. 태그를 정하지 않은 찾기는 B-트리의 태그 요약을 못 써서(`_gtk_text_line_next_could_contain_tag`가
  NULL이면 다음 줄을 하나씩) 다음 경계가 나올 때까지 줄을 하나씩 넘긴다. 위에서 아래로 칠할 때 아래가 아직 칠하지 않은 줄뿐이면(창이 뜨기 전 첫 칠하기,
  큰 삽입으로 생긴 줄) 줄마다 문서 끝까지 훑어 4,000줄 275ms, 16,000줄 4.2초, 40,000줄 26초였다 (gdb로 표본: 거의 모든 시간이 이 함수 안).
  강조를 꺼도 같은 것은 바탕 태그만으로도 생기기 때문. 이제 `clear_tags`가 다음 줄이 칠해져 있으면(그 시작에 바탕 태그 경계가 있어 바로 멈춤)
  `remove_all_tags`를 그대로 쓰고, 아니면 프리뷰의 태그마다(버퍼의 태그는 모두 프리뷰 것) 줄 시작에 걸려 있거나 줄 안에 경계가 있는지
  태그를 정한 찾기(B-트리 요약으로 건너뜀)로 보고 그 태그만 뗀다. 결과는 같다 (줄의 모든 태그를 뗀 뒤 다시 붙임).

  | 첫 칠하기 (창이 뜨기 전, 강조 켬 / 끔) | 이전 | 이후 |
  |---|---|---|
  | 2,000줄 (`tests/perf.sh`) · 2,000줄 rust 블록 (`PERF_CODE=1`) | 100.5ms · 75.1ms (첫 프레임 257 · 217ms) | 47.3ms · 28.0ms (첫 프레임 184 · 173ms) |
  | 4,007줄 (rust 블록) | 271 / 273ms (첫 프레임 399ms) | 51 / 48ms (첫 프레임 186ms) |
  | 16,007줄 | 4,211 / 4,246ms | 209 / 204ms |
  | 40,007줄 | 26,292 / 26,647ms | 544 / 519ms |

  큰 파일 넣기 (빈 문서 둘째 줄에 `Ctrl+V`로 rust 파일, 설정 한도 50,000줄·4MB로 잼, release, Xvfb). "넣은 뒤 칠하기"는 넣은 직후 다시 칠하기 1회,
  "입력"은 넣고 0.3초 뒤부터 글자 20개 + 백스페이스 20개 (100ms 간격)의 다시 칠하기 p95 / 키→프레임 p95·최대:

  | | 이전 | 이후 |
  |---|---|---|
  | 4,000줄 넣은 뒤 칠하기, 강조 켬 | 12.2~12.9ms(68줄) 3회 (리뷰는 297·13·323·12ms) | 5.8~10.8ms (130줄, 5회 모두) |
  | 4,000줄, 강조 끔 | 280·278ms(4,006줄), 10ms(68줄) (리뷰는 10·280·10·11ms) | 3.2~3.4ms (154줄, 5회 모두) |
  | 4,000줄 뒤 유휴 칠하기 (켬) | 59회 합 308ms, 한 번 최대 8.3ms | 30회 합 117ms, 최대 4.3ms |
  | 16,000줄 넣은 뒤 칠하기 (켬 / 끔) | 4,426 / 4,230ms (전체), 또는 41ms + 유휴 298회 합 3.2초(한 번 최대 18ms) | 15.4 / 7.1ms |
  | 16,000줄 넣고 바로 입력 (켬) | 4.4초 멈춘 뒤 | 칠하기 p95 13.3ms · 키→프레임 p95 18.9 최대 19.9ms |
  | 16,000줄 넣고 3초 뒤 입력 (끔) | 칠하기 p95 29.5 · 키→프레임 p95 32.3 최대 46.5ms (유휴 칠하기 중) | 칠하기 p95 6.5 · 키→프레임 p95 16.5 최대 17.7ms |

  보통 크기 문서는 그대로다 (`tests/perf.sh` 2,000줄 글자 입력 칠하기 p95 3.1 → 3.0ms, 표 50개 3.8 → 4.9ms(흔들림 안), `PERF_CODE=1` 4.3 → 4.0ms).
  설정 창의 파일 넣기 한도 상한은 이 측정으로 정했다 (17절 "제한").
- **훑기 끝 캐시 정리 (M4 리뷰 12c)**: 코드 블록 토큰·표 격자 캐시의 정리(`prune`: 지난 정리 뒤 쓰지 않은 것을 버림)는 훑기가 문서 맨 위부터였을 때만
  (`sweep_full`) 한다. 커서만 움직여 보이는 곳 아래부터 시작한 훑기가 끝날 때 정리하면 위쪽에 아직 있는 블록의 캐시까지 버려 다시 나눴다.
- M4-A(16절 "성능"): `raw`만 다른 줄은 태그를 다시 붙이지 않고, 보이는 곳 밖 원문 줄(같은 블록 안 입력이면 모두, 원문 범위가 바뀌면 보이는 곳 아래)과
  커서만 움직였을 때 보이는 곳 아래 원문 줄은 유휴 시간에 칠한다. `buffer_lines`는 줄 시작 글자 위치로 줄 길이를 잰다.
- 측정 (`tests/perf.sh`, 이 컨테이너: Xvfb, GPU 없음, `GSK_RENDERER=cairo`, release, 문서 가운데에서). "키→프레임" 중앙 / p95 / 최대, "다시 칠하기" p95:

  | 동작 | 2단계 (2,000줄) | 3단계 (2,000줄) | 3단계, 표 50개 (2,400줄 / 118KB) |
  |---|---|---|---|
  | 글자 입력 50회 | 11.0 / 17.7 / 54.2 · 칠하기 4.3 | 10.1 / 17.4 / 18.6 · 3.2 | 11.6 / 17.9 / 18.3 · 4.5 |
  | 백스페이스 30회 | 9.1 / 18.0 / 18.7 · 5.6 | 11.9 / 18.8 / 19.5 · 3.6 | 11.1 / 19.2 / 19.8 · 4.9 |
  | 줄 이동 ↓↑ 30회 | 10.1 / 17.8 / 18.1 · 0.3 | 13.2 / 17.9 / 18.1 · 0.5 | 9.6 / 18.0 / 18.7 · 0.3 |
  | Enter 10회 | 14.7 / 17.4 / 17.4 · 3.6 | 13.3 / 18.2 / 18.2 · 5.5 | 11.6 / 17.0 / 17.0 · 4.7 |
  | 줄 앞에 ``` 치고 지우기 (아래 전체가 코드 블록이 됐다 돌아옴) | 11.3 / **42.6** / 42.6 · **38.7** | 15.9 / 17.8 / 17.8 · 4.8 (유휴 11회 합 40.9, 최대 4.5) | 11.4 / 13.4 / 13.4 · 7.2 (유휴 23회 합 100.8, 최대 5.6) |
  | 표 드나들기 ↓ / ↑ 60회 (격자 ↔ 원문) | | | 9.0 / 18.1 / 18.9 · 0.3, 10.5 / 18.5 / 19.0 · 0.3 |

  같은 날 3단계 작업 전에 다시 잰 펜스 p95는 33.4ms(다시 칠하기 29.6ms)였다. 처음 열 때 전체 칠하기: 2,000줄 약 96~119ms,
  표 50개 문서 약 170~240ms (표마다 Pango 측정이 든다. 보통 크기 프롬프트는 수 ms).
  "키→프레임"은 키 이벤트를 받은 때부터 그 뒤 첫 프레임의 `after-paint`까지라 다음 프레임 대기(약 16.7ms 간격)가 들어 있다. 프리뷰를 꺼도 p95가
  17ms 안팎이다. NFR-3(D25)이 보는 앱 처리 시간은 "다시 칠하기" 열 + 그리기다. 순수 분석만: `cargo test --release -- --ignored --nocapture bench`.

#### 커서·클릭 (MD-R3, MD-R6)

- 클릭은 GTK가 보이는 글자 → 버퍼 위치로 바꾼다 (위 "숨김 방식" 덕분에 정확). 그 위치를 그대로 두고 그 줄을 원문으로 바꾼다.
- 위/아래 화살표로 렌더링된 줄에 들어가면 GTK가 화면 x 위치로 자리를 고른다. 그래서 `# 제목` 줄에는 `# ` 뒤로, `- [ ] 할 일` 줄 처음에는
  `- ` 뒤(`[` 앞)로 들어간다. 커서는 그 원문 위치를 그대로 가리킨다.
- **화면 튐 보정**: 위쪽 원문 줄이 렌더링으로 바뀌며 높이가 줄면(긴 링크 URL이 숨어 두 줄 → 한 줄, 표 원문 → 격자 등) 클릭한 줄이 밀린다.
  커서만 움직여 원문 줄이 바뀔 때 새 커서 줄의 화면 y(`visual_line_y`: 격자 안이면 격자에서 그 행의 y)를 기억했다가,
  프레임 시계 레이아웃 단계(`restore_anchor`)에서 차이만큼 스크롤한다.
  - 스크롤로 다 못 받는 경우(3단계, 결함 B2): 문서 맨 위에서 위로 스크롤해야 하면 그만큼 **위 여백**(`top_extra`, `set_top_margin`)을 늘리고,
    문서 끝에서 아래로 더 스크롤해야 하면 **아래 여백**(`bottom_extra`)을 늘리고 스크롤 범위(upper)를 같은 값으로 바로 넓혀 스크롤한다
    (G3 전에는 GTK가 upper를 다시 잡을 때까지 레이아웃을 거듭 요청하며 기다렸다(`pending_scroll`): 그동안 한 프레임이 밀린 자리로 그려지고
    GDK "layout continuously requested" 경고가 났다).
    로그 "커서 줄 위치 고정: 줄 L Δpx (스크롤 a → b, 위 여백 +t, 아래 여백 +b)".
  - 여백은 화면 밖으로 나가면 접는다(`fold_extras`, 스크롤 `value-changed` 뒤 **유휴 시간에**, `schedule_fold`).
    신호 안에서 바로 접으면 안 된다: GtkTextView는 줄 높이를 다시 재는 도중(`gtk_text_view_validate_onscreen`)에도 스크롤 값을 바꾸고,
    그때 여백을 바꾸면 레이아웃 전체가 무효가 되어 `priv->onscreen_validated` 단언으로 abort한다 (F2에서 상단 바를 34px로 줄여
    편집 영역이 12px 커지자 `table_bytes_unchanged`의 클릭 순서에서 매번 재현됨, 고친 뒤 통과).
    접는 규칙: 위 여백만큼 아래로 스크롤해 있으면 여백을 없애고 스크롤을 같은 만큼 줄인다
    (화면은 그대로). 아래 여백은 화면 아래로 벗어나면 없앤다. 그래서 문서 맨 위에서 클릭한 뒤 바로 위로 스크롤하면 맨 위에 빈 간격이 보인다
    (밀리지 않는 대가). 위 여백이 남아 있을 때 다시 아래로 밀릴 일이 생기면 그 여백부터 줄인다.
  - **문서가 화면보다 짧을 때 아래로 밀리는 경우** (F2, CI에서만 `table_click_cell` 실패 "72 → 75"): 스크롤 범위 upper는
    max(화면 높이, 내용 높이 + 여백)이라 짧은 문서에서는 모자란 px만큼 아래 여백을 더해도 upper가 늘지 않아 스크롤하지 못했다.
    그래서 아래 여백은 내용 높이(`line_yrange(끝)` + 위·아래 기본 여백)에서 "upper = 원하는 스크롤 + 화면 높이"가 되게 바로 계산한다.
    원문 표 줄(고정폭 13px + 한글은 대체 글꼴)과 격자 행(본문 글꼴 13px)의 높이 차이는 글꼴 구성마다 다르다: 이 컨테이너 기본(Inter 등 많음)은
    원문 행이 2px 위로(위 여백으로 받음), Noto Sans CJK + DejaVu(CI와 같음)는 3px, Noto CJK만이면 6px 아래로 밀린다.
    재현: `FONTCONFIG_FILE`로 글꼴 폴더를 `/usr/share/fonts/opentype/noto`(+ `truetype/dejavu`)만 둔 설정을 만들어
    `tests/integration.sh table_click_cell`. 고친 뒤 세 구성 모두 같은 자리(±0px).
  - **바뀌기 전 줄 높이로 재던 경합** (G3, CI에서 `table_click_cell` "72 → 52", 이 컨테이너에서 가끔 "72 → 55"): 클릭 → 마크 이동 →
    HIGH_IDLE 다시 칠하기(격자 → 원문 태그) 다음, GtkTextView가 바뀐 줄 높이를 다시 재는 것은 자기 유휴 처리(first_validate)나
    크기 배정(`size_allocate` → `validate_onscreen`)에서다. `restore_anchor`는 프레임 시계 `layout` 신호에 먼저 붙어 있어 창(GtkRoot)의
    크기 배정보다 **앞서** 불렸고, 유휴 처리보다 프레임이 먼저 오면 줄 높이가 격자 상태 그대로(받침 줄 94px, 접힌 줄 2px)였다.
    그래서 누른 행을 `y=98`로 재 38px 스크롤하려 했고, 원문 문서는 그만큼 스크롤할 수 없어 26px에서 멈춰 행이 20px 위로 올라갔다
    (`LMP_LOG_LINE_Y`로 본 그 프레임도 겹친 줄로 그려짐). 글꼴 구성에 관계없이 생기고, 부하를 걸면 G2 전(b157bef)에도 20회 중 7~10회 실패했다.
    고침: `restore_anchor`를 `layout` 신호에 **뒤에**(`connect_after`) 붙이고, 고정할 줄을 기억할 때 `queue_allocate`로 그 프레임에
    TextView가 크기 배정(=화면 줄 검증)을 받게 한다. 이제 늘 검증이 끝난 줄 높이로 잰다. 여백은 여전히 스크롤 신호 밖(레이아웃 단계, 접기는 유휴)에서만 바꾼다.
  - **화면 위에서 시작하는 표 줄을 미리 재기** (격자 아래 빈칸 수정): 커서 줄이 든 표가 화면 위에서 시작하면 `restore_anchor`가 재기 전에
    표 첫 줄부터 커서 줄까지 한 화면씩 스크롤해(다음 걸음은 화면 아래 끝에 걸친 줄의 시작, 그 줄이 화면을 통째로 덮으면 그 끝: 걸음 두 번마다
    줄을 하나 이상 지나므로 걸음 수를 그 사이 줄 수의 두 배로 묶는다. 전에는 64번으로 묶어 70단어 칸의 199행 표에서 누른 행이 84px, 한 화면씩만
    걸어 원문 행 하나가 한 화면보다 높은 150단어 칸에서 108px 밀렸다. 아직 안 잰 줄의 끝(추정 높이)으로 건너뛰면 그 사이 줄이 나중에 재어지며
    `table_click_big`이 72~144px 밀렸다) GTK가 그 줄들을 지금 다시 재게 한다 (스크롤 `value_changed` → 화면 검증,
    위에서 아래로라 재는 줄이 늘 첫 문단 아래). 그 뒤 최종 자리로 스크롤하므로 중간 자리는 그려지지 않는다. 이유: GTK는 화면 맨 위 줄(첫 문단:
    스크롤 값 자리, 즉 보이는 맨 위 + `top_margin` 12px의 줄)부터 한 화면만 바로 다시 재고, 그 위 줄은 나중에 재며 첫 문단을 붙들어 두려고
    스크롤을 보정한다. GTK 4.14 `changed_handler`는 그 보정에서 `yoffset`(스크롤 값 − 위 여백)을 스크롤 값으로 그대로 넣어 위 여백만큼 화면이
    밀린다. 격자 행 자리를 줄마다 나눈 뒤(9절 "표 격자")에는 첫 문단이 받침 줄이 아니라 화면 맨 위 행이 되어, 표 아래쪽 행을 누르면 화면 위 표 줄이
    나중에 재어질 때마다 누른 행이 16px·12px씩 밀렸다 (그 전에는 첫 문단이 격자를 통째로 가진 받침 줄이라, 받침 줄 안 위치까지 한꺼번에 재어졌다).
  - 통합 테스트 `top_click_no_shift`, `table_click_cell`(누른 행이 ±2px 안에 남음), `table_click_big`(머리글 포함 200행 = `MAX_GRID_ROWS` 격자의
    아래쪽 행, D45 ①, 위 "한 번에 동기로 칠하는 줄 수 상한"), `table_click_tall`(칸마다 70단어·150단어로 감겨 원문이 아주 긴 200행 표의 아래쪽 행:
    누른 뒤 그린 프레임마다 ±2px, 걸음 수를 64번으로 묶던 빌드는 59 → 143).

#### 조합 중 (MD-R5)

- 조합 중(`preedit-changed`로 추적한 문자열이 비어 있지 않음)에는 다시 칠하기를 건너뛰고, 조합이 끝나면(빈 문자열) 다시 예약한다.
  조합이 시작될 때 다시 칠하기가 밀려 있으면(클릭 직후 바로 한글 입력) 한 번 칠해 커서 줄을 원문으로 만든 뒤 고정한다.
  예약이 idle이라, ibus가 "확정 + 새 조합"을 한 이벤트 안에서 보내도 그 사이에 칠하지 않는다.
  격자 편집 중(커서가 숨긴 표 원문 줄 위)이면 예외로 조합 중에도 칠한다 (D67, 21절 "격자 편집"의 조합).
- 조합 글자 모양: 밑줄은 입력기가 준 속성 그대로다 (GTK 4.14에는 TextView 조합 글자 스타일을 바꾸는 API·CSS 노드가 없다).
  **옅은 강조색 배경은 장식으로 그린다**: 커서 자리 글자 위치(조합 글자 시작) ~ `cursor_locations`의 강한 커서(조합 커서) x.
  조합 커서가 조합 글자 끝에 있다는 가정이다 (ibus-hangul은 그렇다). 조합 글자가 줄바꿈되면 배경을 그리지 않는다.
- GTK 기본 입력기(`Ctrl+Shift+U`)로만 확인했다 (통합 테스트 `preview_preedit`, 스크린샷). ibus-hangul은 실기기 §6.2 시나리오 7.

#### 블록 대체: 원문 줄을 접고 그 자리에 직접 그리기 (3단계 TBL-1, 다음 IMG-5)

커서 밖 블록의 원문을 숨기고 그 자리에 다른 것을 보인다. 버퍼에는 아무것도 넣지 않는다 (U+FFFC·child anchor·위젯 없음). 태그와 그리기뿐이다.

1. **순수 분석** (`preview.rs`): 대체할 블록은 `Unit`이고 `Unit::block`에 내용 번호가 있다 (표는 `Analysis::tables[번호]`).
   `resolve(줄, raw=false)`는 단위의 모든 줄을 줄 끝까지 `Hidden` + `Collapse`로 하고, 첫 줄(받침 줄)에 `Deco::Block { unit, key }`를 붙인다.
   `Collapse`는 줄 간격·줄바꿈 간격 0이라 접힌 줄은 각각 약 0.3px이다. `raw=true`이면 평소 원문 스타일(표는 `Style::Table` + 파이프 `Syntax`).
   `Analysis::block_unit_of(줄)`로 그 줄이 속한 대체 단위를 찾는다.
2. **표시물** (`ui/blocks.rs`): `trait BlockView { height(); draw(snap, x, y, &BlockColors); hit(x, y) -> (단위 안 줄, 바이트); line_y(단위 안 줄) }`.
   `BlockCache::get(analysis, unit, ctx, font_base, accent, avail)`가 단위 종류에 따라 만들고, `Table::key`와 쓸 수 있는 너비로 캐시한다
   (위쪽 줄이 늘고 줄어도 다시 만들지 않는다. 문서 전체를 훑은 뒤 `prune`으로 안 쓴 것을 버리고, 테마·글꼴이 바뀌면 `clear`).
3. **자리 잡기** (`ui/preview.rs`): 칠한 상태 `Painted { r: LineRender, block_h, pads }`. 받침 줄에 `pixels-above-lines = height()`인 태그를
   높이별 태그 묶음(`height_tags`, 이름 `lmp-blockh-N`)에서 꺼내 붙인다. 높이가 바뀌면(창 너비가 바뀌어 줄바꿈이 달라짐) 그 줄만 다시 칠한다.
4. **그리기**: `paint`(BelowText)가 보이는 받침 줄마다 `line_yrange(받침 줄).y`, x = 그 줄 시작의 `iter_location().x`에 `draw`.
5. **클릭** (MD-R6): 캡처 단계 `GestureClick`이 체크박스 다음으로 `block_at`을 본다. 블록 위면 `hit`으로 원문 위치를 얻어 `place_cursor` →
   이미지는 원문이 되고 화면 튐 보정이 누른 행을 그 자리에 둔다 (`line_y`). 표는 격자 그대로 그 칸을 편집한다 (21절 "격자 편집"). 로그 "블록 클릭 → 줄:바이트".
6. 원문이 바뀔 때마다 분석은 다시 하지만 표시물은 캐시에서 나오므로, 표 밖 편집은 표를 다시 재지 않는다.

**이미지 썸네일(IMG-5)**도 같은 방법이다 (`UnitKind::Image`, `ui/image_thumbs.rs`의 `ImageBlock`). 15절.
**긴 코드 블록 접기(MD-14)**도 같은 방법이다 (`UnitKind::CodeBlock`, `Analysis::fold_code`, `ui/blocks.rs`의 `FoldBar`). 단위 전체가 아니라
뒷부분(`Analysis::block_lines`)만 접는다. 20절.

장단점: 버퍼·저장·실행 취소·검색을 전혀 건드리지 않고 위젯 수명·위치 동기화가 없다. 대신 격자 안 글자는 스크린 리더에 드러나지 않고,
격자 편집의 캐럿·선택은 GTK가 아니라 우리가 그린다 (복사는 원문으로 됨, 21절). 접은 코드 블록의 가운데 줄은 `invisible`이라 GTK가 보이는 글자로 치지 않는다: 복사는 그 전에 다시 칠해 원문이 되게 했고,
스크린 리더에는 빠진다 (20절).

쓰지 말 것 — **child anchor(U+FFFC)**: 앵커를 넣고 빼는 것이 버퍼 편집이라 실행 취소 기록에 들어가거나(`begin_irreversible_action`이면 기록이 비워짐),
줄 안 위치 대응이 어긋나고, 복사 경로에 U+FFFC가 섞일 수 있다. `TextView::add_overlay` 위젯은 가능하지만 위쪽 줄 높이가 바뀔 때마다
`move_overlay`가 필요하고 클릭을 가로챈다.

#### 표 격자 (TBL-1·2, MD-8)

- 모델 (`table.rs`, 순수): pulldown-cmark 표 이벤트에서 `Table { aligns, rows: [Row { line, cells: [Cell { text, runs, src }] }], key }`.
  셀 글자는 화면에 보일 글자(기호 뺌)이고 `runs`가 굵게·기울임·취소선·코드·링크 구간과 원문 바이트 대응(`Cell::source_at`)을 갖는다.
  행의 칸이 모자라면 빈 칸을 채우고 그 칸은 줄 끝을 가리킨다. `key`는 캐시 열쇠.
  - **열쇠 = 표가 걸친 줄 전체 원문 + 행마다 줄 기준 위치** (`TableBuilder::finish`, F2 수정). 격자의 `hit`과 원문 칸 맞춤 여백은
    **줄 기준 바이트**를 캐시에서 그대로 다시 쓰므로, 열쇠가 같으면 그 위치도 같아야 한다. 예전 열쇠는 파서의 표 범위 원문(첫 줄의
    `|`부터)이라 첫 줄 들여쓰기·`> `가 빠졌다: 원문 표 첫 줄 앞에 공백을 치거나 접두만 다른 같은 표 두 개 사이를 오가면 한 바이트씩
    밀린 위치를 GTK에 넘겼다 (안전장치가 "줄 안 위치 보정"으로 막아 abort는 피했지만 위치가 틀림). 줄 번호는 열쇠에 넣지 않는다
    (위쪽 줄이 늘고 줄어도 다시 재지 않음). 단위 테스트 `table_key_includes_line_prefix`, 통합 테스트 `table_indent_first_line`,
    `table_twin_prefix`, `table_quoted`.
- 열 너비: 셀마다 `pango::Layout`(본문 글꼴 × 13/14, 머리글 굵게)로 **Pango가 잰 너비**를 쓴다 (글자 수로 세지 않음; 한글은 Noto Sans CJK에서
  힌팅으로 글자당 정수 px). 최소 너비는 공백으로 나눈 가장 넓은 단어(최대 6em; Pango 줄바꿈 탐침은 한글 음절 사이마다 끊을 수 있어 "이름"이 "이/름"이 되므로 쓰지 않음). `fit_columns(자연, 최소, 쓸 너비)`: 다 들어가면 자연 너비,
  아니면 최소 너비 + 남는 폭을 자연 너비 비율로 나눔. 그래도 넘치면 최소 너비로 두고 셀 안에서 글자 단위로도 줄바꿈(`WrapMode::WordChar`).
  긴 칸 안의 줄바꿈은 Pango(UAX #14) 규칙이라 한글 단어 가운데(음절 사이)에서도 끊긴다 (브라우저 기본 `word-break: normal`과 같음).
  쓸 너비 = 편집 영역 너비 − 왼쪽·오른쪽 여백. **창보다 넓은 표는 가로 스크롤 없이 셀 글자를 줄바꿈한다** (EDIT-5의 줄바꿈 원칙과 같게).
- 모양 (§4.7, 시안 Main/TableEdit/Dark): 셀 안쪽 여백 12×3px, 1px 테두리(`table_border` 색), 머리글 행 배경(`table_head_bg` 색), 정렬은 Pango 정렬로.
  위·아래 바깥 여백 6/4px. 다크 테마는 색 토큰만 바뀐다.
- **셀 인라인 코드 바탕** (MD-3): 격자는 글자 태그를 쓰지 않으므로 바탕을 직접 칠한다 (`paint_code`). 상자(`CellView::code_boxes`)는 열 너비를
  정한 뒤 한 번 재고, 화면 줄마다 하나다. 색은 본문 태그와 같은 반투명 `theme::code_tag_bg`라 머리글 행 배경 위에서도 그만큼 진해져 구분된다.
  반투명이라 겹치거나 벌어진 자리가 줄로 보이므로, 맞닿은 코드 조각(`\|`에서 나뉜 것)은 하나로 잇고(`code_ranges`) 상자 끝은 정수 px로 맞춘다.
  찾기 결과보다 먼저 칠한다. 격자 편집 중인 칸(원문 글자)에는 없다.
- **첫 줄 기준선**: 행의 칸마다 글자를 `CellView::dy`만큼 내려 첫 줄 기준선을 맞춘다. 코드만 있는 칸은 고정폭 글꼴이라 줄이 낮아, 칸 맨 위에 맞추면
  글자가 옆 칸보다 3px쯤 떠 보였다. 그리기·찾기 결과·캐럿·클릭 판정(`hit`)이 모두 `dy`를 더한 자리를 쓴다.
- **자리 나누기 (격자 아래 빈칸 없음)**: 격자는 받침 줄 맨 위부터 그리고, 자리(`pixels-above-lines`)는 표 줄마다 나눠 잡는다
  (`blocks::fold_pixels`, `BlockView::fold_px`). 줄 `rel`의 위가 격자 안 그 행의 y(`line_y`; 받침 줄은 격자 맨 위, 구분 줄은 머리글 아래
  경계라 다음 행은 2px 밀림)에 오고, 마지막 줄 끝이 격자 아래 끝(아래 바깥 여백 포함)에 오게 한다. 접은 줄은 `Hidden`(0.02배) 글자만으로도
  얼마간 높이를 차지하므로 줄마다 그만큼 뺀다.
  받침 줄은 `lmp-blockh-N`, 나머지 줄은 `lmp-foldh-N` 태그. 이미지 줄(줄 하나)은 받침 줄에 전부.
  - **접은 줄 높이는 줄마다 GTK 식으로 잰다** (`folded_heights`): GtkTextLayout은 줄 높이를 Pango 논리 높이의 반올림(`PANGO_PIXELS`,
    gtktextlayout.c `display->height`)으로 정한다. 0.02배 글자의 논리 높이는 글꼴·대체 글꼴·화면 배율에 따라 소수 px이라 줄마다 다르다
    (본문 14px·한글 글꼴·배율 1은 2px, 배율 2는 0px, 한글 없는 본문 글꼴(DejaVu Sans 등)은 한글 줄이 대체 글꼴 높이를 탄다). 그래서
    **TextView가 줄 배치에 쓰는 그 컨텍스트**(`gtk_text_view_get_ltr_context`)에 본문 글꼴(위젯 기본 컨텍스트의 CSS 글꼴: 창이 뜨기 전에는
    줄 배치 컨텍스트에 아직 CSS 글꼴이 없어 "Sans")을 얹어, 표 하나의 줄을 줄바꿈으로 이은 레이아웃 하나로 배치하고 줄(문단)마다 같은 식으로
    반올림하고, 표·이미지 열쇠별로 캐시한다 (줄마다 레이아웃을 만들어도 시간은 같았다: 표 50개 문서 첫 칠하기 약 10ms). 올림(`pixel_size`)으로 한 높이로 쓰던 첫 구현은 배율 2나 한글 없는 본문 글꼴에서 줄마다 1px 크게 잡아,
    200행 표 뒤 글이 격자 아래쪽을 약 200px 덮었다 (덮인 행은 누를 수 없음).
  - 배율이 높이에 들어가는 길: `gtk_widget_update_pango_context`는 배율이 1이면 글꼴 메트릭 힌팅을 켜고(`hint-metrics on`,
    글리프 위치 반올림) 1보다 크면 `gtk-hint-font-metrics` 설정을 따른다(기본 끔). 그래서 배율 1이냐 아니냐로 접은 줄 높이가 2px/0px로
    갈린다. GTK 4.14 TextView는 배율이 바뀌어도 자기 줄 배치 컨텍스트를 바로 고치지 않는다 (`gtk_text_view_update_pango_contexts`는
    CSS 글자 스타일·DPI·글꼴 설정이 바뀔 때만). 위젯 기본 컨텍스트로 재면 창이 뜬 뒤 배율이 바뀔 때 GTK와 어긋났다 (배율 1 → 2에서 2행 표 8px 빈칸).
  - **다시 재기** (`remeasure`): 프레임 시계의 레이아웃 단계마다(`attach_anchor`, GTK가 스타일을 갱신하고 크기를 배정한 뒤·그리기 전)
    잴 때의 두 컨텍스트(줄 배치용, 위젯 기본)의 주소·`serial`과 지금을 비교하고, 달라졌으면 높이에 드러나는 상태(`Metrics`: 글꼴 맵, 글리프
    위치 반올림, 본문 글꼴과 그 메트릭, 0.02배·원래 크기 시험 글자의 크기)를 다시 잰다. `serial`만 보면 창이 뜰 때마다(줄 배치 컨텍스트에 CSS
    글꼴이 들어감) 모든 격자를 버리고 다시 만들어, 표 50개 문서에서 첫 프레임 안에 17ms를 더 썼다. 상태가 같으면 `serial`만 새로 적고 끝이다.
    달라졌으면 접은 줄 높이·격자·이미지 자리·원문 표 여백을 버리고, 이미 칠한 블록 단위 줄을 그 자리에서 다시 칠한다(자리가 같은 줄은 태그를
    건드리지 않음). 그리고 `queue_allocate` + 레이아웃 단계 요청으로 같은 프레임 안에서 다시 배정받는다(프레임 시계는 레이아웃 단계를 요청이
    없을 때까지 최대 4번 되풀이, gdkframeclockidle.c). 그래서 바뀐 컨텍스트로 그리는 첫 프레임부터 자리가 맞다. 유휴 시간으로 미루지 않는다.
  - **화면이 밀리지 않게**: 다시 칠하기 전 화면 맨 위 줄과 그 위치를 커서 줄 고정(`anchor`)에 넣고(커서 줄 고정이 이미 걸려 있으면 그것),
    화면 위에서 다시 칠한 첫 줄을 `walk_from`에 둔다. 같은 처리기의 `restore_anchor`는 이번 단계에서는 건너뛰고(GTK가 바뀐 줄을 아직 재지
    않았다), 다음 레이아웃 단계에서 `walk_from`부터 위에서 아래로 걸어 재게 한 뒤 맨 위 줄을 제자리로 돌린다. 이것이 없으면 GTK가 화면 위
    줄을 나중에 잴 때마다 위 여백(12px)만큼 밀어, 배율·DPI·힌팅을 바꿀 때마다 화면 위에 200행 격자가 있으면 36px, 60행이면 12px 밀렸다.
    - 글꼴 지표가 바뀐 프레임(DPI 등)의 맨 위 줄은 **지난번 그린 화면의 것**(`painted_top`, 그릴 때 적음)이다. DPI가 바뀌면 GTK가 모든 줄을
      무효로 하고, 우리 처리기(`connect_after`)보다 먼저 도는 GtkRoot의 레이아웃 처리기가 화면 줄을 다시 재며(`changed_handler`) 화면을
      이미 밀어 놓는다. 지금 화면 맨 위를 잡던 빌드는 그 밀린 자리를 지켜 배율 2에서 DPI를 바꾸면 첫 프레임에 표 50개 문서 +8px, 5천 줄
      +19px, 2만 줄 +75px 밀렸다. 너비만 바뀐 프레임은 지금 화면 맨 위 줄(그사이 사용자가 스크롤했을 수 있다).
    - **걸음 시간 제한**: 한 프레임의 걸음(`walk`)이 24ms(`WALK_BUDGET`)를 넘으면 거기서 멈추고, 지금까지 잰 높이로 맨 위 줄을 맞춘 뒤
      고정을 다음 프레임에 이어 건다(`walk_next_frame`: 이어 갈 줄 `walk_resume`, 같은 프레임에서 되풀이되는 레이아웃 단계에는 쓰지 않게
      `walk_hold`에 프레임 번호, 그린 뒤 HIGH_IDLE에서 다음 프레임 레이아웃 요청). 그사이 GTK가 유휴 시간에 줄을 재며 화면을 밀어도 다음
      프레임은 그리기 전에 되돌린다. 배율 2에서 맨 위에 표가 있고 끝까지 내린 문서의 DPI 변경: 한 프레임 105ms(5천 줄)·388ms(2만 줄)
      멈추던 것이 프레임마다 약 28ms씩 나뉘고(2만 줄 약 16프레임), 모든 프레임에서 맨 위 줄이 그 자리(리뷰 시나리오 `rv_walk_cost`).
      걸음 시작 줄(`walk_from`)은 `restore_anchor`에 들어오자마자 가져간다(일찍 돌아가도 묵은 값이 다음 고정에 남지 않게).
    - **키로 커서를 옮긴 프레임**: 다시 잰 프레임에 커서 이동 키(`move-cursor`, `cursor_key`)가 왔으면 맨 위 줄을 되돌린 다음 커서가 화면 밖일 때 그 사이를 걸어 잰 뒤 최소한으로 스크롤해 보이게 한다
      (`reveal_cursor`, `scroll_mark_onscreen`과 같은 자리). GTK는 키를 처리할 때 커서 스크롤을 미뤄 두었다가 프레임 뒤 유휴 시간에 아직 안
      잰 줄(추정 높이)로 계산해, 배율을 바꾸고 50ms 안에 Ctrl+End를 누르면 끝 줄이 화면 아래 7,000~12,000px에 남았다(표 60행 × 5개).
      Ctrl+Home은 맨 위 줄 고정이 키 이동을 덮어 첫 줄이 화면 위 5,000px에 있었다.
      - 보이게 한 자리는 GTK가 그 키를 그대로 처리할 때와 같다(`_gtk_text_view_scroll_to_iter`, 여유 0): 커서가 화면 위였으면 커서 칸 위를
        보이는 영역 맨 위에(편집 영역 위 여백 12px와 줄 위 간격 1px가 가려져 Ctrl+Home 뒤 첫 줄 y=−1. 표 없는 문서에서도 GTK가 늘 이렇다),
        아래였으면 커서 칸 아래를 맨 아래에. 걸음이 남긴 자리(첫 줄 맨 위 = 스크롤 0, 첫 줄 y=12)를 그대로 두던 빌드는 키가 다시 잰 프레임에
        드느냐에 따라 Ctrl+Home 뒤 첫 줄이 12 또는 −1이라 CI에서 시험이 깨졌다.
      - 다시 잰 프레임 뒤 500ms(`FOLLOW_AFTER_REMEASURE`) 안에 온 커서 이동 키도 같이 한다: 다시 칠한 줄을 GTK가 유휴 시간에 다 재기 전이면
        GTK의 커서 스크롤(애니메이션)도 추정 높이로 목표를 잡아, 부하가 있을 때 배율 변경 직후 Ctrl+End의 끝 줄이 화면 아래 5,000px에 남았다
        (CPU 4개를 바쁘게 돌리면 5번에 3번).
      - 보이게 한 뒤에도 스크롤 값과 범위(`upper`)가 두 프레임 그대로일 때까지(`FOLLOW_STABLE`, 길어도 2.5초 `FOLLOW_MAX`) 프레임마다 커서를
        다시 보이게 한다(`follow_track`): 남은 줄을 GTK가 재며 화면 고정 보정(위 여백 12px + 바뀐 높이)으로 밀면 커서가 이미 문서 끝인데
        Ctrl+End를 누른 때 끝 줄이 200 → 212로 내려갔다. 3프레임(`FOLLOW_FRAMES`)만 보던 빌드는 표 50개 문서(2,400줄)에서 GTK가 그 뒤에도
        위쪽 원문 표 줄을 재며 프레임마다 약 96px씩 밀어 Shift+Ctrl+End 1.5초 뒤 끝 줄이 392~524였다(지금 200, 격자 전 빌드 10,513).
        Ctrl+End → Ctrl+A → →도 같다(476 → 200). 휠·막대로 멈추는 것은 아래와 같다.
      - **따라가기를 시작·멈추는 조건**: 커서 이동 키로만 시작한다. 입력·클릭·선택 끌기·IME로 커서가 움직인 것은 GTK에 맡긴다(앞 버전은 커서
        위치가 바뀐 것만 봐서, 그 뒤 3프레임 안에 휠로 커서를 화면 밖으로 내리면 되돌렸다). 휠·터치패드(`EventControllerScroll`, 잡기 단계)나
        스크롤 막대를 누르면 그만둔다. PageUp/PageDown은 GTK가 한 쪽 움직이는 애니메이션이 멈춘 뒤(스크롤 값이 두 프레임 같을 때, 600ms까지)
        한 번 본다(`settle`: 중간에 고치면 애니메이션과 싸워 86px 고쳤다). 창이 뜨기 전에는 하지 않고, `reveal_cursor`는 프레임마다 한 번까지
        (`revealed_frame`).
      - **창이 검게 남던 결함**(8b3fc90): 아직 그리지 않았을 때의 커서 위치를 −1로 두어 첫 프레임의 레이아웃 단계마다 "커서가 움직였다"가 참이었고,
        창이 뜰 때 너비가 짐작과 달라 다시 칠한 직후라 따라가기가 레이아웃 단계마다 돌았다. 그 프레임에는 스크롤이 수렴하지 않아(46 → 140 →
        234 → 9,291) GDK가 레이아웃을 4번 되풀이한 뒤 포기했고("layout continuously requested, giving up after 4 tries", "Trying to snapshot
        GtkApplicationWindow … without a current allocation"), 창은 크기를 바꿀 때까지 그려지지 않았다. 스크롤 막대가 늘 보이는 설정
        (GNOME "스크롤 막대 항상 표시", `Gtk/OverlayScrolling 0`)에서 막대가 15px를 차지해 짐작(590)과 실제(575)가 달라지면 첫 화면에 다시
        감기는 표가 있는 긴 문서에서 10번에 10번. a945edb는 같은 원인으로 창이 93px 내려간 채 떴다. 통합 `table_grid_startup_scrollbar`.
      - **선택을 늘리는 키**(Shift+Ctrl+End): 선택이 표들을 덮으면 모두 원문이 되어 줄 높이가 바뀌는데, GTK는 바뀌기 전 높이로 커서에 스크롤해
        커서가 화면 아래 약 8,000px에 남았다(격자 전 빌드부터). 칠하기(`render`)가 키로 옮긴 커서(`keyed_render`)가 화면 밖인데 커서 줄이나
        그 위의 블록 단위(표·이미지)가 격자 ↔ 원문으로 바뀐 것을 보면 따라가기를 건다. 같은 문서에서 끝 줄 y=200 (Shift 없는 Ctrl+End와 같음).
        블록 단위가 안 바뀌면 GTK 스크롤 그대로다: 원문 줄 범위가 바뀌기만 하면 걸던 빌드(5f880f5)는 표가 없는 문서에서도 화면 밖으로 가는
        키(맨 위 줄 ↑, Ctrl+Home·End, PageUp/Down)마다 GTK의 부드러운 스크롤(약 280ms) 대신 한 프레임에 뛰었고, 첫 줄이 제목이면 Ctrl+Home
        뒤 첫 줄이 GTK의 −26 대신 −1이었다. 통합 `table_grid_plain_keys`(표 없는 문서: "커서 보이게" 로그 없음, 같은 키는 같은 자리).
  - **너비가 바뀔 때**: 같은 레이아웃 단계에서 화면에 보이는(화면 아래 끝보다 위에서 시작하는) 블록 단위만 지금 다시 칠하고 위와 같이
    화면 맨 위 줄을 지킨다. 격자는 그릴 때 새 너비로 다시 만들어지므로, 다시 훑기(`resweep`, 유휴)를 기다리면 그사이 1~3프레임은
    격자와 줄 자리가 어긋났다(격자 아래가 −420~+2,820px). 화면 위에 줄바꿈되는 표가 있으면 너비를 바꿀 때마다 12px씩 밀리던 것도 없어졌다.
    받침 줄을 다시 칠할 때 그 표의 자리 전체(`Painted.slots`)가 바뀌었으면 표의 다른 줄도 한꺼번에 다시 칠한다(`regrid`; 받침 줄 자리 = 머리글
    행만 보면 본문 행이 다시 감길 때 놓쳤다). 화면 아래 밖에서 시작하는 단위와 화면 밖 나머지 줄은 다시 훑기가 칠한다.
    창 크기를 끄는 동안 드는 시간은 보이는 격자를 새 너비로 만드는 것이 거의 전부다(줄바꿈되는 199행 × 3열 표 프레임마다 약 55~60ms).
    고치기 전 빌드도 같은 격자를 그리기(`snapshot`)에서 만들었다: 리뷰 시나리오 `rv_resize_storm`에서 격자 만들기 12번·약 5.3초 동안
    프레임 175개(고치기 전)와 11~12번·180개(지금)로 같다.
  - **창이 처음 뜰 때 너비**: 첫 칠하기(창이 뜨기 전, 너비 0)는 `ViewOpts::width_hint`(`ui/mod.rs`: 창 기본 너비, 합성 관리자가 없으면
    GTK 기본 테마 `window.solid-csd`의 안쪽 여백 4px + 테두리 1px 양쪽을 뺌)로 격자를 만들고, 레이아웃 단계 너비 비교·그리기의 너비 비교도
    그 값에서 시작한다. 짐작이 맞으면 창이 뜰 때 아무것도 다시 만들지 않는다(로그에 "너비 N: 보이는 블록 줄" 없음). 틀리면(다른 테마,
    창 관리자가 크기를 바꿈) 위 너비 경로가 첫 프레임 안에서 고친다. 너비 제한 없이 만든 격자를 창이 뜰 때 다시 만들던 빌드는 첫 화면에
    줄바꿈되는 표가 있으면 첫 프레임이 늦었다(120행 +18ms, 199행 × 3열 +37ms).
    첫 프레임 (main 기준 중앙값, Xvfb·cairo, 5번씩 번갈아; 리뷰 문서 `notable`·`t50`·`wraptop`·`wraptop199`):

    | 문서 | 표 격자 전(base) | 3174fcc | 지금 |
    |---|---|---|---|
    | 표 없는 2,000줄 | 173.3ms | 171.3ms | 175.1ms |
    | 표 50개 (2,400줄) | 197.6ms | 208.7ms | 212.5ms |
    | 첫 화면에 줄바꿈되는 120행 표 | 157.7ms | 167.0ms | 147.5ms |
    | 첫 화면에 줄바꿈되는 199행 × 3열 표 | 220.0ms | 249.4ms | 201.1ms |

    표 50개 문서의 +12~15ms는 접은 줄 높이를 줄마다 재는 값이다(D49에서 받아들임). 줄바꿈되는 표는 창이 뜨기 전 첫 칠하기("프리뷰:")가
    제한된 너비로 감느라 더 걸리지만, 창이 뜬 뒤 다시 만들지 않아 첫 프레임은 빨라졌다.
  - **창이 뜨기 전 배율** (첫 칠하기는 창이 뜨기 전, D43 ⑫): `gtk_widget_get_scale_factor`는 실현 전이면 최상위 창, 그것도 없으면
    모니터 0의 배율을 돌려준다. X11(Xvfb 포함)은 배율이 디스플레이 전체 값(`GDK_SCALE` 또는 XSETTINGS `Gdk/WindowScalingFactor`)이라
    첫 칠하기 때 이미 맞다: 로그로 확인, 배율 2에서 접은 줄 높이(0px)는 창이 뜨기 전 첫 칠하기에서 한 번 재고 창이 뜰 때 다시 재지 않으며
    처음 그린 프레임의 빈칸 0. Wayland(GTK 4.14)는
    서피스를 만들 때 모니터 0의 정수 배율로 시작하고(gdksurface-wayland.c `constructed`), 실제 배율은 합성기가 창을 모니터에 놓은 뒤
    보낸다(mutter 46: `wp_fractional_scale_v1.preferred_scale`·`wl_surface.preferred_buffer_scale`, 창의 가장 높은 배율 모니터 기준).
    모니터가 하나이거나 모두 같은 배율이면 처음 추정이 맞아 다시 잴 일이 없다. 배율이 다른 모니터 여럿에서 모니터 0이 아닌 곳에 뜨면
    GTK 자신도 첫 프레임을 추정 배율로 그린 뒤 다시 그리는데, 그때도 위 컨텍스트 비교가 그 다시 그리는 프레임 전에 맞춘다. 실제 Wayland는
    여기서 확인하지 못했다 (통합 테스트는 X11).
  - 통합: `table_grid_gap`(2행 표는 처음 그린 프레임의 빈칸도 봄, 시작할 때 다시 재지 않음), `table_grid_scale_live`(xsettingsd로 창이 뜬 뒤
    배율 1 → 2 → 1, 바뀐 뒤 그린 모든 프레임에서 빈칸 −1~2px이고 화면 위에 200행 격자가 있어도 맨 위 글 줄이 ±2px. 위젯 기본 컨텍스트로
    재던 빌드는 8px, 맨 위 줄을 지키지 않던 빌드는 36px), `table_grid_scale_keys`(배율을 바꾸지 않고 누른 Ctrl+End·Ctrl+Home 자리를 기준으로,
    배율을 바꾸자마자(지연 0)와 30ms 뒤 Ctrl+End·Ctrl+Home 자리가 기준 ±1px. 고치기 전 빌드는 끝 줄 y=9,218, 앞 버전 시험은 첫 줄 y=12를
    바랐는데, 키가 다시 잰 프레임 뒤에 들면 GTK 자리(−1)라 CI에서 깨졌다), `table_grid_resize`(너비 420 → 900 → 500, 바뀐 뒤 모든 프레임에서 빈칸 −1~2px,
    표가 화면 위일 때 맨 위 글 줄 ±2px).
  - 다시 재기가 보는 `Metrics`에는 글꼴 맵의 변경 번호(`pango_font_map_get_serial`)도 들어 있어 시험 글자 밖의 글꼴 구성 변경도 잡는다.
    창이 뜰 때는 바뀌지 않는다(`table_grid_gap`의 "시작할 때 다시 재지 않음").
  - `width_hint` 확인(QA): 합성 없는 X11 590, 합성 X11(xcompmgr, openbox 있이·없이) 600, `GDK_SCALE=2` 502(=512 − 10), 기본 테마
    Default-dark·Default-hc에서 실제 편집 영역 너비와 같다. 틀리는 것: 스크롤 막대가 늘 보이는 설정(575, 막대 15px. 환경 변수
    `GTK_OVERLAY_SCROLLING=0`은 GTK가 따르지 않고 설정만 따른다) — 그때는 창이 뜰 때 보이는 표를 다시 만든다(첫 프레임에 그만큼 더 듦).
    확인하지 못한 것: Wayland, 다른 GTK4 테마. DPI 변경은 Xvfb + xsettingsd(`Xft/DPI`)로만 봤다.
  - 통합 테스트는 lmp 로그(`LMP_LOG`)에 GLib 경고(`도메인-WARNING **:`·`-CRITICAL **:`, 도메인은 Gtk·Gdk·Gsk·GdkPixbuf·GLib-GIO 등 무엇이든,
    도메인 없는 `WARNING **:`도)나 `CRITICAL`이 있으면 실패로 센다(lmp는 GLib 경고를 로그로 보내 stderr 검사가 보지 못했다). 중간에 로그를
    비우는 테스트 6곳은 비우기 전에 같은 검사를 한다(`log_clean`). 뺀 것은 셋이다: D-Bus 세션 버스가 없을 때 GTK가 시작하며 내는
    "Unable to acquire session bus"와 같은 까닭으로 파일 고르기 창이 GSettings를 dconf에 쓰지 못하는 "dconf-WARNING … failed to commit
    changes to dconf: … dbus-launch"(모든 도메인을 보게 되며 처음 잡힘, 파일·이미지 고르기 창을 여는 테스트 8개), 그리고 스크롤 막대 부품을 배정 전에 그리는 "Trying to snapshot GtkGizmo … without a current allocation"
    (격자 전 빌드부터 난다. 짧은 문서가 한 화면을 넘을 때 — `table_bytes_unchanged`·`table_twin_prefix`·`write_fail_rollback`·
    `syntax_big_insert` — 뿐 아니라 보통 이동에서도: 막대가 늘 보일 때 Ctrl+Home 뒤 휠, 줄바꿈되는 표를 화살표로 지나기, 표 많은 문서에서
    Shift+Ctrl+End, Ctrl+A. 원인은 아래 "알려진 한계").
  - 전에는 자리를 받침 줄에만 잡아 접은 줄이 격자 아래에 줄마다 2px씩 빈칸으로 남았다: 200행 표 402px, 2행 표 8px (통합 `table_grid_gap`:
    다음 줄 위 − 격자 아래가 −1~2px 안, 고치기 전 402px. 배율 1·2와 DejaVu Sans 본문에서 본다: 높이를 올림으로 잡던 빌드는 뒤 둘에서 −201px). 받침 줄 자리만 줄이면(접은 줄을 격자 아래쪽 2N px에 겹치게) 화면 맨 위가 그 띠에
    있을 때 GTK의 첫 문단(9절 "커서·클릭" 화면 튐 보정)이 행과 상관없는 접은 줄이 되어 `table_click_big`이 1,300px 밀렸다. 줄마다 나누면 격자 위
    한 점의 `line_at_y`가 그 행의 줄이라 첫 문단도 화면 맨 위 행이다.
  - `invisible`로 접은 줄을 0px로 만드는 방법은 쓰지 않았다: GTK는 높이 0인 줄을 커서 이동에서 건너뛰어(`gtk_text_layout_move_iter_to_previous_line`)
    표 아래에서 ↑를 누르면 마지막 행이 아니라 받침 줄(머리글)로 간다. 줄 높이 배율(`line-height`)로 줄여도 0px이 되면 같다.
    접은 코드 블록(20절)은 가운데 줄에 쓰되 마지막 줄(닫는 펜스)은 남겨 ↑가 거기로 간다.
  - 보이는 영역 맨 위가 받침 줄이 아닌 표 줄이면 그리기(`paint`)는 받침 줄부터 훑는다 (격자를 그리는 장식은 받침 줄에만 있다).
- 원문 ↔ 격자 전환: 선택이 표 밖까지 걸치면 표 전체가 원문이다 (다른 여러 줄 단위와 같음). 커서·선택이 표 안에만 있으면 격자 그대로
  칸을 편집한다 (21절 "격자 편집", D66). 리스트 항목 안 표는 커서가 들어가면 원문이다 (`table_edit::editable`).
- **아주 큰 표 (D32)**: 200행(머리글 포함, 구분 줄 빼고) 또는 셀(행 × 열) 4,000개를 넘으면(`table::too_big`) 표 모델을 만들지 않는다.
  단위(`UnitKind::Table`)는 남고 `block`이 없어서 `resolve`가 커서 밖에서도 원문 모양(고정폭 + 파이프 기호 색)으로 칠하고,
  원문 칸 맞춤(TBL-3)도 재지 않는다 (셀마다 Pango 측정이라 표 크기에 비례해 느려지므로). 단위 테스트 `huge_table_stays_raw`, `too_big_limits`.
  `PERF_BIGTABLE=1 tests/perf.sh` (2,000줄 문서 끝에 300행 × 6열 28KB 표 붙여넣기, 이 컨테이너): 다시 칠하기 p95 — 붙여넣기 7.2ms,
  표 밑 입력 6.8ms, 표 안 입력 5.6ms, 표 위로 나간 뒤 입력 7.0ms (한 번 19.3ms). 같은 측정을 D32 전 빌드로 하면 붙여넣기 34.2ms,
  표 안 입력 p95 23.7ms(칸 맞춤 다시 재기), 표 위 입력 p95 47.5ms(격자).
- GFM 규칙 그대로라 주의할 점 (테스트·문서 작성 때): 표 바로 다음 줄을 빈 줄 없이 쓰면 그 줄도 표 행이 된다 (lazy row).
  리스트 항목 바로 다음 줄에 빈 줄 없이 쓴 표는 pulldown-cmark가 표로 보지 않는다 (원문 그대로 보임).

#### 원문 표 칸 맞춤 (TBL-3)

원문 상태에서 같은 열의 `|`가 세로로 맞게, 칸 글자 뒤에 **글자 간격(letter-spacing) 태그**(`lmp-pad-N`, 늘릴 px별 묶음)를 붙인다. 바이트는 그대로다.
칸마다 고정폭 글꼴로 Pango가 잰 너비 중 열 최대에 맞춘다 (`table::raw_pads`, `Preview::measure_raw_pads`, `Table::key`별 캐시 `raw_pads`).
Pango는 글자 간격을 글자 앞뒤로 반씩 나눠 주므로 여백은 칸 끝 공백에 주고, 구분 줄(`---`)은 대시마다 고르게 나눠 점선처럼 끊겨 보이지 않게 했다.
TBL-4(실제 텍스트를 맞추는 명령)는 하지 않았다.

#### 굵게 + 취소선 (결함 B1)

GTK 4.14.5 + Pango 1.52.1에서 굵은 한글 구간 가운데에 취소선 속성이 있고 그 뒤에 글자가 더 있으면 취소선이 그려지지 않는다 (`pango-view`로도 재현:
Pango 버그). 그래서 `Strike` 태그는 속성 없이 표시만 하고, `paint_above`(AboveText 층)가 화면 줄마다 취소선 구간을 직접 긋는다:
글꼴 메트릭의 `strikethrough_position`·`thickness`를 쓰고 제목 크기 비율을 곱한다. 격자 셀의 취소선도 같은 방법으로 직접 긋는다.
통합 테스트 `strike_bold`(화면 픽셀).

#### 알려진 한계

- 글자 자리 계산은 GTK 레이아웃을 묻는다. 장식이 많은 화면에서 그리기 비용이 조금 늘지만 보이는 줄만 훑는다.
- 리스트 항목이 줄바꿈될 때 둘째 화면 줄의 내어쓰기(hanging indent)는 없다.
- 격자 안 글자는 스크린 리더에 원문 줄이 접힌 상태로 남는다 (격자 편집 중인 칸도 같음).
- 원문 표의 칸 맞춤은 줄바꿈이 생길 만큼 긴 행에서는 맞지 않을 수 있다 (줄바꿈된 줄은 그대로).
- 표에서 커서를 옮겨 원문↔격자가 바뀌며 커서 줄 위치 고정이 아래 여백을 늘리는 프레임에 `Gtk-WARNING Trying to snapshot GtkGizmo … without a
  current allocation`이 한 번 나올 수 있다 (G2 L12 조사, 고치지 않음). 경고의 위젯은 스크롤 막대의 `trough`(GtkGizmo ← GtkRange ← GtkScrollbar ←
  GtkScrolledWindow, gdb로 확인). G2 때는 같은 프레임에 "gdk-frame-clock: layout continuously requested, giving up after 4 tries"도 났는데
  (`apply_pending_scroll`이 같은 프레임에 레이아웃을 거듭 요청), G3에서 스크롤 범위를 바로 넓히게 바꿔 그 경고는 없어졌다. trough 경고는 남는다
  (창의 크기 배정 뒤 레이아웃 단계에서 조정값 범위가 바뀌는 순서). 화면·바이트에는 영향이 없다. QA는 격자 전 빌드에서도 보통 이동 중에
  봤다: 막대가 늘 보일 때 Ctrl+Home 뒤 휠, 줄바꿈되는 표를 화살표로 지나기, 표 많은 문서에서 Shift+Ctrl+End, Ctrl+A.

### 10. 설정 파일 (CFG-1/2/4, SET-3/5, HIST-7)

- 위치 `$XDG_CONFIG_HOME/lmp/config.toml` (`paths::config_file`). 파일이 없거나 일부만 있으면 나머지는 기본값. 편집 창은 파일을 만들지 않는다.
- 모양 (전부 선택):

  ```toml
  [appearance]
  theme = "system"          # system | light | dark  (--theme가 이긴다)
  font = "Noto Sans CJK KR" # 본문 글꼴. 비우면 기본 목록(theme::BODY_FONTS)
  mono_font = ""            # 고정폭. 비우면 theme::MONO_FONTS
  font_size = 14            # 10~28. 프리뷰 제목·코드는 비율 태그라 같이 커진다
  syntax_highlight = true   # 코드 블록 문법 강조 (SYN-3, 16절)
  fold_code_lines = 30      # 긴 코드 블록 접기 기준 내용 줄 수. 0 끔, 10~1000 (MD-14, 20절)
  [window]
  width = 600               # 360~7680
  height = 320              # 200~4320
  remember_size = true      # WIN-9
  [editing]
  list_continuation = true
  path_complete = true      # `@` 경로 자동 완성 (EDIT-10, 19절)
  indent = "spaces-2"       # spaces-2 | spaces-4 | tab  (정수 2·4도 받음)
  [shortcuts]
  save_and_close = "Ctrl+Enter"
  discard_and_close = "Shift+Esc"
  open_history = "Ctrl+R"
  insert_file = "Ctrl+O"    # FILE-1
  [history]
  enabled = true            # 꺼도 저장 실패·신호 종료는 남긴다 (D11)
  limit = 200               # 10~10000
  [images]
  keep_days = 7             # 1~365. 이미지 정리 (IMG-7, 15절)
  location = "cache"        # cache | project (IMG-9: 작업 폴더의 .lmp/images, 15절)
  [files]
  insert = "content"        # content | path (FILE-3, 17절)
  max_bytes = 262144        # 1024~16777216
  max_lines = 5000          # 10~1000000
  ```

- 읽기는 `config::load` (실측 약 0.1ms, `toml_edit` 파서). 잘못된 값은 그 키만 기본값으로 두고 `Warning`을 모은다. 문법 오류면 전부 기본값 +
  "N번째 줄 문법 오류". 단축키(저장 닫기·버리고 닫기·기록 열기·파일 넣기) 중 겹치는 것이 있으면 모두 기본값 (D22). 편집 창은 이것을 **안내 줄 경고 상태**로 보여 준다 (요구사항에 방법이 없어 정함).
- 쓰기는 `config::write_field` 하나뿐이다: 매번 파일을 **다시 읽어** `toml_edit::DocumentMut`에서 그 키만 바꾼다 (값 뒤 주석·키 순서·다른 주석 보존).
  임시 파일 + `rename`으로 원자적으로 쓰고, 심볼릭 링크면 링크 대상에 쓰고, 권한 비트를 유지한다. 문법 오류인 파일은 덮어쓰지 않는다 (설정 창에 오류 표시).
- 단축키 규칙은 `shortcut.rs`: 표기 `Ctrl+Alt+Shift+Super+키`. `Shortcuts::check`가 다른 동작과 겹침, `reserved_reason`이 Esc 단독(한글 입력기),
  수식키 없는 글자, 편집 단축키(Ctrl+Z/Y/C/X/V/A, Ctrl+Shift+U 등), Alt+F4 등을 막는다. 키 이벤트 → `Shortcut`은 `ui/keys.rs`
  (`translate_key`로 Shift 안 누른 keyval을 얻어 `Shift+Enter`와 `Shift+Return`을 같게 본다).
  수식키는 `keys::effective_mods`로 본다: X11에서 Alt 키에 함께 잡히는 Meta(`META_MASK`)는 Alt와 같이 오면 버리고, 혼자 오면 Super로 본다 (D32,
  그러지 않으면 `Alt+X`가 `Alt+Super+X`가 되어 `Alt+↑` 등이 듣지 않음). `Alt+↑↓`(HIST-9) 비교도 같은 함수. 단위 테스트 `alt_with_meta_is_not_super`.
- 창 크기 기억은 `$XDG_STATE_HOME/lmp/window-size`(`WxH`)에 닫을 때 쓴다.
  최대화·전체 화면이거나 처음 크기와 같으면 쓰지 않는다. 위치는 기억하지 않는다.

#### 열린 편집 창에 바로 반영 (SET-7, D64)

- 편집 창은 뜰 때 설정 파일을 `gio::File::monitor_file`로 지켜본다 (`Editor::watch_config`). `write_field`는 임시 파일 + `rename`이라
  한 번 저장에 `Deleted`·`Created`·`ChangesDoneHint`처럼 신호가 여럿 온다: 100ms(`CONFIG_RELOAD_DELAY`) 안의 신호를 몰아 한 번 읽는다.
  설정 파일이 심볼릭 링크면 링크 대상 자리도 지켜본다 (`write_atomic`은 링크 대상 폴더에 쓴다). 폴더가 아직 없으면 GLib이 몇 초마다
  다시 확인하므로, 창이 다시 활성화될 때(`is-active`, 설정 창을 닫고 돌아올 때)도 한 번 읽는다. 로그 "설정 파일 신호: …".
- `Editor::reload_config`: 다시 읽은 `Config`가 지금 값과 같으면 아무것도 하지 않는다. 다르면 `apply_config`가 달라진 값만 반영하고
  "설정 다시 읽어 반영함 (Nms)"를 남긴다 (실측 약 25ms, 대부분 CSS 다시 만들기). 문법 오류 등 `Loaded::error`면 지금 설정을 그대로 두고
  안내 줄 경고 "설정 파일을 읽지 못해 바뀐 설정을 반영하지 않았어요 (…)". 잘못된 값 경고(`Loaded::notice`)도 다시 읽을 때마다 바꾸거나 내린다
  (`config_notice`, 첫 프레임 뒤 확인 전이면 그 확인이 지금 값을 건다). 편집 창은 설정 파일에 쓰지 않는다.
- 반영 방법:
  - 테마: `Appearance::set_choice` (명령줄 `--theme`이 있으면 그대로). 시작할 때 시스템 따라가기가 아니었으면 "시스템"으로 바꿀 때
    포털 감시를 띄워 붙인다 (`Appearance::attach_portal`, `Editor::portal`이 살려 둔다).
  - 글꼴·글자 크기: `theme::set_fonts` → `Appearance::refresh`(CSS 다시 만들기, `connect_changed` 처리기가 팔레트도 다시 줌) → 편집 영역 줄 간격
    (`set_line_spacing`) → `Preview::reconfigure`. 본문 글꼴·크기는 CSS가 바꾸고, Pango 컨텍스트가 바뀐 프레임에 `remeasure`가 격자·접은 줄 높이를
    다시 잰다 (9절). 고정폭 글꼴은 CSS가 아니라 태그(`set_family`)라 `reconfigure`가 고정폭 태그 6개를 바꾸고 글꼴에 매인 캐시(격자·접은 줄 높이·
    원문 표 여백·이미지 자리·`font_base`)를 버린다. 기록 패널이 있으면 그 미리 보기도 (`HistoryPanel::reconfigure`).
  - 문법 강조·긴 코드 블록 접기: `syntax::set_enabled`, `Preview::reconfigure`(토큰 캐시를 버리고 `syntax_on`·`fold_code`를 바꿈).
    `reconfigure`는 글을 고친 것처럼 `text_dirty`로 다시 분석·칠한다: 결과가 달라진 줄만 태그를 다시 붙이고(9절 비교), 보이는 곳 밖은 유휴 시간에 훑는다.
  - 리스트 이어쓰기·들여쓰기: `EditState`의 `Cell`. 리스트 이어쓰기 처리기는 늘 붙여 두고 처리기 안에서 본다.
  - `@` 경로 자동 완성: 끄면 `PathComplete::set_enabled(false)`(목록을 닫고 더 열지 않음), 꺼진 채 시작했으면 처음 켤 때 붙인다 (마크다운 문서만).
  - 단축키: 키 처리는 `Editor::config`를 바로 본다. 안내 줄 칩(`HintBar::set_shortcuts`)과 기록·파일 버튼 툴팁을 바꾼다.
  - 파일 넣기 방식·한도, 이미지 저장 위치: `ImageInput::set_options` (진행 중인 작업은 시작할 때 값). 저장 위치가 바뀌면 기록 메타데이터에 남길 이미지 폴더를 더한다
    (`Session::add_history_image_dir`, 예전 폴더도 남김).
  - 기록 남기기·보관 개수: `Session::set_history_enabled`(다시 켜면 복구 초안을 다시 씀)·`set_history_limit`.
  - 다음 실행부터: 기본 창 크기(열린 창 크기는 바꾸지 않음), 업데이트 확인(첫 화면 뒤 한 번), 이미지 보관 기간(시작할 때 정리). 마지막 크기 기억은 닫을 때 지금 값을 본다.
- 통합 테스트: `settings_live`(설정 창으로 테마·글자 크기·리스트 이어쓰기 → 편집 창 로그·바탕 픽셀·입력), `settings_live_file`(파일을 `mv`로 바꿔 넣어
  단축키·들여쓰기, 이어서 그 자리 덮어쓰기로 문법 오류 → 경고·설정 유지).

### 11. 설정 창 (SET-1~8)

- `lmp --settings` → `ui::settings::run`. 편집 창과 같은 실행 파일, 다른 `GtkApplication`(NON_UNIQUE, prgname `lmp`). 600×580 고정 크기.
  상단 바 `CenterBox`: 아이콘+"설정" | [일반|편집|보관] | ✕. 아래는 `GtkStack`(`vhomogeneous=false`)과 바닥줄(설정 파일 경로 + [파일 열기] + 저장 상태).
- 일반 탭: 모양(테마·본문 글꼴·고정폭 글꼴·글자 크기·코드 블록 문법 강조) | 창. 문법 강조 스위치는 M4-A에서 모양의 마지막 줄로 넣었다
  (그래서 창 섹션 줄이 51px 내려감: 통합 테스트 `settings_window`의 "마지막 크기 기억" 좌표 475).
- 바꾸는 즉시 `write_field`. 테마는 그 창에도 바로 적용 (`Appearance::set_choice`). 열린 편집 창은 파일 감시로 따라온다 (10절 "열린 편집 창에 바로 반영").
- 상단 바 ✕(`button.lmp-set-close`)는 배경을 `background` 단축 속성으로 칠한다. `background-color`만 쓰면 GTK 테마가 버튼에 까는 배경 그림
  (`background-image`)이 위를 덮어, 시스템 GTK 테마가 다크면 라이트 테마에서도 버튼이 어둡게 남았다 (통합 테스트 `settings_close_theme`:
  `GTK_THEME=Adwaita:dark` + 라이트에서 ✕ 바탕 픽셀이 `nav_bg`). 글꼴 목록은 창을 띄운 뒤 채운다 (한글 '가'를 가진 글꼴만, 약 30ms).
  너비·높이 칸은 범위 안일 때만 저장하고, 포커스를 잃으면 저장된 값으로 되돌린다.
- 단축키 캡처: [변경] → 창 캡처 단계 키 컨트롤러가 다음 조합을 받는다. 거부하면 이유를 그 줄에 빨갛게. [취소]는 원래 값.
- `center-new-windows`: `gio::SettingsSchemaSource`로 `org.gnome.mutter` 스키마를 먼저 찾고(없으면 "확인할 수 없음", `Settings::new`는 스키마가 없으면 abort하므로),
  켜짐/꺼짐 + [명령 복사].
- 보관: 기록 스위치, 개수 −/+ (100 미만 ±10, 이상 ±50), 기록·이미지 폴더 열기(없으면 0700으로 만든 뒤 `gio::AppInfo::launch_default_for_uri_async`),
  이미지 저장 위치 드롭다운(IMG-9, 이 줄 때문에 보관 페이지가 창보다 18px 길어 굴려야 [모두 지우기]가 다 보임: `settings_clear_all`이 굴린 뒤 누름),
  이미지 보관 기간 드롭다운, [모두 지우기] (`gtk::AlertDialog`, 기본·취소 = [취소]) → `storage::clear_all` (기록 폴더 파일 전부 + 이미지 폴더).
- 편집 창의 설정 버튼(SET-2): `ui/launch.rs`의 `spawn_settings`. `pre_exec`에서 한 번 더 fork하고 `setsid` → 손자가 `lmp --settings`를 exec,
  중간 프로세스는 바로 끝나고 편집기가 그것만 거둔다. stdin/stdout/stderr는 `/dev/null`. 편집기의 자식도, 같은 세션도 아니므로
  편집기가 끝나도 살아 있고, 파이프 모드에서 출력 파이프를 물지 않는다 (통합 테스트 `settings_button_detached`, `settings_button_pipe`).
  Wayland면 `XDG_ACTIVATION_TOKEN`을 넘긴다 (포커스 이동 허락).
- **설정 창은 하나만** (3단계, `single.rs`): GTK 초기화 전에 `$XDG_RUNTIME_DIR/lmp/`(없으면 `임시폴더/lmp-<uid>`, 0700·본인 소유 확인)의
  `settings.lock`을 `flock`(비차단)으로 잡는다.
  - 잡으면 주인: 남은 `settings.sock`이 있으면 지우고(죽은 프로세스가 남긴 것, 로그 "남은 설정 창 소켓을 지움") 새로 `bind`·`listen`한다.
    GLib 메인 루프에서 소켓을 보다가(`unix_fd_add_local`) `present [토큰]\n`을 받으면 창을 앞으로 올리고 `ok\n`을 답한다.
    Wayland에서 토큰이 오면 `set_startup_id(토큰)` 뒤 `present()` (xdg-activation으로 포커스 허락).
    받은 연결 읽기는 메인 루프를 오래 막지 않는다: `accept` 한 번에 모두 합쳐 100ms 안에서만 읽고(연결마다 남은 시간을 읽기 시간 제한으로),
    8개까지, 줄은 256바이트까지 (연결만 하고 보내지 않는 상대가 있어도 창이 멈추지 않음, 단위 테스트 `silent_client_does_not_block_accept`).
  - 못 잡으면 이미 떠 있다: 소켓에 연결해(최대 2초 재시도) `present`를 보내고 답을 받으면 종료 코드 0으로 바로 끝난다 (창을 만들지 않음).
  - 잠금은 프로세스가 끝나면 커널이 푼다 (kill -9여도). 정상 종료·SIGTERM/SIGINT/SIGHUP이면 소켓 파일도 지운다.
  - 폴더가 내 것이 아니거나, 심볼릭 링크거나, 권한이 정확히 0700이 아니면 고치지 않고 소켓 기능을 쓰지 않는다 (로그만 남기고 그냥 띄움.
    다른 사람이 소켓·잠금 파일을 바꿔치기할 수 있으므로). 디렉터리를 쓸 수 없는 등 다른 오류도 막지 않고 창을 띄운다.
  - app_id·WM_CLASS는 그대로 `lmp`, 편집 창은 이 장치를 쓰지 않으므로 여러 개 뜬다 (INT-2). 통합 테스트 `settings_single`, `settings_button_once`.

### 12. 안내 줄 상태와 시작 뒤 확인 (CFG-4, WIN-11)

- `ui/hintbar.rs`: 우선순위 **잠깐 알림(IMG-6, 15절) > 오류 > 기록 패널(HIST-5, 14절) > 찾기(EDIT-9, 18절) > 경고(노랑) > 정보(파랑, 두 줄: 문구 + 명령 + [명령 복사], 명령이 없으면 문구만, D47) > 기본(단축키 칩)**
  (D36, 순수 함수 `hintbar::pick_state`, 단위 테스트 `hintbar::tests::priority`).
  칩 글자는 설정의 단축키. 상태 이름(로그 "안내 줄 상태: …")은 `notice`/`error`/`panel`/`find`/`warning`/`info`/`default`.
  잠깐 알림은 방금 한 동작의 결과라 몇 초 동안 오류 위에도 보이고, 사라지면 그 아래 상태(오류가 걸려 있으면 오류, 패널이 열려 있으면 패널 안내)로 돌아간다.
  예전에는 오류가 맨 위라 저장 실패가 한 번 뜨면 그 뒤 모든 알림이 가려졌다 (G2, L4). 저장 실패 오류는 패널보다 위(패널 위에서도 [다시 시도]가 보이게).
  오류는 닫기 저장(다시 시도 포함)이 성공하면 `HintBar::clear_error`로 내린다 (D36).
  기록 패널이 열린 동안은 잠깐 알림의 `Ctrl+Z 되돌리기` 칩을 숨긴다 (그때 `Ctrl+Z`는 검색 칸으로 간다).
  잠깐 알림에 동작 버튼을 하나 둘 수 있다 (`HintBar::flash_with_action` + `flash_action` 버튼, M4-B "너무 커요 · [경로만 넣기]", 경고 색 `lmp-flash-btn`).
  경고는 쌓이고 먼저 온 것을 보인다. `remove_warning`으로 내릴 수 있다 (복구 안내, 6a절).
- 기본 상태 왼쪽 칸 "마크다운 · N줄 · M자 (선택 K자)" (WIN-7, D60): 문구는 순수 모듈 `counts.rs`의 `count_variants`(긴 것부터,
  마지막 수가 1만 이상이면 `선택 1.2만자`처럼 만 단위로 줄인 단계를 하나 더, 단위 테스트 `counts::tests`), 글자 세기 규칙은
  `counts::text_chars`(줄바꿈 `\n`·`\r`을 뺀 char 수). 천 단위 쉼표 `counts::group_thousands`는 파일 넣기 알림도 쓴다.
  편집 창(`ui/mod.rs` `attach_counts`)은 줄바꿈 글자 수(`Breaks`)를 시작할 때 원문에서 한 번 세고, 그 뒤로는 `insert-text`·`delete-range`의
  기본 처리 전에 넣는 글·지우는 범위만 보고 더하고 뺀다. 그래서 그 뒤 `changed`에서 `char_count() - 줄바꿈`으로 바로 맞는 값이 나온다.
  선택 글자 수는 `mark-set`·`has-selection`이 바뀐 뒤, 그리고 선택이 있는 채 글이 바뀐 뒤(여러 줄 `Tab` 들여쓰기는 선택 표지를 옮기지 않음) 50ms에 한 번 센다.
  `HintBar::fit_counts`는 칸에 줄 수 있는 너비(안내 줄 내용 너비 − `default_box`에서 칸 말고 나머지의 자연 너비)에 들어가는 가장 긴 문구를 고르고,
  줄인 문구면 툴팁에 전체 문구를 둔다. 배치 전이나 다른 상태가 보이는 동안은 긴 문구를 넣어 둔다(첫 프레임부터 값이 맞게, `get_visible`로 판단).
  창이 뜬 뒤, 창 표면의 `layout`에서 너비가 바뀐 뒤(크기 조절·최대화·타일. `default-width`는 타일·최대화에서 안 바뀌고, `layout`은 프레임마다 오므로 지난 너비와 비교, 높은 우선순위 idle 한 번으로 몰아서), 단축키 칩이 바뀐 뒤,
  기본 상태로 돌아올 때(상자 표시를 다 바꾼 뒤) 다시 고른다. 칸은 최소 너비(`COUNT_MIN_CHARS`) + 말줄임이라 창을 넓히지 않는다. 툴팁은 `set_has_tooltip`만 바꾸고 글은 `query-tooltip`에서 만든다:
  `set_tooltip_text`는 같은 글이어도 툴팁을 다시 물어(X 왕복), 툴팁이 떠 있으면 툴팁 창 배치 → `layout` → 다시 고르기가 끝없이 돌았다.
  `set_has_tooltip(false)`는 떠 있는 툴팁을 내리지 않으므로 끌 때만 `trigger_tooltip_query`를 한 번 부른다. 칸 글이 키마다 바뀌어 안내 줄을 다시 배치하며 X 왕복이 조금 늘지만(키당 약 12번) 입력 지연에는 드러나지 않는다.
  로그: "안내 줄 글자 수: 12줄 · 340자 (선택 25자)"(값이 바뀔 때), "안내 줄 글자 수 칸: N (보이는 문구)"(줄인 정도가 바뀔 때, 그래도 넘치면 끝에 " 말줄임"). 테스트 `t_char_count*`.
- 첫 프레임의 `after-paint` 뒤 낮은 우선순위 idle에서 `run_checks` (실측 1ms 미만, 첫 프레임을 늦추지 않는다):
  1. 한글 글꼴: 본문 글꼴 fontset에서 '가'를 가진 글꼴이 있는지 (`ui/checks.rs`). 없으면 경고.
     **경고 문구에 영어를 앞에 둔 이유**: 한글 글꼴이 없으면 한글 문구가 두부(□)로 보이기 때문이다.
  2. 설정 파일 경고 (위 10번).
  3. 복구 초안 옮기기 (6a절, D30). 하나라도 옮겼으면 경고.
  4. GNOME Wayland(`XDG_CURRENT_DESKTOP`에 GNOME)에서만 `center-new-windows`를 보고 꺼져 있으면 정보 상태.
  5. (`run_checks` 다음) 3시간에 한 번 업데이트 확인을 백그라운드로 시작 (UPD-5, "업데이트" 절).
- 디버그 스위치 `LMP_CHECK_CENTER=1`: GNOME Wayland가 아니어도 4를 한다 (테스트용).

### 13. X11 배치 (WIN-1 X11, WIN-2, §6.3)

- `ui/x11.rs`. `gdk4-x11`로 `X11Display`/`X11Monitor::workarea()`를 얻고, 포인터 위치(`XQueryPointer`)와 창 이동(`XMoveWindow`)만 Xlib를 직접 부른다 (NFR-9, 새 크레이트 없음).
- 포인터가 있는 모니터(없으면 가장 가까운 것)의 작업 영역 가운데. 기본 크기가 작업 영역보다 크면 줄인다 (WIN-2). 창 실현(realize, 매핑 전)과 매핑 뒤 idle에서 두 번 옮긴다
  (창 관리자가 매핑 때 자리를 다시 잡는 경우 대비).
- Wayland에서는 위치를 절대 주지 않는다 (D7). 크기만 가장 작은 모니터 크기에 맞춰 줄인다 (작업 영역은 Wayland GDK에서 알 수 없음).
- 한계: 창 관리자가 `_GTK_WORKAREAS`를 주지 않으면 GDK는 `_NET_WORKAREA`를 **주 모니터에만** 적용한다. 다른 모니터에서는 모니터 전체 영역 가운데가 된다.
- 다중 모니터 확인: Xvfb는 출력(output)이 하나라 GDK 모니터가 하나뿐이다. Xorg + dummy 드라이버(`xserver-xorg-video-dummy`, 출력 DUMMY0~15)로
  `xrandr --addmode DUMMY1 1920x1080; xrandr --output DUMMY0 --mode 1920x1080 --pos 0x0 --output DUMMY1 --mode 1920x1080 --pos 1920x0` 해서 확인했다.
  포인터 (500,…) → (660,380), (2500,…) → (2580,380). openbox(위쪽 여백 40)에서 주 모니터 작업 영역 y=40 → (660,400). 자동 테스트에는 넣지 않았다.
- Xvfb 메모: 마지막 클라이언트가 끊기면 서버가 초기화되어 `xdotool mousemove`·`xrandr --setmonitor`가 사라진다. 손으로 실험할 때는 `-noreset`.

### 14. 기록 패널 (HIST-3~6, HIST-8, HIST-9)

- 구조: `ui/mod.rs`가 편집 영역(`ScrolledWindow`)과 패널을 `GtkStack`("edit"/"history")에 넣고 바꿔 보인다. 패널 위젯은
  **처음 열 때 만든다** (`Editor::panel()`, 약 수 ms). 시작할 때는 패널도 기록도 만들거나 읽지 않는다 (HIST-8, 아래 시작 시간 표).
- 열기/닫기: 설정 단축키(기본 `Ctrl+R`, `Action::OpenHistory`)와 상단 바 기록 버튼이 `toggle_history`. 열려 있는 동안 버튼에
  `lmp-active`(라이트 `#e3edfb` 바탕 + 아이콘 `#1a5fb4`, 시안 History), 툴팁 "기록 닫기 (Ctrl+R)". 편집 영역에서 조합 중이었으면 먼저 확정한다.
  닫으면 읽은 기록을 버리고 편집 영역에 포커스.
- 키 (HIST-5): 창 **캡처 단계** 처리기(`panel_or_nav_key`)가 단축키 다음으로 본다. 패널이 열려 있으면 수식키 없는 `↑`/`↓`는 목록 이동,
  `Enter`(Return/KP_Enter/ISO_Enter)는 커서 위치에 넣기. 검색 창(`GtkText`)보다 먼저 받으므로 검색 창에 포커스가 있어도 목록이 움직인다.
  `Esc`는 받지 않는다 (GtkText도 Esc에 동작이 없음: 패널이 닫히지 않고 검색어도 그대로, 통합 테스트 `hist_escape_noop`).
  `Ctrl+Enter`·`Shift+Esc`·✕·창 닫기·신호는 그대로 편집 중인 문서(숨은 편집 버퍼)를 저장·버린다.
  목록·미리 보기·버튼은 포커스를 받지 않아(`can_focus=false`) 포커스는 늘 검색 창에 있다. 행을 누르면 고르고, 두 번 누르면 넣기.
- 검색 (HIST-3): `history_index::Query` — 소문자로 바꿔 공백으로 나눈 낱말이 제목+본문에 **모두** 들어 있으면 맞음 (부분 문자열).
  검색 창의 **조합 중 글자도 붙여서** 찾는다 (`preedit-changed`): ibus-hangul에서 마지막 음절을 조합 중이어도 결과가 맞고 `↑↓`·`Enter`가 그 결과에서 동작한다.
  **조합 중 `Enter`는 넣지 않고 입력기에 넘긴다** (F2, `HistoryPanel::composing`): 입력기가 확정하고 검색어가 확정된 글자로 바뀐다. 조합이 없을 때
  `Enter`만 넣기다 (그래서 조합 중이면 Enter를 두 번: 확정 + 넣기). 예전에는 캡처 단계에서 넣기가 먼저 일어나 조합 중 글자가 버려졌다.
  통합 테스트 `hist_search_preedit_enter`(GTK 기본 입력기 `Ctrl+Shift+U`로 조합). ibus-hangul이 확정 뒤 Enter를 다시 넘기더라도 검색 창 `activate`에는 아무것도 붙어 있지 않다. 실기기 확인은 §6.2 시나리오 8.
  소문자 사본은 처음 검색할 때 만든다 (1,000개에 약 13ms 한 번).
- **패널이 열린 동안 붙여넣기·이미지 버튼** (F2에서 정함, 통합 테스트 `hist_paste_in_panel`): `Ctrl+V`는 포커스가 있는 검색 창(GtkText)이 받는다.
  클립보드에 글자가 있으면 검색어로 붙는다(GtkText 기본). 글자 없이 그림·파일만 있으면 **숨은 편집 문서에 넣지 않고** 안내 줄 잠깐 알림
  "기록 패널에서는 이미지를 넣을 수 없어요. 패널을 닫고 넣으세요."(`PANEL_IMAGE_NOTICE`, 경고 색)만 보이고 검색 창 기본 처리도 막는다
  (`stop_signal_emission_by_name("paste-clipboard")`. 막지 않으면 GtkText가 PNG 바이트를 글자로 읽어 `\u{89}PNG…`를 검색어로 붙였다).
  글자도 그림도 없으면 아무 일도 없다. 상단 바 이미지 버튼도 패널이 열린 동안은 같은 안내만 하고 파일 선택 창을 띄우지 않는다.
  끌어다 놓기는 패널이 열린 동안 편집 영역이 숨어 있으므로 받지 않는다.
- 제목 (HIST-3 "첫 제목 또는 첫 줄"): **문서가 제목으로 시작하면 그 제목, 아니면 첫 블록의 첫 줄** (`title_of`). 문서 중간의 제목은 쓰지 않는다
  (`요청\n\n## 규칙` → "요청"). 마크다운 기호는 빼고, 120자에서 자른다. git 메시지 파일 이름이면 `#` 주석 줄을 건너뛴다.
  pulldown-cmark는 문서 전체 블록 구조를 먼저 만들므로 첫 블록(첫 빈 줄까지, 최대 1KB)만 넣는다.
- 목록: `GtkListView` + `gio::ListStore<BoxedAnyObject(행 번호)>`. 행 = ★(고정) + 제목(13px, 고른 행은 굵게) / 메타 줄(11px)
  "고정 · 12월 2일 · 저장 · 이미지 1". 정렬은 고정 먼저, 그 안과 나머지는 최신순(id 순).
  - 시각 문구 (`when_short`/`when_long`, 지역 시간대는 `glib::DateTime`): 오늘 "오늘 오후 2:32", 어제 "어제"(미리 보기는 "어제 오후 3:10"),
    올해 "12월 14일"(미리 보기 "12월 14일 오전 9:05"), 다른 해 "2025년 12월 14일". 오전 12시 = 0시, 오후 12시 = 정오.
  - 성능: GtkListView는 크기가 정해지기 전(숨은 Stack 쪽)에 넣은 행을 모두 위젯으로 만들고, 그 뒤에도 앞뒤로 200개 가까이 만들어 둔다
    (200개에 약 40ms). 그래서 **열 때 12행만 넣고 나머지는 유휴 시간에 24행씩 넣는다** (`FIRST_BATCH`, `LOAD_CHUNK`).
    다시 거를 때는 행마다 미리 만든 **같은 객체**를 넘겨 위젯을 재사용하고, 결과가 0개면 모델은 그대로 두고 빈 상태 화면만 보인다
    (모델을 비우면 위젯을 다 버렸다 다시 만든다). 로그 "기록 행 위젯 N개 만듦", "기록 목록 나머지 넣기 끝".
- 미리 보기: 라이브 프리뷰(`ui/preview.rs`)를 `Preview::attach_with(.., ViewOpts { margin: 12, read_only: true, font_scale: 12.5/14, compact: true })`로
  재사용한다. `read_only`면 원문 줄이 없고(모두 렌더링) 클릭으로 바꾸지 않으며, `compact`면 제목 15/13.5/13px(본문 12.5px 기준), 빈 줄은 0.45배 높이.
  위 메타 줄 "오늘 오후 2:32 · claude-prompt-8f3a.md · 저장함"(파일 이름이 없으면 "표준 출력"). 모드는 늘 마크다운(git 메시지 주석 표시는 안 함).
- 넣기 (HIST-4): `Item::insert_text` = BOM 떼고 줄바꿈을 `\n`으로. 편집 문서가 CRLF 파일이면 저장할 때 `document::encode`가 CRLF로 바꾼다
  (통합 테스트 `hist_insert_button`). 커서 위치에 넣기는 선택 영역이 있으면 그것을 바꾼다. `begin_user_action`으로 묶어 실행 취소 한 번에 되돌아가고
  (`EditState::suppress`로 리스트 이어쓰기가 끼지 않음), 패널을 닫고 커서를 넣은 글 끝에 둔다. 파일을 못 읽어 편집을 막은 상태면 버튼이 꺼진다.
- 고정 (HIST-6): [☆]가 `set_pinned`로 바로 쓰고, 목록을 다시 정렬해 같은 항목을 고른 채 둔다. 고정이면 채운 별(`#c88800`), 툴팁 "고정 풀기".
- 빈 상태: 기록 없음 "아직 기록이 없습니다", 검색 결과 없음 "맞는 기록이 없습니다 / ‘검색어’ — 다른 낱말로 찾아 보세요.",
  기록 꺼짐(`[history] enabled = false`)이고 남은 기록이 없으면 "기록이 꺼져 있습니다" + [설정 열기], 남은 기록(저장 실패·신호 종료, D11)이 있으면
  목록 위에 파란 안내 줄 "기록이 꺼져 있습니다. 저장 실패·신호 종료 때만 남깁니다." + [설정 열기]. [설정 열기]는 설정 버튼과 같은 `launch::spawn_settings`.
- 안내 줄 (§4.7): 패널이 열린 동안 "기록 · 최근 N개까지"(설정 보관 개수) + `↑↓` 고르기 · `Enter` 넣기 · `Ctrl+R`(설정 단축키) 닫기.
  우선순위는 12절 (잠깐 알림 > 오류 > 기록 패널 > 경고 > 정보 > 기본).
- **이미지 작업과 패널 (D33, G2)**: 패널을 열면 `ImageInput::set_hold(true)` — 그동안 끝난 이미지 작업은 숨은 문서에 넣지 않고 쌓아 두었다가
  패널을 닫을 때(`set_hold(false)`) 넣는다 (로그 "기록 패널이 열려 있어 이미지 링크는 패널을 닫을 때 넣음", "쌓아 둔 이미지 작업 N개를 넣음").
  기록 [넣기]·[바꾸기]·`Enter`, `Alt+↑↓`는 문서를 통째로 바꾼 것으로 보고 `bump_generation`으로 세대를 올린다 (패널을 닫기 전에 올리므로 쌓아 둔 것도 해당).
  통합 테스트 `image_panel_defer`, `image_doc_replaced`.
- 다크 색(§4.7 "구현 단계에서 정함", `theme::DARK`): 패널 바탕 `#232327`, 선택 행 `#263852`(+ 왼쪽 강조색 2px), 선택 행 메타 `#b9cbe6`,
  고정 `#e5a50a`, 눌린 버튼 `#263852`/`#99c1f1`. 강조 버튼은 흰 글자 대비 4.5:1을 위해 다크에서도 `#1c71d8` 바탕.
- **HIST-9 `Alt+↑`/`Alt+↓`** (패널이 닫혀 있을 때, 조합 중이 아닐 때): 첫 `Alt+↑`에 기록 id 목록(고정과 상관없이 최신순)과 지금 문서를 기억하고,
  `Alt+↑`마다 하나 이전 기록으로 **문서 전체를 바꾼다** (셸 기록처럼). `Alt+↓`는 하나 다음, 가장 최근에서 한 번 더 내리면 처음 문서로.
  지금 문서와 같은 기록은 건너뛴다. 바꿀 때마다 실행 취소 한 단계. 그 사이 사용자가 고쳤으면 고친 문서에서 새로 시작한다. 초성 검색은 하지 않았다.
- 측정 (이 컨테이너, Xvfb, cairo, release. `PERF_HISTORY=N tests/perf.sh`, 키→프레임은 다음 프레임 대기 포함):

  | | 기록 200개 | 기록 1,000개 |
  |---|---|---|
  | 열기 (읽기 / 색인 / 목록) | 1.5 / 1.8 / 5.5ms | 6~8 / 7~10 / 5~7ms |
  | 열기 `Ctrl+R` → 패널을 그린 첫 프레임 | 중앙 27ms, 최대 41ms | 중앙 37ms, 최대 53ms |
  | 나머지 행 넣기 (유휴 시간, 입력을 막지 않음) | 약 85~145ms에 걸쳐 끝남 | 약 105~120ms |
  | 검색 입력 키→프레임 | 중앙 12ms (거르기 0.1ms) | 중앙 12~16ms, p95 56~59ms (첫 글자: 소문자 사본 만들기 + 결과가 크게 바뀔 때 행 다시 묶기 약 24ms) |
  | `↑`/`↓` 키→프레임 | 중앙 10ms, p95 17ms | 중앙 10~12ms, p95 17~19ms |

  메타만 먼저 읽고 본문을 나중에 읽는 방식은 쓰지 않았다 (1,000개 본문 전체 읽기가 6~8ms).

### 15. 이미지 (4b단계: IMG-1~7, MD-12)

IMG-8(큰 이미지 줄이기)은 P2라 하지 않았다. 프로젝트 폴더 저장(IMG-9)은 아래 "프로젝트 폴더에 저장".

#### 파일과 모듈

```
src/images.rs            순수: 파일 이름·링크 문자열·순번·넣을 글 모양·형식 판별(머리 바이트)·썸네일 크기 계산·용량 표시,
                         링크 대상 → 로컬 경로(file://·~/·상대 경로), 이미지 폴더 저장·복사(0700/0600), 정리와 보호 목록
src/preview.rs           (추가) UnitKind::Image, ImageRef, Analysis::image — 이미지만 있는 줄을 블록 대체 단위로
src/ui/image_decode.rs   디코딩 (작업 스레드): gdk-pixbuf, WebP는 libwebp를 dlopen
src/ui/image_thumbs.rs   썸네일 상태(대기·준비·없음)와 디코딩 대기열, ImageBlock(BlockView 구현), "이미지를 찾을 수 없음"
src/ui/image_input.rs    Ctrl+V 가로채기, 끌어다 놓기(GtkDropTarget), 파일 선택 창(GtkFileDialog), 링크 넣기, 안내 문장
src/ui/hintbar.rs        (추가) 잠깐 알림 flash/end_flash (+ Ctrl+Z 되돌리기 칩)
examples/clip_offer.rs   테스트용: 클립보드에 글자+그림+파일 목록을 같이 올림 (xclip은 한 형식만)
examples/drag_source.rs  테스트용: 파일을 끌어 오는 창 (파일 관리자 흉내)
```

기존 파일에서 고친 곳: `ui/mod.rs`(모듈 선언, `Editor.image_input`, 상단 바 이미지 버튼 반환, `attach_images`,
`run_checks`에서 정리 시작, `Preview::attach`에 문서 폴더 전달 → 합친 뒤 `ViewOpts::doc_dir`), `ui/preview.rs`(이미지 단위 분기, `Painted.note`,
`refresh_image`, 첫 그리기 뒤 디코딩 시작), `ui/blocks.rs`(`BlockColors.muted`), `ui/icons.rs`(`Icon::Saved`),
`theme.rs`(알림 CSS 두 규칙), `lib.rs`.

#### 넣기 (IMG-1·2·3·4·6)

- **붙여넣기 순서** (`ImageInput::on_paste`, TextView `paste-clipboard` 신호를 가로챔): 클립보드 형식에
  역직렬화 가능한 GType을 더해(`union_deserialize_types`) 본다.
  1. 파일 목록(`GdkFileList` = `text/uri-list` 등)이 있으면 읽어서 이미지 파일이 하나라도 있으면 복사해 넣는다
     (이미지가 아닌 파일은 빼고 안내). 이미지가 하나도 없고 글자도 있으면 글자를 붙여 넣는다 (경로 글자).
     파일 관리자는 경로 글자를 같이 넣는 일이 있어서 파일 목록을 글자보다 먼저 본다 (요구사항에 없던 순서, 결정).
  2. 글자가 있으면 GTK 기본 붙여넣기 (서식 없음, EDIT-8). 오피스 표 복사(글자+그림)는 글자 (IMG-1).
  3. 그림(`GdkTexture`)만 있으면 PNG로 저장해 넣는다.
- **저장**은 `gio::spawn_blocking`(작업 스레드)에서: 그림은 `Texture::save_to_png_bytes` 뒤 `images::save_png`,
  파일은 `images::copy_in`(내용으로 형식 판별, 확장자는 형식대로 `.png/.jpg/.gif/.webp`, 원본 권한과 상관없이 0600).
  이름은 `YYYYMMDD-HHMMSS-xxxx.ext`(지역 시각, `getrandom` 16비트), `O_EXCL`로 만들고 겹치면 다른 값으로 다시.
  폴더는 `paths::image_dir`(`$XDG_CACHE_HOME/lmp/images`), 없으면 0700으로 만들고 권한이 넓으면 0700으로 고친다.
  복사 대상 형식은 PNG·JPEG·GIF·WebP (그 밖은 "이미지 파일만 넣을 수 있어요" 경고 알림).
  클립보드 파일 목록·끌어다 놓기 경로는 `images::open_regular`로 연다 (G2, L11): `symlink_metadata`로 먼저 일반 파일(심볼릭 링크면 그 대상)인지 보고,
  `O_NONBLOCK`으로 연 핸들의 `fstat`이 일반 파일이고 미리 본 것과 같은 장치·inode인지 확인한 뒤 판별과 복사를 **그 핸들 하나로** 한다.
  FIFO·장치는 거절한다 (예전에는 FIFO를 열면 작업 스레드가 영원히 막혔고, 판별 뒤 경로를 다시 열어 그사이 바뀐 파일을 복사할 수 있었다).
  일반 이미지 파일을 가리키는 심볼릭 링크는 전처럼 받는다 (복사본은 일반 파일).
- **넣는 자리**: 요청한 때의 커서(끌어다 놓기는 놓은 자리)에 텍스트 마크를 만들어 두고, 저장이 끝나면 그 자리에
  넣는다. 마크와 함께 **세대 번호**를 담은 자리표(`Ticket`)를 둔다 (D33, G2): 문서를 통째로 바꾸면(기록 넣기·바꾸기·`Alt+↑↓`,
  `ImageInput::bump_generation`) 세대가 오르고, 세대가 다른 작업은 링크를 넣지 않고 잠깐 알림 "문서가 바뀌어서 이미지 링크를 넣지 않았어요"만 한다
  (예전에는 마크가 문서 맨 앞으로 밀려 링크가 엉뚱한 글 맨 위에 섞였다. 만든 파일은 링크가 없으므로 IMG-7 정리 규칙에 맡김).
  진행 중인 작업 수(`pending`, 클립보드 읽기부터; 파일 선택 창은 고른 뒤부터)는 닫기가 기다리는 데 쓴다 (5절). 패널이 열린 동안 끝난 작업은 14절. 썸네일이 보이도록 링크가 한 줄을 차지하게 한다: 커서 앞에 글자가 있으면 앞에 줄바꿈, 뒤에 글자가 있으면 뒤에
  줄바꿈 (`images::insertion`, 결정). 커서는 링크 끝 → 그 줄은 원문 링크로 보이고 Enter를 치면 썸네일이 된다 (시안 ImagePaste).
  여러 파일이면 한 줄에 하나씩. 설명은 `이미지 N` (`images::next_number`: 문서 안 이미지 수와 기존 `이미지 N`의 최댓값 중 큰 값 + 1).
- 링크는 절대 경로. 경로에 공백·괄호·`<>`가 있으면 `<...>`로 감싸고 안의 `<`·`>`·`\`는 역슬래시로 (pulldown-cmark로 되읽어 확인하는 단위 테스트).
- **실행 취소**: 넣기는 `begin_user_action`/`end_user_action` 하나 → `Ctrl+Z` 한 번에 링크(와 붙인 줄바꿈)만 지워진다.
  파일은 남는다 (IMG-7 정리 때). 버퍼 `undo` 신호에서 "되돌리기" 알림을 거둔다.
  GTK 실행 취소 기록(`GtkTextHistory`)은 넣기 바로 뒤에 친 글자를 앞 넣기와 한 단계로 합친다 (그러면 `Ctrl+Z` 한 번에
  링크와 친 글자가 같이 지워짐, 실측). 그래서 넣기를 "링크 + 공백 넣기 → 공백 지우기" 두 동작의 묶음으로 만들어 합쳐지지 않게 한다
  (바이트 결과는 같다). 통합 테스트 `image_undo`가 붙여넣기 → `x` → `Ctrl+Z`에서 링크가 남는지 본다.
- **안내 줄** (IMG-6): `HintBar::flash` — 우선순위는 12절 (잠깐 알림 > 오류 > 기록 패널 > 경고 > 정보 > 기본). 4초 뒤 `end_flash(세대)`.
  저장: 파란색 + 체크 아이콘 "이미지를 저장하고 링크를 넣었어요 · W×H · 용량" + `Ctrl+Z` 되돌리기 칩.
  여러 개면 "이미지 N개를 … · 합계 용량". 거절·실패는 노란색 경고 모양(칩 없음). 로그 "안내 줄 알림: …", 상태 이름 `notice`.
  저장 알림이 보이는 동안 상단 바 이미지 버튼에 `lmp-active`(기록 버튼과 같은 색: 라이트 `#e3edfb` 바탕 + `#1a5fb4` 아이콘, 다크 `#263852`/`#99c1f1`,
  시안 ImagePaste). `HintBar::set_done_watch`가 안내 줄 상태를 다시 정할 때마다 알린다 (거둘 때·Ctrl+Z·다른 알림이 덮을 때 함께 꺼짐).
  통합 테스트 `image_paste`가 버튼 자리 픽셀로 확인한다 (F2).
- **끌어다 놓기**: `GtkDropTarget`(타입 `GdkFileList`, `GdkTexture`, 캡처 단계, 복사). 글자 끌어다 놓기는 GTK 기본 그대로.
  놓은 자리가 글자 위가 아니면 그 줄 끝 (왼쪽 여백이면 줄 처음). 로그 "놓은 자리: (x, y) → 줄:글자".
- **이미지 버튼** (IMG-4): `GtkFileDialog::open_multiple`(PNG·JPEG·GIF·WebP 필터, 확인 단추 "넣기"). GTK 4.14는
  포털을 쓸 수 있으면(샌드박스 안, 또는 `GDK_DEBUG=portals`) xdg-desktop-portal FileChooser를, 아니면 GTK 자체 대화상자를 띄운다.
  어느 쪽이 뜨는지는 GTK가 정한다 (아래 "확인할 것").

#### 썸네일 (IMG-5, MD-12) — 9절 "블록 대체"의 이미지 종류

- **분석** (`preview.rs`): 문단 안에서 **줄 하나에 이미지 하나만** 있으면(앞뒤 공백만 허용) `UnitKind::Image` 단위(한 줄)가 되고
  `Unit::block`이 `Analysis::images` 번호다 (`ImageRef { url, alt, key }`, `key` = url·설명 해시). 글 가운데 이미지,
  인용 줄(`> ![]()`), 리스트 첫 줄(`- ![]()`), 한 줄에 둘, 표 칸, 코드 블록 안은 단위가 아니다 (원문 그대로).
  `[![a](b)](c)` 같은 링크 안 이미지도 아니다. 원문 상태에서는 `![`·`](`·`)`를 기호 색(`Syntax`), 그 사이 경로를
  `Style::LinkPath`(`Palette::link_path`: 라이트 `#3d3d45`, 다크 `#dcdce2`)로 칠한다 (`Builder::image_syntax`, 시안 ImagePaste, F2).
  시안 Dark에는 이미지 줄이 없어 다크 값은 Dark의 본문(`#e9e9ec`)보다 한 단계 흐린 kbd 글자색으로 정했다.
  커서 밖이면 줄 전체 `Hidden` + `Collapse` + `Deco::Block`.
- **상태** (`ImageThumbs`): 경로마다 `Pending` → `Ready(텍스처)` / `Missing`. 처음 물으면 대기열에 넣는다.
  디코딩은 **첫 그리기 뒤**(`Preview::paint` 첫 호출에서 LOW 우선순위 idle로 `start`) 하나씩 `gio::spawn_blocking`으로 한다
  (메인 루프의 async 반복 하나가 대기열을 비운다). 그릴 때 보이는 이미지 줄은 `promote`로 대기열 맨 앞에.
  끝나면 `on_ready(경로)` → `Preview::refresh_image`가 그 경로를 쓰는 이미지 줄만 `applied`를 비우고 다시 칠한다.
  로그 "썸네일 디코딩 시작", "썸네일: 경로 W×H 형식 (ms)", "썸네일 없음: 경로 (이유)", "썸네일 반영: …".
- **경로**: `images::local_path` — 절대 경로, `file://`(퍼센트 인코딩 풀기), `~/`, 상대 경로는 편집 중인 파일의 폴더 기준
  (파이프 모드면 작업 폴더). `http:`·`data:` 등 스킴이 있으면 썸네일을 만들지 않는다(원문 링크만, 안내도 없음).
  이미지 폴더 밖 경로도 읽기만 한다.
- **디코딩** (`image_decode::decode`): 형식은 머리 바이트로 판별. gdk-pixbuf `file_info`로 크기를 보고 필요하면
  `from_file_at_scale`로 바로 줄여 읽는다(JPEG는 축소 디코딩이 빠르다). EXIF 방향 적용. 크기는 높이 108 × 화면 배율(최대 3)까지.
  - Ubuntu 24.04 gdk-pixbuf 2.42.10: PNG·JPEG 내장, GIF 로더 있음(첫 프레임). **WebP 로더는 기본 설치에 없다**
    (`webp-pixbuf-loader` 꾸러미). 그래서 로더가 읽지 못하는 WebP는 `libwebp.so.7`을 `dlopen`해 `WebPDecodeRGBA`로 읽는다.
    libwebp7은 GTK4(libtiff6)가 이미 끌어오므로 새 의존성이 아니다. 움직이는 WebP는 이 경로로는 못 읽는다("찾을 수 없음").
    로더가 있으면 첫 프레임.
  - 결과 텍스처는 `gdk::Texture::for_pixbuf`(작업 스레드에서 만들어 넘김, Texture는 Send).
- **표시물** (`ImageBlock`): 그림 = `images::thumb_size(원본, 쓸 너비 − 2, 108)`(비율 유지, 키우지 않음) + 테두리 1px
  (`table_border` 색, 시안 `#d9d9de`) + 모서리 6px(`push_rounded_clip` + `append_scaled_texture` 삼선형 필터) + 바탕 `table_head_bg`.
  위·아래 여백 6/4px → 줄 자리 높이 = 그림 높이 + 2 + 10 (1280×720이면 120px). 그림 오른쪽 10px에 아래 맞춤 설명
  "설명 · W×H"(본문 × 11/14, 보조 색, 자리가 60px 미만이면 생략). `hit` = (0, 0) → 누르면 그 줄 처음으로 커서(MD-R6), 줄은 원문이 된다.
  캐시: (내용 값, 쓸 너비) → 표시물. 테마가 바뀌면 비운다. 창 너비가 바뀌면 다시 훑는다(넓은 그림).
- **찾을 수 없음**: 파일이 없거나 못 읽으면 커서 밖에서도 원문 결과(`resolve(줄, true)`)로 칠하고, 줄에 `lmp-img-note`
  태그(아래 여백 18px)를 붙여 그 자리에 "이미지를 찾을 수 없음"(11px 보조 색)을 쓴다. 커서 줄이어도 쓴다. 디코딩 중(`Pending`)에는
  원문 링크만 (안내 없음). 없던 파일은 3초가 지난 뒤 그 줄을 다시 칠할 때 다시 확인한다(그사이 깜박이지 않게 "없음" 유지).
- 버퍼는 건드리지 않는다 (U+FFFC 없음, 저장 바이트 그대로: 통합 테스트 `image_thumbnail`이 닫은 뒤 바이트 비교).

#### 정리 (IMG-7)

- 첫 프레임 뒤 `run_checks`(LOW idle)에서 `std::thread`로 `images::cleanup_with_protection`. 로그 "이미지 정리 (보관 N일): …".
- 대상: 이미지 폴더의 **lmp가 만든 이름**(`YYYYMMDD-HHMMSS-xxxx.png|jpg|gif|webp`, `is_our_file_name`)인 일반 파일 중
  수정 시각이 `images.keep_days`(기본 7일)보다 오래된 것. 다른 이름·폴더·심볼릭 링크는 건드리지 않는다 (결정).
- 보호: ① 고정한 기록(`HistoryStore::list` → `pinned` → `read`)의 원문에서 뽑은 이미지 링크 + 메타데이터 `images`
  (`pinned_history_images`, 기록 상대 경로는 그 기록 원래 파일의 폴더 기준), ② 지금 문서(정리 시작 때의 버퍼)가 참조하는 이미지.
  ③ 복구 초안 전부와 이번 실행에서 복구한 기록 (D33, G2: `draft::read_all`로 복구 전에 읽은 초안 원문 → `images::ProtectedText`, 상대 경로는 초안의
  원래 파일 폴더 기준. 정리는 복구 뒤에 시작). 예전에는 비정상 종료 초안이 참조하던 오래된 이미지를 복구 직후 정리가 지웠다.
  이미지 폴더 안 이름으로 비교한다(`names_in_dir` → `name_in_dir`, 기록 메타데이터 `images`와 같은 판정). `history.rs`는 고치지 않았다.
  `is_our_file_name`은 바이트 20 앞이 ASCII인지 본 뒤에 자른다 (`name.get(20..)`, G2 L5: 비ASCII 이름에서 패닉하던 것).
- 붙여넣은 뒤 `Ctrl+Z`로 링크를 지운 이미지는 그 실행에서는 최근 파일이라 남고, 보관 기간이 지난 뒤 다음 실행에서 지워진다.

#### 프로젝트 폴더에 저장 (IMG-9, D58)

- 설정 `[images] location = "cache" | "project"` (`config::Config::image_location`, `images::Location`, 기본 `cache`). 잘못된 값은
  다른 값처럼 경고 + 기본값. 설정 창 보관 › 이미지 맨 위 "저장 위치" 드롭다운 (캐시 폴더 / 프로젝트 폴더). 열린 편집 창에도 바로 (SET-7, 10절).
- 저장할 곳은 `images::SaveTarget { cache, project }`. 편집 창이 뜰 때 `image_input::save_target(location)`이
  `current_dir()`과 홈(`canonicalize`)으로 만든다 (파일 시스템은 건드리지 않음). `images::project_problem`(순수)이 작업 폴더가
  `/`이거나 홈 그 자체이거나 상대 경로이거나 이름이 UTF-8이 아니면(링크에 U+FFFD가 들어가므로) 이유를 돌려주고, 그러면 `project = Some(Err(이유))` → 늘 캐시. 로그 "이미지 저장 위치: project /x/.lmp/images",
  "이미지 저장 위치: cache …", "이미지 저장 위치: 캐시로 (작업 폴더가 홈 폴더) …".
- 저장은 작업 스레드에서 `SaveTarget::save(|폴더| …)`: `prepare_project_dir`가 `.lmp`가 없으면 옆 임시 폴더 `.lmp.tmp-<pid>-<xxxx>`(0700)에
  `.gitignore`(`*`)를 먼저 쓰고 `renameat2(RENAME_NOREPLACE)`로 `.lmp`로 바꿔 넣는다 (로그 "프로젝트 이미지 폴더를 만듦: …").
  그래서 `.gitignore` 없는 `.lmp`가 남지 않는다: 쓰다 실패하면(디스크 가득) 임시 폴더를 지우고 캐시로, 창 두 개가 동시에 처음 저장하면
  진 쪽(`EEXIST`)은 임시 폴더를 지우고 이긴 쪽의 `.lmp`를 쓴다. 파일 시스템이 `RENAME_NOREPLACE`를 모르면(EINVAL·ENOSYS, `rename_fallback`)
  있는지 본 뒤 `rename`. 프로세스(창)마다 첫 프로젝트 저장 때 한 번(`AtomicBool`), 작업 폴더에서 lmp가 만드는 이름 모양 그대로인(앞자리 0 없는 pid, 소문자 16진수 4자리) 임시 폴더 가운데 주인 프로세스가 없고(`kill(pid, 0)` = ESRCH) 수정 시각이 1시간(`STALE_TMP_AGE`) 넘게 지난 내 폴더를 지운다 (비정상 종료로 남은 것, 로그 "남은 임시 폴더를 지움"). `kill`은 같은 pid 공간 안에서만 뜻이 있어(NFS 홈, 호스트·컨테이너가 같이 마운트한 프로젝트) 다른 기계의 lmp가 만드는 중인 것을 지우지 않게 나이를 함께 본다. 시각이 미래면(시계 차이) 남긴다.
  `.lmp`와 `.lmp/images`는 `symlink_metadata`로 보고 `dir_trust`(순수)로 가른다: 심볼릭 링크·폴더 아님은 안 됨, 주인이 나면 됨,
  주인이 달라도 내가 root가 아니고 `mode & 0o022 == 0`이면 됨(주인을 마운트 옵션으로 정하는 sshfs·NFS all_squash·`uid=` vfat·CIFS에서는
  내가 만든 폴더도 주인이 달라 보인다. 남이 만든 폴더에 내가 쓰려면 보통 그 비트가 있어야 하므로 공유 `/tmp`의 남의 `.lmp`는 여전히 막힘),
  root는 남의 폴더를 쓰지 않음(컨테이너 안 root가 호스트 사용자의 폴더를 채우거나 지우지 않게). 안 되면 캐시로.
  저장과 정리(`cleanup_dirs`)가 같은 판정을 쓴다. 내 폴더일 때만 `.lmp/images`를 0700으로 맞춘다 (링크 대상·남의 폴더 권한은 바꾸지 않음).
  그 뒤 파일 만들기도 폴더를 다시 만지지 않는다: `SaveTarget::save`가 넘기는 `ImageDir`가 프로젝트면 `ready`라 `create_new`가 `ensure_dir`(chmod)를 건너뛴다.
  캐시 폴더(`ImageDir::ensure`)는 예전처럼 저장할 때 만들고 0700으로 맞춘다 (`save_png_to`·`copy_open_to`, `save_png`·`copy_open`은 캐시 방식).
  이미 있던 `.lmp`는 권한도 `.gitignore`도 건드리지 않는다. `.lmp`를 만들 수 없거나(자리에 파일, 권한) 그 안 저장이 실패하면
  캐시 폴더에 다시 저장하고 이유를 돌려준다 (로그 "이미지 저장 위치: 캐시로 (이유)"). `InvalidData`(이미지가 아님)는 다시 하지 않는다.
  `copy_open`은 처음으로 되감고 복사하므로 다시 해도 같은 내용이다. 그래서 `.lmp`는 이미지를 처음 저장할 때 생긴다 (창만 띄워서는 안 생김).
- 붙여넣기 그림(`save_png`), 파일 목록·끌어다 놓기·이미지 버튼·파일 넣기의 이미지(`copy_image` → `copy_open`) 모두 이 길 하나다.
  대신 캐시에 저장했으면 `JobResult.fallback` → `Summary.fallback` → 알림 끝에 " · 프로젝트 폴더에 쓸 수 없어 캐시 폴더에 저장했어요".
- 링크는 그대로 절대 경로(IMG-2)라 썸네일(`local_path`)은 바꿀 것이 없다. 기록 메타데이터(HIST-2): `HistoryStore::with_image_dir`를 두 번 불러
  캐시와 지금 프로젝트 이미지 폴더(`SaveTarget::project_dir`) 아래 링크를 담는다.
- 정리: `images::cleanup_dirs(target)` = 캐시 + (위치가 project이고 지금 작업 폴더의 `.lmp`와 `.lmp/images`가 `dir_trust`를 지날 때) 그 폴더.
  보호 목록은 `protected_paths`로 한 번 모으고 `cleanup_all`이 폴더마다 `names_in_dir`로 비교한다 (규칙은 IMG-7 그대로). 폴더와 `.gitignore`는 지우지 않는다.
  로그는 캐시가 예전 문구 "이미지 정리 (보관 N일): …", 프로젝트는 "이미지 정리 (보관 N일, /x/.lmp/images): …".
- [모두 지우기](`storage::clear_all`)와 `--purge`는 바꾸지 않았다: 프로젝트 폴더를 모른다. 설정 창 줄 설명·확인 대화상자·README에 적었다.
- 테스트: 단위 `images::tests::{location_parse_and_problem, project_dir_created_with_gitignore, project_dir_falls_back_to_cache, cleanup_project_dir_too}`,
  `project_dir_partial_failure_leaves_nothing, project_dir_race_uses_winner, project_dir_refuses_symlinks, project_dir_refuses_foreign_owner,
  non_utf8_cwd_and_no_cache_reason, dir_trust_rules, cleanup_skips_foreign_dir_as_root, stale_tmp_dirs_removed, rename_fallback_without_noreplace, ready_dir_is_not_touched`, `config::tests::image_location_values`, `history::tests::writes_with_permissions_and_metadata`, `ui::image_input::tests::messages`.
  통합 `image_project_paste`(0700/0600·`.gitignore`·링크·메타데이터·다시 열면 썸네일·있던 `.gitignore` 그대로), `image_project_fallback`
  (`.lmp` 자리에 파일 → 캐시 + 알림, 작업 폴더가 홈 → 홈에 `.lmp` 없음), `image_project_cleanup`(다른 프로젝트·다른 이름·참조 중·최근은 남김,
  위치가 cache면 보지 않음), `image_project_settings`(드롭다운 → `location = "project"`, 주석 보존). `settings_clear_all`은 프로젝트 `.lmp`가 남는지도 본다.
  root로 돌면 권한으로 쓰기를 막을 수 없어서 "쓸 수 없음"은 `.lmp` 자리에 파일을 두어 만든다.

#### 테스트

- 단위: `images::tests`(이름·링크·되읽기·순번·넣을 글·썸네일 크기·용량·형식·경로·정리 규칙·권한·고정 기록 보호),
  `preview::tests::image_line_block`, `ui::image_decode::tests`(PNG 축소·JPEG·GIF·WebP·이미지 아님), `ui::image_input::tests`.
- 통합 (`tests/integration.sh`, 9개): `image_paste`(xclip 그림 → 파일 이름·0700/0600·픽셀 같음·링크·안내 줄·4초 뒤 기본·순번 2),
  `image_paste_text_first`(clip_offer 글자+그림 → 글자), `image_paste_uri_list`(한글·공백 경로 JPEG 복사, 이미지가 아닌 파일 거절),
  `image_undo`, `image_thumbnail`(태그로 썸네일/원문 전환, 자리 높이, 첫 프레임 뒤 디코딩, 클릭 → 1:0, 바이트 그대로),
  `image_missing`(없는 파일·깨진 파일 → 원문 + 안내, 나중에 생기면 썸네일), `image_cleanup`(오래된 것 삭제, 고정 기록·현재 문서·최근·
  다른 이름은 남김, 보관 30일 설정), `image_button_dialog`(GTK 자체 파일 선택 창에 경로를 붙여 넣어 고름), `image_drop`(drag_source 창에서 XDND로 끌어다 놓기).
  G2 수정 4개: `image_close_wait`(5절), `image_panel_defer`·`image_doc_replaced`(14절), `image_cleanup_drafts`(복구 초안의 10일 지난 이미지는 남고 참조 없는 것만 지움, 정리가 복구 뒤).
  필요한 것: `xclip`, ImageMagick `convert`, python3 + PIL, `cargo build --release --example clip_offer --example drag_source`.
- 성능: `PERF_IMAGES=30 tests/perf.sh`, `PERF_IMAGES=30 PERF_LINES=300 tests/perf.sh` (아래 표).

- 측정 (이 컨테이너: Xvfb, GPU 없음, `GSK_RENDERER=cairo`, release; 다른 작업과 CPU를 나눠 써서 흔들림이 크다).
  "키→프레임" 중앙 / p95 / 최대 ms · "다시 칠하기" p95 ms. 이미지는 1280×720 PNG(ImageMagick plasma, 압축이 잘 안 되는 그림).

  | 동작 | 2,000줄 (이미지 없음) | 2,030줄 + 이미지 줄 30개 | 330줄 + 이미지 줄 30개 (화면마다 썸네일 2~3개) |
  |---|---|---|---|
  | 글자 입력 50회 | 12.3 / 17.4 / 19.3 · 3.1 | 9.4 / 17.3 / 19.9 · 6.4 | 8.9 / 16.8 / 17.9 · 1.0 |
  | 백스페이스 30회 | 11.0 / 19.8 / 27.4 · 2.7 | 10.7 / 18.0 / 18.4 · 6.4 | 9.8 / 17.6 / 17.6 · 0.9 |
  | 줄 이동 ↓↑ 30회 | 11.1 / 18.1 / 19.2 · 0.3 | 11.3 / 17.6 / 17.6 · 0.2 | 8.2 / 17.5 / 18.9 · 0.2 |
  | Enter 10회 | 9.1 / 16.2 / 16.2 · 6.7 | 11.8 / 18.7 / 18.7 · 3.3 | 10.0 / 17.3 / 17.3 · 0.8 |
  | 펜스 열고 닫기 | 10.6 / 15.3 / 15.3 · 4.5 | 6.3 / 7.5 / 7.5 · 4.8 | 8.4 / 10.2 / 10.2 · 1.6 |
  | 이미지 드나들기 ↓ / ↑ 60회 (썸네일 ↔ 원문) | | 11.2 / 17.7 / 19.7 · 0.3, 9.2 / 18.6 / 19.5 · 0.3 | 9.9 / 18.0 / 18.7 · 0.2, 9.9 / 18.1 / 19.9 · 0.3 |

  썸네일 디코딩(작업 스레드, 첫 프레임 뒤): 30개 합 1.3~1.7초, 하나 최대 48~81ms (이 그림이 PNG로 무거움. 스크린샷은 보통 5~15ms).
  그동안 입력은 막히지 않는다 (위 표는 디코딩이 끝난 뒤 잰 값). 처음 칠하기(2,000줄)는 이미지 30개가 있어도 약 100~106ms로 같다.
  시작 시간 (작은 문서 + 이미지 줄 하나, cairo, 4b 전 빌드와 번갈아 10번, main 기준 첫 프레임): 4b 전 105~167ms(중앙 126) /
  4b 108~164ms(중앙 116). 차이는 흔들림 안이다. 디코딩·정리는 첫 프레임 뒤 로그에 찍힌다 (통합 테스트가 순서를 확인).

#### 알려진 한계·확인할 것

- 창보다 긴 원문 링크는 줄바꿈된다 (EDIT-5). 시안은 한 줄에서 잘라 보인다.
- 움직이는 GIF·WebP는 첫 프레임만, 움직이는 WebP는 로더가 없으면 "찾을 수 없음".
- 디코딩 중인 썸네일은 원문 링크로 보였다가 끝나면 바뀐다 (보통 수십 ms, 큰 PNG는 더). 바뀔 때 아래 줄이 밀린다.
- 실기기(GNOME Wayland)에서 볼 것: 브라우저 "이미지 복사"·GNOME 스크린샷·오피스 표 복사 때 들어오는 형식(V7, 로그 "붙여넣기 형식"),
  Nautilus 파일 복사/끌어다 놓기, 이미지 버튼이 포털 파일 선택 창을 쓰는지, HiDPI(배율 2)에서 썸네일 선명도, `webp-pixbuf-loader` 유무.
- 에이전트가 `~/.cache` 밖 읽기를 막는지(V6)는 확인하지 않았다. 막는 설정을 위해 프로젝트 폴더 저장(IMG-9)을 더했다.

#### 기록 패널(4a)과 합친 부분

- 상단 바 순서는 그대로 이미지 · 기록 · 설정 · ✕ (`TopbarButtons { history, image }`). 좌표도 그대로다.
  (M4-B에서 그 왼쪽에 파일 넣기 버튼이 더해졌다: 파일 · 이미지 · 기록 · 설정 · ✕.)
- `Preview::attach_with`의 `ViewOpts`에 `doc_dir`(이미지 상대 경로 기준)를 더했다. 편집 창은 파일 폴더, 기록 미리 보기는 `None`.
- 안내 줄 우선순위는 12절 (잠깐 알림이 오류·기록 패널 안내보다 위, D36).
- GTK에 줄 안 바이트 위치를 넘기는 새 코드는 이미지 쪽에 없다: 링크 넣기는 텍스트 마크와 글자 오프셋(`iter_at_offset`, 범위를 넘으면 끝으로 잘림),
  놓은 자리는 `iter_at_location`, 안내·썸네일 자리는 줄 시작 iter만 쓴다.

### 16. 코드 블록 문법 강조 (M4-A: MD-11, SYN-1~5)

펜스 정보 문자열의 첫 단어(` ```rust `, ` ```py `)로 언어를 정해 코드 블록 안을 6색(키워드·문자열·주석·숫자/상수·타입·함수)으로 칠한다.
모르는 언어, 언어 없음, 들여쓴 코드 블록은 지금처럼 색 없이 둔다. 커서가 블록 안(원문)이어도 강조는 그대로다 (원문 그대로라 바꿀 것이 없음).
태그만 붙인다: 버퍼 = 원문 (1절), U+FFFC 없음.

#### 엔진 고르기 (SYN-5)

이 컨테이너(4코어, GPU 없음, 다른 빌드가 함께 돌아 흔들림 있음)에서 잰 값. 2,000줄 Rust 블록(92KB, 한글 문자열·주석 포함)을 기준으로 했다.
syntect와 tree-sitter는 작업 폴더 사본의 `lmp`에 의존성을 넣고 `LMP_PROBE=파일`일 때 그 블록을 칠하는 경로를 붙여 쟀다
(LTO가 안 쓰는 코드를 버리지 않게 실제로 부르는 경로. 제품에는 들어가지 않음).

| | 직접 만든 토크나이저 (**고름**) | syntect 5.3 (`default-syntaxes` + `regex-fancy`, 순수 Rust) | tree-sitter 0.25 + highlight + 문법 16개 |
|---|---|---|---|
| release 실행 파일 (기준 2,222,712 B) | 2,302,328 B (**+78 KB, +3.6%**) | 4,390,408 B (+2.1 MB, ×2.0) | 28,552,336 B (+26.3 MB, ×12.8) |
| 언어 (SYN-2 16개) | 16개 모두 | 기본 묶음에 TypeScript·TOML 없음 (따로 넣으면 더 커짐) | 16개 (C 문법 표가 크다: cpp·typescript 각 수 MB) |
| 엔진 준비 | 없음 (정렬된 상수 배열, 이진 탐색) | 덤프 읽기 0.5ms + **첫 줄 18~55ms** (정규식 컴파일) | Rust 설정 22~29ms, 16개 185~295ms |
| 2,000줄 블록 한 번 칠하기 | **1.65ms** (`bench_tokenize`), 앱 안 1.3~2.1ms | 190~480ms | 29~31ms (증분 강조 없음) |
| 2,000줄 블록 안 입력, 앱 다시 칠하기 p95 (D25) | 글자 7.3 · 백스페이스 7.4 · 펜스 10.7 · 블록 주석 9.2ms (아래 표) | 블록을 다시 칠하는 데만 190ms 넘음 → NFR-3 불가 (줄 상태 캐시를 해도 앞쪽 줄을 고치면 뒤 전체) | 입력마다 29ms 넘음 → NFR-3 넘음 |
| 시작 시간 (main → 첫 프레임) | 차이 없음 (아래) | 코드가 첫 화면에 있으면 첫 줄 정규식 준비만큼 늦어짐 (18~55ms) | 첫 화면 코드 언어 설정 22~29ms+ |
| 깨끗한 release 빌드 | 기준과 같은 범위 (2m 안팎, LTO가 대부분) | 2m10s~2m19s (기준 2m15s) | 2m00s~2m37s (C 문법 컴파일) |
| lmp만 다시 빌드 (LTO) | 31.2s (기준 29.3s) | 42.6s | 38.4s |
| 새 크레이트 | 없음 | syntect, fancy-regex, bincode, flate2 … | tree-sitter, tree-sitter-highlight, 문법 16개 (cc) |

결론: 직접 만든 토크나이저. 새 크레이트가 없고 실행 파일이 78KB만 늘며, 준비 비용이 없어 시작 시간에 영향이 없고, 2,000줄 블록도 2ms 안에 다시 나눈다.
"읽기 쉽게" 수준이면 충분하다는 SYN-1(키워드·문자열·주석·숫자·타입·함수 이름 정도)에 맞는다. 대신 정확한 문법 분석은 아니다 (아래 한계).

#### 파일과 흐름

```
src/lang.rs    언어 목록(Lang 16개)과 이름: from_fence_info(첫 단어, 대소문자 무시, 별칭), from_path(확장자·.bashrc 등), fence_name
               — 파일 넣기(FILE-2)도 이 표를 쓴다 (공개 API 고정).
src/syntax.rs  토크나이저 (순수): line(lang, State, 줄 글자, &mut LineTokens) -> 다음 State, highlight_lines(lang, 줄들),
               블록 캐시 Cache(열쇠 → Rc<Vec<LineTokens>>, prune), 켜기/끄기 전역(set_enabled/enabled).
src/preview.rs 분석: 펜스 언어를 아는 블록마다 CodeBlock { lang, lines(내용 줄), key }. 줄마다 (블록 번호, 내용 시작 바이트).
               code_line(줄) / code_texts(블록, 원문) / syntax_spans(줄, 토큰) → Style::Syn(Tok) 구간.
src/ui/preview.rs compute()가 resolve() 결과에 Syn 구간을 더한다 (캐시에서). 나머지(비교·칠하기·안전장치)는 9절 그대로.
```

- **줄 상태**: 블록 첫 줄은 `State::default()`, 줄마다 다음 상태를 넘긴다. 줄을 넘는 것: 블록 주석(Rust는 겹침), 여러 줄 문자열(Rust `"`, JS·Go 백틱,
  셸 `'`·`"`, SQL `'`, 줄 끝 `\`), Python·Java·TOML 삼중 따옴표, 셸 here-doc(`<<EOF`·`<<-EOF`·`<<'EOF'`, 끝 표시 24바이트까지), HTML `<!-- -->`와 태그 안 속성,
  CSS 중괄호 깊이·주석, YAML 블록 글(`key: |` 뒤 더 깊은 줄). 언어별 방식: C 계열 일반 토크나이저(`Spec` 표: Rust·Python·JS·TS·JSON·셸·Go·C·C++·Java·SQL)와
  따로 만든 TOML·YAML·HTML·CSS·diff.
- **커밋 메시지 모드 (INT-11, D43 ①)**: `#` 주석 줄은 코드 블록 안에 있어도 코드가 아니다. 내용 시작을 줄 끝으로 두어 토크나이저에는 빈 줄로 넘기고
  (앞뒤 줄의 상태는 이어짐), 강조 태그가 없어 주석 모양(흐린 색) 그대로다. 분석은 주석 줄을 같은 길이의 공백으로 바꾼 사본(`src`)을 파싱하는데,
  예전에는 파서 오프셋으로 **원문**을 잘라 해시했다. 들여쓴 펜스(` ```` 앞 공백 2칸 등)의 내용 줄에서 파서가 떼어 낸 들여쓰기 뒤 위치가 원문 `#글`의 `글`
  가운데라 패닉 → 즉시 종료(코드 0, git이 반쯤 쓴 메시지로 커밋. M4 리뷰 1, 최소 입력 `"  ```rust\n#글"`). 이제 분석(`Builder`)은 잘라 볼 때 늘 `src`를 쓰고
  (주석이 아닌 줄은 원문과 바이트까지 같다), 내용 시작이 글자 경계가 아니면 다음 경계로 민다. 단위 테스트 `git_comment_in_code_block`·
  `git_korean_template_fence`, 고정 시드 무작위 문서 2만 개를 두 모드로 분석·resolve·강조까지 도는 `random_docs_both_modes`(1초 안팎, 고치기 전 실패),
  통합 `git_code_block`.
- **토큰 위치**: 줄 안 바이트, 내용 시작(인용 `> `·목록 들여쓰기 뒤) 기준. 경계는 ASCII 바이트나 줄 끝에서만 생겨 언제나 글자 경계다 (한글 등 ASCII 밖 바이트는 이름 글자로 넘김).
  `syntax_spans`가 줄 기준으로 옮기며 줄 내용 끝(줄 끝 문자 앞)을 넘지 않게 자르고, GTK에 넘길 때는 9절 위치 안전장치(`LineText::iter`)를 거친다 (`apply_line`).
- **내용 시작**: pulldown-cmark가 코드 블록 안에서 내는 글자 조각(`Event::Text`)의 시작 중 그 줄에서 가장 앞. 조각이 없는 줄(빈 줄, `>`만 있는 줄)은 내용 없음.
  인용·목록 안 블록도 같다 (단위 테스트 `code_highlight_in_quote_and_list`). 단독 `\r`은 GTK 줄 경계를 그대로 받는다(9절)
  — pulldown-cmark는 단독 `\r`을 줄 끝으로 보지 않아 펜스 줄 끝이 단독 `\r`이면 코드 블록이 되지 않는다 (지금과 같음).
- **캐시 열쇠** `CodeBlock::key` = 언어 + 내용 줄 글자의 해시. 줄 번호·줄 앞 접두는 넣지 않는다 (위쪽 줄이 늘어도 다시 나누지 않음). 블록 안을 고치면 열쇠가 바뀌어
  그 블록만 다시 나눈다 (2,000줄 약 1.3~2ms). 펜스 언어를 바꾸면 열쇠가 바뀌므로 다시 칠한다 (9절 비교가 다른 줄만 태그를 바꿈).
  문서 전체를 훑은 뒤(맨 위부터 시작한 `sweep_step`의 끝, 또는 전체를 한 번에 칠했을 때) 그사이 쓰지 않은 블록을 버린다 (`Cache::prune`, 9절 "훑기 끝 캐시 정리").
- **태그**: `Style::Syn(Tok)` 6개(`lmp-Syn(Keyword)` 등)를 `Style::Code` 다음에 만든다 (인용의 흐린 글자색보다 우선). 색은 `set_palette`가 바꾼다 (테마 전환 즉시).
- **켜기/끄기 (SYN-3)**: `[appearance] syntax_highlight = true`(기본). 편집 창이 설정을 읽은 뒤 `syntax::set_enabled`로 정하고 `Preview`가 붙을 때 읽는다
  (열린 창에서 바꾸면 `Preview::reconfigure`, SET-7·10절). 설정 창 일반 › 모양의 마지막 줄에 스위치. 쓰기는 10절 `write_field`(주석 보존).

#### 색 (SYN-3, §4.7 토큰 `syn_*`)

시안에는 코드 블록 강조가 없어 시안 톤(채도 낮은 색, 강조색 파랑 계열)에 맞춰 정했다. 대비는 본문 배경, 코드 블록 배경, 코드 배경 위 원문 줄 배경(커서가 블록 안) 세 곳에서
모두 4.5:1 이상이다 (단위 테스트 `theme::tests::syntax_contrast`가 WCAG 식으로 계산).

| 토큰 | 라이트 | 대비 (본문 / 코드 / 원문 줄) | 다크 | 대비 (본문 / 코드 / 원문 줄) |
|---|---|---|---|---|
| 키워드 | `#8b3a7e` | 6.99 / 6.15 / 5.57 | `#dd9fd3` | 7.89 / 6.41 / 5.17 |
| 문자열 (diff 더한 줄) | `#2f7034` | 6.02 / 5.29 / 4.80 | `#9ccc8c` | 9.04 / 7.34 / 5.93 |
| 주석 | `#62626b` | 6.04 / 5.31 / 4.81 | `#b0b0b9` | 7.72 / 6.27 / 5.06 |
| 숫자·상수 (diff 뺀 줄) | `#a1461a` | 6.16 / 5.42 / 4.91 | `#ecae86` | 8.67 / 7.04 / 5.68 |
| 타입 | `#1f6b80` | 6.05 / 5.32 / 4.82 | `#82c6d4` | 8.68 / 7.05 / 5.69 |
| 함수 (diff `@@`) | `#2d5bb0` | 6.49 / 5.71 / 5.17 | `#9cbcf0` | 8.60 / 6.98 / 5.63 |

diff는 더한 줄 = 문자열 색, 뺀 줄 = 숫자 색, `@@ … @@` = 함수 색, 머리(`diff`·`---`·`+++`·`index`) = 키워드 색. 스크린샷: 작업 기록의 m4a 폴더.

#### 성능 (SYN-4)

- **시작 시간**: 엔진 준비가 없다. 창이 뜨기 전 첫 전체 칠하기(9절)에서는 처음 보일 문서 맨 위(`2 × NEAR_LINES`줄)와 커서 근처(`NEAR_LINES`의 3배)만
  강조하고, 나머지는 창이 뜬 뒤(`connect_map` → `resweep`) 유휴 시간에 칠한다 (`syntax_only`, `syntax_deferred`). 커서는 문서 끝에서 시작하지만 첫 화면은
  맨 위라, 예전(커서 근처만)에는 맨 위 코드가 첫 프레임에 강조 없이 보였다 (M4 리뷰 5, 통합 `syntax_startup_top`). main → 첫 프레임 중앙값 (cairo, 이전 빌드와 번갈아):
  | 문서 | 이전 | 이번 |
  |---|---|---|
  | 코드 없는 짧은 문서 (12번) | 111.7ms | 109.2ms |
  | 코드 블록 3개 짧은 문서 (12번) | 113.1ms | 114.1ms |
  | 2,000줄 코드 블록 하나 (8번) | 190.9ms | 186.5ms |
- **입력 지연** (`PERF_CODE=1 tests/perf.sh`: 2,000줄 rust 블록 하나, 블록 가운데에서. "키→프레임" 중앙 / p95, "다시 칠하기" p95. 같은 때 잰 강조 끔과 비교):

  | 동작 | 강조 켬 | 강조 끔 (`PERF_SYNTAX=off`) |
  |---|---|---|
  | 글자 입력 50회 | 7.2 / 16.0 · 칠하기 7.3 | 7.6 / 16.0 · 1.0 |
  | 백스페이스 30회 | 11.6 / 18.1 · 7.4 | 9.6 / 16.8 · 1.1 |
  | 줄 이동 ↓↑ 30회 | 11.7 / 17.8 · - | 11.9 / 17.2 · - |
  | Enter 10회 | 9.7 / 22.1 · 6.1 | 7.3 / 16.8 · 1.3 |
  | 줄 앞에 ``` 치고 지우기 (블록이 둘로 갈림) | 14.7 / 17.4 · 10.7 (유휴 16회 합 65ms) | 9.0 / 13.5 · 1.7 |
  | 줄 앞에 `/*` 치고 지우기 (아래 전체가 주석) | 10.1 / 16.7 · 9.2 (유휴 19회 합 88ms) | 2.1 / 7.8 · 0.9 |
  | 줄 끝 `"` 치고 지우기 | 13.0 / 15.6 · 10.9 | 13.4 / 17.7 · 1.1 |
  | 블록 밖↔안 ↑↓ 12회 (블록 전체 원문 전환) | 10.8 / 15.9 · 0.9 | 9.1 / 18.6 · 0.5 |

  부하가 있는 상태(평균 부하 5, 다른 빌드가 함께 돎)라 흔들림이 크다. 부하가 낮을 때는 켬의 다시 칠하기 p95가 글자 4.0 · 백스페이스 5.0 · 펜스 6.9 · 블록 주석 5.9ms였다.
  켬의 늘어난 몫: 블록 다시 나누기 약 1.3~2ms(2,000줄) + 태그가 많은 버퍼에서 `buffer.text`가 1.5ms쯤 더 든다 (GTK가 태그 경계 조각을 훑음).
  `PERF_CODE=40`(언어가 다른 블록 40개, 1,962줄)은 다시 칠하기 p95 2.1~5.9ms.
- 강조 때문에 바꾼 9절 칠하기 (restore_anchor·여백 접기·스크롤 코드는 그대로):
  1. **`raw`만 다른 줄은 태그를 다시 붙이지 않는다** (`paint_line`): 원문 줄 배경은 `inner.raw`로 그리므로 태그와 상관없다. 커서가 2,000줄 블록에 드나들 때
     블록 전체를 다시 칠하던 것이 계산만 하게 됐다 (0.9ms).
  2. **보이는 곳 밖 원문 줄**: 원문이 바뀐 다시 칠하기에서 원문 줄 범위가 그대로면(같은 블록 안 입력) 보이는 곳 밖 원문 줄은 유휴 시간에, 범위가 바뀌었으면
     보이는 곳 **아래** 줄만 유휴 시간에 (위 줄은 화면 위치에 영향이 있어 지금). 커서만 움직였을 때도 보이는 곳 아래 원문 줄은 유휴 시간에 (`sweep`을 그 줄부터).
     전에는 긴 코드 블록 안에서 펜스를 치면 1,294줄을 그 자리에서 다시 칠해 43~55ms였다.
  3. `buffer_lines`가 줄마다 `bytes_in_line`(그 줄의 태그 경계 조각을 다 훑음) 대신 줄 시작 글자 위치(`offset`)를 모아 원문에서 바이트로 바꾼다. 결과는 같다
     (`lines_from_lengths`가 합·글자 경계를 확인, 통합 테스트 `lone_cr_*`).

#### 테스트

- 단위: `lang::tests` 5개(펜스 첫 단어·별칭·대소문자, 펜스 이름 왕복, 확장자·셸 설정 파일), `syntax::tests` 18개(언어별 경계, 한글 문자열·주석·이름, 겹친 블록 주석,
  여러 줄 문자열·삼중 따옴표·here-doc·YAML 블록 글, 잘린 입력에서 패닉 없음·글자 경계, 정렬된 키워드 표, 캐시) + `#[ignore]` `bench_tokenize`
  (`SYN_BENCH=파일 cargo test --release -- --ignored --nocapture bench_tokenize`), `preview::tests::code_highlight_*` 4개(펜스 언어·모르는 언어·들여쓴 코드, 인용·목록 안,
  여러 줄 상태·캐시 열쇠, CRLF·단독 `\r`·GTK가 끊은 줄 경계), `theme::tests::syntax_contrast`, `config` 테스트에 `syntax_highlight`.
- 통합 (`tests/integration.sh`, 화면 픽셀 + `LMP_LOG_TAGS`): `syntax_highlight`(키워드 자리 픽셀이 키워드 색, 블록 안을 눌러도·블록 안에서 고쳐도 유지, 바이트 그대로),
  `syntax_off`(설정으로 끄면 키워드 색 0·본문 색, 강조 태그 없음), `syntax_fence_lang`(다크 테마, ` ```text ` → ` ```py `로 바꾸면 칠하고 ` ```nope `면 다시 뺌),
  `syntax_long_block`(300줄 블록: 첫 칠하기에서 미룬 끝 줄이 창이 뜬 뒤 칠해짐, 맨 위 `/*`로 끝 줄까지 주석 → 지우면 돌아옴).
  M4 리뷰 수정: `git_code_block`(한국어 git 템플릿 빈 줄에 `   ```sh` → 살아 있음, 주석 줄은 주석 태그만, 코드 줄은 강조, 바이트),
  `syntax_big_insert`(4,000줄 rust 파일을 네 번 넣었다 되돌림: 넣은 직후 한 번에 칠한 줄 ≤ 400, 유휴 뒤 첫·끝 줄 강조, 바이트),
  `syntax_startup_top`(첫 칠하기의 태그 기록에서 맨 위 코드 강조), `syntax_cache_partial_sweep`(긴 블록에 드나든 뒤 위쪽 블록을 다시 나누지 않음).
  넷 모두 고치기 전 빌드로 돌리면 실패한다 (확인함). `settings_window`에 스위치 끄기 → `syntax_highlight = false`.
  색 픽셀은 `color_px`(PIL, 색 거리 32 안)로 센다. 이전 빌드로 돌리면 `syntax_highlight`·`syntax_fence_lang`·`syntax_long_block`이 실패한다 (확인함).
- 성능: `PERF_CODE=1 tests/perf.sh`(2,000줄 블록 하나), `PERF_CODE=40`(블록 40개), `PERF_SYNTAX=off`(비교). 단계 "블록 주석 열고 닫기", "따옴표 열고 닫기",
  "블록 안 Page↓", "블록 드나들기"와 "블록 토큰 나누기 N회 합·최대"를 더 보인다. `bench_doc`의 다섯째 인자가 코드 블록 수.

#### 한계

- 정확한 문법 분석이 아니다: 정규식 리터럴(JS), 문자열 안 `${}`·`{}` 보간, C++ raw 문자열, Rust 중첩 제네릭의 타입 판단, HTML 안 `<script>`·`<style>` 내용, YAML 여러 줄 따옴표 등은
  따로 보지 않는다. 대문자로 시작하는 이름을 타입으로 보는 언어(Rust·Python·JS·TS·C++·Java)에서 상수 아닌 대문자 이름도 타입 색이다.
- 블록 안 입력마다 그 블록 전체를 다시 나눈다 (2,000줄 약 1.3~2ms). 더 큰 블록에서 문제가 되면 줄별 상태 캐시로 고친 줄부터만 나누면 된다.
- 셸 내장 명령(echo 등)과 명령 위치의 낱말은 칠하지 않는다. diff는 줄 첫 글자로만 본다.

### 17. 파일 넣기 (M4-B: FILE-1~5)

#### 파일과 모듈

```
src/files.rs            순수: InsertMode·Limits, read_text/read_open(일반 파일만·UTF-8·한도), fence_for, code_span, at_ref,
                        normalize_eol, content_block(경로 줄 + 코드 블록), Piece·compose(여러 조각 잇기), display_name
src/lang.rs             확장자 → 언어, 펜스 이름 (Lang, from_fence_info, from_path, Lang::fence_name). 문법 강조(16절)와 같은 표를 쓴다
src/ui/image_input.rs   이미지 넣기를 첨부 넣기로 넓힘 (아래 "이미지 넣기와 공통화")
```

기존 파일에서 고친 곳: `shortcut.rs`(`Action::InsertFile`, `Shortcuts.insert_file`, 겹침 검사를 모든 동작으로, `is_insert_file_shifted`),
`config.rs`(`[files]` 세 키, `Field::FileInsert/FileMaxBytes/FileMaxLines`, `insert_file` 단축키), `images.rs`(`open_regular`·`sniff_open` 공개,
`copy_in`을 `copy_open`으로 나눔), `ui/mod.rs`(파일 버튼·`insert_file`·`Ctrl+Shift+O`/`Ctrl+Shift+V`, [경로만 넣기], 넣은 버튼 강조),
`ui/hintbar.rs`(`flash_with_action`), `ui/icons.rs`(`Icon::File`), `ui/settings.rs`(편집 페이지 "파일 삽입" 절, 단축키 줄은 `Action::ALL`로 저절로),
`theme.rs`(`lmp-flash-btn`), `lib.rs`.

#### 넣는 방법 (FILE-1)

- 상단 바 [파일 삽입] 버튼(이미지 버튼 왼쪽, 같은 `bar_button`·28px, 접힌 귀퉁이 문서 아이콘 `Icon::File`, 툴팁 "파일 삽입 (Ctrl+O, Shift: 경로만 넣기) · 끌어다 놓기·붙여넣기도 됩니다").
  단축키 `Ctrl+O`(설정 `[shortcuts] insert_file`, 설정 창 편집 페이지 단축키 넷째 줄, 겹침·금지 규칙 D22·SET-5 그대로).
  둘 다 `GtkFileDialog::open_multiple`(필터 없음, 제목 "파일 삽입", 확인 단추 "삽입"). 포털 여부는 이미지 버튼과 같다 (15절).
  기록 패널이 열려 있으면 열지 않고 안내 "기록 패널에서는 파일을 넣을 수 없어요…".
- 끌어다 놓기·`text/uri-list` 붙여넣기: 예전에는 이미지가 아닌 파일을 거절했다. 이제 파일마다 아래 순서로 가른다 (이미지와 텍스트를 섞으면 놓은 차례대로).
  로컬 경로가 하나도 없는 파일 목록(원격 URI 등)이면 예전처럼 글자를 붙여 넣는다.
  끌어다 놓기도 같다 (D43 ⑧): 놓기 대상(`DropTarget`)이 끌어 오는 동안 값을 미리 읽고(`set_preload`) 로컬 경로가 하나도 없으면
  `reject()` → 편집 영역 자체의 글자 놓기가 받는다 (브라우저 링크를 끌면 URL 글자). 미리 읽기 전에 놓아 버린 경우에도 `drop`에서 `false`.
  순수 판정은 `image_input::local_paths` (단위 `drop_without_local_files_falls_through`), 통합 `file_drop_url`(`drag_source`가 `://` 인자를
  URI로 받아 파일 목록 + 글자로 내보냄).
  파일과 섞인 목록(놓기·붙여넣기)이면 파일만 넣고, 파일이 아닌 항목은 넣지 않은 수(" · 넣을 수 없는 파일 N개는 뺐어요")에 센다
  (D45 ⑥, `split_files` → `Ticket::skipped` → 작업 결과의 `rejected`, 통합 `file_drop_url` 둘째 부분).
- **가르는 순서** (작업 스레드, `images::open_regular`로 연 핸들 하나로): 일반 파일이 아님(폴더·FIFO·장치·없음) → 거절 "일반 파일만 넣을 수 있어요" →
  머리 바이트가 PNG·JPEG·GIF·WebP → 이미지(§4.9 그대로: 복사 + 링크, 넣는 방식과 상관없음) → 경로만 넣기 → `@/경로` →
  아니면 텍스트로 읽기(한도, NUL·잘못된 UTF-8은 거절 "UTF-8 텍스트나 이미지(PNG·JPEG·GIF·WebP) 파일만 넣을 수 있어요 · 이름").
  이미지 버튼으로 고른 것이 이미지가 아니면 예전 문구 "이미지 파일만 넣을 수 있어요 (PNG·JPEG·GIF·WebP)"(`images_only`).
  경로만 넣기는 내용을 읽지 않으므로 바이너리(PDF 등)도 경로로 넣는다 (일반 파일이기만 하면).
  **경로만 넣기는 파일을 열어 일반 파일인지 보지 않는다** (D43 ⑤, `do_path`): `fs::metadata`(링크는 따라감)로 일반 파일인지만 보고,
  이미지인지는 `open_regular` + 머리 읽기가 될 때만 본다(이미지면 §4.9). 못 열면(읽기 권한 없음, `chmod 000`) 그냥 `@/경로`.
  FIFO·장치·폴더는 메타데이터에서 거절되어 열지 않는다.

#### 넣는 모양 (FILE-2)

- `files::ContentBlock::new(path, 내용, eol)`(작업 스레드) → `render(outer)`(넣을 때, 메인 스레드): `` `/절대/경로/main.rs` `` + 줄 끝 + 펜스 + 언어
  + 줄 끝 + 내용 (+ 줄 끝, 내용이 `\n`으로 끝나지 않으면) + 펜스. `content_block(path, 내용, eol)` = `render(None)`.
  언어는 `lang::from_path(&path).map(Lang::fence_name)` (모르면 언어 없이 ` ``` `).
- **코드 블록 안에 넣기** (D43 ⑦): 넣는 블록이 시작하는 줄(커서 앞에 글자가 있으면 다음 줄)에서 펜스 코드 블록 안이면
  (`markdown::open_fence`, `in_fenced_code`와 같은 줄 단위 규칙) 바깥과 다른 펜스 글자를 쓴다: 바깥이 백틱이면 물결
  (내용 속 가장 긴 물결 줄기 + 1, 최소 3), 바깥이 물결이면 백틱. 그래서 넣은 블록의 펜스가 바깥 블록을 닫지 않고, 바깥 블록은 원래 닫는 펜스에서 닫힌다
  (단위 `fence_inside_outer_block`이 pulldown-cmark로 확인, 통합 `file_in_code_block`). 로그 "코드 블록 안에 넣음: 바깥 펜스 Some('`')".
  넣는 **내용** 속에 바깥 블록을 닫는 줄(들여쓰기 공백 3칸 이하 + 바깥과 같은 펜스 글자가 `open_fence` 길이 이상 + 뒤는 공백뿐,
  `ContentBlock::closes_outer`)이 있으면 펜스 글자를 바꿔도 바깥 블록이 거기서 닫히므로 **그 파일은 넣지 않는다** (D45 ⑤, 내용 바이트는 바꾸지 않으므로).
  안내는 너무 큰 파일과 같은 모양(경고 색, 8초, [경로만 넣기]): "코드 블록 안에는 넣을 수 없어요 · README.md · 바깥 블록을 닫는 줄이 있어요"
  (`Notice::TooBig::in_code`, 다른 파일은 넣었으면 그 요약을 뒤에, 너무 큰 파일과 함께면 " · 코드 블록 안이라 N개는 넣지 않았어요").
  [경로만 넣기]는 너무 큰 파일과 같은 목록(`Editor::too_big`)으로 지금 커서 자리에 `@/경로`를 넣는다.
  단위 `files::tests::content_that_closes_outer_block`, 통합 `file_in_code_closing`(` ```rust ` 블록 안에 ` ```bash ` 블록이 있는 README).
- 펜스 = 내용 속 가장 긴 백틱 줄기가 3 이상이면 그보다 하나 긴 백틱, 아니면 ` ``` ` (`fence_for`). pulldown-cmark로 되읽어 블록 하나인지 단위 테스트.
- 경로 줄은 CommonMark 코드 스팬: 경로 속 가장 긴 백틱 줄기 + 1개 백틱, 백틱으로 시작·끝나면 공백을 덧댐 (`code_span`, 되읽기 테스트).
  경로에 줄바꿈이 있으면 그 글자만 `U+FFFD`로 바꿔 보인다 (경로 줄은 보이기용, 한 줄을 지키려고. 결정).
- 줄 끝 (D19): 시작 때 문서가 CRLF 전용(`document::detect_line_ending(initial_text) == Crlf`)이면 넣는 글 전체(경로 줄·펜스·조각 사이)를 `\r\n`,
  아니면 `\n`. 파일 내용의 `\r\n`·`\n`·단독 `\r`을 그 줄 끝으로 바꾼다(`normalize_eol`, D43 ④: 단독 `\r`로만 줄이 끝나는 파일을 넣어도
  닫는 펜스가 제 줄에 와서 뒤 글이 코드가 되지 않게. 통합 `file_lone_cr`). 탭, 후행 공백, 그 밖의 바이트는 그대로.
  UTF-8 BOM은 떼고 넣는다. 섞인 문서(Mixed)는 새 줄이 `\n`이라는 D19대로 `\n`.
- 자리 (`files::compose`): 요청한 때의 커서(놓기는 놓은 자리). 커서 앞(같은 줄)에 글자가 있으면 새 줄에서 시작하고, 조각 사이 줄바꿈,
  **블록(파일 내용)이 마지막이면 늘 줄바꿈으로 끝내고** 커서를 그다음 줄 처음에 둔다 (닫는 펜스 뒤에 이어 치면 펜스가 깨지므로. 결정).
  이미지 링크 한 줄은 예전 이미지 규칙 그대로(뒤에 글자가 있을 때만 줄바꿈, 커서는 그 줄 끝 — 조각이 이미지뿐이면 `images::insertion`과 같은 결과, 단위 테스트).
  **경로만 넣기(조각이 모두 `Piece::Path`)는 줄을 바꾸지 않고 커서 자리에 넣는다** (D43 ⑩): 커서 앞 글자가 공백이 아니면(줄 처음이 아니면) 앞에 공백 하나
  (`(^|\s)@`가 지켜지게), 경로 여럿은 공백 하나로 잇는다. 뒤가 줄 끝이거나 공백이 아닌 글자면 경로 뒤에 공백 하나를 두고 커서를 그 뒤에 둔다
  (D43 ⑤: `@/p/README.md참고`처럼 붙으면 Claude Code의 `@([^\s]+)`가 잘못 읽으므로). 뒤가 공백·탭이면 공백을 더하지 않고 커서는 경로 바로 뒤.
  예: `이것|봐` → `이것 @/p/a.md 봐`. 내용 블록·이미지와 섞이면 조각마다 줄을 차지하는 규칙 그대로이고, 마지막이 경로면 뒤 공백만 위와 같다.
- **선택 영역** (D43 ⑥, D45 ②): 넣기를 요청할 때 선택 영역이 있으면 자리표가 선택 시작(왼쪽 gravity 마크), 끝(**왼쪽** gravity 마크: 끝 자리에 친 글자는 범위 밖)과
  그때 선택했던 글(`Ticket::sel_end`)을 기억한다. 넣을 때 그 범위의 글이 선택했던 글과 같을 때만 같은 사용자 동작 안에서 지우고 넣는다
  → `Ctrl+Z` 한 번에 선택했던 글까지 되돌아간다 (로그 "선택 영역을 넣은 것으로 바꿈"). 작업하는 사이(큰 그림 인코딩, 포털 창) 그 범위를 고쳤으면
  지우지 않고 시작 자리에 넣기만 한다 (로그 "선택했던 글이 바뀌어 선택을 지우지 않고 넣음"). 선택 끝에서 친 글자는 범위 밖이라 그대로 남는다.
  통합 `file_replace_selection`: 파일·이미지 각각 바꾸기·되돌리기 + `LMP_TEST_ATTACH_DELAY_MS=1500` 사이 선택 끝에서 `XYZ`(남음)·선택 안에서 `Q`(지우지 않음). 끌어다 놓기는 놓은 자리에 넣고 선택은 그대로 둔다 (GTK 글자 놓기와 같게. 결정).
  로컬 파일이 없는 클립보드의 글자 붙여넣기 경로는 선택을 다시 잡고 GTK 기본 붙여넣기로 선택을 바꾼다.
- **한글 조합 중** (D43 ③·⑪): 자리를 정하기 전에 `ImageInput::settle_then` → `ui::ime::settle_then`으로 조합을 확정하고, **자리표는 확정이 들어온 뒤에** 만든다:
  1. `reset_im_context()`. reset 안에서(동기로) 확정이 들어왔으면 바로 이어 간다 (로그 "조합 확정: reset 안에서 들어옴").
  2. 아니면 `InputMethod::commit_wait`(150ms, 닫기와 같은 값)까지 10ms마다 확정(확정 횟수가 늘고 조합 중이 아님)을 기다린다.
     GNOME Wayland text-input + ibus-hangul처럼 다음 메인 루프 이후에 확정하는 입력기가 이 경우다 (로그 "조합 확정: 늦게 들어옴 (Nms)").
  3. 끝내 오지 않으면(확정하지 않고 지우는 입력기) 조합 문자열을 직접 넣는다 (`Settle::finish`, 닫기와 같은 함수, `u…`는 빼기 D32).
  넣을 자리는 그다음에 정하므로 늦게 온 확정도 넣을 자리 앞에 들어가고, 직접 넣기와 겹쳐 두 번 들어가지 않는다 (방식 (b): 자리 정하기를 미룸.
  (a) "직접 넣은 뒤 같은 확정을 삼키기"는 같은 음절을 곧바로 다시 친 입력까지 삼킬 수 있고 GtkTextView의 확정을 가로챌 공개 API가 없어 고르지 않음).
  기다리는 동안은 진행 중 작업으로 센다 (`pending`, 닫기가 기다림 D33). 그사이 문서가 통째로 바뀌면(세대) 직접 넣지 않는다.
  파일 선택 창은 기다린 뒤 닫기·패널이 시작됐으면 열지 않는다 (`Editor::choose_files`). 놓기는 `drop`에서 `true`를 돌려주고 자리(좌표 → iter)는 기다린 뒤 정한다.
  Ctrl+O·파일 버튼·이미지 버튼·Ctrl+V·Ctrl+Shift+V·[경로만 넣기]·놓기 모두 이 길로 온다. 로그 "조합 중 넣기: \"…\" 먼저 확정".
  **기록 패널 열기**도 같은 함수를 쓰고, 패널(`set_hold`, 검색 창 `grab_focus`)은 확정이 끝난 뒤(`then` 안, `Editor::open_history_now`)에 연다 (D45 ③):
  GNOME Wayland text-input(GTK 4.14 `gtkimcontextwayland.c`)은 늦게 온 확정을 그때 포커스를 가진 위젯에 넣으므로, 먼저 검색 창에 포커스를 주면
  확정이 검색 창으로 새고 문서에도 직접 넣기로 또 들어간다. 그래서 조합 중일 때만 패널이 최대 150ms 늦게 열린다 (보이는 지연, 조합 중이 아니면 바로).
  기다리는 동안 패널이 없으므로 패널의 넣기·바꾸기(세대 올림)는 일어날 수 없고, `Alt+↑↓`(문서 바꾸기)도 기다리는 동안은 받지 않는다.
  `preedit_late_commit`의 패널 경우가 로그 차례("조합 확정: 늦게 들어옴"이 "기록 패널 열기:"보다 먼저)를 본다. 시험용 장치는 편집 영역 버퍼에 바로 넣으므로
  "검색 창으로 샘" 자체는 통합 테스트로 재현하지 못한다 (실기기 CHECKLIST 4절).
- **확정을 기다리는 중의 다른 요청** (D45 ④): 단축키·버튼(Ctrl+O, 파일 버튼, 이미지 버튼)은 확정을 기다리는 중이거나 파일 선택 창이 열려 있으면
  무시한다 (`ImageInput::request_busy`, 로그 "넣기 요청 무시: …"). 창이 둘 뜨거나 하나가 조합 글자 앞에 넣는 일을 막는다.
  붙여넣기·놓기·[경로만 넣기]·기록 패널 열기는 기다리는 중이면 대기열(`ImageInput::queue`)에 넣어 확정이 끝난 뒤 차례대로 부른다
  (로그 "조합 확정을 기다리는 중: … 요청은 그 뒤에", 대기 중인 것도 진행 중 작업으로 셈). 통합 `file_request_during_settle`
  (늦은 확정 110ms 사이 Ctrl+O 두 번 → 창 하나·조합 글자 뒤에 넣음, 창을 닫으면 다시 받음, Ctrl+Shift+V 두 번 → 둘 다 차례대로).
  한계: 150ms를 넘겨 더 늦게 오는 확정은 직접 넣은 것과 겹칠 수 있다 (닫기 경로와 같은 한계).
  시험용 장치 `LMP_TEST_LATE_COMMIT_MS`(reset N ms 뒤 조합 문자열을 입력기 확정처럼 넣음) + 통합 `preedit_late_commit`
  (Ctrl+O·Ctrl+Shift+V·기록 패널: 글자 하나만, 넣은 것 앞에. 기다림을 0으로 줄인 빌드에서는 실패하는 것을 확인함).
  통합 `file_preedit_insert`는 GTK 기본 입력기의 데드 키(´)로 조합을 만든다 (이 입력기는 reset 때 지우므로 직접 넣는 길이 돈다).
  보통 `Ctrl+V`는 그 입력기가 조합 중에 키를 먹어 붙여넣기 신호까지 오지 않아 통합 테스트로 못 보고, 창 단축키인 `Ctrl+Shift+V`로 같은 길을 본다.

#### 경로만 넣기 (FILE-3)

- 설정 `[files] insert = "content" | "path"`(기본 content, 설정 창 편집 페이지 "넣는 방식"). `path`면 `@/절대/경로` 한 줄 (`files::at_ref`).
- **형식 근거**: 설치된 Claude Code(`@anthropic-ai/claude-code/cli.js`)의 프롬프트 파일 참조 추출이 `(^|\s)@"([^"]+)"`와 `(^|\s)@([^\s]+)\b` 두 정규식이다.
  그래서 감싸지 않은 형식은 공백에서 끊기고, 끝의 `\b`(JS, ASCII 단어 경계) 때문에 마지막 글자가 ASCII 글자·숫자·`_`가 아니면(`)`·`~`·한글로 끝나는 이름)
  앞쪽 단어 경계까지 잘린다. 공백이 있거나 끝 글자가 그런 경우만 `@"/경로"`로 감싸고, 나머지는 `@/경로`.
  Codex CLI는 `@`가 입력창의 파일 찾기 팝업일 뿐 보낸 글의 `@경로`를 따로 풀지 않는다(코드 검색으로 본 범위: `codex-rs/tui/src/bottom_pane`의
  파일 검색·멘션 팝업). 에디터에서 돌아온 글의 `@/절대/경로`는 모델이 그대로 읽고 셸로 연다 (절대 경로라 작업 폴더와 상관없음). 실기기 확인은 남음.
  경로에 `"`와 공백이 함께 있으면 어느 형식도 정확하지 않다 (감싼 형식을 그대로 씀, 드묾).
- `Shift`를 누르고 넣으면 반대 방식: 버튼 클릭·끌어다 놓기는 그때 키보드 장치의 수식키 상태(`image_input::shift_held`, `gdk::Device::modifier_state`),
  단축키는 `Ctrl+Shift+O`(파일 넣기 단축키 + Shift, 그 조합이 다른 동작에 없을 때 `Shortcuts::is_insert_file_shifted`),
  붙여넣기는 `Ctrl+Shift+V`(`ImageInput::paste_flipped`: 클립보드에 파일이 없으면 보통 붙여넣기). `Shift+Insert`는 늘 Shift가 눌려 있는 붙여넣기 키라
  반대 방식으로 보지 않는다 (결정). 이미지는 Shift와 상관없이 §4.9.
- X11(Xvfb)에서 Shift를 누른 채 놓아도 GTK 끌어다 놓기가 COPY로 들어오는 것을 통합 테스트로 확인했다 (`file_drop`). Wayland·Nautilus에서 Shift가
  이동(MOVE)을 고르게 해 놓기를 거절하는지는 실기기에서 볼 것.

#### 제한 (FILE-4)

- `files::read_open`: `fstat` 크기가 한도보다 크면 읽지 않고 `TooBig`. 아니면 한도 + 1바이트까지만 읽고(읽는 사이 커져도 막힘), NUL → `Binary`,
  UTF-8 아님 → `NotUtf8`, 줄 수(`\n`·`\r\n`·단독 `\r`, 끝 줄바꿈 없는 마지막 줄 포함) > 한도 → `TooBig`. 한도와 같으면 넣는다.
  설정 `[files] max_bytes`(1KB~16MB, 기본 256KB), `max_lines`(10~1,000,000, 기본 5,000), 설정 창은 고르기 목록(64KB~**512KB**, 1,000~**20,000**줄,
  설정 값이 목록에 없으면 끼워 넣음).
- 설정 창 상한 (D43 ②): 그 한도까지 넣은 뒤에도 입력이 NFR-3을 지키는 가장 큰 목록 값. 9절 고침 뒤, 빈 문서에 rust 파일을 넣고 2초 뒤
  블록 바로 뒤(밖)와 블록 안(20줄 위)에서 글자 30개 + 백스페이스 30개를 쳐 다시 칠하기 p95를 쟀다 (강조 켬 / 끔, ms. 키→프레임 p95는 모두 다음 프레임 대기가 든 15~19ms):

  | 넣은 파일 | 블록 밖 | 블록 안 | 판단 |
  |---|---|---|---|
  | 2,000줄 57KB (비교) | 1.5 / 1.0 | 2.7 / 1.1 | |
  | 5,000줄 256KB (기본 한도) | 3.9 / 2.2 | 5.6 / 2.3 | |
  | 10,000줄 256KB | 4.4 / 3.3 | 5.8 / 3.0 | |
  | 10,000줄 512KB | 7.5 / 4.0 | 12.2 / 4.2 | |
  | 10,000줄 568KB (줄 길이가 고르지 않은 실제 코드) | 9.1 / 5.0 | 15.1 / 4.5 | |
  | 20,000줄 512KB | 8.9 / 6.6 | 11.1 / 6.6 | **상한** |
  | 10,000줄 1MB | 11.7 / 5.1 | **16.5** / 5.3 | 넘음 |
  | 20,000줄 1.1MB | **19.7** / 10.0 | **28.9** / 8.7 | 넘음 |
  | 50,000줄 500KB | **17.0** / 14.4 | **21.7** / 14.2 | 넘음 |

  입력마다 드는 몫은 문서 전체 분석(512KB 약 3.5ms, 1MB 약 5ms)과 `buffer.text`(강조 태그가 많으면 더 듦), 블록 안이면 그 블록 다시 나누기라
  바이트에 비례하고, 줄 수가 아주 많으면(50,000줄) 줄마다 드는 몫이 더해진다. 그래서 목록을 512KB·20,000줄까지로 줄였다 (1MB·4MB, 50,000줄 뺌).
  설정 파일로는 여전히 더 크게 정할 수 있다 (그때는 NFR-3을 넘을 수 있음).
- 넘으면 넣지 않고 안내 줄 경고 색 "너무 커요 · 이름 · 300KB (한도 256KB)"(줄이면 "6,000줄 (한도 5,000줄)", 여럿이면 개수) + [경로만 넣기] 버튼, 8초.
  크기는 올림(`images::human_size_ceil`), 한도는 반올림(`human_size`)으로 보이고, 그래도 같은 글이면 둘 다 바이트로("1,601B (한도 1,600B)")
  — 262,145B가 "256KB (한도 256KB)"로 보이지 않게 (D43, `image_input::over_limit_sizes`, 단위 `too_big_sizes_never_look_equal`).
  다른 파일은 넣었으면 그 요약을 뒤에 붙이고 `Ctrl+Z` 칩도 보인다. 버튼을 누르면 그 파일들을 지금 커서 자리에 `@/경로`로 넣는다(`ImageInput::insert_paths`, 같은 작업 경로).
- 읽기는 작업 스레드(`gio::spawn_blocking`), FIFO·장치는 `open_regular`가 열기 전에 거절 (`O_NONBLOCK` + 같은 inode 확인, 15절).

#### 이미지 넣기와 공통화 (D33 장치)

- `ImageInput`(이름은 그대로 둠)이 이미지와 파일을 함께 다룬다: 작업 하나 = 자리표(`Ticket`: 마크·선택 끝 마크·세대·진행 중 셈·넣는 방식·`images_only`) +
  작업 스레드 결과(`JobResult { items: 차례대로 Image/Text/PathRef, rejected, too_big, errors }`) → `apply`가 한 번에 `compose`해서 넣는다.
  그래서 파일 넣기도 진행 중 셈(`pending`, 닫기 2초 대기 D33), 세대 번호(문서 통째 바꾸기 뒤 넣지 않고 "문서가 바뀌어서…"), 패널 hold(패널을 닫을 때 넣음),
  패널이 열린 채 저장 닫기의 `flush`를 그대로 쓴다. 이미지 순번(`이미지 N`)은 넣을 때 정한다.
- `ImageInput::attach`에 `FileOptions { mode, limits, crlf }`를 넘긴다. `choose_files(parent, Chooser::Images|Files, flip)`.
- 로그: 이미지가 있으면 예전대로 "이미지 링크 넣음: …", 파일이 있으면 "파일 넣음 (내용 N, 경로 M): K 글자", 결과 "넣기 결과: …", 작업 "첨부 작업 …ms".
  닫기 대기 로그 "닫기 …: 이미지 N개 저장을 기다림"은 기존 테스트가 읽어 문구를 그대로 두었다 (파일 작업도 센다).

#### 안내·되돌리기 (FILE-5)

- 넣으면 파란 잠깐 알림 4초: "파일 내용을 넣었어요 · main.rs · 120줄 · 3KB", 여럿이면 "파일 3개의 내용을 넣었어요 · 450줄 · 12KB",
  경로만이면 "파일 경로를 넣었어요 · 이름", 이미지와 섞이면 "이미지 1개·파일 내용 1개를 넣었어요" + `Ctrl+Z 되돌리기` 칩 (IMG-6과 같은 `HintBar::flash`).
  넣을 수 없는 파일이 섞여 있으면 " · 넣을 수 없는 파일 N개는 뺐어요" (예전 "이미지가 아닌 파일 N개는 뺐어요"를 바꿈).
  읽기·복사에 실패한 것이 섞여 있으면(D43 ⑧) " · N개는 읽지 못해 넣지 않았어요" (예전에는 하나라도 넣으면 오류를 말없이 버렸다).
  작업 결과는 오류를 파일마다 모은다(`JobResult::errors`); 하나도 넣지 못했으면 예전처럼 첫 오류로 "넣지 못했어요 (…)".
  세는 값은 `Summary::rejected`·`failed` (너무 큰 파일과 함께인 안내에도 붙음). 통합 `file_unreadable`(nobody로 띄워 `chmod 000` 파일).
- 알림이 보이는 동안 이미지가 들어 있으면 이미지 버튼, 파일만이면 파일 버튼에 `lmp-active` (같은 `set_done_watch`).
- 넣기는 사용자 동작 하나(이미지와 같은 "넣기 + 공백 지우기" 묶음) → `Ctrl+Z` 한 번에 넣은 것 전체(여러 파일 포함), 뒤에 친 글자와 합치지 않는다.
  원본 파일은 읽기 전용으로만 연다.

#### 테스트

- 단위: `files::tests`(펜스 길이·되읽기, 줄 끝 LF/CRLF·탭·후행 공백·단독 `\r`·빈 파일, 경로 감싸기·되읽기·`@` 참조, UTF-8/NUL/BOM, 줄 수,
  한도·정확히 한도·FIFO·폴더·`/dev/null`, 조각 잇기와 `images::insertion` 같음, 방식 뒤집기), `lang::tests`, `config::tests::file_values_checked`·`all_keys`·
  `value_roundtrip_all_fields`, `shortcut::tests::action_lookup`(Ctrl+Shift+O, 겹침), `ui::image_input::tests::messages`.
- 통합 (11개): `file_button_dialog`(버튼 → GTK 자체 파일 선택 창 → 바이트·탭·후행 공백 그대로, 안내 문구, 파일 버튼 강조 픽셀, 원본 그대로),
  `file_shortcut`(Ctrl+O, 줄 가운데 새 줄, Ctrl+Shift+O = `@"공백 경로"`, 설정 `insert = "path"`·단축키 바꾸기), `file_drop`(두 파일 차례대로, Shift + 놓기 = 경로),
  `file_paste_uri`(백틱 경로·내용 속 펜스 → 긴 펜스, Ctrl+Shift+V = 경로, 글자 클립보드의 Ctrl+Shift+V는 보통 붙여넣기),
  `file_too_big`(줄·바이트 한도, [경로만 넣기] 클릭 `FLASH_BTN` (548, 302)), `file_reject`(NUL·Latin-1·FIFO·폴더, 멈추지 않음),
  `file_crlf`(CRLF 문서·LF 문서), `file_undo`, `file_panel_defer`(시험용 지연 600ms, 패널에서 Ctrl+O 막음), `file_close_wait`(저장 닫기·SIGTERM 기다림,
  3초 지연이면 머물고 알림, Shift+Esc는 원본 그대로), `file_settings`(설정 창 단축키 줄 캡처·겹침 거부·주석 보존 → 편집 창 반영).
  기존 `image_paste_uri_list`·`image_drop`은 텍스트 파일이 이제 들어가므로 거절 예를 NUL 파일로 바꾸고, 이미지 + 텍스트 차례대로를 더했다.
  설정 창 좌표: 파일 삽입 [변경] (533, 474) (단축키 줄 간격 51px, 편집 절에 경로 자동 완성 줄이 들어와 51px 내려감), "파일 삽입" 절은 편집 페이지 맨 아래(스크롤).
- M4 리뷰 수정 (D43 ③~⑪) 통합 7개: `file_preedit_insert`(조합 중 Ctrl+O·파일 버튼·이미지 버튼·Ctrl+Shift+V → "ab´" 뒤에 넣음),
  `file_lone_cr`(단독 CR 파일 → LF·CRLF 문서, 뒤 글 태그가 코드 아님), `file_unreadable`(경로만 넣기 = `chmod 000`도 경로, 내용 넣기 = 읽은 것만 + 실패 수),
  `file_drop_url`(http URI 놓기 → URL 글자), `file_replace_selection`(파일·이미지가 선택을 바꿈, Ctrl+Z 한 번), `file_in_code_block`(바깥 백틱 블록 안 → 물결 펜스, 바깥 블록 끝 그대로).
  + `preedit_late_commit`(D43 ⑪, 위).
- M4 재리뷰 수정 (D45 ②~⑥) 통합 2개 추가: `file_request_during_settle`, `file_in_code_closing`. 늘린 것: `file_replace_selection`(D45 ②), `file_drop_url`(D45 ⑥),
  `preedit_late_commit`(패널을 확정 뒤에 여는 차례). 새 통합 테스트와 늘린 경우는 고치기 전 main 빌드에서 실패하는 것을 확인했다.
  단위: `files::tests::content_that_closes_outer_block`, `ui::image_input::tests::messages`(코드 블록 안내), `drop_without_local_files_falls_through`(`split_files`).
  바뀐 기대값 (명세 변경): `file_paste_uri`의 `…README.mdplain` → `…README.md plain`, `file_shortcut`·`file_drop`·`file_too_big`의 `@/경로` 뒤 공백 하나,
  `file_shortcut`·`file_drop`의 경로는 새 줄이 아니라 같은 줄에 공백 하나 뒤 (D43 ⑩: `B @"…/run.log" `, `앞 줄 @…/a.py `).
  `file_too_big`의 바이트 한도 파일은 3,000B → 2,049B (한도 + 1B, 반올림하면 "2KB (한도 2KB)"가 되는 크기).
  단위: `files::tests::fence_inside_outer_block`·`line_endings_follow_document`(단독 CR)·`compose_pieces`(경로 공백), `images::tests`(`human_size_ceil`),
  `ui::image_input::tests`(`too_big_sizes_never_look_equal`, `drop_without_local_files_falls_through`, `path_mode_does_not_need_read_access`, `messages` 실패 수), `markdown::tests`(`open_fence`).
- 합치기(M4) 통합 1개: `syntax_inserted_file`(Ctrl+O로 넣은 ` ```python ` 블록의 키워드 색·`lmp-Syn(Keyword)` 태그, 밝은·어두운 테마, 바이트 그대로).

#### 알려진 한계·확인할 것

- 포털 파일 선택 창(GNOME)에서의 여러 개 고르기, Nautilus에서 복사·끌어다 놓기한 텍스트 파일, Shift + 놓기(MOVE)는 실기기에서 볼 것.
- 큰 파일(수만 줄)을 넣으면 라이브 프리뷰가 그 블록을 한 번에 칠한다 (5,000줄 기본 한도 안에서 4,000줄 넣기는 통합 테스트에서 수백 ms. NFR-3은 입력 지연 기준이라 넣는 순간은 예외로 둠).
- 비UTF-8 경로 바이트는 `to_string_lossy`로 보인다 (경로 줄·`@` 참조가 실제 경로와 다를 수 있음, 이미지 링크와 같은 한계).
- 합치기(M4): `src/lang.rs`는 문법 강조(16절)의 정식판 하나다. 셸 파일의 펜스 이름은 ` ```sh `(정식판 `Lang::Shell.fence_name()`),
  파일 넣기 최소판에 있던 `lang::tests::path_and_fence`는 정식판의 `path_extensions`·`path_lang_has_fence`·`fence_name_round_trips`와 겹쳐 뺐다.
  넣은 코드 블록은 펜스 언어가 붙으므로 문법 강조가 그대로 칠한다 (`syntax_inserted_file` 통합 테스트).
- 합치기(M4) 설정 창 일반 페이지: 모양(문법 강조 스위치 포함) → 창 → 업데이트 차례. 업데이트 절은 창 절 아래라 처음 화면에서는
  스크롤해야 보이고, 위쪽 좌표는 그대로다 (마지막 크기 기억 스위치 (531, 475)). 맨 아래로 스크롤하면 업데이트 확인 스위치는 (531, 503).

### 18. 찾기·바꾸기 (EDIT-9, D55)

시안: UI 시안 캔버스의 찾기·바꾸기 **안 B** (오른쪽 위 상자, `Find.dc.html`). 안 A(상단 바 아래 막대)와 견줘 B로 정했다 (D55).

#### 파일

- `src/find.rs` (순수, 단위 시험): 위치는 모두 **글자(char) 단위**다 (GtkTextBuffer 오프셋과 같음).
  - `find_all(text, query, case_sensitive)`: 겹치지 않게 앞에서부터. 대소문자 무시는 글자 하나가 소문자 **한 글자**로 바뀔 때만 접는다
    (`İ`처럼 두 글자가 되는 것은 그대로): 접은 글과 원문의 위치가 1:1이어야 결과 자리가 원문 자리다. 개수 한도 없이 모두 센다
    (다음·이전·바꾸기가 문서 끝까지 닿게. 처음에는 9,999개에서 멈췄는데 그 뒤 결과로 갈 수 없었다: 리뷰 3).
  - `first_from(hits, at)`(at 이후 첫 결과, 없으면 처음으로), `step(hits, sel, forward)`(돈다), `index_of(hits, sel)`(선택이 결과인가).
  - `count_label`: `""`(검색어 없음) · "결과 없음" · `2/5` · `5개`(선택이 결과가 아님). 칸이 좁으면 끝이 `…`로 줄어든다.
  - `seed_from_selection`: 한 줄이고 1~200글자인 선택만 검색어로. `after_replace`: 바꾼 뒤 다음 결과를 찾을 자리(바꾼 글 끝).
  - `cover_shift(runs, box, gap)`: 지금 결과의 글자 띠들이 상자와 겹치면 내려야 할 px.
- `src/ui/find.rs` (`FindBar`): 상자 위젯과 동작. `src/ui/mod.rs`가 `gtk::Overlay`(`edit_area`)로 스크롤 창 위에 올리고
  (`halign End`, `valign Start`, 오른쪽 14px = 스크롤 막대 자리), 단축키·상단 바 버튼·안내 줄·잠깐 알림·기록 패널과 잇는다 (`Editor::attach_find`).
- `src/ui/preview.rs`: `set_find_marks(Some(FindMarks { hits, current }))`로 결과를 받아 BelowText 층에 칠한다.
  원문 줄과 렌더링된 줄은 결과 글자마다 `iter_location`으로 띠를 만들어 칠하고(지금 결과는 선택 색이라 건너뜀),
  격자로 접은 블록(표)은 `BlockView::draw_marked`에 (블록 안 줄 번호, 줄 안 바이트 범위)를 넘겨 셀 글자 아래(인라인 코드 바탕 위)에 칠한다
  (`table::Cell::display_range`가 원문 바이트 → 셀 표시 글자 바이트). 코드 블록 등 접히지 않은 블록은 보통 줄과 같다.
  인라인 코드 배경은 글자 태그(`Style::Code`)라 GTK가 BelowText 층 **위에** 그린다. 불투명하면 인라인 코드 안의 결과가 가려지므로
  `theme::code_tag_bg`가 편집 영역 배경 위에서 `code_bg`가 되는 반투명 색을 만든다 (원문 줄 배경 위에서는 그 색이 살짝 비침).
- `src/ui/hintbar.rs`: 찾기 상태(`set_find(Some(FindHint))`)와 잠깐 알림 `FlashKind::Changed`(모두 바꾸기, 파란색 + 체크).
- `src/theme.rs`: `find_match`·`find_border`·`find_shadow`·`find_btn_bg`와 `find_css`. 단위 시험 `find_match_contrast`:
  결과 배경 위 본문 글자 7:1 이상, 다른 글자 색은 선택 색 위에서보다 덜 읽히지 않게.

#### 동작

- **열기**: `Ctrl+F` = 찾기, `Ctrl+H` = 찾아 바꾸기, 상단 바 찾기 버튼(열려 있으면 닫기). 창의 캡처 단계 단축키(`attach_shortcuts`의
  `find_mode`)가 받는다. 기록 패널이 열려 있거나 닫는 중(조합 확정·이미지 저장 대기 포함)이면 아무 일도 없다.
  편집 영역에서 한글을 조합하는 중이면 `image_input.settle_then("찾기 열기", …)`로 먼저 확정한다 (D43 ③과 같은 길).
  선택이 한 줄·200글자 이하이면 그 글로 연다(로그 "찾기 열기: 찾기 (선택한 글)"). 바꾸기 모드에서 찾을 내용이 있으면 바꿀 내용 칸으로 간다.
- **칸에서 단축키**: 같은 모드의 단축키 = 닫기, 다른 쪽 = 모드 바꾸기. 상자의 칸에 포커스가 있으면 `Alt+↑↓`(HIST-9)는 칸 몫이다.
  예전 설정 파일이 `Ctrl+H`를 다른 동작에 지정했으면 그 동작이 먼저다 (`action_for`가 먼저 돈다). 설정 창은 새로 지정하지 못하게 막는다
  (`Shortcuts::check`, "Ctrl+H은(는) 찾아 바꾸기와(과) 겹쳐요"). `Ctrl+F`는 원래 예약 키다.
- **지금 결과 = 버퍼 선택** (`select_range(끝, 처음)`): 선택 색으로 보이고, 그 줄은 커서가 있는 줄처럼 원문으로 펼쳐진다.
  열린 동안은 버퍼를 PRIMARY 선택 클립보드에서 떼어 둔다(`remove_selection_clipboard`, 닫을 때 `add_selection_clipboard`):
  칸이 글을 고르면(포커스·모두 고르기) PRIMARY를 가져가고, 그러면 GtkTextBuffer가 자기 선택을 풀어 지금 결과가 사라진다
  (선택한 글로 다시 열기·칸 사이 `Tab`에서 "2/5"가 "5개"로 바뀌던 문제). 그동안 문서에서 고른 글은 가운데 클릭 붙여넣기에 쓰이지 않는다.
  고른 뒤 `Preview::follow_selection`(키로 옮긴 것처럼 따라가기)과, 보이지 않으면 `scroll_to_mark(…, 0.5)`로 가운데에.
  사용자가 편집 영역에서 커서를 옮기면 그 자리가 다음 찾기의 기준(`anchor`)이 되고 개수는 `5개`로.
- **가린 결과**: 고른 뒤 틱 콜백(`watch_cover`)이 스크롤이 2프레임 멈추기를(최대 90프레임) 기다렸다가 상자 영역(`compute_bounds`)과
  결과 띠를 견준다. 겹치면 그만큼 위로 스크롤하고, 문서 맨 위라 모자라면 `Preview::add_top_room`으로 위 여백을 더한다
  (로그 "찾기: 상자에 가린 결과를 Npx 내림 (위 여백 +M)"). 더한 여백은 스크롤하면 접히고(`fold_extras`, 9절) 닫을 때 `release_top_room`이 되돌린다.
- **새로 세기**: 검색어·대소문자 구분이 바뀌면 바로, 문서가 바뀌면(`changed`) 유휴 시간에 한 번. 같은 (검색어, 구분)이고 문서가 그대로면
  다시 찾지 않는다. 상태가 바뀔 때마다 로그 `찾기: "검색어" 2/5`.
- **바꾸기**: [바꾸기]·바꿀 내용 칸 `Enter`는 선택이 결과일 때만 바꾸고(아니면 다음 결과로 가기만) `after_replace` 자리에서 다음 결과를 고른다.
  [모두 바꾸기]는 끝까지 찾아 뒤에서부터 바꾸고 한 사용자 동작으로 묶는다(실행 취소 한 번). 바꾼 수만큼 `doc_undo`를 세어 두고,
  칸에서 `Ctrl+Z`는 그동안 문서를 되돌린다(로그 "찾기: 칸에서 Ctrl+Z → 문서 되돌리기"). 칸 글을 고치면 칸의 되돌리기로 돌아간다.
  모두 바꾸기 뒤 잠깐 알림 "N곳을 바꿨어요" + `Ctrl+Z` 되돌리기. 문서를 바꿀 수 없을 때(닫는 중·넣기의 조합 확정 대기)는 바꾸지 않는다 (상태를 다시 보일 때 버튼도 끈다).
- **키**: 칸에서 `Enter` = 다음, `Shift+Enter` = 이전(바꿀 내용 칸에서는 `Enter` = 바꾸고 다음), 조합 중이면 `Enter`는 입력기로
  (로그 "찾기: 조합 중 Enter → 입력기", 기록 검색과 같음). 바꾸기 모드의 `Tab`/`Shift+Tab`은 두 칸 사이. `Esc` 단독은 아무 일도 없다 (EXIT-3).
  `Ctrl+Enter`·`Shift+Esc`는 칸에서도 저장·버리고 닫기.
- **붙여넣기**: 칸에 글자 없는 클립보드(그림·파일만)는 넣지 않고 경고 알림 "찾기 칸에는 글자만 붙여 넣을 수 있어요.".
- **칸에서 조합 중 닫기·모드 바꾸기** (`FindBar::settle_then`): 포커스를 옮기기 전에 칸의 조합을 칸에 확정한다. GNOME Wayland text-input은
  늦게 온 확정을 그때 포커스가 있는 위젯에 넣으므로(D43 ⑪) 그냥 닫으면 선택된 지금 결과를 조합 글자로 덮어쓴다. GtkText는 공개 reset이 없어
  키 컨트롤러에 붙은 입력기 문맥을 바로 reset하고(5a절),
  `commit_wait`(150ms)까지 칸에 확정이 들어오기를 기다린다 (편집 영역과 같은 `ui::ime::settle_then`, 칸의 `Composition`).
  안 들어오면(확정하지 않고 지우는 입력기) 조합 문자열을 칸에 직접 넣는다(유니코드 입력 문자열은 빼기, D32). 기다리는 동안 다른 닫기·모드 요청은 버리고,
  기록 열기는 이것과 편집 영역 확정(`image_input.settle_then`)을 차례로 기다린다. 버튼([바꾸기]·[모두 바꾸기])은 포커스를 가져가지 않으므로
  바꿀 내용에 조합 중인 글자를 넣어 쓴다(찾을 내용도 같음). 문서를 바꿀 수 없을 때 칸의 `Ctrl+Z`는 아무 일도 하지 않는다.
- **닫기**: 칠한 결과와 더한 위 여백을 거두고 편집 영역으로 포커스를 돌린다(선택은 지금 결과에 남음). 검색어는 다음에 열 때 그대로.
  기록 패널을 열면 먼저 닫는다 (`open_history_now`).

#### 테스트

- 단위: `find::tests` 10개, `table::tests::display_range_for_find_marks`, `theme::tests::find_match_contrast`·`code_tag_bg_matches_over_editor`, `shortcut::tests::conflicts_between_actions`(Ctrl+H),
  `hintbar::tests::priority`(찾기 자리).
- 통합 6개 (`tests/integration.sh`): `find_basic`(Enter·Shift+Enter 돌기, Esc 무시, Aa, 닫은 뒤 선택 덮어쓰기),
  `find_replace`(Tab, 바꾸고 다음, 모두 바꾸기 알림, 칸에서 Ctrl+Z), `find_covered`(첫 줄 오른쪽 결과 → 위 여백, 닫으면 되돌림),
  `find_panel`(상단 바 버튼, 기록 패널이 닫음, 패널 동안 Ctrl+F 무시), `find_preedit_enter`(칸에서 `Ctrl+Shift+U` 조합 중 Enter),
  `find_preedit_open`(편집 영역에서 데드 키 조합 중 Ctrl+F → 먼저 확정), `find_preedit_close`(칸에서 데드 키 조합 중 모드 바꾸기·닫기 → 칸에 확정, 문서 그대로).
- 좌표 (창 기준, 600px 창): 찾기 버튼 (396, 21) — 파일 넣기 버튼 왼쪽에 넣어 다른 버튼 좌표는 그대로. 상자 첫 줄 y 57(`Aa` x 426),
  둘째 줄 y 86([모두 바꾸기] x 540). 상자 배치를 바꾸면 `FIND_*`·`REPL_*` 상수를 다시 잴 것.
- 상자 높이가 바뀌면(열기·모드 바꾸기, `set_mode`) 지금 결과가 가리는지 다시 본다 (`watch_cover`).

#### 알려진 한계

- 정규식·낱말 단위 찾기·선택 안에서만 찾기는 없다. 찾는 대상은 원문이라 렌더링된 글(기호를 숨긴 글)과 다르게 맞을 수 있다 (D55).
- 상자는 지금 결과만 비켜 간다. 다른 결과나 보통 글은 상자 밑에 가릴 수 있다 (VS Code와 같음).
- ibus-hangul 조합 중 Enter·단축키는 실기기에서 볼 것 (CHECKLIST).

### 19. 경로 자동 완성 (EDIT-10, D57)

Claude Code·Codex 입력창의 `@` 파일 고르기를 lmp 안에서도 한다. 기준 폴더는 lmp 프로세스의 작업 폴더(CLI가 물려줌).

#### 파일

- `src/mention.rs` (순수, 단위 시험):
  - `token_before(줄 처음~커서)`: 끝의 공백 없는 낱말에서 맨 처음이거나 `(` 바로 뒤인 마지막 `@`. 질의에 `@`·`` ` ``가 있으면 아님.
  - `in_code(문서 처음~줄 처음, 줄 처음~@)`: `markdown::in_fenced_code` 또는 같은 줄의 닫히지 않은 백틱 묶음(`in_inline_code`, 같은 길이 묶음이 닫음).
    GTK 계층은 둘을 따로 부른다: 인라인은 키마다(줄 하나), 펜스는 줄 처음 자리마다 한 번 (`fence_cache`, 그 앞이 바뀌거나 닫으면 지움).
    인라인 코드를 쓰는 중(닫는 백틱이 아직 없음)이어도 코드로 본다. 여러 줄에 걸친 인라인 코드와 들여쓴 코드 블록은 보지 않는다.
  - `base_ok`: 절대 경로이고 `/`·홈 폴더 그 자체가 아님.
  - `collect`: `git_list`(`git ls-files -co --exclude-standard -z`, stdin·stderr /dev/null, `GIT_OPTIONAL_LOCKS=0`, `update::die_with_parent`,
    읽기 스레드 + `recv_timeout(2초)` 넘으면 kill, 출력 8MiB에서 끊음) → `from_git_output`(UTF-8 아닌 경로 빼기, 경로에서 폴더 뽑기, 2만 개).
    git이 실패하거나(작업 트리 아님·git 없음) 빈 목록이면 `walk`(너비 우선, 숨은 폴더·`.git`·`node_modules`·`target` 빼기, 숨은 파일은 넣음(git 목록과 같게), `file_type`로 링크 안 따라감,
    깊이 12·2만 개·2초).
  - `Entry`: 상대 경로(폴더는 끝 `/`), 소문자 사본·이름 자리·글자 수를 미리 둔다. `filter`: 순위(이름 시작 0 · 이름에 있음 1 · 경로에 있음 2 · 흩어짐 3,
    질의에 `/`가 있으면 경로로 0·2·3, 질의와 같은 폴더 빼기. 같은 파일은 남겨 맨 앞) → (순위, 글자 수, 경로) 순, `select_nth_unstable`로 50개만 정렬.
  - `Entry::insertion(뒤 글자)`: 파일 `경로 `(뒤가 이미 공백이면 공백 없이), 폴더 `폴더/`. `rest_overlap(경로, 커서 뒤)`: 커서 뒤(공백 전까지) 앞부분 가운데 경로 끝과 같은 가장 긴 것의 길이(대소문자 무시, 없으면 0). `plan`: (지울 커서 뒤 글자 수, 넣을 글, 커서 자리).
- `src/ui/path_complete.rs` (`PathComplete`): `ui/mod.rs`가 찾기 상자와 같은 `edit_area`(`gtk::Overlay`)에 올린다. 설정이 꺼져 있거나 git 메시지 모드(INT-11)면 만들지 않는다.
  상자(`lmp-pathc`)는 포커스를 받지 않는 `Label` 8줄 + "찾는 중…" 한 줄. 폴더 부분은 테마 `muted` 색(Pango 글자 속성), 고른 줄은 선택 색(`theme::path_css`).
- `src/config.rs`: `[editing] path_complete`(기본 true, `Field::PathComplete`). `src/ui/settings.rs`: 편집 절 셋째 줄 스위치.

#### 동작

- **언제 보나**: 버퍼 `changed`, 커서 마크 `mark-set`, 조합 끝(`preedit-changed` 빈 글)마다 `HIGH_IDLE` 유휴 하나로 묶어 `update`(그 프레임을 그리기 전).
  줄 처음~커서만 읽는다(키마다 문서 전체를 읽지 않음). `@` 낱말이 있을 때만 코드 안인지 본다.
- **여는 조건 (D57)**: 목록은 사용자가 그 `@` 낱말 안에서 직접 치거나 지웠을 때만 연다. 버퍼 `insert-text`·`delete-range`(기본 처리 전)에서
  `suppress`·`programmatic`이 아니고, `ARM_WINDOW`(500ms) 안에 글자 키가 편집 영역에 왔거나 조합이 바뀌었으면(Wayland text-input은 확정 글자를 키 없이 보냄)
  그 자리를 `armed`에 둔다. 글자 키(`typing_key`)는 수식키가 없고(Shift만 허용) 제어 문자가 아닌 글자를 내는 키 또는 `BackSpace`·`Delete`다.
  다른 키(`Shift+Insert`, `Ctrl+V`, `Ctrl+Z`, 방향키 등)는 기록을 지우고, Ctrl·Alt·Super 키는 조합 기록도 지운다(ibus-hangul은 `Ctrl+Z`에서 조합을 확정하고 키를 넘겨, 방금 바뀐 조합으로 실행 취소가 사용자 편집으로 세지 않게). 붙여넣기는 모두 `gtk_text_buffer_paste_clipboard`를 거쳐 넣은 뒤 같은 처리 안에서
  `paste-done`을 내므로 거기서 `armed`를 지운다(가운데 단추·메뉴·이미지 입력의 `paste_clipboard`까지). 지우기는 `MAX_ARM_DELETE`(8글자) 이하이고 공백(줄바꿈 포함)이
  없을 때만 센다(줄 잇기로 다음 줄 낱말이 `@` 낱말에 붙었을 때 `Enter`가 그 낱말을 지우지 않게). `Alt+↑` 기록 불러오기는 창 캡처 단계가 먼저 먹어
  편집 영역 키 기록에 오지 않고, 불러온 글은 `suppress` 안에서 들어가 `armed`가 되지 않는다. 시작 문서·실행 취소도 키 기록이 없거나 글자 키가 아니라 열지 않는다.
  `update`는 `armed`도 떠 있는 목록도 없으면 바로 돌아가고, 같은 `@`의 목록이 떠 있거나
  `armed`가 (`@`, 커서] 안일 때만 연다. 닫으면(`Esc` 포함) `armed`를 지우므로 커서만 옮겨서는 다시 뜨지 않고, 그 낱말을 다시 쳐야 뜬다. 조합 중이면 아무것도 바꾸지 않는다(버퍼에 조합 글자가 없으니 확정된 글자로만 거른다).
  선택이 있거나, 편집 영역에 포커스가 없거나(찾기 칸·기록 검색 창), 편집할 수 없으면 닫는다. 포커스가 나가면(`EventControllerFocus::leave`) 닫는다.
- **모으기**: 처음 `@` 낱말이 나올 때 `gio::spawn_blocking`으로 한 번. 그동안 "찾는 중…"을 보이고, 끝나면 다시 `update`. 창이 떠 있는 동안 다시 모으지 않는다.
  창을 닫으면 프로세스가 끝나며 스레드도 끝나고 git은 `PR_SET_PDEATHSIG`로 함께 끝난다 (INT-2).
- **자리**: `@` 글자의 `iter_location` → 위젯 좌표 → `compute_point`로 겹침 좌표. 아래 공간이 모자라면 위, 둘 다 모자라면 넓은 쪽에 들어가는 줄만.
  너비 380px(창이 좁으면 줄임), 왼쪽은 `@`에서 8px 앞. 겹침에 `set_clip_overlay`(편집 영역 밖에 안 그림). 떠 있는 동안 틱 콜백이 프레임마다
  (겹침 크기, `@` 자리, 줄 높이)를 보고 바뀌면 다시 놓는다(스크롤·창 크기·줄바꿈). `@` 줄이 조금도 안 보이면 숨기고(`hidden`) 키를 먹지 않는다.
- **키**: 창의 캡처 단계 처리기(`attach_shortcuts`)가 사용자 단축키·찾기 단축키를 본 다음 `PathComplete::key`를 부른다(기록 패널이 열린 동안은 안 부름).
  먼저 예약된 `update`가 있으면 돌린다(몰려 온 키 사이에 낡은 목록으로 넣지 않게). 목록이 떠 있고(숨지 않고) 조합 중이 아니고 수식키가 없을 때만
  `↑`/`↓`(끝에서 돎)·`Enter`·`Tab`(넣기)·`Esc`(닫기)를 먹는다. 그래서 behavior의 `Tab` 들여쓰기와 리스트 이어쓰기보다 먼저다.
  결과가 아직 없거나(찾는 중) 커서 앞이 더는 그 `@` 낱말이 아니라 넣지 못하면 키를 그대로 보낸다.
- **넣기**: 커서 앞이 여전히 그 `@` 낱말인지 보고, `@` 뒤~커서와, 커서 뒤(같은 줄)에서 고른 경로 끝과 겹치는 앞부분(`mention::plan`/`rest_overlap`)만 지우고 `Entry::insertion`을 넣는다(뒤가 이미 공백인 파일이면 그 공백 뒤로 커서).
  겹치지 않는 커서 뒤 글(조사 `를`, `.)`, `**`, 이모지, 다른 낱말)은 남는다(리뷰 3: 옛 `word_rest`는 공백·문장 부호 전까지 통째로 바꿔 사용자 글을 지웠다).
  `begin_user_action`으로 묶어 실행 취소 한 번, 묶음 안은 늘 동작 둘 이상(`경로 ` 넣고 끝 공백 지우기, `image_input`과 같음)이라 빈 질의(지울 것 없음)여도
  GTK 실행 취소가 앞뒤에 친 글과 합치지 않는다, `suppress`로 리스트 이어쓰기·확정 횟수·`armed`에서 뺀다.
  파일이면 닫고, 폴더면 `armed`를 넣은 자리로 다시 두어(넣기는 `suppress`라 스스로 열지 않으므로) 바뀐 버퍼로 다시 `update`해서 `폴더/` 질의로 그 안을 거른다. 마우스는 단추를 뗀 뒤 유휴 시간에 넣는다
  (누른 채 상자를 숨기면 "Broken accounting of active state" 경고). 그때 조합 중이면 `ui::ime::settle_then("경로 넣기")`로 먼저 확정하고
  누른 항목을 넣는다(확정 뒤 `update`를 따로 부르지 않는다. 폴더면 넣기가 다시 연다)(D43 ③: 커서 옮기기가 입력기를 reset해 조합 글자가 사라지거나 경로 뒤에 붙지 않게).
- **닫기**: 기록 패널 열기(`open_history_now`), 찾기 상자 열기(`set_on_toggle`), 포커스 나감, 낱말이 깨짐(공백·커서 이동·`@` 지움), 맞는 것 없음.
- **로그**: `경로 완성: 모음 git|walk N개 (Mms)`, `경로 완성: 열기 "질의" N개`(찾는 중이면 `(찾는 중)`), `경로 완성: 거르기 "질의" N개`, `경로 완성: 넣기 경로`,
  `경로 완성: 닫기`, `경로 완성: 작업 폴더가 없거나 너무 넓어(/, 홈) 끔`.

#### 테스트

- 단위: `mention::tests` 10개 (낱말 규칙, 커서 뒤 겹침(`rest_overlap`·`plan`, 리뷰 3 재현 입력 전부: 마침표·따옴표·조사·오타·`**`·이모지·다른 낱말·폴더 뒤 `/main.rs`)·정확한 파일 경로, 인라인 코드·펜스, 기준 폴더, 순위, 한글·나누기·넣을 글, git 출력, 직접 훑기 제외·상한, 실제 git 저장소(하위 폴더 기준 포함),
  2만 개 거르기 시간: 디버그 250ms·릴리스 16ms 안. 이 기계 릴리스 약 3ms), `config::tests`(`path_complete`).
- 통합 14개: `path_complete_git`(`@ma` → `Enter` = `@src/main.rs `, 실행 취소 두 번으로 `@ma`(목록은 안 뜸), 기록 패널이 닫음, `Esc` 뒤 `←`로는 안 뜸·`↑`는 줄 이동·`Enter`는 줄바꿈),
  `path_complete_noopen`(시작 문서의 `@경로` 끝·`Alt+↑` 기록에서는 안 뜸, 정확한 경로 `@src/main.rs`가 `examples/src/main.rs`로 안 바뀜, 낱말 가운데서 넣기, 몰려 온 `BackSpace`×3 + `Enter`는 줄바꿈),
  `path_complete_click_preedit`(`Ctrl+Shift+U` 조합 중 클릭 → 먼저 끝내고 넣기), `path_complete_git_hang`(멈춘 가짜 `git` → 2초 뒤 직접 훑기, 모으는 중 닫기 1.5초 안·git 안 남음),
  `path_complete_scrolled`(휠로 `@` 줄을 밖으로 → 숨고 `Enter`는 줄바꿈, 창 크기 바꾸면 다시 놓기),
  `path_complete_dir`(직접 훑기, `- (@sr` → `Tab`으로 `src/`, 그 안 2개, `↓`로 돎, 마우스로 `src/util.rs`, 닫힌 뒤 `Enter`는 리스트 이어쓰기),
  `path_complete_code`(펜스·인라인 코드·이메일·`` `@sr` ``·줄 앞에 백틱을 넣은 `@`에서는 안 뜨고 모으지도 않음), `path_complete_preedit`(데드 키 조합 중 `Enter`는 입력기 몫, 확정한 글자로 다시 거름),
  `path_complete_paste`(`Shift+Insert`·Shift를 먼저 누른 `Ctrl+Shift+V`·친 바로 뒤 가운데 단추 붙여넣기로는 안 뜸), `path_complete_join`(`BackSpace`·`Delete`로 줄 잇기 뒤 `Enter`는 줄바꿈, 다음 줄 낱말 그대로, 넣을 때 뒤의 ` .`·` ,` 남김),
  `path_complete_rest`(`(see @ma|.)`·`@ma|를`·`@src|/main.rs` + 폴더 → 붙은 글 남김), `path_complete_undo_empty`(빈 질의로 파일·폴더 넣은 뒤 `Ctrl+Z`는 뒤에 친 글·넣기만 되돌림),
  `path_complete_click_dir`(조합 중 폴더 줄 클릭 → 확정 뒤 `폴더/`로 열린 채 그 안을 거름),
  `path_complete_off`(설정 끔, `COMMIT_EDITMSG`, 작업 폴더 = 홈). 작업 폴더는 `pc_start`가 `pushd`로 정한다(다른 테스트는 테스트를 돌린 폴더 그대로).
- 좌표: `path_complete_dir`의 둘째 줄 (100, 120), `path_complete_click_preedit`의 첫 줄 (100, 96) (600px 창, 첫 줄에 커서). 설정 창 편집 페이지는 이 스위치 (531, 225)가 들어와 단축키 줄이 51px 내려갔다
  (버리고 닫기 [변경] (533, 372), 기록 열기 (533, 423), 파일 삽입 (533, 474)).

#### 알려진 한계

- 경로에 공백이 있으면 그대로 넣는다 (에이전트가 공백에서 끊을 수 있음, README). 따옴표 규칙이 CLI마다 달라 감싸지 않는다.
- 목록은 창을 연 뒤 처음 한 번 모은다: 그 뒤 만든 파일은 다음 창부터. 2만 개를 넘는 저장소는 얕은 것·앞의 것만.
- 유니코드 정규화(NFC/NFD)는 맞추지 않는다 (macOS에서 만든 NFD 이름은 한글 질의에 안 맞을 수 있음). 대소문자 무시는 글자마다 소문자.
- 목록은 편집 영역 밖으로 나가지 못한다 (겹친 상자, D57). 아주 낮은 창에서는 8줄이 다 안 보일 수 있다.
- 키도 조합도 없이 확정 글자만 보내는 입력기(일부 ibus-table·m17n, 화면 키보드)로 친 글자는 목록을 열지 않는다. 키를 누른 뒤 500ms보다 늦게 오는 확정도 열지 않는다.
  (버퍼 신호로는 사람이 친 글과 프로그램이 넣은 글을 가를 수 없어 키·조합 기록으로 가르기 때문, D57.)
- ibus-hangul 조합 중 `Enter`·`↑↓`, `Shift+Insert`·가운데 단추 붙여넣기, GNOME Wayland에서의 자리는 실기기에서 볼 것.

### 20. 긴 코드 블록 접기 (MD-14, D59)

커서 밖에서 긴 펜스 코드 블록의 뒷부분을 접고 "⋯ N줄 더 보기" 막대 한 줄을 보인다. 9절 "블록 대체"를 그대로 쓴다 (버퍼는 원문 그대로).

- **분석** (`preview.rs`, 순수): `analyze` 뒤 `Analysis::fold_code(원문, 기준)`. 내용 줄(펜스 줄 빼고)이 `기준`과 `FOLD_KEEP`(5)보다 많은
  펜스 블록(` ``` `·`~~~`, 닫는 펜스 없는 것, 인용 안의 블록 포함)마다 `CodeFold { lines, hidden, key }`를 만들고 `Unit::block`에 번호를 둔다.
  `lines` = 여섯째 내용 줄부터 단위 끝(닫는 펜스 포함), `hidden` = 숨은 내용 줄 수(닫는 펜스 빼고, 막대의 N), `key` = 접는 줄 원문 해시.
  들여쓴 코드 블록은 접지 않는다. 기준 0이면 아무것도 하지 않는다.
- **줄 모양** (`resolve`, 커서 밖): 받침 줄(`lines`의 첫 줄)과 마지막 줄은 `Hidden` + `Collapse`, 그 사이 줄은 `Style::Invisible`
  (GTK `invisible`, 높이 0) 하나. `Hidden`만으로는 줄마다 약 2px이 남아 막대 아래가 길어졌다. 받침 줄·마지막 줄을 남기는 것은
  ↑/↓로 블록에 들어올 수 있게 (GTK는 높이 0인 줄을 건너뜀). 모든 줄에 `Deco::CodeBg`, 받침 줄에 `Deco::Block`.
  원문 규칙은 표와 같다: `raw_lines`가 블록 어느 줄에서든 단위 전체 (MD-R2).
- **막대** (`ui/blocks.rs` `FoldBar`): 한 줄 높이(본문 글자 크기 × 26/14), 위에 1px 구분선(`border`), 흐린 글자(`muted`).
  찾기 결과가 숨은 줄에 있으면 오른쪽에 찾기 색 알약 "찾은 결과 K개". `line_y(0)` = 0, 그 뒤 줄은 막대 아래 끝이라 화면 튐 보정(MD-R3)은
  받침 줄을 막대 위에, 닫는 펜스를 막대 아래에 맞춘다. 자리는 받침 줄과 마지막 줄만 재고(`folded_heights`) 가운데 줄은 0.
- **칠하기** (`ui/preview.rs`): 가운데 줄은 늘 `[Invisible]` 하나(인용 안 블록도 인용 구간을 뺌: 섞이면 "이미 칠함"으로 보지 못해 입력마다
  남은 줄 전체를 다시 칠해 2,000줄 인용 블록에서 글자마다 0.5초 걸렸다)이고 문법 강조를 붙이지 않고 `paint_hidden`이 덩어리째 한 번에 칠한다 (태그 범위째 떼기, 바탕 태그
  하나, `invisible` 하나). 그래서 접히는 4,000줄 파일을 블록 밖에 넣어도 지금 칠하는 줄 수 상한(D43 ②)을 지킨다 (예외는 아래 "편집으로 펼침"). 덩어리 안 줄은 바탕 태그가 같아 줄
  경계가 없으므로, 하나씩 다시 칠할 때는 `boundary_after`가 거짓이 되어 태그마다 찾아 뗀다 (`remove_all_tags`가 덩어리 끝까지 훑어
  2,000줄 블록을 펼치는 데 160ms 걸렸다). 펼칠 때는 보이는 근처·커서 근처 밖 줄의 문법 강조(색만)를 유휴 시간에 미루고
  (`syntax_only`), 그 줄들은 `paint_code_runs`가 덩어리로 칠한다: 줄 전체 구간(`CodeBlock`, 인용 안이면 `Quote`)은 덩어리째, 인용 줄의 `> `
  기호 같은 줄 일부 구간은 줄마다. 이미 강조가 붙은 줄은 미루지 않는다. 커서 이동·편집(보이는 곳 위 원문 줄, 커서와의 사이) 모두 이렇게 칠하고,
  원문 범위 안에 접는 블록이 하나라도 있으면 쓴다(`raw_folds`). 2,000줄 블록: 문서 끝에서 Ctrl+Z로 화면 위 깊은 곳에 들어감 프리뷰 9ms
  (고치기 전 105ms), 블록 뒤에 글이 있을 때 Ctrl+A 5ms(73ms), 인용 안 블록에 ↑로 들어감 13~16ms·키→프레임 41~48ms(57ms·87ms).
- **화면 튐**: 펼친 가운데 줄은 GTK가 아직 재지 않아 높이 0으로 남는다. `restore_line`은 접은 코드 블록이면 받침 줄이 화면 안이어도
  `walk`로 재고, `walk`는 끝을 고정할 줄의 y가 아니라 화면 마지막 픽셀의 줄로 보며, 스크롤 범위(upper)가 묵은 높이로 짧으면 넓혀서 스크롤한다.
- **편집으로 펼침**: 실행 취소·바꾸기로 커서가 화면 아래 접힌 블록 깊은 곳에 들어가면, 보이는 곳과 커서 사이 원문 줄의 높이를 지금 바꾸고
  (강조는 미룸) 커서 따라가기(`follow_cursor`)를 건다. 전에는 그 줄들이 높이 0으로 남았다가 유휴 칠하기가 펼치며 커서 줄을 화면 밖(28,000px)으로 밀었다.
  이 사이에는 줄 수 상한(D43 ②)을 두지 않는다(예외): 상한을 두면 남은 줄이 다시 높이 0으로 남는다. 짧은 블록 안에 4,000줄을 붙여 넣으면
  4,003줄을 지금 칠하고 약 11ms(20,000줄 32ms, 강조는 미루므로 줄당 비용이 작다).
- **invisible의 대가**: GTK의 "보이는 글자" API가 가운데 줄을 뺀다.
  - 낱말 이동(`Ctrl+←/→`): GTK는 보이는 낱말만 세어 블록 아래 줄 맨 앞에서 `Ctrl+←`가 받침 줄(숨김 글자는 보이는 글자로 침)까지 2,000줄을
    거슬러 갔다. `move-cursor`에서 보이는 낱말과 모든 낱말로 센 자리가 다르면 모든 낱말로 직접 옮긴다(`word_move`, 로그 "코드 접기: 낱말 이동").
    받침 줄도 `invisible`로 하면 막대 자리(`pixels-above-lines`)를 잡을 줄이 없어진다.
  - 복사·잘라내기: 클립보드 text/plain은 보이는 글자로 만들어져, `Ctrl+A` 바로 뒤 `Ctrl+C`(다시 칠하기 전)면 접힌 줄이 빠졌다.
    `copy-clipboard`·`cut-clipboard` 앞에서 예약된 다시 칠하기를 먼저 한다.
  - 스크린 리더: 접힌 줄이 빠지고 그 뒤 캐럿 위치가 어긋난다 (GTK 접근성이 보이는 글자만 씀, 소스로 추론). 한계.
- **클릭** (MD-R6): 막대의 `hit`은 (0, 0) = 첫 숨은 줄 맨 앞. 로그 "코드 접기 막대 클릭 → 줄:바이트".
- **찾기** (EDIT-9): 개수·다음·이전은 원문 기준 그대로. 숨은 줄의 결과는 막대의 개수로만 보이고, 그 결과로 가면 선택이 블록에 들어가 펼쳐진다.
  `find_lines`는 숨은 줄을 칠하지 않는다.
- **로그**: "코드 접기: 줄 N 숨김 M줄 (접은 줄 a..b)"(받침 줄을 접힌 모양으로 칠함, N은 여는 펜스 줄), "코드 접기 막대: 줄 a 숨김 M줄 높이 h".
- **펜스 판정**: 여는 펜스는 앞의 공백·인용 `>`·목록 표지(`- `, `1. ` 등)를 떼고 보고(`fence_open`), 닫는 펜스는 여는 펜스와 같은 글자로
  그 길이 이상이고 뒤에 공백만 있어야 한다(`fence_closes`). 분석의 닫는 펜스 줄 표시(`LineBlock::CodeFence`)와 접기의 숨은 줄 수가 같은 규칙을 쓴다
  (```` 블록 안의 ``` 줄, ``` 블록 안의 ~~~ 줄은 내용).
- **낱말 이동의 출발점**: Shift 없이 선택이 있으면 GTK처럼 방향 쪽 선택 끝(←는 앞끝, →는 뒤끝)에서 센다.
- **설정**: `[appearance] fold_code_lines`(기본 `FOLD_CODE_DEFAULT` 30, 0 끔, 10~1000). 설정 창 일반 › 모양의 − / +는 10줄씩
  (`config::fold_code_step`, 10에서 −면 끔). 기록 패널 미리 보기는 접지 않는다 (`fold_code: 0`).

#### 테스트

- 단위 (`preview::tests`): `code_fold_range`, `code_fold_unclosed_and_indented`, `code_fold_resolve`(줄마다 태그, `fold_middle`, 원문 범위),
  `code_fold_key`, `code_fold_keeps_syntax_cache`, `code_fold_two_blocks_and_table`, `random_docs_both_modes`(접기 불변식). `config::tests::fold_code_lines_values`.
- 통합 (`tests/integration.sh`): `code_fold_basic`(막대·클릭으로 펼침·나가면 접힘, 바이트 그대로), `code_fold_up_down`(↑로 닫는 펜스에 들어와도
  커서 줄이 그 자리, ↓로 나가도 그 자리), `code_fold_limits`(30줄은 안 접히고 31줄은 접힘, 닫는 펜스 없는 블록, 설정 0), `code_fold_big_insert`(4,000줄 파일 넣기:
  지금 칠한 줄 400 이하, 가운데 줄 한 덩어리), `code_fold_find`(숨은 줄 결과로 가면 펼침, 개수 그대로),
  `code_fold_quote`(인용 안 1,000줄 블록 밖 입력에 다시 칠한 줄 20 이하), `code_fold_undo`(화면 밖 깊은 곳 Ctrl+Z 뒤 커서 줄이 화면 안),
  `code_fold_word`(Ctrl+←·Shift+Ctrl+←·선택 뒤 Ctrl+←·접힌 채 Ctrl+→가 블록을 건너뛰지 않음), `code_fold_copy`(Ctrl+A 바로 뒤 Ctrl+C·Ctrl+X가 원문 그대로). 태그 기록은 바뀌는 곳만 남으므로
  덩어리 안 줄은 `tags_over`로 본다. `syntax_long_block`·`syntax_big_insert`는 블록 끝 줄 강조를 보므로 접기를 끄고 돈다.
  `settings_window`에 + 한 번 → `fold_code_lines = 40`.
- 성능 (Xvfb, 2,000줄 rust 블록): `PERF_CODE=1 tests/perf.sh`는 접기를 끄고 블록 안을 잰다 (접기 전 빌드와 같음: 글자 입력 키→프레임 p95 17.5ms).
  `PERF_FOLD=on`을 더하면 접힌 채로 블록 바로 아래(문서 끝)에서 입력한다: 프리뷰 중앙 0.8ms, 키→프레임 중앙 13.8 / p95 22.1ms
  (접기 전 빌드의 같은 자리 9.5 / 17.7ms 안팎). 아래 "알려진 한계"의 프레임 비용과 드나들기 비용.

#### 알려진 한계

- 접힌 블록이 화면에 보이는 동안 프레임마다 숨은 줄 수에 비례한 비용이 든다: GTK `gtk_text_layout_snapshot`이 화면 첫 줄~끝 줄 사이 모든 줄에
  `get_line_display`를 부르고 줄 표시 캐시도 밀린다 (GTK 쪽이라 받아들임, D59). 블록 바로 아래 입력의 키→프레임 중앙 / p95:
  2,000줄 12.5 / 20~22.7ms (접기 전 9.5 / 17.7~17.9, p95 +4~5ms), 8,000줄 19 / 29ms (접기 전 12 / 18). 블록이 화면 밖이면 차이가 없다.
- 블록 드나들기가 느려졌다: 최대 38~50ms (접기 전 18ms). 펼친 줄을 GTK가 재는 시간이다. 아래에서 ↑로 들어가면 GTK가 줄을 재는 동안
  커서 줄이 어긋났다가 제자리로 온다: 2,000줄은 1프레임 95px, 8,000줄은 5프레임 95px (`walk`가 프레임 예산을 넘겨 다음 프레임에 이어 감).
- 스크린 리더에는 접힌 줄이 빠진다 (위 "invisible의 대가").
- 숨은 줄의 찾기 결과 위치는 막대의 개수로만 알 수 있다.
- 접은 상태를 블록마다 기억하거나 손으로 접고 펴는 기능은 없다 (D59).

### 21. 표 넣기·편집 (TBL-5~8, D65·D66·D67)

원문 표를 손으로 치지 않고 넣고 고치게 한다. 규칙은 `src/table_edit.rs`(순수), 버퍼에 적용·위젯은 `src/ui/table_tools.rs`(`TableTools`),
격자 편집 그리기는 `src/ui/preview.rs`·`src/ui/blocks.rs`. 버퍼는 늘 원문이고(1절) 바뀌는 바이트만 바꾼다 (INT-5).

- **표 범위**: 어느 줄부터 어느 줄까지가 표인지는 라이브 프리뷰의 문서 분석(`preview::Analysis::unit_of`, `UnitKind::Table`)으로 정한다.
  `ui::preview::Preview::unit_at`이 지금 분석을 돌려주고, 분석이 버퍼보다 늦으면(`text_dirty`, 입력 직후) `TableTools`가 그 자리에서
  `preview::analyze`를 다시 돌린다 (키 하나에 한 번, 표 안에서 Tab·Enter를 누를 때만). `LMP_PREVIEW=off`여도 같은 분석을 쓴다.
  `table_edit::editable`이 거르는 표(두 줄 미만, 구분 줄에 칸 없음, 리스트 항목 안 `- | a |`)는 다루지 않는다.
  커서 줄에 파이프가 없으면(표 바로 뒤에 붙어 행이 된 글, D28) 표 밖으로 본다.
- **위치**: `table_edit`은 표 첫 줄(머리글)을 0번으로 하는 줄 번호와 **줄 시작 기준 바이트**만 다룬다. 결과는 `Plan { changes, cursor }`:
  `Change::Edit { line, range, text }`(줄 안 바꾸기), `Insert { at, text }`(앞 줄 끝에 줄바꿈 + 글), `Delete { line }`(줄을 줄바꿈까지).
  `TableTools::apply`가 뒤에서부터 적용하고(앞 위치가 흔들리지 않게) 줄바꿈은 문서 규칙(D19, `crlf`)을 따른다. 마지막 버퍼 줄을 지울 때는
  앞 줄바꿈을 지운다. 모두 `begin_user_action` 하나(`Ctrl+Z` 한 번)이고 `EditState.suppress`로 리스트 이어쓰기 등을 막는다.
- **열 넣기·지우기** (`insert_col`·`delete_col`): 줄마다 칸을 나눠(`parse_row`, `\|`만 글자, 인라인 코드 안 파이프도 칸 경계 = GFM) 그 칸
  자리만 바꾼다 (`diff_line`으로 앞뒤 같은 바이트를 뺀 `Edit`). 구분 줄 새 칸은 ` --- `. 칸이 모자란 본문 행은 그대로, 여닫는 파이프 없는
  줄은 맨 앞·맨 뒤에 넣을 때 파이프를 더하고, 지운 뒤 파이프가 없어지는 줄은 `| … |`로 감싼다.
- **넣기** (`empty_table`·`insertion`): D65 ②. 넣는 기준 줄은 커서가 여러 줄 단위(표, 밑줄 제목) 안이면 그 단위 마지막 줄, 아니면 커서 줄.
  코드 블록 안 판정은 분석의 `UnitKind::CodeBlock`(펜스 줄 포함)이다.
- **격자 편집** (TBL-5, D66): 커서가 표 안이어도 표를 원문으로 바꾸지 않고 칸 안에서 편집한다. 버퍼 커서는 숨긴 표 원문 줄 위에 있고,
  화면에만 칸 안 캐럿을 그린다.
  - 상태: `Preview::render`가 `grid_state(삽입 줄, 삽입 바이트, 선택 끝 줄)`로 `GridEdit { lines, active: Active, line, span, snap }`를 정한다.
    조건은 삽입·선택 끝이 같은 `UnitKind::Table` 단위 안, `table_edit::editable`, 표 모델이 있음(D32 큰 표가 아님). 그러면 원문 범위(`raw`)를
    비워 표가 격자로 남는다. `grid`가 바뀌면(표·활성 칸) 그 표의 모든 줄을 다시 칠하고(받침 줄이 활성 칸을 섞은 표시물을 씀), 편집 영역에 CSS
    클래스 `lmp-grid-edit`를 붙인다: GTK 캐럿(`caret-color`)과 선택 색을 투명하게. GTK 4.14는 캐럿 색을 `> text`가 아니라 `textview` 노드에서
    읽으므로 둘 다에 준다. 그래서 진짜 캐럿 색은 글자 색이고, 칸 캐럿도 글자 색(`BlockColors::caret`)으로 그린다.
  - 커서 맞추기: `table_edit::snap`이 칸 글자 밖 커서(줄 맨 앞·파이프·여백·구분 줄)를 가까운 칸 글자로 옮길 자리를 주고, `render`가 내부 상태를
    놓은 뒤 선택이 없을 때만 `place_cursor`한다 (로그 `격자 편집: 커서를 칸 안으로 L:B`). 칸 안 범위는 `cell_span`(앞뒤 공백 뺀 글자, 빈 칸은 가운데
    한 점)에 커서 자리를 더한 `cell_span_at`이다: 파이프 옆 여백 한 칸보다 안쪽 공백 위 커서는 그대로 둔다. 이것이 없으면 `New` 뒤에 친 공백 뒤
    커서가 글자 끝으로 끌려가 다음 글자가 공백 앞에 붙었다 (`New York` → `NewYork `, 통합 시험 `table_grid_edit`의 `Ctrl+Backspace`가 잡음).
  - 활성 칸 그리기: `BlockCache::get(..., active)`가 `Active { row, col, raw, start }`를 열쇠에 섞어 따로 만든 표시물을 준다. 그 칸은 기호를 뺀
    글자 대신 원문 글자 `raw`를 런 하나(`exact`, 원문 시작 `start`)로 가져 `source_at`·`display_range`가 원문 바이트로 바로 간다. 칸 너비도 원문
    글자로 잰다. `paint`가 `cell_edit`으로 `CellEdit { caret, sel, marks, preedit, text }`를 만들어 `draw_edit`에 넘긴다: 캐럿은 1px 막대
    (`index_to_pos`), 칸 안 선택은 강조색 배경, 여러 칸에 걸친 선택은 찾기 결과처럼 줄마다 원문 범위(`marks`), 조합 중 글자는 레이아웃 사본에
    끼워 밑줄 + 옅은 배경(MD-R5). 표시물이 칠하기보다 늦을 때를 위해 `text`에 버퍼의 지금 칸 글자를 실어 그린다.
  - 조합 (D67): `render`는 격자 편집 중이면 조합 중에도 돈다 (`self.grid`가 있을 때만. 격자 밖 조합은 MD-R5대로 미룸). `preedit-changed`도
    격자 편집 중이면 다시 칠하기를 예약한다. 조합 중이면 `Active::preedit`에 (원문 안 커서 바이트, 조합 문자열)을 넣어 표시물 열쇠가 바뀌고,
    `TableBlock::build`는 그 칸 레이아웃의 사본(`CellView::sized`)에 조합 글자를 끼워 너비(`natural`·`widest_word`)와 행 높이를 잰다. 칸
    레이아웃 글자는 `raw` 그대로라 `hit`·`source_at`은 원문 바이트와 1:1이다. 조합 중에는 원문 범위를 비워 두고(표를 원문으로 바꾸지 않음)
    커서 맞추기(`snap`)도 하지 않는다. 이것이 없을 때 GNOME Wayland(text-input-v3: 확정과 다음 조합이 한 `done`에 옴)에서는 낱말이 끝날 때까지
    조합이 끝나지 않아 칠하지 않았고, 머리글 칸 확정의 `after_edit`가 받침 줄(`Deco::Block`) 상태를 비운 채 남아 `paint`가 표시물을 못 찾았다
    (격자가 사라지고 `table_box`가 없어 막대가 줄 끝 x로 감). 본문 칸은 받침 줄이 남아 격자는 보였지만 옛 열 너비의 레이아웃에 조합 글자를
    끼워 칸 안에서 줄바꿈되었다.
  - GTK 조합 글자: GTK 4.14 `add_preedit_attrs`는 조합 글자에 줄 글꼴(`style->font`)만 쓰고 `font_scale`을 넣지 않아, 숨긴 줄(`Style::Hidden`,
    ×`HIDDEN_SCALE`)에서도 제 크기로 놓였다 (줄이 높아져 아래 글이 20px쯤 내려감, ibus X11은 검은 바탕 조합 글자가 표 위에 보임).
    `place_ime_tag`가 격자 편집 줄 하나에 태그 `lmp-grid-ime`(배율 `1/HIDDEN_SCALE`, 글자 크기 = 본문 글꼴 크기 × `HIDDEN_SCALE`을 정수로
    버림, 절대 크기면 절대 크기)를 둔다. GTK는 태그 배율을 곱하고(0.02 × 50 = 정확히 1.0) Pango도 배율 곱을 정수로 버리므로 숨긴 줄 글자
    크기는 같고, 조합 글자만 줄인 크기다. 매 칠하기 끝에 둔다 (줄을 다시 칠하면 `clear_tags`가 뗌. 다른 줄에 남은 범위는 지움). 본문 글꼴이
    바뀌면(SET-7) 크기를 다시 넣는다(`ime_font`). 글자 크기를 넣기 전에는 태그를 두지 않는다 (배율만 있으면 숨긴 줄이 제 크기가 됨).
  - 키 (`TableKey::Move`·`Erase`·`Pipe`, `grid_only`): 같은 갈고리(`EditState::table_keys`)에서 받는다. 처리 전에 `Preview::grid_editing()`이
    밀린 다시 칠하기를 먼저 해(조합 중이 아니면) 맞춘 커서 자리에서 본다. 규칙은 `table_edit::step`(←→↑↓ Home End Ctrl+←→, `Go::To/Above/Below`),
    `extend`(Shift: 칸 안에서만), `erase`(칸 경계면 `None` = 키를 먹음, 글자 하나는 GTK에 맡김, Ctrl 낱말은 직접 지움), `cell_text`(`|` → `\|`,
    줄바꿈·탭 → 공백). 표 밖에서 `↑`·`↓`가 격자 표로 들어가면 `enter_grid`가 `Preview::grid_entry`로 같은 x의 칸 자리를 찾는다. 조합 중 지우기 키는
    입력기에 맡기고, 다른 키는 확정 뒤(`key_after_settle`) 처리한다. `Tab`·`Enter`는 칸 안 선택이 있어도 표 규칙이다. 문서 맨 위 표의 첫 머리글 칸
    맨 앞(`at_first_cell_start`) `Enter`는 `line_above_table`이 버퍼 맨 앞에 줄바꿈 하나를 넣는다.
  - 붙여넣기: 편집 영역 `paste-clipboard` 신호(이미지 붙여넣기 다음에 이음)에서 격자면 기본 처리를 막고, 조합을 확정한 뒤 클립보드 글을 읽어
    `grid_insert`(선택 지우기 + `cell_text` + `insert_interactive_at_cursor`, 사용자 동작 하나)로 넣는다.
  - 마우스: 격자 클릭은 `hit`(활성 칸은 원문 바이트) → `place_cursor`, 두 번·세 번 누르기는 `select_in_cell`(`table_edit::select_at`),
    끌기는 클릭과 묶은 `GestureDrag`(캡처 단계)가 `drag_select`(`table_edit::drag_to`: 누른 칸 안으로 줄임, 격자 밖이면 끈 방향으로 칸 끝·처음).
  - 도구 막대 자리(`place`): 격자면 `Preview::table_box`(버퍼 좌표 격자 상자) 오른쪽 끝, 높이는 첫 본문 행 줄 위까지(머리글 행). 숨긴 줄의
    줄 끝 x는 격자와 상관없어 쓰지 않는다.
- **표 안 키** (`EditState::table_keys`): `behavior::attach_tab`의 편집 영역 캡처 키 처리기가 들여쓰기보다 먼저 부르는 갈고리(`KeyHook`).
  창 캡처 처리기(단축키·찾기·경로 목록)가 먼저 돌므로 경로 목록이 떠 있으면 그쪽 `Tab`·`Enter`가 이긴다. 조합 중(`state.composing()`)이면
  키를 멈추고 `image_input.settle_then("표 키", …)`로 확정한 뒤 같은 키를 처리한다. 확정 뒤 표 규칙이 없는 `Enter`(커서가 표 밖으로 나감 등)는
  `insert_interactive_at_cursor("\n")`로 줄바꿈을 넣는다 (키를 이미 먹었으므로). 표 안 `Tab`은 칸을 못 옮겨도(첫 칸 `Shift+Tab`) 늘 먹는다.
- **넣기 창 (격자 선택기, D66 ⑤)**: `attach_insert`가 `gtk::Popover`(CSS `lmp-tablepop`)를 상단 바 상자에 붙이고 `set_pointing_to`로 버튼을
  가리킨다 (`halign(Start)`: 버튼 왼쪽 끝에서 오른쪽으로 자람). 버튼에 붙이면 `can-focus` 거짓인 버튼 아래라 창 안 위젯이 포커스를 받지 못했다.
  안은 제목 줄("표 삽입" + 강조색 크기 글), 포커스를 받는 `gtk::DrawingArea`(칸 20px, 간격 3px, `draw_pick`이 cairo로 둥근 칸), 안내 한 줄.
  크기 규칙은 `table_edit::pick_view`(보이는 격자: 고른 크기 + 1, 8×5 ~ 20×15), `pick_step`(화살표, 열 1~20 · 행 1~50), `pick_at`(마우스 칸 →
  크기, 머리글 줄은 본문 1행), `pick_label`. 마우스 움직임 → `pick_hover`, 누르기 → 넣기, 창의 캡처 키 처리기가 화살표·`Enter`·`Space`를 받는다.
  합성기가 없으면(`gdk::Display::is_composited` 거짓) 화살표를 빼고 CSS `lmp-flat`(그림자·둥근 모서리 없이 테두리만): Xvfb에서 창 모서리가
  검게 보였다. 열면 격자에 포커스를 주고, 배정이 끝난 첫 틱에 격자 왼쪽 위를 창 표면 좌표로 남긴다(`표 넣기 격자 자리`, 시험이 마우스로 누름).
  닫히면(`closed`) 편집 영역에 포커스를 돌려준다. 색은 `set_palette`(테마가 바뀌면 다시).
  상단 바 버튼은 `ui/mod.rs`의 `attach_table`이 잇는다: 기록 패널이 열려 있으면 `PANEL_TABLE_NOTICE` 알림, 닫는 중·저장 중이면 무시,
  아니면 `toggle_insert`(조합 확정 → 코드 블록이면 `IN_CODE_NOTICE` 경고 → 창 열기).
- **도구 막대**: 편집 영역 `gtk::Overlay`(찾기 상자·경로 목록과 같은 `edit_area`)에 얹은 `gtk::Box`(CSS `lmp-tablebar`), 버튼 여섯은
  `can-focus`·`focus-on-click` 거짓(EDIT-10처럼 조합이 편집 영역에 남음). 버퍼 `changed`·`mark-set`마다 `HIGH_IDLE`에 한 번 `update`:
  보일지(`want`: 숨김 / 조합 중이고 분석이 늦으면 그대로 / 늦으면 두 번까지 다시 / 보임) 정하고 버튼을 흐리게 한다. 자리는 틱 콜백(`ensure_tick`)이
  `place`로 맞춘다: 스크롤·창 크기·줄 높이가 바뀌어도 따라가고, 바뀐 것이 없으면(`placed` 서명) 아무것도 하지 않는다. 자리 규칙은 D65 ④.
  여백(`margin_start`·`margin_top`)으로 자리를 잡으므로 `measure` 값에서 여백을 뺀다. 찾기 상자가 열리면 `set_suppressed(true)`로 숨긴다.
- **CSS** (`theme.rs` `table_css`): 막대는 찾기 상자와 같은 배경·테두리·그림자, 버튼 26×26, 흐린 버튼은 `hint_sep` 색. 아이콘은 `icons.rs`의
  `Icon::Table`(상단 바)과 `RowAbove`·`RowBelow`·`ColLeft`·`ColRight`·`RowDelete`·`ColDelete`(14px, 표 띠 + `+`/`×`).
- **로그**: D65 ⑦, D66 ⑦, D67 ④. `표 도구 막대 버튼 위에_행=x,y …`는 막대 자리를 바꾼 뒤 레이아웃이 끝나(버튼 자리가 여백과 같아진 뒤) 한 번 남기는
  버튼 가운데 좌표로, `root.surface_transform()`을 더한 X 창 좌표다 (Xvfb에서 CSD 테두리 약 5px 차이). 통합 테스트가 이 값으로 누른다.

#### 테스트

- 단위 (`table_edit::tests`, 22개): `empty_table_shape`, `insertion_rules`(빈 줄·글 줄·문서 끝·CRLF), `parse_rows`(접두·이스케이프·여닫는 파이프),
  `cells_and_carets`, `tab_moves`, `rows_insert_delete`, `enter_rules`(새 행·머리글 맨 앞·마지막 빈 행 끝내기·인용 접두), `editable_tables`(리스트 항목 안 표 거름),
  `columns_insert`, `columns_insert_no_pipes`, `columns_delete`, `columns_delete_keeps_table`, `diff_keeps_bytes`, 격자 편집 `grid_spans_and_snap`
  (칸 안 범위·맞추기·맨 위 첫 칸), `grid_typed_spaces`(친 공백 위 커서), `grid_left_right`, `grid_up_down`, `grid_words_and_extend`, `grid_erase`,
  `grid_cell_text`, `grid_mouse_selection`, `picker_rules`. 바꾼 결과는 `apply`로 줄 목록에 적용해 비교한다.
  `ui::blocks::tests::active_cell_shows_raw_text`: 활성 칸은 원문 글자(`**` 포함)로 재고, 그 칸 클릭은 원문 바이트로 간다.
  `active_cell_sized_with_preedit`(D67): 조합 글자를 넣어 재면 열이 늘고 행 높이는 그대로, 글자 가운데 바이트·빈 조합 글자, 칸 끝 클릭은 원문 끝,
  좁은 너비에서는 감기는 만큼 행이 높아진다.
- 통합 (`tests/integration.sh`): `table_insert_button`(격자 선택기: 화살표 → 2×1과 `Enter`, 앞뒤 빈 줄, CRLF 문서 끝 줄, 버튼·`Esc`로 닫기·다시 열기,
  마우스로 맨 오른쪽 칸·4×2 칸 위에 올리고 누르기), `table_insert_guard`(코드 블록 안·기록 패널 알림, `Ctrl+Z` 한 번),
  `table_keys`(Tab·Shift+Tab·마지막 칸 Tab·Enter·마지막 빈 행 Enter·맨 위 표 첫 칸 앞 Enter, 칸 안 선택 + Tab은 칸 이동, 표 밖까지 고른 선택 + Tab은 들여쓰기),
  `table_toolbar`(막대 버튼 여섯을 로그 좌표로 누름, 흐린 버튼, 찾기 상자가 열리면 숨김),
  `table_preedit`(dead key 조합 중 Tab·Enter·막대 클릭이 조합을 확정한 뒤 처리, `LMP_TEST_LATE_COMMIT_MS=80` 늦은 확정),
  `table_grid_edit`(칸 맞추기, `|` → `\|`, ←→↑↓로 칸·행 넘기, 칸 경계 Backspace·Delete, Ctrl+Backspace 뒤 공백, Shift+End, 표 밖으로 나가고 들어오기, 실행 취소),
  `table_grid_paste`(여러 줄·탭·`|` 붙여넣기, 실행 취소 한 번), `table_grid_mouse`(두 번·세 번 누르기, 표 밖까지 끌기),
  `table_grid_preedit`(D67: `Ctrl+Shift+U` 유니코드 입력으로 머리글·본문 칸 조합 → 조합 중 로그 `조합 "uac00" @0`, 열 너비가 늘고 표 높이는 그대로,
  격자 편집 시작·조합 중에 창 왼쪽 띠에서 표 위 글(`위`)과 아래 글(`끝`) 사이 px가 그대로 = 숨긴 줄이 높아지지 않음(`ink_span`, 화면 위 여백은 빼고 봄).
  태그를 빼면 148 → 168로 잡힌다),
  `table_code_bg`(MD-3: 표 칸 인라인 코드의 바탕색이 본문 인라인 코드와 같고, 머리글 행에서도 머리글 배경과 다름. 두 테마, 화면 픽셀).
  `table_grid_toggle`은 커서가 들어가도 격자, 표 밖까지 걸친 선택일 때만 원문(칸 맞춤)을, `table_indent_first_line`은 리스트 항목 안 표(원문)로 본다.
  막대 버튼은 `tb_click <이름> <로그 말>`(로그 `표 도구 막대 버튼`의 좌표를 누르고 `표 도구 <이름>` 로그를 기다림)로 누른다.

#### 알려진 한계

- 리스트 항목 안 표는 격자 편집·키·막대가 다루지 않는다 (D65 ⑥, 커서가 들어가면 원문).
- 격자 편집에서 `Delete`는 커서 뒤에 친 공백이 더 있어도 칸 글자 끝(`cell_span_at`의 끝)에서 멈춘다. 칸 앞에 친 공백은 활성 칸에 보이지 않는다
  (GFM이 버리는 공백이라 원문에는 남는다).
- 열을 넣고 빼도 다른 칸의 간격은 맞추지 않는다 (원문 칸 맞춤 TBL-3이 화면에서만 맞춤, 실제 정렬 TBL-4는 아직 없음).
- 표 넣기 단축키가 없다. 실기기(GNOME Wayland + ibus-hangul)에서 격자 칸 한글 조합, 넣기 격자 선택기, 조합 중 막대 클릭은 CHECKLIST로 본다.
- 확정과 다음 조합이 한 번에 오는 입력기(D67 ①)는 자동 시험(GTK 기본 입력기)으로 흉내 내지 못한다. 고칠 때 headless gnome-shell(Wayland) +
  ibus-hangul(키는 mutter RemoteDesktop D-Bus), Xvfb + ibus-hangul, headless sway + fcitx5-hangul에서 화면을 찍어 확인했다.

## 설치·배포 (5단계: INS-1~6, D27)

사용자용 설명은 [`README.md`](../README.md). 여기는 구현과 검증 방법.

### 파일

```
src/cli.rs       실행 모드 판별(편집/설정/설치/삭제/도움말/버전), --help 문구, 터미널 출력이 허용되는 모드 처리
src/install.rs   --install / --uninstall 공통 (선택지, 묻기, 안전한 쓰기, 설치 기록, 버전 비교, --purge)
src/install/unix.rs     리눅스·맥 (경로, 표식 블록 추가·삭제, .desktop 내용, GNOME, 실행부)
src/install/windows.rs  윈도우 (묶음 복사, 사용자 환경 변수, 시작 메뉴, 쓰고 있는 파일, D69)
src/fallback.rs  화면 없을 때 대체 에디터 exec (INS-6)
tests/install.sh        설치·삭제·대체 에디터 통합 테스트 (화면 필요 없음, 임시 HOME, 가짜 gsettings·vi)
tests/gtk_min_version.py 실행 파일이 부르는 GTK·GLib·Pango 함수의 도입 버전 (INS-5)
.github/workflows/ci.yml       push·PR: fmt, clippy -D warnings, test, 릴리스 버전 시험, 최소 GTK 확인, install.sh, integration.sh(Xvfb), ime.sh.
                               macOS·Windows 잡: clippy, test, tests/native.py, 화면과 실행 파일 아티팩트 (D69)
.github/workflows/labeler.yml  PR(pull_request): 커밋 메시지(Conventional Commits, AGENTS.md)로 릴리스 라벨 하나 붙이기 (D52·D53·D54)
.github/workflows/bump.yml     "릴리스 만들기"(PR을 합친 커밋의 CI 성공 뒤 자동, 또는 수동): plan 잡(읽기 권한) 합쳐진 PR의 라벨로 자리 정하기 →
                               release 잡 새 버전 계산 → 버전 커밋·주석 태그 → 한 번에 push → release.yml을 태그 ref로 실행 (D48·D51).
                               릴리스하지 않을 때(모두 release:none) site/가 바뀌었으면 site 잡이 pages.yml 실행 (D53)
.github/workflows/release.yml  v* 태그(push 또는 bump.yml의 실행): check 잡 태그 ref 확인 → build·build-macos·build-windows 잡(읽기 권한, 나란히) 시험 → release 빌드 →
                               아티팩트(build는 버전 확인과 릴리스 노트도),
                               publish 잡(쓰기 권한, gh만) 출처 증명 → 초안에 자산 셋과 저마다의 .sha256 → (draft가 아니면) 공개,
                               site 잡 (Latest로 공개했으면) pages.yml 실행
.github/workflows/pages.yml    홍보 페이지 배포: release.yml이 부름(태그의 site/), 또는 수동
.github/pull_request_template.md  PR 본문 양식 (커밋 규칙·릴리스 노트 안내)
AGENTS.md                      사람·에이전트가 따르는 커밋 메시지·PR·릴리스 규칙
tools/release_version.py       버전 계산, 커밋 메시지 → 자리(labeler.yml), PR 라벨 → 자리, Cargo.toml/Cargo.lock 버전 줄, 최신 릴리스 표시, 노트 옮기기 (표준 라이브러리만)
tests/release_version_test.py  위 스크립트 시험 (unittest, 진짜 Cargo.toml·Cargo.lock 사본으로 cargo metadata --locked --offline --filter-platform x86_64-unknown-linux-gnu,
                               진짜 홍보 페이지·요구사항 사본의 최신 릴리스 표시, set·mark-latest의 출력 문자열,
                               커밋 메시지 분류, 워크플로의 태그 정규식이 TAG_RE와 같은지, labeler.yml의 라벨이 RELEASE_LABELS와 같은지,
                               AGENTS.md의 type 표가 COMMIT_TYPES와 같은지)
```

`main.rs`의 순서: ① `fallback::exec_if_headless()` (GTK·환경 변수 설정보다 먼저) ② `cli::run_terminal_mode()`
(`--help`·`--version`·`--install`·`--uninstall`·`update`면 여기서 끝) ③ `lmp::run()` (편집·설정, INT-8 출력 차단).
`args.rs`는 새 옵션을 모르므로 편집 모드에서는 INT-9대로 무시된다.

### 설치 (`lmp --install`)

- 실행 파일: `current_exe()`를 읽어 `~/.local/bin/.lmp.lmp-tmp.<pid>`에 쓰고 0755, fsync 뒤 rename.
  `canonicalize`가 같으면(이미 그 자리에서 실행) 건너뛴다. 그 자리의 파일에 `StartupWMClass=lmp`
  바이트(내장 `.desktop` 내용이라 lmp 실행 파일에는 늘 있음)가 없으면 다른 프로그램(LAMMPS `lmp`, D9)으로 보고
  덮어쓰지 않고 1로 끝난다. `--uninstall`도 그런 파일은 지우지 않는다.
- **Claude Code용 링크 (D50)**: `~/.local/bin/lmp-notepad` → `lmp` 상대 심볼릭 링크 (`install::ensure_gui_link`). 상대 경로라 `lmp update`가
  rename으로 바꾼 실행 파일, cargo 설치를 가리키는 `lmp` 링크를 그대로 따라간다. 상태는 `install::gui_link_state`:
  `lmp` 또는 `~/.local/bin/lmp`(절대)를 가리키는 링크면 설치가 만든 것(가리키는 곳이 없어도), 그 밖의 파일·링크는 건드리지 않고
  알리며 셸 줄은 `lmp` 한 줄로 쓴다. 다른 프로그램이 `~/.local/bin/lmp`에 있으면(D9) 그 전에 멈추므로 링크도 없다.
  lmp는 `argv[0]`을 보지 않으므로(`args_os().skip(1)`, `current_exe()`는 링크를 푼 경로) 이 이름으로 실행해도 똑같다.
- `.desktop`·아이콘은 `include_str!`/`include_bytes!`로 내장(`data/`). `Exec=`의 첫 낱말만 설치한 절대 경로로 바꾼다
  (Desktop Entry 인용 규칙: 공백 등이 있으면 큰따옴표, `%`는 `%%`). `XDG_DATA_HOME`(절대 경로일 때) 아래에 둔다.
  `~/.local/bin`은 XDG 변수가 없어 언제나 `$HOME/.local/bin`.
- 셸 설정: `$SHELL`의 이름으로 bash(`~/.bashrc`)·zsh(`$ZDOTDIR/.zshrc`)·fish(`$XDG_CONFIG_HOME/fish/conf.d/lmp.fish`) 중 하나.
  넣는 내용은 `# >>> lmp (Let Me Prompt) >>>` … `# <<< lmp (Let Me Prompt) <<<` 사이 세 줄(`VISUAL=…/lmp`, 설명 주석,
  화면이 있으면 `…/lmp-notepad`로 바꾸는 `if` 한 줄, D50. 링크를 쓸 수 없으면 예전처럼 첫 줄만)이고, 파일이 비어 있지 않으면
  앞에 빈 줄 하나를 둔다. bash·zsh의 `if`는 조건이 거짓이어도 상태 0으로 끝난다(셸 설정 끝에 있어도 첫 프롬프트가 실패로 보이지 않게).
  표식 사이가 이 버전이 넣는 줄의 다른 쪽(예전 한 줄 등, `Shell::is_known_body`)이면 같은 질문으로 그 자리에서 바꾸고
  (`install::replace_block`, 뒤에 블록이 더 있으면 지움), 손으로 고친 블록·짝이 맞지 않는 표식은 건드리지 않고 알린다.
  `--install --refresh`(업데이트)는 링크가 없으면 만들고, 셸 설정에 예전 줄이 있으면 `lmp --install`을 안내만 한다. 삭제는 표식 사이와 그 앞 빈 줄 하나만 지워 원래 바이트로 돌아간다 (원래 파일이 줄바꿈으로
  끝났을 때. 아니면 줄바꿈 하나가 남는다). 끝 표식이 없으면 건드리지 않는다. 원래 권한을 유지한다.
  **심볼릭 링크(stow 등 dotfile 관리 도구, D36)면 링크는 그대로 두고 가리키는 실제 파일을 고친다** (`install::rewrite_keep_mode`).
  끊긴 링크면 고치지 않는다 (링크를 일반 파일로 바꾸지 않게). **하드 링크가 있는 파일(nlink > 1)은 inode를 바꾸지 않게
  제자리에 덮어쓴다** (`document::write_in_place`, 실패하면 원래 바이트로 되돌림). 그 밖에는 임시 파일 + rename.
  임시 파일은 `O_EXCL|O_NOFOLLOW`, 처음 0600으로 만들고 다 쓴 뒤 대상 권한으로 바꾼다 (`install::write_atomic`, 실행 파일·.desktop·아이콘도 같음). 표식 블록이 이미 있으면 건너뛰고, 블록 밖에 다른 `VISUAL=` 줄이 있으면 알려만 준다.
- GNOME 판별은 `XDG_CURRENT_DESKTOP`(콜론 목록에 `GNOME`). 값 확인·변경은 `gsettings` 명령을 실행한다
  (설치 모드는 GTK를 초기화하지 않는다). `gsettings`가 없거나 스키마가 없으면 안내만.
- 질문은 `isatty(0)`일 때만 읽는다. `--yes`는 모두 예, 터미널이 아니면 모두 아니요(안내만). 답은 `y`/`yes`/`예`/`네`/`ㅛ`.
- 설치·삭제 모드에서는 모르는 옵션을 오류(코드 2)로 본다 (사람이 직접 치는 명령이라서. 편집 모드의 INT-9와 다름).

### 맥의 설치 (D69)

리눅스와 같은 코드(`install/unix.rs`)에서 `.desktop`·아이콘·GNOME 확인만 뺀다. 셸 줄의 화면 판단은 `[ -z "$SSH_CONNECTION" ]`이고,
bash는 맥 터미널이 로그인 셸로 띄우므로 `~/.bash_profile`(없으면 있는 `~/.bash_login`·`~/.profile`, 셋 다 없으면 `~/.bash_profile`)에 넣는다.

### 윈도우의 설치 (D69)

- 자리: `%LOCALAPPDATA%\Programs\lmp`의 `bin\lmp.exe`, `bin\lmp-notepad.exe`(복사본), `cmd\lmp.cmd`, 묶음의 DLL·데이터.
  묶음에서 실행했는지는 실행 파일의 폴더 이름이 `bin`이고 그 위에 `lmp-files.txt`가 있는지로 본다. 목록에 적힌 파일만 복사하고
  (`..`·절대 경로는 버림), 목록도 설치 자리에 남겨 다음 설치가 빠진 파일을 지우고 삭제가 그 파일만 지운다.
  묶음이 아니면(`cargo install`) 실행 파일만 복사하고, GTK DLL이 어느 폴더의 것인지와 그 폴더가 `PATH`에 있어야 한다는 것을 알린다.
- 쓰고 있는 exe·DLL: 윈도우는 덮어쓰기와 지우기를 막지만 이름 바꾸기는 된다. `<설치 자리>\.old-<pid>`로 옮기고 새것을 쓴다.
  설치·삭제를 시작할 때 `.old-*`를 지운다(아직 쓰고 있으면 남음). 삭제는 자기 자신도 옮기므로, 떨어진 `cmd.exe`가 2초쯤 뒤 그 폴더를 지운다.
- 환경 변수는 `HKCU\Environment`를 직접 읽고 쓴다 (`setx`는 1024자에서 자른다). `PATH`의 형식(`REG_EXPAND_SZ`)과 `%이름%`은 풀지 않고 그대로 두고,
  바꾼 뒤 `WM_SETTINGCHANGE`를 보내 새 터미널이 바로 읽게 한다. 삭제는 우리 `VISUAL`일 때만 지우고 `PATH`에서는 우리 폴더만 뺀다.
- `VISUAL` 값은 `/`를 쓰고, 폴더 경로에 빈칸이 있으면 8.3 짧은 이름으로 바꾼다 (`GetShortPathNameW`. 드라이브가 짧은 이름을 만들지 않으면
  긴 경로 그대로다: 그때는 빈칸에서 값을 자르는 CLI에서 뜨지 않는다).
- 시작 메뉴 항목(`.lnk`)은 윈도우에 든 PowerShell의 `WScript.Shell`로 만든다. 못 만들어도 설치는 성공이다.

### Claude Code의 에디터 판별 (D50)

사용자 보고: Claude Code에서 `Ctrl+G`로 lmp를 띄우면 창을 닫을 때까지 Claude Code 화면이 통째로 사라진다. VS Code는 대화가 보이고
입력창 자리에 "Save and close the editor to continue…"가 뜬다. Codex는 괜찮다.

- **판별**: Claude Code 2.1.112(cli.js가 들어 있던 마지막 npm 배포)의 소스에서 확인. `VISUAL`(없으면 `EDITOR`) 첫 낱말의
  `basename`에 `["code","cursor","windsurf","codium","subl","atom","gedit","notepad++","notepad"]` 중 하나가 **들어 있으면**(부분 문자열)
  GUI 에디터다. 정확히 `code`·`subl`이면 `code -w`·`subl --wait`로 바꿔 실행한다. 바꾸는 설정·환경 변수는 없다.
  - 터미널 에디터: Ink의 `enterAlternateScreen()`(그리기 멈춤, 원시 모드 끄기, kitty 키보드·modifyOtherKeys 되돌림, 마우스 추적 끔,
    `ESC[?1049h`(전체 화면 모드면 이미 대체 화면), `ESC[2J`)로 화면을 비운 뒤 `spawnSync(…, {stdio: "inherit"})`, 끝나면 되돌리고 다시 그린다.
  - GUI 에디터: `pause()`(그리기만 멈춤)와 `suspendStdin()`(원시 모드 끄기)만 하고 같은 `spawnSync`. 화면·마우스 추적·키보드 모드는 그대로다.
    입력창 자리에 "Save and close the editor to continue…". (2.1.352는 이때 마우스 추적·포커스 알림(`ESC[?1000l`~`?1006l`, `?1004l`)은 끄지만
    kitty 키보드(`ESC[<u`)·modifyOtherKeys(`ESC[>4m`)·bracketed paste(`?2004l`)·대체 화면은 되돌리지 않는다. 터미널 에디터 쪽은 모두 되돌린다.
    아래 의사 터미널 기록에서 `Ctrl+G` 뒤 에디터가 시작하기 전까지 보낸 문자열로 확인.)
  - 파일을 줄 번호와 함께 여는 경로(대화 기록 화면의 `v` 등)는 GUI 에디터를 `detached`·`stdio: "ignore"`로 띄우고 기다리지 않는다.
    인자는 `code` 계열이 `-g 파일:줄`, `subl`이 `파일:줄`, 나머지는 파일 하나. 터미널 에디터는 대체 화면에서 기다린다(vi 계열은 `+줄`).
- **2.1.352에서 확인** (네이티브 바이너리라 소스는 못 봄): 격리한 HOME·가짜 API 키·닿지 않는 `ANTHROPIC_BASE_URL`로 의사 터미널에서 띄우고
  `Ctrl+G`를 보낸 뒤, 에디터가 떠 있는 동안의 화면을 pyte로 재현했다. 가짜 에디터 이름별 결과:
  `lmp`·`zed`·`kate`는 빈 화면, `code`·`lmp-code`·`gedit`·`subl`·`lmp-notepad`·`lmp-atom`은 대화와 "Save and close…".
  받은 인자: `code`·`lmp-code`는 `-g 파일:1`, `subl`은 `파일:1`, 나머지는 `파일`. 실제 lmp(Xvfb)도 `lmp-notepad` 링크로 띄우면 대화가 보이고,
  창을 닫으면(SIGTERM 저장 종료) 고친 글이 입력창에 들어온다.
- **이름**: `lmp-notepad`. `notepad`는 파일 하나만 받는 이름이라 lmp의 인자 해석(INT-1)을 바꾸지 않아도 된다. `notepad` 그대로는 wine 등의
  명령과 겹치고, `gedit`·`atom`은 다른 실제 에디터 이름이라 헷갈린다. 대화 기록 화면의 "v to open in …" 안내는 이름이 8자를 넘어 "editor"로 나온다.
- **화면이 없을 때는 `lmp`**: GUI로 보면 Claude Code가 터미널을 넘겨주지 않으므로(위), INS-6의 `vi`가 제대로 동작하지 않는다.
  전체 화면 모드(이 시험의 2.1.352는 시작할 때 `ESC[?1049h`)면 `vi`가 끝내며 보낸 `ESC[?1049l`로 터미널은 일반 화면으로 돌아가는데
  Claude Code는 대체 화면인 줄 알고 바뀐 줄만 그린다. vi처럼 대체 화면을 오가는 가짜 에디터로 확인: 터미널 에디터 이름이면 Claude Code가
  대체 화면으로 돌아가 다시 다 그리지만, `lmp-notepad`면 일반 화면에 입력창 네 줄만 남고 대화가 사라진다. kitty 키보드·modifyOtherKeys를
  쓰는 터미널(kitty, WezTerm, foot 등)에서는 `vi`가 키를 CSI u 꼴로 받을 수 있다 (2.1.112는 마우스 추적까지 켜 둔 채).
  lmp가 대신 터미널을 정리하고 되돌릴 수도 없다 (Claude Code가 켜 둔 모드를 알 수 없고, 끈 모드를 Claude Code가 다시 켜지 않는다).
  그래서 셸 설정 줄이 lmp와 같은 기준(`fallback::has_display`의 두 변수)으로 셸을 시작할 때 고른다. 셸을 시작한 뒤 `DISPLAY`를 바꾸는
  경우만 어긋난다.
- **Codex**: 에디터 이름을 보지 않는다 (사용자 확인: 원래 대화가 보임). git도 이름을 보지 않는다.
- Claude Code가 판별을 바꾸면 `lmp-notepad`는 `lmp`와 똑같이 편집·저장하고 화면만 예전처럼 가려진다 (실기기 확인 E1).

### 최소 GTK 버전 (INS-5): `install::MIN_GTK` = 4.14

조사 결과 (`tests/gtk_min_version.py`, `nm -D` + `/usr/include/gtk-4.0` 헤더의 `GDK_AVAILABLE_IN_4_x`):

- **실행 파일이 부르는 함수**: GTK는 4.12가 가장 높다 (`gtk_css_provider_load_from_string`, `ui/appearance.rs`).
  그 밖에 4.10: `gtk_alert_dialog_*`(설정 창 "모두 지우기" 확인), `gtk_widget_get_color`. GLib 2.54, Pango 1.50.
  Rust는 `BIND_NOW`로 링크하므로 이 함수 중 하나라도 없는 GTK에서는 실행 파일이 아예 시작하지 않는다 (`undefined symbol`).
  그래서 `--install`의 경고는 4.12~4.13에서만 보일 수 있다.
- **빌드**: 기능 플래그 `v4_14`라 빌드에는 GTK 4.14 헤더가 필요하다. 플래그를 낮춰 `cargo check`한 결과:
  `v4_12`에서 막히는 것은 `ui/textview.rs`의 `@implements gtk::AccessibleText`(GtkTextView가 4.14부터 구현하는
  인터페이스를 Rust 타입에 표시만 함)와 `ui/behavior.rs`의 `gdk::ModifierType::NO_MODIFIER_MASK`(값 0인 상수) 둘뿐이다
  (나머지 오류는 이 둘에서 번진 메서드 이름 모호함). `v4_10`은 여기에 `CssProvider::load_from_string`,
  `v4_8`·`v4_6`은 `AlertDialog`·`update_property`·`accessible` 등이 더해진다.
- 그래서 4.14로 정했다: 빌드·테스트한 버전이고 목표 배포판(Ubuntu 24.04·Fedora 40·Debian 13)이 모두 4.14 이상이다.
  위 두 줄을 바꾸고 4.12 기계에서 확인하면 4.12까지 내릴 수 있다 (Ubuntu 23.10·Fedora 39, 둘 다 지원 종료).
  Debian 12(4.8)·Ubuntu 22.04(4.6)는 `AlertDialog`·`load_from_string`을 다른 것으로 바꿔야 한다.
- 새 GTK 함수를 쓰면 `tests/gtk_min_version.py`가 CI에서 `MIN_GTK`보다 높은 함수를 잡는다. 함수가 아닌 것
  (속성 이름으로 설정하는 값, CSS, 동작 차이)은 이 검사로 알 수 없다.
- 미리 빌드한 실행 파일은 ubuntu-24.04에서 빌드하므로 glibc 2.34 이상이 필요하다 (2.39 심벌 `pidfd_spawnp`·`pidfd_getpid`는 약한 참조).

### 화면 없을 때 (INS-6)

- `WAYLAND_DISPLAY`·`DISPLAY`가 둘 다 비었거나 없을 때만. 편집 모드면 `args::parse`의 파일 인자 하나만 넘긴다
  (`--theme`, `+12` 등 lmp용 인자는 넘기지 않음. `-`로 시작하는 상대 경로는 `./`를 붙임).
- `LMP_FALLBACK_EDITOR`가 있으면 `sh -c '<값> "$@"' '<값>' <파일>` (git과 같은 방식, 값에 인자 가능), 없으면 `vi <파일>`.
  `std::os::unix::process::CommandExt::exec`로 프로세스를 바꾼다 (포크 없음, 종료 코드가 그대로 호출자에게).
  exec에 실패하면 stderr에 한 줄, 종료 코드 127.
- 반복 막기: exec할 때 `LMP_FALLBACK_PID=<지금 pid>`, `LMP_FALLBACK_DEPTH=<n+1>`을 넘긴다. 화면 없는 lmp가
  자기 pid나 부모 pid가 `LMP_FALLBACK_PID`와 같거나 깊이가 4 이상이면, 설정한 에디터 대신 `vi`를 exec한다.
  vi 안에서 `:!git commit`처럼 정상적으로 한 단계 더 들어간 경우는 pid가 달라 설정한 에디터를 그대로 쓴다.
- 파일 없는 파이프 모드(INT-10)는 화면이 없으면 오류(코드 1): 대체 에디터의 화면이 표준 출력으로 나가 버리므로.
- `--settings`는 화면이 없으면 stderr 한 줄 + 코드 1. `--install`·`--uninstall`·`--help`·`--version`은 그대로 동작 (D29: SSH로 설치).
  화면이 없으면 설치는 GNOME `center-new-windows` 확인(gsettings 질문·실행)만 건너뛰고 한 줄 알린다 (세션 D-Bus가 없을 수 있어서.
  `XDG_CURRENT_DESKTOP`과 상관없이, `--no-gnome`이면 알림도 없음). 통합 테스트 `headless_install`.
- 맥·윈도우에서는 `SSH_CONNECTION`이 비어 있지 않으면 화면이 없는 것으로 본다 (D69). 윈도우는 `sh`와 exec가 없어 `LMP_FALLBACK_EDITOR`를
  낱말로 나눠(큰따옴표 안의 빈칸은 그대로) 바로 실행하고 끝나기를 기다려 그 종료 코드로 끝난다. 기본은 `edit`.
- 편집 모드 출력 금지(INT-8)의 예외: 이 경로의 오류 문구는 화면이 없을 때만 나온다 (창을 띄울 수 없으니 알릴 곳이 터미널뿐).

### 테스트

```sh
cargo build --release
tests/install.sh                  # 44개 (업데이트 23개 포함, 끝에 "통과 N, 실패 N, 건너뜀 N"). 대화형 질문은 util-linux `script`로 의사 터미널을 만들어 확인
tests/install.sh fallback_exec    # 일부만, KEEP=1이면 임시 폴더를 남김
tests/gtk_min_version.py -v       # 버전별 함수 목록
actionlint .github/workflows/*.yml
```

- `tests/install.sh`는 `env -i`로 임시 `HOME`·`XDG_*`만 넘기고, 가짜 `gsettings`(`get`은 파일 값, `set`은 기록)와
  가짜 `vi`·대체 에디터를 `PATH` 앞에 둔다. 진짜 홈과 셸 설정은 건드리지 않는다. fish가 있으면 설치한 conf.d 파일을
  실제 fish로 읽어 `VISUAL` 값을 확인한다 (bash도 같은 확인). zsh는 파일 내용만 본다.
- exec 확인: 백그라운드로 띄운 lmp의 pid를 잡고, 0.5초 뒤 `/proc/<pid>/exe`가 lmp가 아니며 가짜 에디터가 그 pid이거나
  그 자식인지 본다. 반복 확인은 `LMP_FALLBACK_EDITOR`가 lmp 자신인 경우와 lmp를 포크해서 부르는 스크립트인 경우.
- CI의 `ubuntu-24.04` 러너는 root가 아니다. `tests/integration.sh`는 그 경우 `setpriv` 없이 돈다.
- 맥·윈도우: `tests/native.py window`(창·키·클립보드·이미지·표준 출력·설정 창·대체 에디터)와 `tests/native.py install`(설치·삭제, 윈도우는
  창이 떠 있는 채로 다시 설치). 키보드·마우스·클립보드를 진짜로 쓰므로 보통 CI에서 돌린다. 윈도우 시험은 MSYS2 밖에서 푼 묶음으로 해서
  빠진 DLL이 있으면 실패한다. CI 실행의 아티팩트 `macos`·`windows`에 화면과 실행 파일이 7일 동안 남는다.

### 릴리스

PR을 합치면 릴리스한다 (D51). PR마다 릴리스 종류 라벨 `release:major`·`release:minor`·`release:patch`·`release:none` 가운데
**정확히 하나**가 붙는다. 라벨은 라벨러(`labeler.yml`)가 PR의 커밋 메시지로 정한다 (D52, 규칙은 [`AGENTS.md`](../AGENTS.md)).
라벨 없이 합쳐진 PR(라벨러가 실패했거나 포크 PR)은 합칠 때 `bump.yml`이 그 PR의 커밋 메시지로 정한다 (D54).
라벨이 붙은 PR을 사람이 합치는 것이 외부 공개 확인이다 (D27). `release:none` PR(문서·CI·시험 등, 내려받는 프로그램이 그대로)만으로는,
그리고 기본 브랜치에 PR 없이 push한 커밋만으로는 릴리스하지 않는다 (D53). 0.x에서도 major는 major다 (0.4.1 → 1.0.0, D70).

올리는 자산 (D69): `lmp-x86_64-linux`, `lmp-aarch64-macos`, `lmp-x86_64-windows.zip`과 저마다의 `.sha256`. 이름은 `src/update.rs`의 `ASSET`,
`release.yml` publish 잡의 `ASSETS`, README·홍보 페이지의 주소가 같아야 한다. 셋 가운데 하나라도 빌드·시험이 실패하면 아무것도 올리지 않는다.
리눅스 aarch64, 맥 Intel, 윈도우 ARM64는 없다.

- 라벨러: PR을 열거나 push하거나 누가 라벨을 바꿀 때 돈다 (`pull_request`, D54). PR의 커밋(`pulls/<번호>/commits`, 250개까지,
  합치기 커밋은 뺌)마다 제목을 Conventional Commits로 읽어 주요 변경(type 뒤 `!` 또는 꼬리말 `BREAKING CHANGE:`) major,
  `feat` minor, `fix`·`perf`·`refactor`·`build`·`revert` patch, `docs`·`style`·`test`·`ci`·`chore` none (`revert`는 되돌린 커밋의 type이 none이면 none),
  그 가운데 가장 큰 자리 (major > minor > patch > none, `tools/release_version.py classify-commits`의 `COMMIT_TYPES`).
  `release:<자리>`를 붙이고 다른 릴리스 라벨은 뗀다. 형식이 틀린 커밋이 하나라도 있으면
  릴리스 라벨을 모두 떼고 실패한다 (잡 요약에 커밋마다 판정). 라벨러가 GITHUB_TOKEN으로 바꾼 라벨은 이벤트를 만들지 않으므로 다시 돌지 않고,
  사람이 바꾸면 다시 계산해 되돌린다. CI처럼 PR의 병합 커밋에 있는 이 파일과 스크립트로 돈다(라벨러를 고친 PR에는 고친 라벨러가 돈다).
  포크에서 온 PR은 GitHub이 토큰을 읽기 전용으로 주므로 라벨은 바꾸지 않고 판정과 형식 확인만 한다 (잡 요약 "커밋 판정").
  손으로 붙인 라벨이 판정과 다르면 경고한다 (합칠 때는 붙어 있는 라벨이 먼저).
  처음에는 `pull_request_target`(포크 PR에도 쓰기 토큰)이었지만 GitHub이 2026-12-02부터 공개 저장소의 `pull_request_target`을
  기본으로 막아 실행이 잡 없이 `startup_failure`로 끝났다 (PR #2가 라벨 없이 합쳐짐). 그래서 `pull_request`로 바꿨다.
- 흐름: PR 합치기 → 기본 브랜치에 push된 그 커밋의 CI(`ci.yml`) 성공 → `bump.yml`(workflow_run) → plan 잡이 올릴 자리를 정하고 →
  release 잡이 버전 커밋·태그 → `release.yml`이 빌드·시험·공개 → Latest면 `pages.yml`이 그 태그의 홍보 페이지를 올린다.
- 올릴 자리: 마지막 `vX.Y.Z` 태그 뒤 기본 브랜치의 커밋(`git rev-list --first-parent`: 합치기 커밋·squash 커밋·rebase한 커밋)마다
  GitHub의 "커밋에 연결된 PR"(`commits/<sha>/pulls`)로 PR을 찾고, 기본 브랜치에 합쳐진 PR만 번호로 하나씩 모아
  라벨 가운데 가장 큰 자리 (major > minor > patch > none). 계산은 `tools/release_version.py bump-from-prs`.
  릴리스 라벨이 없는 PR(`unlabeled-prs`)은 그 PR의 커밋(`pulls/<번호>/commits`, 라벨러와 같은 모양, 250개까지)을 받아
  기본 브랜치의 스크립트로 라벨러와 같이 분류한다 (`--commits-dir`, 잡 요약에 "라벨 없음: 커밋 메시지로 정함", D54).
  라벨이 여러 개이거나, 라벨이 없는데 커밋 메시지도 규칙에 맞지 않는 PR이 하나라도 있으면 그 번호를 알리고 멈춘다:
  그 PR의 라벨을 하나만 남기거나 붙인 뒤 수동 실행(bump `auto`). 커밋이 300개를 넘으면 수동으로 고른다.
- 릴리스하지 않을 때: PR이 모두 `release:none`이거나 PR이 없으면 알리고 끝난다. 그때 마지막 릴리스 태그 뒤 `site/`(`site/tools` 빼고)가
  바뀌었으면 site 잡(`actions: write`만)이 `pages.yml`을 tag 없이 기본 브랜치에서 실행해 그 끝의 `site/`를 올린다. 마지막 릴리스 뒤에
  합친 PR이 모두 `release:none`이라 페이지에 릴리스되지 않은 기능 설명이 들어가지 않는다. 그 사이 새 커밋이 합쳐졌으면 그 실행에 맡긴다.
- 합친 뒤 CI가 끝나기 전에 또 합치면: 앞 커밋의 실행은 브랜치 끝이 아니라서 알리고 건너뛰고, 뒤 커밋의 실행이 두 PR을 함께 본다
  (가장 큰 자리 한 번). `concurrency`로 두 실행이 겹치지 않고, 기다리던 실행이 새 실행에 밀려 취소돼도 빠지는 PR이 없다.
  CI가 실패하거나 취소된 커밋은 릴리스하지 않는다.
- 수동: **Actions → 릴리스 만들기 → Run workflow**, 기본 브랜치. `bump` = `auto`(위와 같은 계산, 기본)·`patch`·`minor`·`major`(라벨을 보지 않음).
  `draft`·`dry_run`은 수동에서만. `auto`인데 릴리스할 PR이 없으면 오류로 끝난다.
- 새 버전 = 정확히 `vX.Y.Z` 모양인 태그 가운데 가장 높은 것(숫자로 비교: `v0.10.0` > `v0.9.3`, `v1.0.0-rc.1` 같은 다른 모양은 무시,
  없으면 0.0.0)을 그 자리만큼 올린 값. major는 0.x에서도 1.0.0으로 간다.
- 멈추는 경우 (잡 로그에 이유, 자동이면 알림만 남기고 성공으로 끝나는 것은 *): 기본 브랜치가 아닌 곳에서 실행, 실행한 커밋 뒤로 브랜치가 움직임*,
  실행한 커밋이 이 워크플로가 만든 릴리스 커밋이거나 이미 `vX.Y.Z` 태그가 붙음*, 그 커밋의 CI(push) 실행이 없거나 아직 실행 중이거나 성공이 아님,
  합쳐진 PR이 없거나 모두 `release:none`*, 라벨이 여러 개인 PR이나 라벨이 없는데 커밋 메시지도 규칙에 맞지 않는 PR, 새 태그가 이미 있음, 새 버전이 Cargo.toml 버전보다 낮음, 홍보 페이지·요구사항의 최신 릴리스 표시를 못 찾음,
  `docs/releases/next.md`와 `docs/releases/vX.Y.Z.md`가 둘 다 있음.
- 릴리스 커밋 ("chore(release): vX.Y.Z", `github-actions[bot]`, v0.1.1까지는 "릴리스 vX.Y.Z"): `tools/release_version.py set`이 Cargo.toml `[package]` version 줄과 Cargo.lock의
  `name = "lmp"` version 줄만, `mark-latest`가 `site/index.html`의 최신 릴리스 표시(첫 화면 배지·바닥글의 `releases/tag/vX.Y.Z">vX.Y.Z</a>` 두 곳,
  소스 설치의 `--tag vX.Y.Z --locked` 한 곳)와 `docs/REQUIREMENTS.md` 제목 줄의 "최신 vX.Y.Z)"만 바꾼다 (개수가 다르면 멈춤, 바뀐 줄은 버전 자리만 다른지 확인).
  `docs/releases/next.md`가 있으면 `vX.Y.Z.md`로 옮긴다(아래 "릴리스 노트"). 이 파일들 말고 바뀐 것이 있으면 멈춘다. 바꿀 것이 없으면 커밋 없이 태그만.
  → 주석 태그 `vX.Y.Z`("Let Me Prompt vX.Y.Z") → `git push --atomic --force-with-lease=<브랜치>:<실행한 커밋>`으로 브랜치와 태그를 한 번에
  (그 사이 브랜치가 움직였으면 둘 다 안 됨) → `gh workflow run release.yml --ref vX.Y.Z -f draft=<입력, 자동은 false>`(실패하면 몇 번 다시).
  두 잡 모두 잡 요약에 계획(합쳐진 PR과 자리)과 단계별 실제 결과, 링크를 남긴다.
  push 전에 원격 태그 목록(`git ls-remote`)과 release.yml이 활성이고 `workflow_dispatch`가 있는지도 본다 (dry_run에서도).
- 왜 태그 ref로 직접 실행하나: GITHUB_TOKEN으로 push한 태그는 다른 워크플로를 깨우지 않는다(workflow_dispatch는 깨운다).
  그리고 출처 증명 신원이 `release.yml@refs/tags/vX.Y.Z`여야 `lmp update`의 확인(D44 ①)이 통과한다.
  같은 까닭으로 릴리스 커밋에는 CI가 돌지 않아 `bump.yml`이 다시 깨지 않는다.
- `draft`(기본 꺼짐): 켜면 릴리스를 초안으로 둔다 (공개는 GitHub에서 직접). 꺼져 있으면 `release.yml`의 모든 단계가 성공한 뒤 공개한다.
- `dry_run`: 계산과 확인(CI 결과, 태그, 버전 줄·표시 바꾸기, 로컬 커밋·태그, `git push --dry-run`)만 하고 잡 요약에 계획을 남긴다.
  원격에는 아무것도 쓰지 않고 release.yml도 부르지 않는다.
- 릴리스 노트: 사용자에게 보이는 변경이면 PR에서 `docs/releases/next.md`에 적는다. 버전은 머지 때 정해지므로 그 자리는 `{{tag}}`로 쓴다
  (`--tag {{tag}}` 등). 여러 PR이 한 릴리스에 들어가면 같은 파일에 이어 적는다. 릴리스 커밋이 `{{tag}}`를 채워 `vX.Y.Z.md`로 옮기고
  (`release_version.py release-notes`, 다른 `{{…}}`가 남거나 비어 있으면 멈춤. CI가 PR에서 `check-notes`로 미리 확인),
  `release.yml`이 그것을 본문으로 쓴다 (빌드 잡이 아티팩트에 넣어 넘김). 없으면 GitHub 자동 노트 + 설치 안내 한 단락.
- 홍보 페이지: 페이지 수정도 PR에 넣는다. `pages.yml`은 push로 돌지 않고, `release.yml`의 site 잡이 Latest로 공개한 뒤 기본 브랜치에서
  `-f tag=vX.Y.Z`로 실행해 그 태그의 `site/`를 올린다 (페이지가 받을 수 있는 최신 릴리스와 같게, 최신 릴리스 표시는 릴리스 커밋이 바꿔 둠).
  `release:none` PR만 합쳤으면 위 "릴리스하지 않을 때"처럼 `bump.yml`의 site 잡이 기본 브랜치 끝의 `site/`를 올린다.
  github-pages 환경의 배포 규칙이 기본 브랜치를 허용해야 한다. 직접 돌릴 때 tag를 비우면 실행한 브랜치 끝의 `site/`.
- `release.yml`의 올리기: 늘 초안으로 먼저 만들고(이미 초안이면 본문을 새로 쓰고 `--clobber`) 자산 셋·`.sha256` 셋과 출처 증명을 붙이고 파일 목록이 이 여섯과 같은지 확인한 뒤,
  `workflow_dispatch`이고 `draft`가 꺼져 있을 때만 `gh release edit vX.Y.Z --draft=false`로 공개. 공개된 릴리스에 파일이 빠지는 일이 없다.
  Latest는 이 태그가 원격의 정확한 `vX.Y.Z` 태그(`git ls-remote`, 같은 정규식) 가운데 가장 높을 때만 `--latest`, 아니면 `--latest=false`
  (`lmp update`는 releases/latest만 보므로 옛 버전을 나중에 공개해도 Latest를 빼앗지 않게).
- 올리기 전에 출처 증명을 `lmp update`와 똑같이 확인한다 (`src/update_cli.rs` `verify_attestation`과 같은 인자):
  (자산마다)
  `GH_HOST=github.com gh attestation verify dist/<자산> --repo <저장소> --cert-identity https://github.com/<저장소>/.github/workflows/release.yml@refs/tags/<태그>`.
  실패하면 올리지도 공개하지도 않는다. 인증서 신원이 태그 ref가 아니면(브랜치에서 돌린 경우 등) 여기서 막힌다.
  이미 공개된 릴리스면 실패한다.
- push는 됐는데 Release 실행 요청이 끝내 실패하면 잡이 오류로 끝나며 복구 방법을 알린다: 릴리스 만들기를 다시 돌리지 말고
  **Actions → Release → Run workflow → Use workflow from: 태그 `vX.Y.Z`**, `draft`를 원하는 값으로 (공개하려면 끔).
- 다시 하기: 태그는 그대로 두고 **Actions → Release → Run workflow**에서 ref를 그 태그(`vX.Y.Z`)로 골라 돌린다. `draft`는 기본 켜짐(초안으로 둠).
  끄면 성공한 뒤 공개한다. 태그가 아닌 ref(브랜치)로 돌리면 첫 단계에서 거절한다. 같은 버전을 다시 만들려고 릴리스 만들기를 또 돌리지 않는다
  (다음 버전이 된다). 빌드가 아예 잘못됐으면 고치는 PR을 `release:patch`로 합쳐 새 patch 버전을 낸다.
  홍보 페이지 배포만 실패했으면 **Actions → Pages → Run workflow**, 기본 브랜치, tag `vX.Y.Z`.
- 손으로 태그를 push해도 (`git tag -a vX.Y.Z -m … && git push origin vX.Y.Z`, Cargo.toml 버전과 같아야 함) 예전처럼 초안만 만든다.
  태그와 Cargo.toml 버전이 다르면 빌드 잡이 실패한다.

워크플로 보안 (D35, `ci.yml`·`bump.yml`·`pages.yml`·`labeler.yml`도 같은 원칙):
- `bump.yml`: 최상위 `permissions: {}`. plan 잡은 `contents: read`·`actions: read`(CI 결과)·`pull-requests: read`(커밋에 연결된 PR)만,
  release 잡만 `contents: write`(커밋·태그)와 `actions: write`(release.yml 실행). site 잡은 `actions: write`(pages.yml 실행)만, checkout 없음.
  기본 브랜치에서만 돌고, cargo 빌드·빌드 스크립트·의존성 코드는 돌리지 않는다 (기본 브랜치의 `tools/release_version.py`만).
  workflow_run은 기본 브랜치의 워크플로 파일로 돌고, 잡 조건이 기본 브랜치에 push된 이 저장소 커밋의 성공한 CI만 받는다
  (PR의 CI, 포크의 `main` 브랜치는 빼기). PR 제목·라벨은 스크립트에 데이터로만 넘긴다.
  checkout은 토큰을 남기지 않는다(`persist-credentials: false`). `GH_TOKEN`은 잡 env가 아니라 gh·git 원격을 쓰는 단계(CI 확인, 버전 계산의
  원격 태그·워크플로 확인, push, Release 실행)의 env에만 두고, 스크립트는 `env -u GH_TOKEN`으로 토큰 없이 돌린다.
  git에는 `GIT_CONFIG_COUNT`/`GIT_CONFIG_KEY_0`/`GIT_CONFIG_VALUE_0`(extraheader)로 넘긴다 (`git -c`처럼 명령줄에 남지 않게).
  `concurrency`로 두 실행이 겹치지 않는다.
- `labeler.yml`: `pull_request`(D54)라 PR의 병합 커밋에 있는 워크플로와 `tools/release_version.py`(표준 라이브러리만)로 돈다.
  빌드·의존성 설치는 없다. `contents: read`·`pull-requests: write`만이고, 같은 저장소의 PR(쓰기 권한이 있는 사람이 만든 것)에서만
  라벨을 바꾼다. 포크 PR은 GitHub이 토큰을 읽기 전용으로 낮추므로 라벨을 바꾸지 않는다. 커밋 메시지는 API로 읽어 파일로
  스크립트에 넘기고 셸 명령에 끼워 넣지 않는다. 스크립트 단계에는 토큰이 없다. 잡 요약·오류에 넣는 커밋 제목은 제어 문자를 지운 한 줄.
  라벨이 PR 쪽 코드로 정해지므로 릴리스의 마지막 판단은 합친 뒤 기본 브랜치에서 도는 `bump.yml`이 한다 (라벨 없는 PR은 커밋으로).
- `pages.yml`: `contents: read`·`pages: write`·`id-token: write`, checkout은 토큰을 남기지 않고 `site/`를 복사만 한다.
  release.yml의 site 잡은 `actions: write`만 갖고 저장소를 받지 않는다.
- 최상위 `permissions: {}`(ci.yml은 `contents: read`). 저장소 코드(빌드 스크립트·테스트)를 돌리는 잡은 `contents: read`만,
  `actions/checkout`은 `persist-credentials: false`(토큰을 `.git/config`에 남기지 않음). release의 결과물은 `actions/upload-artifact`로 넘긴다.
- `publish` 잡만 `contents: write`·`id-token: write`·`attestations: write`. 저장소를 checkout하지 않고, 받은 아티팩트의 sha256을 확인한 뒤
  `actions/attest-build-provenance`로 실행 파일에 출처 증명을 붙이고 gh만 실행한다.
- 올리기 전에 `gh release view "$TAG" --json isDraft`: 없으면 초안을 만들어 올리고, 초안이면 `--clobber`로 덮고(같은 태그 재실행),
  **이미 공개된 릴리스면 실패**한다 (덮어쓰기 금지). "not found" 말고 다른 오류면 멈춘다.
- 액션은 커밋 SHA로 고정하고 옆에 태그를 주석으로 둔다. SHA는 `git ls-remote https://github.com/<owner>/<action> refs/tags/<tag> 'refs/tags/<tag>^{}'`로
  확인한다 (annotated 태그면 `^{}` 쪽 커밋). `dtolnay/rust-toolchain`은 태그가 없어 master 커밋을 고정하고 `toolchain: 1.97.0`으로
  버전을 고정한다 (로컬 `rustc --version`과 같게). 올릴 때는 같은 방법으로 새 SHA를 확인하고 `actionlint`로 검사한다.
  지금 고정: checkout v7.0.1, upload-artifact v7.0.2, download-artifact v8.0.2, attest-build-provenance v4.2.2, rust-cache v2.9.3, setup-msys2 v2.35.0,
  configure-pages v6.0.0, upload-pages-artifact v5.0.1, deploy-pages v5.0.1 (세 Pages 액션은 가벼운 태그라 태그가 곧 커밋).
- 받는 사람 확인: `gh attestation verify lmp-x86_64-linux --repo <owner>/<repo>`. sha256 파일은 같은 곳에서 받으므로 전송 중 손상 확인용이다 (README).

## 업데이트 (M4-C: UPD-1~6, D37·D38, 리뷰 보강 D42·D44, 요청 한도 D56, 출력 D62)

사용자용 설명은 README "업데이트". 여기는 구현과 검증 방법.

### 파일

```
src/update.rs      공통: semver(Version), releases/latest 응답(parse_release), .sha256 읽기, 받는 곳 검사(check_url),
                   설치 기록 install.toml(InstallRecord), 자동 확인 상태 update-check.toml(CheckState, check_due·should_notify),
                   HTTP(Client: 시스템 curl/wget 실행, 리다이렉트를 한 단계씩 검사), 편집 창 확인(background_check),
                   API 요청 한도 때 github.com 주소로 다시 확인(fetch_latest_web, D56)
src/update_cli.rs  lmp update / --check / --rollback 흐름 (방식 고르기, 받기·확인·교체, cargo 경로, 되돌리기)
src/sha256.rs      SHA-256 (의존성 없이, FIPS 시험 벡터로 단위 테스트)
tests/fake_releases.py  가짜 GitHub Releases 서버 (127.0.0.1, routes.json, 요청 기록, 지연 응답)
tests/fake_releases.sh  위 서버를 띄우고 가짜 릴리스(셸 스크립트 lmp)를 만드는 도우미 (install.sh·integration.sh가 source).
                        github.com 주소(FR_WEB)의 302와 API 요청 한도 응답(fr_rate_limit)도
```

### 명령 (UPD-1, D37)

- `cli::mode`: 첫 인자가 `update`면 `Mode::Update`. 단 인자가 그것 하나뿐이고 현재 폴더에 `update`(파일·폴더·끊긴 링크,
  `symlink_metadata`)가 있으면 `Mode::Edit` (`$VISUAL` 계약). `--update`는 어디에 있어도 업데이트 (`--` 뒤 제외).
  순수 부분은 `cli::mode_in(args, exists)`로 단위 테스트. 우선순위: 도움말 > 버전 > 업데이트 > 삭제 > 설치 > 설정.
- `fallback::decide`는 `Mode::Update`를 Continue (화면 없이 동작). 터미널 출력은 이 모드에서만.
- 옵션: `--check`, `--rollback`, `-y`/`--yes`, `--skip-attestation`. 모르는 옵션은 코드 2 (`--check --rollback`,
  `--rollback --skip-attestation`도 2). 종료 코드 0 = 바꿈·이미 최신·확인 성공, 1 = 실패(공개 릴리스 없음, 확인 실패, 거절,
  묻지 않음, 외부 링크 포함), 2 = 잘못된 옵션. 외부 링크(아래)는 묻기 전·받기 전에 거절한다 (D44 ⑥). 실패 안내는 둘로 나눈다 (`update_cli::Fail`): 아무것도 바꾸지 않았으면
  "지금 버전(0.3.2)을 그대로 둡니다.", cargo가 이미 실행 파일을 바꾼 뒤의 실패면 무엇이 바뀌었는지와 `lmp.prev`·`--rollback`을 알린다.
- **출력 (D62)**: 지금 버전, 진행 단계, 결과만 쓴다. 성공하면 아래가 전부다 (cargo 방식은 `받는 중…` 대신
  `소스로 빌드 중 (cargo install, 몇 분 걸릴 수 있습니다)…`이고 cargo는 `--quiet`라 오류만 직접 쓴다):

  ```
  Let Me Prompt 업데이트 (지금 0.3.2)
    최신 버전 확인 중… 0.3.3
    업데이트할까요? (0.3.2 → 0.3.3) [y/N] y
    받는 중…
    설치 중…
  업데이트 성공: 0.3.2 → 0.3.3
  되돌리려면: lmp update --rollback
  ```

  쓰지 않는 것: 설치 방식과 그 근거, API 대신 github.com 주소로 확인한 것(D56), 받은 주소, sha256 값, 건너뛰거나 확인한 빌드 출처 증명,
  `lmp.prev`·설치 기록·`.desktop`·아이콘 경로, 새 실행 파일의 `--install --refresh` 출력(`참고:`·`오류:` 줄만 옮김, `update_cli::say_notes`),
  "이미 떠 있는 창은…" 안내. 실패하면 `업데이트 실패: <무엇>`(`--check`는 `업데이트 확인 실패`, 되돌리기는 `되돌리기 실패`) 뒤에
  한 줄에 한 가지씩 들여 쓴다 (`say_fail`: 오류 문자열의 첫 줄이 머리, 나머지 줄이 자세한 내용). 최신 버전 확인이 실패하면 물은 곳마다
  `GitHub API: 서버 응답 403`·주소 한 줄, API의 403·429면 요청 한도 두 줄(`RATE_LIMIT_ADVICE`), 그다음 `github.com`도 같은 모양
  (`update::LatestError`의 `tried`, `say_tried`). 받기·검사·설치 실패는 까닭, `주소:`(받은 파일), 명령(cargo·gh), `설치 방식: … (근거)`를 붙인다.
  숫자 뒤 조사는 쓰지 않는다 (`업데이트할까요? (0.3.2 → 0.3.3)`, `새 버전이 있습니다: 0.3.3`).
- 질문은 설치와 같은 `install::Ui::ask`(y/N). 표준 입력이 터미널이 아니고 `--yes`가 없으면 묻지 않고 바꾸지 않는다 (1, `--yes` 안내).

### 설치 방식 (UPD-2)

- `release.yml`의 release 빌드 단계에만 `LMP_BUILD_SOURCE=release`. 코드는 `option_env!("LMP_BUILD_SOURCE")`
  (`update::build_method`, 없으면 소스 빌드 = `cargo`). 시험(`cargo test`) 단계에는 주지 않는다.
- `release.yml` 빌드 잡이 빌드 직후 빈 HOME에서 `target/release/lmp --install --refresh`를 돌려 설치 기록의 방식이 `release`인지
  확인한다 (표시가 빠진 릴리스를 올리지 않게, 리뷰 L6).
- `lmp --install`(그리고 `--install --refresh`)이 `$XDG_DATA_HOME/lmp/install.toml`(폴더 0700)에 남긴다:
  `method = "release"|"cargo"`, `version`, `path`(= `~/.local/bin/lmp`). 읽을 때 모르는 키·잘못된 값·문법 오류는 무시 (UPD-6).
  `--install`은 이 실행 파일의 빌드 방식을 적고, `--install --refresh`(업데이트가 부름)는 이미 있는 기록의 방식을 그대로 둔다.
  업데이트·되돌리기 뒤에는 `lmp update`(옛 실행 파일)도 기록을 다시 읽어 방식이 바뀌었거나 버전이 다르면 원래 방식으로 고쳐 쓴다
  (`keep_method`, D42 ⑧: 새 실행 파일이 이전 버전이거나 빌드 표시가 빠져도 방식이 cargo로 바뀌지 않게).
  `--uninstall`은 이 파일과 `lmp.prev`를 지우고, 그 둘만 있던 폴더면 폴더도 지운다 (`--purge` 없이도: 기록이 아니라 설치가 만든 것).
- 기록이 없으면(이 기능 전 설치) 짐작하고 근거를 출력한다: 실행 파일이 cargo 설치 폴더(아래)에 있음, 또는
  `$CARGO_INSTALL_ROOT/bin`·`$CARGO_HOME/bin`·`~/.cargo/bin`에 있음 → cargo / `~/.local/bin/lmp`가 `~/.cargo/bin/lmp`와 같은 내용
  → cargo / 그 밖에는 이 실행 파일의 빌드 방식.
- `release`: 최신 공개 릴리스의 `update::ASSET`(리눅스 `lmp-x86_64-linux`, 맥 `lmp-aarch64-macos`, + `.sha256`)를 받아 `~/.local/bin/lmp`를
  바꾼다. CPU가 `update::ASSET_ARCH`와 다르면 안내. 윈도우는 새 버전을 확인한 뒤 새 묶음(또는 cargo)으로 다시 설치하는 방법만 알리고 1로 끝난다
  (`update_cli::say_windows_steps`, D69).
- `cargo`: `cargo install --git https://github.com/kost0806/let-me-prompt --tag <최신 태그> --locked --force --quiet --root <설치 폴더>`
  (기준과 다른 점: `--tag`를 붙여 기본 브랜치 끝이 아니라 비교한 그 릴리스를 빌드한다. `--quiet`는 진행 출력(Compiling …)과 경고를 숨기고
  오류만 남긴다, D62. 실패하면 이 명령과 `--root`를 고른 근거를 안내에 붙인다). `cargo`는 PATH 또는 cargo bin 폴더에서
  찾고, 없으면 rustup·미리 빌드한 실행 파일 안내(1). 만든 실행 파일을 `--version`으로 확인한 뒤 `~/.local/bin/lmp`가 따로 있으면
  아래 교체 절차로 그것도 바꾼다. 태그는 cargo 인자가 되므로 `parse_release`가 모양(영숫자·`.-_+`, `-`로 시작 안 함)을 검사한다.
- **cargo 설치 폴더 (`--root`, 리뷰 L7 c)**: 늘 `--root`를 줘서 cargo가 설치하는 곳과 `lmp update`가 읽는 곳(`<폴더>/bin/lmp`)을
  같게 한다. 고르는 차례: ① `~/.local/bin/lmp`(링크면 대상)가 cargo 설치 폴더에 있음 ② 지금 실행 파일이 cargo 설치 폴더에 있음
  ③ `$CARGO_INSTALL_ROOT` > `$CARGO_HOME` > `~/.cargo`. "cargo 설치 폴더"는 `<폴더>/bin/lmp`이고 `<폴더>/.crates.toml`(또는
  `.crates2.json`)에 `"lmp ` 항목이 있는 곳 (`cargo_root_of`). 그래서 cargo 설정의 `install.root`(예: `~/.local`)로 설치한 경우도
  ①로 그 폴더를 찾는다. 설정 파일(`~/.cargo/config.toml`)은 읽지 않는다: `install.root`로 설치한 lmp를 `lmp --install`로 따로
  복사해 썼다면 ①②로 못 찾고 ③에 새로 설치한다 (설치하는 곳과 읽는 곳은 그래도 같다. 옛 cargo 쪽 파일은 그대로 남음).
- **cargo 방식의 이전 실행 파일 (D42 ⑦, D44 ④)**: cargo 전에 지금 `~/.local/bin/lmp`를 데이터 폴더의 임시 이름
  `.lmp.prev.lmp-tmp.<pid>.<n>`(0700, fsync)으로 써 두고(`update_cli::StagedPrev`), 실행 파일이 실제로 바뀌는 순간에만 `lmp.prev`로
  rename한다: `~/.local/bin/lmp`가 cargo가 덮어쓸 바로 그 파일이면(①, 또는 cargo 설치를 가리키는 링크) cargo가 성공한 직후,
  따로 복사한 파일이면 교체 절차의 4단계(`replace(…, Prev::Staged)`). cargo install이 실패하면(cargo는 빌드에 성공한 뒤에만 바꿈),
  따로 복사한 파일이 그대로인 채 끝나면(버전 다름·교체 실패), 신호로 끝나면(터미널 Ctrl-C) 이전 `lmp.prev`가 그대로 남는다.
  임시 이름은 그 자리에서 지우거나(`Drop`) 신호로 남으면 다음 실행이 지운다 (아래 "남은 임시 파일"). 안내: 아무것도 안 바뀌었으면
  "그대로", cargo가 바꾼 뒤의 실패면 "이미 바뀜"(`lmp.prev`로 옮겼을 때만 `--rollback` 안내).
- **외부 링크 (D42 ⑥, D44 ③⑥, 리뷰 L8)**: `lmp --install`은 링크를 만들지 않는다(실행 파일을 복사한다. cargo 설치도 `~/.cargo/bin/lmp`를
  `~/.local/bin/lmp`로 복사). 그래서 `~/.local/bin/lmp`가 심볼릭 링크면 stow·home-manager 같은 다른 도구가 만든 것으로 보고
  업데이트(방식과 상관없이)와 `--rollback`은 안내와 함께 1로 끝난다 (rename이 링크를 일반 파일로 바꿔 버리므로). 업데이트는 방식을
  정한 직후, 받기 전·묻기 전에 거절하고, `--check`는 확인한 뒤 "이 설치는 lmp update로 업데이트할 수 없습니다: …"를 알린다 (0).
  예외는 cargo 설치 폴더의 `bin/lmp`를 가리키는 링크(`cargo_link_target`): 업데이트(cargo가 대상을 바꿈)도 `--rollback`도 그 대상
  자리(정규화한 `…/bin/lmp`)에서 바꾸고 링크는 그대로 둔다 (`swap_path`). 그래서 업데이트 뒤 "되돌리려면: lmp update --rollback"
  안내가 그대로 맞는다. 판정은 `update_cli::is_foreign_link` 하나이고, 편집 창의 새 버전 알림도 이것으로 문구를 고른다 (D47, 아래 "편집 창 알림").

### 확인과 받기 (UPD-3)

- **저장소 이름 (D54)**: 확인 주소, 자산 주소, 빌드 출처 증명의 `--repo`·`--cert-identity`, cargo 설치 주소, 안내 문구의 릴리스
  주소를 모두 `update::REPO`(`kost0806/let-me-prompt`, `repo!` 매크로) 하나에서 만든다. 시험 `update::tests::repo_urls`가 값을 고정한다.
  GitHub는 옛 이름(`popup-editor`) 주소를 새 이름으로 넘겨 주지만, 릴리스의 `browser_download_url`과 출처 증명 인증서(v0.1.2부터)에는
  새 이름이 들어간다. 그래서 옛 이름으로 빌드한 v0.1.2 이하의 release 방식 업데이트는 자산 주소 검사에서 멈추고, 한 번 직접 설치해야 한다
  (릴리스 노트에 알림). 이름을 또 바꾸면 같은 일이 생기므로 `REPO`를 고친 릴리스와 안내를 함께 낸다.
- `GET https://api.github.com/repos/kost0806/let-me-prompt/releases/latest`, `Accept: application/vnd.github+json`,
  `User-Agent: lmp/<버전>`. 그 밖의 정보(토큰·사용자 정보)는 보내지 않는다. 404 = 공개 릴리스 없음. 응답에 `draft`·`prerelease`가 참이면 거절.
- **API 요청 한도 (D56)**: 인증 없는 API 요청은 IP마다 시간당 60번이라 프록시·회사망에서는 금방 넘고, GitHub은 403(`x-ratelimit-remaining: 0`)
  또는 429로 답한다. `update::fetch_latest`는 API가 오류 상태 코드(2xx·3xx·404가 아닌 것, `GetError::Status`)로 답하면
  `update::fetch_latest_web`으로 다시 확인한다: `GET https://github.com/kost0806/let-me-prompt/releases/latest`(`Accept: text/html`, API가 아니라
  요청 한도를 받지 않음)를 리다이렉트를 따라가지 않고 한 번 받아(`Client::redirect_location`, 본문 64KiB 한도) `Location`만 읽는다.
  GitHub은 최신 공개 릴리스(초안·사전 릴리스 제외, API의 `releases/latest`와 같은 것)의 `…/releases/tag/<태그>`로, 공개 릴리스가 없으면 `…/releases`로
  넘겨 준다 (2026-12에 확인: `302 …/releases/tag/v0.2.0`). `update::tag_from_location`이 정확히 `<origin>/kost0806/let-me-prompt/releases/tag/<태그>`인지와
  태그 모양(`check_tag`: `parse_release`와 같음)을 보고, 아니면 거절한다 (다른 저장소·호스트·대소문자, 뒤에 붙은 경로·`?`·`#`·`%`).
  자산 주소는 `expected_asset_url`로 만들고 크기는 모른다(아래 "크기 한도"). 둘을 합친 시간 한도는 그대로 (`lmp update` 20초, 편집 창 3초).
  다시 확인하지 않는 것: 주소 검사·연결·시간 초과·크기 한도·잘린 응답(서버가 답한 상태가 아님. 시험 주소가 진짜 github.com으로 새지 않게),
  404(공개 릴리스 없음), 2xx 응답 내용의 오류. 둘 다 실패하면 API 오류(403·429면 요청 한도 안내)와 github.com 오류를 함께 알린다
  (`update::LatestError`: 물은 곳·주소·`GetError`의 목록. `Display`는 로그용 한 줄).
  `lmp update`는 github.com 주소로 확인에 성공하면 API가 실패한 것을 출력하지 않는다 (D62). 편집 창 확인은 그 사실(`update::fallback_note`,
  403·429면 `update::RATE_LIMIT_HINT`)을 로그에만 남긴다.
  시험 모드(`LMP_UPDATE_URL`이 loopback)에서는 앞부분이 그 시험 주소의 `http://127.0.0.1:<포트>`다 (`download_origin`).
  참고한 것: Codex CLI의 설치 스크립트(`scripts/install/install.sh`)는 요청 한도가 없는 자체 정적 출처(`releases.openai.com/codex/channels/latest`)를
  먼저 읽고 실패하면 GitHub API로 넘어간다 ("GitHub API may be unavailable or rate limited"). lmp는 따로 둔 출처가 없어 github.com 주소가 그 역할을 한다.
- 버전은 semver 2.0 우선순위 (`update::Version`, 사전 릴리스 < 정식, 앞 `v`·뒤 `+빌드` 무시). 지금 버전은 바꿀 파일
  (`~/.local/bin/lmp`)의 것: 이 프로그램이 그 파일이면 내 버전, 아니면 그 파일을 `--version`으로 실행해서.
- 받는 곳: `https` + `api.github.com`·`github.com`·`objects.githubusercontent.com`·`release-assets.githubusercontent.com`(정확히 이
  넷, 포트는 없거나 443, `user@` 거절). 도구가 리다이렉트를 따라가지 않게 하고(curl은 `-L` 없음, wget은 `--max-redirect=0`)
  `Client::get`이 `Location`을 절대 주소로 풀어(`//호스트` 거절) 한 단계마다 `check_url` 뒤 따라간다 (최대 5번).
- 시험용 `LMP_UPDATE_URL`: 있으면 확인 주소를 바꾸고 `http://127.0.0.1`·`http://localhost`(포트 아무거나)도 허용한다. 그 밖의 http는 거절.
- **자산 주소 (D42 ④, 리뷰 L5)**: 실행 파일과 `.sha256`의 `browser_download_url`은
  `https://github.com/kost0806/let-me-prompt/releases/download/<태그>/<자산 이름>`과 정확히 같아야 한다 (`update::checked_asset_urls`,
  받기 전에 둘 다). 시험 모드(`LMP_UPDATE_URL`이 loopback)에서는 앞부분 `https://github.com`만 그 시험 주소의 `http://127.0.0.1:<포트>`로
  바꿔 같은 경로 모양과 비교한다 (`download_origin`). 가짜 서버(`fr_release`)도 그 경로로 준다. 리다이렉트 뒤 주소는 허용 호스트 검사만.
- **크기 한도 (D42 ①, 리뷰 M1)**: 본문은 도구의 표준 출력(파이프)으로 받으며 세고, 한도를 넘는 순간 도구를 끝낸다 (`run_capture`).
  curl·wget이 같고, 메모리에는 한도 + 읽기 한 번(64KiB)까지만. 한도: 확인 응답 2MiB, `.sha256` 4KiB, 실행 파일은 API가 알린
  `size`(256MiB를 넘으면 받기 전에 거절, `size`가 없으면 256MiB). curl에는 `--max-filesize`도 준다 (Content-Length가 크면 받기 전에
  끝남, 종료 코드 63 → 같은 "응답이 너무 큽니다" 문구). 다 받은 뒤 크기가 알린 것과 다르면(작으면) 거절.
  github.com 주소로 확인했으면(D56) 알린 크기가 없어 실행 파일 한도는 256MiB이고 크기 비교는 하지 않는다 (sha256은 그대로).
- 받은 실행 파일: 크기 → `.sha256`(`sha256sum` 형식, 이름이 있으면 `lmp-x86_64-linux`)과 `sha256::hex` 비교 → lmp 표식(D29의
  `StartupWMClass=lmp`) → 빌드 출처 증명 → 교체 절차의 `--version`.
- **빌드 출처 증명 (D35, D42 ⑤, D44 ①②, 리뷰 L4)**: 임시 폴더(0700)에 쓴 파일로
  `gh attestation verify <파일> --repo kost0806/let-me-prompt --cert-identity https://github.com/kost0806/let-me-prompt/.github/workflows/release.yml@refs/tags/<태그>`,
  자식 환경 `GH_HOST=github.com`. `--cert-identity`는 인증서 SAN과 정확히 같아야 통과한다 (이 저장소의 release.yml이 그 태그에서 서명한 증명만).
  - gh 버전별 (cli/cli 소스 태그별로 확인): `gh attestation`·`verify --repo`·`--cert-identity`는 2.49.0부터, `--signer-workflow` 2.52.0,
    `--hostname` 2.57.0, `--source-ref` 2.68.0부터. 그래서 앞의 셋만 쓴다. 호스트는 `GH_HOST`(gh의 `DefaultHost`가 읽음, 2.49부터)로 정한다.
  - `gh auth status`는 쓰지 않는다: 2.40~2.53은 토큰이 무효여도 0, 2.54부터는 그 호스트의 아무 계정이나 무효면 1이라 뜻이 버전마다 다르다.
  - 건너뜀(말없이 바꿈, D62. sha256은 늘 확인): gh가 PATH에 없음 / `gh --version` 첫 줄(`gh version X.Y.Z (…)`)이 2.49.0보다 낮음
    (모르는 모양이면 verify를 해 본다) / verify 표준 오류의 첫 줄이 cobra의 `unknown command `·`unknown flag: `·`unknown shorthand flag: `
    (오래된 gh. 첫 줄만 봐서 확인 실패 문구에 섞인 같은 말로는 건너뛰지 않음) / 종료 코드 4 (로그인 안 됨). 확인에 성공해도 알리지 않는다.
    gh의 4는 `exitAuth`: 명령 실행 전 검사(`CheckAuth`)에서 환경 변수 토큰도
    저장된 호스트도 없을 때만 (2.49 `cmd/gh/main.go`, 2.89 `internal/ghcmd/cmd.go`. verify 안의 API 오류는 감싸져 1). 이 컨테이너의 gh 2.89에서
    인증 없이 4, 모르는 플래그·명령 1 확인.
  - 그 밖의 실패(무효·만료 토큰의 HTTP 401, 증명 없음 404, 다른 워크플로·태그, 시간 초과)는 멈추고 gh의 `Error:` 줄(없으면 마지막 줄),
    실행한 명령, `gh auth login`·`lmp update --skip-attestation`을 안내한다. `--skip-attestation`이면 gh를 부르지 않는다.

### HTTP 클라이언트 (D38) — 시스템 `curl`/`wget` 실행

기준: 실행 파일 크기 +1.5MB 이하, 편집 창 시작 시간 영향 없음. 이 컨테이너에서 잼 (release 프로필 그대로: LTO, codegen-units 1, strip.
각 후보는 `main`에서 `LMP_PROBE` 주소로 GET 하나를 하는 코드만 넣어 링크되게 함. 빌드 시간은 깨끗한 target에서 `cargo build --release`, 4코어):

| 후보 | 실행 파일 | 늘어남 | 깨끗한 빌드 | 비고 |
|---|---|---|---|---|
| 기준 (82daf08) | 2,222,712 B | — | 102.6초 | |
| ureq 3.6 + rustls 0.23 (ring) + webpki-roots | 3,964,384 B | **+1.66 MiB** | 136.1초 (+33.5) | 내장 루트 인증서만: 기업 프록시 CA를 믿지 못함 |
| ureq 3.6 + rustls (ring) + rustls-native-certs | 3,936,880 B | **+1.63 MiB** | (증분만 잼) | 시스템 인증서. 이 컨테이너의 TLS 프록시 너머 api.github.com 응답 받음 |
| ureq 3.6 기본 (rustls + aws-lc-rs + webpki-roots + gzip) | 6,107,936 B | +3.71 MiB | 206.1초 (+103.5, cmake·C) | |
| minreq 3.0 `https-rustls` (aws-lc-rs + webpki-roots) | 5,771,976 B | +3.38 MiB | 122.8초 (+20.2) | 프록시 CA를 몰라 `UnknownIssuer` |
| **시스템 curl/wget 실행 (고름)** | 2,368,064 B | **+0.14 MiB** (업데이트 기능 전체) | 그대로 (새 크레이트 없음) | |

Rust TLS 후보는 가장 작은 것(ring)도 목표(+1.5MB)를 넘는다. 시스템 도구는 크기가 거의 늘지 않고, 배포판의 TLS(OpenSSL/GnuTLS)·
시스템 인증서·`HTTPS_PROXY`/`NO_PROXY`를 그대로 따른다 (회사 프록시에서도 동작). 시작 시간은 어느 후보든 처음 쓸 때만 실행되므로 같다.

- **없을 때**: `curl` → `wget` 순서로 PATH에서 찾는다. 둘 다 없으면 `lmp update`는 "curl 또는 wget이 필요합니다"(1), 편집 창 확인은 로그만.
  Ubuntu·Debian 데스크톱은 wget이, Fedora는 curl이 기본으로 있다.
- **인자 주입**: 셸을 거치지 않고 `Command`에 인자 배열로 넘긴다 (execve). 주소는 실행 전에 `check_url`을 통과해야 하고
  (공백·제어 문자 거절), curl에는 `--url <주소>`(옵션 값), wget에는 `--` 뒤에 넘겨 `-`로 시작해도 옵션이 되지 않는다.
  머리글은 고정 문자열, User-Agent는 컴파일한 버전. 사용자 설정은 읽지 않는다: curl `-q`(맨 앞, `~/.curlrc` 무시), wget `--no-config`.
  curl `-g`(주소의 `{}`·`[]`를 묶음으로 풀지 않음, 리뷰 L1), `--proto =https`(시험 모드만 `=http,https`),
  `--max-time`·`--connect-timeout`·`--max-filesize`. 본문은 표준 출력(curl 기본, wget `-O -`), 머리글·오류는 표준 오류로 받는다
  (둘 다 파이프, 임시 파일 없음). loopback 주소만 `--noproxy '*'`/`--no-proxy` (시험 서버가 프록시로 가지 않게).
  자식 프로세스는 표준 입력 `/dev/null`, 출력은 파이프 (편집 창의 INT-8: 터미널에 아무것도 가지 않음).
  `update::run_capture`가 `poll`로 두 파이프를 읽고, 도구 한도 + 1초가 지나면 끝낸다. 자식이 끝났는데 손자가 파이프를 쥐고 있으면
  100ms 뒤 더 기다리지 않는다.
- **lmp와 함께 끝남 (D42 ③, 리뷰 M2)**: `update::die_with_parent`가 `pre_exec`에서 `PR_SET_PDEATHSIG(SIGKILL)`을 걸고, 그 사이 부모가
  이미 끝났는지(`getppid`가 바뀜) 다시 본다. curl·wget·gh·받은 실행 파일의 `--version`·`--install --refresh`에 쓴다 (cargo는 아님:
  터미널의 Ctrl-C가 같이 간다). 신호는 자식을 만든 스레드가 끝날 때 가므로 자식은 늘 그것을 기다리는 스레드에서 만든다
  (단위 테스트 `child_dies_with_parent_thread`). 컨테이너의 init이 거두지 않은 좀비는 `kill -0`에 살아 있게 보이므로 시험은 상태(`ps`)를 본다.
- **남은 임시 파일 (D42 ③, D44 ⑤, 리뷰 M2·L3)**: 신호로 끝난 lmp는 `$TMPDIR/lmp-update.<pid>.<ms>.<n>`(gh 확인용 0700 폴더),
  `~/.local/bin/.lmp.lmp-tmp.<pid>.<n>`(교체 중. cargo 설치를 가리키는 링크면 그 대상 폴더), `$XDG_DATA_HOME/lmp/.lmp.prev.lmp-tmp.<pid>.<n>`
  (cargo 전에 써 둔 lmp.prev 포함)·`.install.toml.lmp-tmp.<pid>.<n>`, `$XDG_STATE_HOME/lmp/.update-check.toml.lmp-tmp.<pid>.<n>`을 남길 수 있다.
  `lmp update`·`--rollback`이 시작할 때와 편집 창 확인(3시간에 한 번, 작업 스레드)이 `update::clean_stale_all`로 지운다. 모두 맞을 때만:
  이름이 정확히 그 모양(접두어 + 숫자 칸 2개 또는 3개, `update::Stale`), pid의 프로세스가 없음(`kill(pid, 0)`이 ESRCH. 다른 사용자 것이라
  EPERM이면 있음으로 봄), 지금 사용자 소유, 링크가 아님(따라가지도 않음), 종류가 맞음(폴더는 0700, 나머지는 일반 파일),
  마지막으로 바뀐 지 1시간 이상(`STALE_AGE`: HOME·TMPDIR을 여러 컴퓨터가 공유하면 다른 컴퓨터의 pid는 여기서 알 수 없어서).
  지웠으면 한 줄 알린다. 같은 pid가 다른 프로세스로 다시 쓰이면 그동안은 남는다(지우지 않는 쪽).
- curl 응답: `-w '%{stderr}\nlmp-http: %{http_code} %{redirect_url}\n'` (`%{stderr}`는 curl 7.63부터. GTK 4.14가 있는 배포판은 curl 8).
  종료 코드 28은 "시간 초과", 63은 "응답이 너무 큽니다". wget 응답: `--server-response` 출력에서 마지막 `HTTP/x.y NNN`과 `Location`
  (`parse_wget_headers`, 프록시 CONNECT 응답이 앞에 올 수 있어 마지막 것).
- **wget 종료 코드 (리뷰 L2)**: 2xx인데 0이 아니면 오류 (잘린 응답은 4: "응답을 끝까지 받지 못했습니다"). 3xx(`--max-redirect=0`이라
  "0 redirections exceeded")·404·5xx는 8(서버 오류 응답)이 보통이라 0·8이면 상태 코드로 판단하고, 그 밖의 코드는 오류.
- wget2(Fedora 40 이후의 `wget`)의 `--server-response` 출력 형식은 확인하지 못했다 (이 컨테이너는 GNU Wget 1.21). Fedora에는 curl이 있어 보통 그쪽을 쓴다.

### 안전한 교체 (UPD-4)

1. `~/.local/bin/lmp`가 있고 lmp인지 (D29 `install::is_lmp_binary`). 아니면(LAMMPS 등) 받지도 않고 1.
2. 같은 폴더에 `.lmp.lmp-tmp.<pid>.<n>`을 `O_EXCL|O_NOFOLLOW|O_CLOEXEC`, 0700으로 새로 만들어 쓰고 fsync (`update::create_staged`).
3. 그 임시 파일을 `--version`으로 실행 (20초 한도): `lmp <릴리스 버전>`이 아니면 지우고 거절 (시스템 GTK가 낮아 시작하지 못하는 경우도 여기서 걸림).
4. 지금 파일을 `$XDG_DATA_HOME/lmp/lmp.prev`(폴더 0700, 파일 0700, 임시 파일 + rename)로 남긴다 (cargo 방식은 써 둔 것을 rename, 위).
5. 0755로 바꾸고 rename, 폴더 fsync. 떠 있는 lmp 창은 열린 옛 inode로 계속 동작한다.
   바꾸는 자리는 `~/.local/bin/lmp`, 그것이 cargo 설치를 가리키는 링크면 그 대상 (임시 파일도 그 폴더에. 링크는 그대로, D44 ③).
6. 새 실행 파일로 `lmp --install --refresh` (숨은 비대화형 모드: `.desktop`·아이콘·설치 기록만, 셸 설정·gsettings·실행 파일 복사 없음).
   그 버전이 `--refresh`를 모르면(이 기능 전 버전으로 되돌린 경우) 지금 실행 파일에 든 `.desktop`·아이콘을 쓴다.
- `--rollback`: `lmp.prev`가 lmp인지·외부 링크가 아닌지·`--version` 확인 → 묻기 → 같은 교체 절차 (그래서 지금 파일이 `lmp.prev`가 되어
  한 번 더 하면 다시 새 버전). cargo 설치를 가리키는 링크면 그 대상을 되돌린다 (cargo의 `.crates.toml`은 새 버전 그대로라 다음
  `lmp update`가 다시 cargo로 바꾼다).
- 실패하면 어느 단계든 임시 파일을 지우고 지금 파일은 그대로 (시험이 임시 파일 남김을 확인). 신호로 끝나 남은 임시 파일은 다음 실행이 지운다 (위).
- 1단계 전에 외부 링크 검사 (위 "설치 방식"). 설치 폴더에 쓸 수 없으면 2단계에서 "임시 파일을 만들지 못했습니다"로 1 (`lmp.prev`도 안 씀).

### 편집 창 알림 (UPD-5)

- `Editor::start_update_check`: 첫 프레임 `after-paint` 뒤 LOW idle의 `run_checks` 바로 다음. 설정 `[update] check = false`
  (기본 true, `Config::update_check`, 설정 창 일반 탭 "업데이트" 절의 스위치)나 `LMP_UPDATE_CHECK=0`이면 로그만 남기고 끝.
- `gio::spawn_blocking`(GLib 작업 스레드)에서 `update::background_check`, 결과는 `MainContext::spawn_local`의 await로 받아
  메인 스레드에서 `hint.show_info("새 버전 x.y.z가 있어요", Some("lmp update"))`. 창이 이미 닫혔으면 버린다. 닫을 때 기다리지 않는다
  (`std::process::exit`가 스레드와 함께 끝내고, 받던 curl·wget은 `PR_SET_PDEATHSIG`로 바로 끝남. 받는 데 임시 파일을 쓰지 않음).
  작업 스레드로 넘기기 직전에 로그 "업데이트 확인 시작" (시험이 첫 프레임 로그보다 뒤인지 본다).
- 외부 링크 설치 (D47): 알릴 새 버전이 있을 때만 같은 작업 스레드에서 `update::notice_for`가 `update_cli::is_foreign_link`(`lmp update`가
  거절하는 규칙 그대로)를 본다. 링크인지 메타데이터로 보고, 링크면 끝까지 따라가 정규화(`canonicalize`)한 뒤 그 폴더의 cargo 설치 기록
  `.crates.toml`·`.crates2.json`을 읽는다. 참이면 `update::notice`가 "새 버전 x.y.z가 있어요 · 설치한 도구(stow 등)로 업데이트하세요"와 명령 없음을 준다.
  명령이 없으면 안내 줄은 명령 줄과 [명령 복사]를 숨긴다. 눌릴 수 없지만 눌려도 아무것도 복사하지 않는다 (로그 "명령 복사: 복사할 명령이 없음").
  cargo 설치를 가리키는 링크·일반 파일·HOME 없음은 그대로 `lmp update`.
  로그 "업데이트 알림: <문구> (명령 lmp update|없음)". 정보 상태가 배치된 뒤(다음다음 프레임) "안내 줄 정보: 명령 복사 버튼 보임|숨김, 첫 줄 x,y,w,h"
  (버튼이 실제로 그려졌는지(`is_mapped`)와 첫 줄의 창 기준 자리. 버튼은 첫 줄 오른쪽 끝, 세로 가운데).
- 3시간에 한 번 (D63): `$XDG_STATE_HOME/lmp/update-check.toml`(0600, 폴더 0700, 임시 파일 + rename)에 `last_check`(유닉스 초, **받기 전에**
  먼저 적는다: 실패·시간 초과·창을 닫아 중간에 끝난 확인도 한 번으로 센다, D42 ②),
  `latest`, `notified_version`, `notified_at`. 3시간 안이면(`update::CHECK_INTERVAL_S`, `check_due`) 묻지 않고 받아 둔 `latest`로만 판단
  (로그 "업데이트 확인: 3시간 안에 이미 확인함"). 같은 버전 알림은 24시간에 한 번(`DAY_S`, `should_notify`). 새 버전은 찾은 확인에서 바로 알린다. 시계가 뒤로 가면(기록이 미래) 다시 확인. 시간 한도 3초(curl `--max-time`, 남은 시간을 소수 초로).
  실패(오프라인·시간 초과·404·도구 없음)는 로그 "업데이트 확인 실패: …"만.
- [명령 복사]는 지금 정보 상태의 명령을 복사한다 (`HintBar::info_command`: center-new-windows 안내면 gsettings 명령, 업데이트면 `lmp update`,
  외부 링크 설치의 업데이트 알림은 명령이 없어 버튼도 없음. 명령이 없으면 복사하지 않는다: 예전처럼 gsettings 명령으로 돌아가지 않음).
  정보 상태는 한 칸이라 둘 다 있으면 나중에 온 업데이트 알림이 보인다.

### 테스트

- 네트워크에 나가지 않는다: `tests/integration.sh`·`tests/install.sh`·`tests/perf.sh`·`tests/theme_portal.sh`가 맨 위에서
  `export LMP_UPDATE_CHECK=0`(install.sh는 `env -i`라 `lmp_env`가 이 값을 넘김)과 `unset LMP_UPDATE_URL`.
  업데이트 시험만 가짜 서버(`fr_start`)와 `LMP_UPDATE_URL`. install.sh의 업데이트 시험은 PATH를 가짜 명령 + curl로 좁혀
  러너의 진짜 `gh`(GitHub 접속)·`cargo`가 끼지 않게 한다. CI(`ci.yml`)는 이 스크립트들과 `cargo test`만 돌리므로 GitHub에 접속하지 않는다.
- 가짜 새 버전은 셸 스크립트(`fr_asset`: lmp 표식 주석, `--version` → `lmp 9.9.9`, 받은 인자를 `$HOME/fake-lmp.log`에).
- `tests/install.sh` (+23개): `install_record`(기록 내용·폴더 0700·모르는 키·삭제, 업데이트가 실패할 때만 설치 방식과 기록 없음 짐작 근거를
  알림), `update_latest`(이미 최신, 화면 없음, 요청 머리글), `update_replace`(교체·inode·0755·lmp.prev 0700·임시 파일로 --version·--refresh·
  셸/gsettings 안 건드림, 성공 출력 전체 비교 `expect_success`, D62),
  `update_sha_mismatch`, `update_version_fail`(--version 실패·버전 다름), `update_no_release`(404), `update_redirect`(허용 밖 호스트 거절,
  loopback 안 리다이렉트는 따라감, 시험 주소 검사), `update_rollback`(이전 없음, 묻지 않음, 되돌림과 맞바꿈, .desktop 다시 씀),
  `update_foreign`(LAMMPS 보호), `update_d37`, `update_cargo`(가짜 cargo, `--tag`·`--quiet`), `update_noninteractive`, `update_wget`(curl 없이),
  `update_attestation`(가짜 gh: 인자 `--repo`·`--cert-identity …release.yml@refs/tags/v9.9.9`와 `GH_HOST=github.com`, `auth status`·`--hostname`
  등 안 씀, 만료 토큰 401·다른 증명 → 멈춤과 명령·`gh auth login`·`--skip-attestation` 안내, 종료 코드 4 → 말없이 건너뜀, gh 2.45 → verify 안 부르고
  건너뜀, 버전 모르는 gh의 unknown flag·unknown command → 건너뜀, `--skip-attestation` → gh 안 부름·sha256은 확인, gh 2.49로 성공, 성공·건너뜀 모두
  출처 증명을 출력하지 않음(D62), TMPDIR에 안 남음),
  `update_cargo_inplace`(~/.local이 cargo 설치 폴더: `--root`, 덮어쓰기 전 lmp.prev와 되돌리기, cargo 뒤 버전 다름은 "이미 바뀜"과 명령·`--root` 근거·설치 방식,
  cargo 실패는 "그대로"·lmp.prev 그대로),
  `update_cargo_prev`(따로 복사한 설치, 예전 lmp.prev: cargo가 다른 버전 → 실행 파일·lmp.prev 그대로, cargo 실패 → 그대로, cargo 도중 신호 →
  lmp.prev 그대로·써 둔 임시 이름만 남고 1시간 뒤 다음 실행이 지움, 성공하면 교체 직전에 옮김),
  `update_asset_url`(다른 저장소·태그·이름·호스트의 실행 파일 주소, 다른 sha256 주소: 받지 않음), `update_size`(curl·wget 각각: 끝없는 확인 응답·
  알린 크기보다 큰 실행 파일을 받는 도중에 끊음(서버가 보낸 양 < 32MiB, 끝까지 받으면 200MiB), Content-Length가 한도보다 큼, 알린 크기보다 작음),
  `update_truncated`(curl·wget 각각: 잘려도 올바른 JSON, 잘린 실행 파일과 그 주소), `update_rate_limit`(D56, curl·wget 각각: API 403(GitHub 요청 한도 응답 본문) →
  github.com 주소 확인(`Accept: text/html`, 요청 수)·API 실패는 출력하지 않음(D62)·`--check`는 받지 않음·`--yes`로 교체(성공 출력 전체 비교), 429와 sha256 다름 → 그대로,
  github.com이 릴리스 목록으로 넘김 → 공개 릴리스 없음, 다른 저장소의 태그로 넘김 → 받지 않음, github.com도 404 → 곳마다 응답·주소와 요청 한도 안내(`expect_lines`),
  잘린 API 응답·API 404 → github.com으로 가지 않음), `update_readonly`(설치 폴더 쓰기 불가, root면 nobody로: 그대로·lmp.prev 없음,
  cargo 방식은 "바뀌었고 … 그대로" 안내), `update_symlink`(stow 링크: release·되돌리기·cargo 모두 건드리지 않음, 확인·받기·묻기 전에 거절,
  `--check`는 업데이트할 수 없다고 알림, cargo 설치를 가리키는 링크는 cargo로 바꾸고 `--rollback`도 대상 자리에서·링크 그대로),
  `update_keep_method`(새 실행 파일이 방식 cargo를 적어도 release 유지, 되돌린 뒤에도, 이 빌드의 `--install --refresh`도 방식을 지킴), `update_interrupted`(`--version` 단계에서 신호로 끝냄:
  자식도 끝남, 남은 `.lmp.lmp-tmp.<pid>.<n>`·`lmp-update.<pid>.<ms>.<n>`은 1시간 전이면 두고 지난 뒤 지움, 살아 있는 pid·0700이 아닌 폴더·
  모양이 다른 이름은 둠). `update_redirect`의
  `http://127.0.0.2:1`은 연결 거절이 아니라 주소 검사 문구로 확인.
- `tests/integration.sh` (+5개): `update_notice`(첫 프레임 로그 뒤에 "업데이트 확인 시작" → 정보 상태 + [명령 복사] "lmp update", 상태 파일 0600,
  3시간 안의 두 번째 창은 요청·알림 없음, 3시간 지난 뒤 응답 없는 서버 → 3초 시간 초과 로그만, 확인 중에 닫아도 1.5초 안에 끝나고 그때 시도 시각이
  남았고 받던 curl이 남지 않고 TMPDIR이 비어 있음), `update_check_off`(설정·환경 변수), `update_no_notice`(최신 = 지금, 최신 < 지금: 알림·정보
  상태 없음, `latest`는 적음), `update_state_corrupt`(깨진 상태 파일 → 처음처럼 확인·알림 후 0600으로 다시 씀, 상태 파일 자리가 폴더 → 알림은 되고
  쓰기 실패 로그만, 둘 다 편집·종료 그대로), `update_notice_foreign_link`(D47: `~/.local/bin/lmp`가 cargo 설치 폴더 밖 파일을 가리키는 링크 →
  `lmp update`는 받기 전에 1로 거절, 편집 창 알림은 "설치한 도구(stow 등)로 업데이트하세요", 배치 뒤 로그로 [명령 복사]가 그려지지 않았음,
  배치 로그의 첫 줄에서 구한 버튼 자리(한 줄 배치)와 두 줄 배치의 자리 (553, 281)를 눌러도 버튼이 눌리지 않고 클립보드 그대로.
  cargo 설치를 가리키는 링크와 일반 파일은 예전 문구, 같은 방법으로 구한 자리를 누르면 "lmp update"가 복사됨.
  버튼을 늘 보이게 바꾼 빌드에서는 로그 검사에서, 로그까지 "숨김"으로 속인 빌드에서는 클릭 검사에서 실패하는 것을 확인함).
- 단위 테스트: semver, 응답 파싱, sha256 파일, 호스트·리다이렉트, 자산 주소, github.com 리다이렉트의 태그(`web_latest_location`)·
  API 오류 종류와 요청 한도 판정(`get_errors`), wget 머리글, 설치 기록, 상태·일정, 상태 파일 권한, 옵션, D37 모드,
  cargo 폴더·설치 폴더 찾기·외부 링크(`is_foreign_link`, 없는 곳을 가리키는 링크 포함)·cargo 링크의 바꿀 자리, 알림 문구(`update::notice`)와 설치 모양별 판단(`update::notice_for`: 일반 파일, cargo 링크 절대·상대·사슬·`.crates2.json`만,
  외부 링크 절대·상대·사슬·없는 곳·끝이 없는 사슬, 설치 자리 없음, HOME 없음), 남은 임시 파일 정리(이름 모양·종류·나이), `gh --version`·cobra 오류 판별,
  `run_capture`(한도·시간·손자), `PR_SET_PDEATHSIG`, SHA-256 벡터(블록 경계 55·56·63·64·65바이트).

### 실제 릴리스가 공개된 뒤 확인할 것

- `curl -sI` 등으로 자산 다운로드가 `github.com` → `release-assets.githubusercontent.com`(또는 `objects.githubusercontent.com`)으로
  리다이렉트되는지. 다른 호스트로 바뀌면 `update::ALLOWED_HOSTS`에 더한다 (지금은 이 넷만).
- 진짜 `gh attestation verify --repo … --cert-identity https://github.com/kost0806/let-me-prompt/.github/workflows/release.yml@refs/tags/<태그>`가
  받은 파일에서 통과하는지 (이 컨테이너의 gh 2.89에서는 받아들여지는 것만 확인: 증명이 없는 파일은 `Error: HTTP 404`로 1, 인증 정보 없이는 4).
  가능하면 gh 2.49에서도 한 번.
- 릴리스 빌드의 `install.toml`에 `method = "release"`가 적히는지 (`LMP_BUILD_SOURCE`).
- Ubuntu 기본 wget, Fedora curl에서 한 번씩.

## 시작 시간 (NFR-2, 참고치)

이 컨테이너(GPU 없음, Xvfb, llvmpipe)에서 release 빌드, 로그의 "첫 프레임" 값(`after-paint` 첫 번째까지, exec 기준은 /proc 10ms 단위):

| 렌더러 | main → 첫 프레임 | exec → 첫 프레임 |
|---|---|---|
| `GSK_RENDERER=cairo` | 약 103~130ms | 약 120~150ms |
| 기본(ngl, llvmpipe 소프트웨어 GL) | 약 205~330ms (첫 실행 930ms) | 약 220~360ms |
| 포털 다크 응답 대기 포함 (cairo) | 약 114~127ms | 약 129~140ms |

2단계 뒤 다시 잼 (cairo, 설정 파일 없음, 1b 빌드와 번갈아 10번): 1b 106~115ms / 2단계 107~120ms (main 기준), exec 기준 119~129 / 119~140ms.
설정 읽기 약 0.1ms, 첫 프레임 뒤 확인 1ms 미만. 늘어난 몇 ms는 측정 흔들림과 구별하기 어렵다.

GPU가 있는 실제 기계의 값과는 다르다.

**D24 (4a단계)**: `GSK_RENDERER`가 없으면 `lmp::run` 첫 부분(GTK·GLib 초기화, 다른 스레드보다 먼저)에서 `cairo`로 정한다. 사용자가 정했으면(빈 값 포함) 그대로.
설정 창(`--settings`)도 같은 경로다. 로그 "렌더러: cairo (기본값 D24)" / "렌더러: gl (사용자 지정)". 4a단계 측정 (환경 변수 없이, 3단계 빌드와 번갈아 10번, main → 첫 프레임 / exec → 첫 프레임):

| | 3단계 빌드 (GTK 기본 = ngl, llvmpipe) | 4a단계 빌드 (기본 cairo) |
|---|---|---|
| 첫 실행 | 1,490~1,700ms (셰이더 준비) | 141~173ms |
| 나머지 9번 | 264~378ms / 270~380ms | 110~181ms / 119~200ms |

둘 다 `GSK_RENDERER=cairo`로 25번씩 번갈아 재면 중앙값 3단계 134.8ms, 4a단계 133.9ms (기록 패널을 시작 때 만들지 않으므로 차이 없음, HIST-8).
기준 장비(GPU 있는 GNOME)에서 GL 렌더러가 더 빠르면 D24를 다시 본다.

**업데이트 (M4-C, UPD-5)**: 82daf08 빌드와 번갈아 40번씩 (cairo, 새 버전은 `LMP_UPDATE_CHECK=1` + 가짜 서버로 매번 실제로 확인함,
부하 낮을 때): main → 첫 프레임 중앙값 82daf08 127.6ms (p25 121.7, p75 134.1) / 업데이트 124.3ms (p25 120.0, p75 128.5).
확인은 첫 프레임 뒤에 시작하므로 차이는 측정 흔들림 안이다 (부하가 높을 때 잰 20·30번 묶음에서는 중앙값 차이가 ±6ms로 오갔다).

## 다음 단계가 알아야 할 것

- 실기기에서 MD-R5(ibus-hangul, §6.2 시나리오 7) 확인 (표 안 입력 포함). 이미지 쪽 실기기 확인은 15절 끝.
- **TBL-4(표 정렬 명령, P2)**: `table::raw_pads`가 열마다 필요한 너비를 이미 계산한다. 공백을 실제로 넣는 편집은 `begin_user_action`으로 묶어 실행 취소 한 번에.
- **기록 미리 보기의 이미지**: 같은 렌더러라 미리 보기에도 썸네일이 보인다 (미리 보기는 문서 폴더가 없어 상대 경로 이미지는 "찾을 수 없음").
- **실기기 확인 (§6.2 시나리오 8)**: 검색 창 한글 조합, 조합 중 `↑`/`↓`·`Enter` (위 14절 "검색").
- **상단 바 높이 (F2에서 고침)**: GTK 기본 테마가 `set_titlebar`의 `.titlebar`에 머리 막대 규칙(min-height 46px, 테두리·그림자)을 줘서 약 50px였다.
  `WindowHandle`에 `lmp-titlebar` 클래스를 붙여 그 규칙을 지우고(`theme.rs`), 바는 `min-height: 33px` + 아래 테두리 1px = 34px (시안 Main, 버튼 28px·둥근 14px·
  여백 0 4px 0 12px). 창 관리자가 없는 Xvfb에서는 GTK가 solid-csd 테두리(5px)를 두므로 찍은 화면에서 바는 y 5~38이다. 실기기(GNOME, 합성 있음)에서는 그림자 CSD.
  스크린샷: 밝은·어두운 테마 (작업 기록의 f2 폴더).
- **CFG-5 강조색**: 안 했다. `theme::Palette`가 `&'static str` 상수라 포털 `accent-color`를 받아 CSS를 다시 만드는 경로가 필요하다.
- **설정 창 좌표**: 통합 테스트의 설정 창 클릭은 창 기준 좌표다 (`tests/integration.sh`의 `sclick`). 설정 창 배치를 바꾸면 다시 잴 것.
- **NFR-4 측정**: 아직 없다.
- 커밋 메시지는 한국어, 요구사항 ID를 제목에 적는 관례.
