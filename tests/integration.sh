#!/usr/bin/env bash
# lmp 실제 실행 파일 통합 테스트 (Xvfb + xdotool).
#
#   cargo build --release && tests/integration.sh            # target/release/lmp
#   LMP_BIN=target/debug/lmp tests/integration.sh             # 다른 빌드
#   tests/integration.sh save_basic crlf                       # 일부만
#
# 필요한 것: Xvfb, xdotool, (root로 돌릴 때) setpriv. GNOME·Wayland·ibus는 필요 없다
# (ibus·fcitx5와 한글 엔진이 있으면 실제 입력기 시험 ime_*도 돈다. 없으면 건너뜀).
# GTK는 GDK_BACKEND=x11로 Xvfb에 띄운다. 창 관리자가 없으므로 xdotool이 직접 포커스를 준다.
set -u
# 바깥 XDG 설정(GitHub 러너는 XDG_CONFIG_HOME 등을 미리 정해 둠)이 테스트의 HOME 대신 쓰이지 않게 비운다.
# 테스트마다 HOME·XDG_DATA_HOME·XDG_RUNTIME_DIR를 따로 준다.
unset XDG_CONFIG_HOME XDG_CACHE_HOME XDG_STATE_HOME XDG_DATA_HOME XDG_CONFIG_DIRS 2>/dev/null || true
# 시험은 GitHub에 접속하지 않는다: 편집 창의 3시간에 한 번 업데이트 확인(UPD-5)을 모든 실행에서 끈다.
# 그 확인을 보는 테스트(update_notice 등)만 LMP_UPDATE_CHECK=1 + 가짜 서버(LMP_UPDATE_URL)로 켠다.
export LMP_UPDATE_CHECK=0
unset LMP_UPDATE_URL 2>/dev/null || true

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${LMP_BIN:-$ROOT/target/release/lmp}"
[[ "$BIN" = /* ]] || BIN="$ROOT/$BIN"
if [[ ! -x "$BIN" ]]; then
  echo "실행 파일이 없습니다: $BIN (cargo build --release 먼저)" >&2
  exit 2
fi

WORK="$(mktemp -d /tmp/lmp-it.XXXXXX)"
chmod 755 "$WORK"
# root가 아닌 사용자로도 실행할 수 있게 실행 파일을 복사해 둔다.
cp "$BIN" "$WORK/lmp"
chmod 755 "$WORK/lmp"
BIN="$WORK/lmp"

# shellcheck source=tests/fake_releases.sh
. "$ROOT/tests/fake_releases.sh"
# shellcheck source=tests/xvfb.sh
. "$ROOT/tests/xvfb.sh"
XVFB_PID=""
cleanup() {
  fr_stop_all
  pkill -f "$WORK/lmp" 2>/dev/null
  [[ -n "$XVFB_PID" ]] && kill "$XVFB_PID" 2>/dev/null
  [[ -n "${KEEP:-}" ]] || rm -rf "$WORK"
}
trap cleanup EXIT
# 빈 디스플레이 번호에 우리 Xvfb를 띄운다 (DISP·XVFB_PID). 못 띄우면 "[환경 오류]"로 종료 코드 3.
xvfb_start "$WORK" 1024x768x24

export LC_ALL=C.UTF-8
export DISPLAY="$DISP" GDK_BACKEND=x11 GSK_RENDERER="${GSK_RENDERER:-cairo}" NO_AT_BRIDGE=1
# 조합 시험은 GTK 기본 입력기(데드 키·Ctrl+Shift+U)를 쓴다. ibus·fcitx5 GTK 모듈이 깔린 기계에서는 GTK가 그 모듈을
# 먼저 고르므로 고정한다. 실제 한글 입력기 시험(ime_*)만 자기 모듈을 준다 (EXTRA_ENV). 다른 언어의 입력기는 tests/ime.sh.
export GTK_IM_MODULE=gtk-im-context-simple
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY

PASS=0
FAIL=0
FAILED=()

# --- 도우미 -----------------------------------------------------------------

T=""      # 현재 테스트 폴더
PID=""    # 현재 lmp pid
WID=""    # 현재 창 id
RC=""     # 종료 코드

new_case() {
  T="$WORK/$1"
  mkdir -p "$T/home" "$T/data"
  chmod 777 "$T" "$T/home" "$T/data"
}

# start <인자...>: lmp를 띄우고 창이 뜰 때까지 기다린다.
start() {
  local frames; frames=$(grep -c '첫 프레임' "$T/log" 2>/dev/null); frames=${frames:-0}
  LMP_LOG="$T/log" HOME="$T/home" XDG_DATA_HOME="$T/data" XDG_RUNTIME_DIR="$T" \
    ${AS_USER:-} ${EXTRA_ENV:+env $EXTRA_ENV} "$BIN" "$@" >"$T/stdout" 2>"$T/stderr" &
  PID=$!
  WID=""
  for _ in $(seq 100); do
    WID="$(xdotool search --onlyvisible --pid "$PID" 2>/dev/null | head -1)"
    [[ -n "$WID" ]] && break
    sleep 0.05
  done
  if [[ -z "$WID" ]]; then
    echo "  창이 뜨지 않음"; return 1
  fi
  # 첫 프레임을 그릴 때까지 기다린다 (소프트웨어 GL은 셰이더 준비로 1초 가까이 걸릴 수 있다).
  # 그 전에 보낸 키는 X 큐에 쌓였다가 처리되는데, xdotool이 한글처럼 키맵에 없는 글자를 위해
  # 잠깐 바꿔 둔 키맵이 그사이 되돌려지면 글자가 빠진다.
  for _ in $(seq 100); do
    [[ "$(grep -c '첫 프레임' "$T/log" 2>/dev/null)" -gt "$frames" ]] && break
    sleep 0.05
  done
  xdotool windowfocus --sync "$WID" 2>/dev/null
  sleep 0.3
}

typ() { xdotool type --delay 30 -- "$1"; sleep 0.15; }
key() { xdotool key --delay 40 "$@"; sleep 0.15; }

# wait_exit [초]: 끝날 때까지 기다리고 RC에 종료 코드를 둔다. 안 끝나면 RC=timeout.
wait_exit() {
  local limit="${1:-5}" i
  for i in $(seq $(( limit * 20 ))); do
    if ! kill -0 "$PID" 2>/dev/null; then
      wait "$PID"; RC=$?; return 0
    fi
    sleep 0.05
  done
  RC=timeout
}

alive() { kill -0 "$PID" 2>/dev/null; }

kill_case() { kill -9 "$PID" 2>/dev/null; wait "$PID" 2>/dev/null; }

hist_count() { ls "$T/data/lmp/history/"*.entry 2>/dev/null | wc -l; }
hist_latest() { ls "$T/data/lmp/history/"*.entry 2>/dev/null | sort | tail -1; }
# 기록 항목의 본문(첫 줄 메타데이터 다음)을 출력.
hist_body() { tail -n +2 "$1"; }

# 바이트 비교: expect_bytes 파일 printf-형식
expect_bytes() {
  local f="$1" fmt="$2"
  if ! cmp -s "$f" <(printf -- "$fmt"); then
    echo "  내용 다름: $f"
    echo "    기대: $(printf -- "$fmt" | od -c | head -5 | tr -s ' ')"
    echo "    실제: $(od -c "$f" | head -5 | tr -s ' ')"
    return 1
  fi
}

expect_rc() {
  if [[ "$RC" != "$1" ]]; then echo "  종료 코드 기대 $1, 실제 $RC"; return 1; fi
}

expect_quiet() {
  if [[ -s "$T/stderr" ]]; then echo "  stderr에 출력이 있음:"; head -3 "$T/stderr"; return 1; fi
  if [[ "${1:-}" != allow_stdout && -s "$T/stdout" ]]; then echo "  stdout에 출력이 있음"; return 1; fi
}

# 설정 파일 쓰기: write_config <<EOF ... EOF
write_config() { mkdir -p "$T/home/.config/lmp"; cat >"$T/home/.config/lmp/config.toml"; }
config_file() { echo "$T/home/.config/lmp/config.toml"; }

# 창 위치·크기: "x y w h"
win_geom() {
  xdotool getwindowgeometry "$1" | awk '/Position/ {split($2,p,","); x=p[1]; y=p[2]} /Geometry/ {split($2,g,"x"); print x, y, g[1], g[2]}'
}

# 화면을 찍어 SHOT_DIR(있으면)에 남긴다.
shot() {
  [[ -n "${SHOT_DIR:-}" ]] || return 0
  import -window root "$SHOT_DIR/$1.png" 2>/dev/null
}

# start_settings <인자...>: lmp --settings를 띄우고 창을 기다린다 (SPID, SWID).
start_settings() {
  LMP_LOG="$T/slog" HOME="$T/home" XDG_DATA_HOME="$T/data" XDG_RUNTIME_DIR="$T" \
    ${EXTRA_ENV:+env $EXTRA_ENV} "$BIN" --settings "$@" >"$T/sstdout" 2>"$T/sstderr" &
  SPID=$!
  SWID=""
  for _ in $(seq 100); do
    SWID="$(xdotool search --onlyvisible --pid "$SPID" 2>/dev/null | head -1)"
    [[ -n "$SWID" ]] && break
    sleep 0.05
  done
  [[ -n "$SWID" ]] || { echo "  설정 창이 뜨지 않음"; return 1; }
  for _ in $(seq 60); do grep -q '글꼴 목록' "$T/slog" 2>/dev/null && break; sleep 0.05; done
  xdotool windowfocus --sync "$SWID" 2>/dev/null
  sleep 0.3
}
# 설정 창 기준 좌표 클릭 (600×580, Noto Sans CJK KR, 창 관리자 없음에서 잰 값. 레이아웃을 바꾸면 다시 잴 것)
sclick() { xdotool mousemove --window "$SWID" "$1" "$2" click 1; sleep 0.35; }
# 설정 파일에 그 줄이 그대로 있는지
cfg_has() { grep -qxF -- "$1" "$(config_file)" || { echo "  설정 파일에 '$1' 없음:"; sed 's/^/    | /' "$(config_file)"; return 1; }; }

# --- 테스트 -----------------------------------------------------------------

t_save_basic() {   # INT-1·3·8, EXIT-2, HIST-1
  new_case save_basic
  printf 'hello\n' >"$T/p.md"
  start "$T/p.md" || return 1
  typ 'abc'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'hello\nabc' && expect_quiet || return 1
  [[ "$(hist_count)" = 1 ]] || { echo "  기록 수 $(hist_count)"; return 1; }
  grep -q '"closed_by":"saved"' "$(hist_latest)" || { echo "  기록 메타데이터"; return 1; }
  cmp -s <(hist_body "$(hist_latest)") "$T/p.md" || { echo "  기록 본문 다름"; return 1; }
  local m; m=$(stat -c %a "$T/data/lmp/history"); [[ "$m" = 700 ]] || { echo "  폴더 권한 $m"; return 1; }
  m=$(stat -c %a "$(hist_latest)"); [[ "$m" = 600 ]] || { echo "  파일 권한 $m"; return 1; }
}

t_korean() {   # UTF-8 한글 (IME가 아니라 xdotool 키심 입력)
  new_case korean
  printf '# 제목\n' >"$T/p.md"
  start "$T/p.md" || return 1
  # xdotool은 키맵에 없는 글자마다 키맵을 잠깐 바꿨다 되돌린다. 렌더링이 느리면(소프트웨어 GL)
  # 앞 글자를 처리하기 전에 키맵이 바뀌어 글자가 빠지므로 글자 사이를 넉넉히 둔다.
  local ch
  for ch in 한 글 ' ' 입 력; do xdotool type -- "$ch"; sleep 0.25; done
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '# 제목\n한글 입력'
}

t_inode_mode() {   # INT-4: 제자리 덮어쓰기
  new_case inode_mode
  printf 'x\n' >"$T/p.md"; chmod 640 "$T/p.md"
  local ino; ino=$(stat -c %i "$T/p.md")
  ln "$T/p.md" "$T/hardlink.md"
  start "$T/p.md" || return 1
  typ 'y'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'x\ny' || return 1
  [[ "$(stat -c %i "$T/p.md")" = "$ino" ]] || { echo "  inode 바뀜"; return 1; }
  [[ "$(stat -c %a "$T/p.md")" = 640 ]] || { echo "  권한 바뀜"; return 1; }
  cmp -s "$T/p.md" "$T/hardlink.md" || { echo "  하드 링크가 끊김"; return 1; }
}

t_crlf() {   # INT-6: CRLF 유지, 새 줄도 CRLF
  new_case crlf
  printf 'a\r\nb\r\n' >"$T/p.md"
  start "$T/p.md" || return 1
  typ 'c'; key Return; typ 'd'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'a\r\nb\r\nc\r\nd'
}

t_crlf_backspace() {   # CRLF 줄바꿈을 백스페이스로 지우면 \r\n이 함께 지워진다
  new_case crlf_backspace
  printf 'a\r\nb' >"$T/p.md"
  start "$T/p.md" || return 1
  key Left BackSpace
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'ab'
}

t_bom_no_final_newline() {   # BOM, 끝 줄바꿈 없음 유지
  new_case bom
  printf '\xef\xbb\xbfx' >"$T/p.md"
  start "$T/p.md" || return 1
  typ 'y'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '\xef\xbb\xbfxy'
}

t_unchanged_not_rewritten() {   # INT-5: 그대로 닫으면 바이트·수정 시각 그대로
  new_case unchanged
  printf '  **굵게**  \r\n\n\ttab\n\n' >"$T/p.md"
  touch -d '2020-01-01 00:00:00' "$T/p.md"
  local before; before=$(stat -c %Y "$T/p.md")
  start "$T/p.md" || return 1
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '  **굵게**  \r\n\n\ttab\n\n' || return 1
  [[ "$(stat -c %Y "$T/p.md")" = "$before" ]] || { echo "  수정 시각이 바뀜"; return 1; }
}

t_new_file() {   # INT-7
  new_case new_file
  start "$T/new.md" || return 1
  typ 'fresh'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/new.md" 'fresh'
}

t_discard() {   # EXIT-4: 원본 그대로, 코드 0, 기록에 남음
  new_case discard
  printf 'orig\n' >"$T/p.md"
  start "$T/p.md" || return 1
  typ 'thrown away'
  key shift+Escape
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'orig\n' && expect_quiet || return 1
  grep -q '"closed_by":"discarded"' "$(hist_latest)" || { echo "  기록 없음"; return 1; }
  [[ "$(hist_body "$(hist_latest)")" = $'orig\nthrown away' ]] || { echo "  기록 본문 다름"; return 1; }
}

t_escape_noop() {   # EXIT-3: Esc는 아무 일도 없음
  new_case escape
  printf 'keep\n' >"$T/p.md"
  start "$T/p.md" || return 1
  typ 'ab'
  key Escape
  sleep 0.7
  alive || { echo "  Esc로 종료됨"; return 1; }
  key Escape Escape
  typ 'c'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'keep\nabc'
}

t_close_button() {   # EXIT-1: ✕ = 저장하고 닫기
  new_case close_button
  printf 'z' >"$T/p.md"
  start "$T/p.md" || return 1
  typ '1'
  local w; w=$(xdotool getwindowgeometry "$WID" | awk '/Geometry/ {split($2,a,"x"); print a[1]}')
  xdotool mousemove --window "$WID" $(( w - 24 )) "$BAR_Y" click 1
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'z1'
}

t_sigterm() {   # EXIT-6
  new_case sigterm
  printf 's' >"$T/p.md"
  start "$T/p.md" || return 1
  typ 'ig'
  sleep 0.3   # 보낸 키가 처리된 뒤에 신호를 보낸다
  kill -TERM "$PID"
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'sig' || return 1
  grep -q '"trigger":"signal"' "$(hist_latest)" || { echo "  기록 trigger"; return 1; }
}

t_sighup() {   # EXIT-6
  new_case sighup
  printf 'h' >"$T/p.md"
  start "$T/p.md" || return 1
  typ 'up'
  sleep 0.3
  kill -HUP "$PID"
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'hup'
}

t_sigint() {   # EXIT-6: SIGINT도 SIGTERM·SIGHUP처럼 저장하고 0으로 끝난다
  new_case sigint
  printf 'i' >"$T/p.md"
  start "$T/p.md" || return 1
  typ 'nt'
  sleep 0.3
  kill -INT "$PID"
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'int' && expect_quiet || return 1
  grep -q '"trigger":"signal"' "$(hist_latest)" || { echo "  기록 trigger"; return 1; }
  grep -aq "신호 $(kill -l INT) 받음" "$T/log" || { echo "  신호 로그 없음"; return 1; }
}

t_save_failure() {   # EXIT-10, INT-3: 저장 실패 → 창 유지 + 기록, 다시 시도/버리고 닫기
  new_case save_failure
  printf 'ro\n' >"$T/p.md"
  local as=""
  if [[ "$(id -u)" = 0 ]]; then
    chmod 644 "$T/p.md"   # root 소유 → nobody는 못 씀
    as="setpriv --reuid=65534 --regid=65534 --clear-groups"
  else
    chmod 444 "$T/p.md"
  fi
  AS_USER="$as" start "$T/p.md" || return 1
  typ 'more'
  key ctrl+Return
  sleep 0.8
  alive || { echo "  저장 실패인데 창이 닫힘 (rc=$(wait "$PID"; echo $?))"; return 1; }
  expect_bytes "$T/p.md" 'ro\n' || return 1
  grep -q '"closed_by":"save_failed"' "$(hist_latest)" || { echo "  실패 기록 없음"; return 1; }
  [[ "$(hist_body "$(hist_latest)")" = $'ro\nmore' ]] || { echo "  기록 본문 다름"; return 1; }
  grep -q '쓰기 권한 없음' "$T/log" || true
  xdotool search --onlyvisible --pid "$PID" >/dev/null || { echo "  창이 안 보임"; return 1; }
  import -window root "$WORK/save_failure.png" 2>/dev/null && cp "$WORK/save_failure.png" "${SHOT_DIR:-$WORK}/" 2>/dev/null
  # 권한을 풀고 다시 저장 (= [다시 시도]와 같은 경로)
  chmod 666 "$T/p.md"
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'ro\nmore'
}

t_save_failure_discard() {   # 저장 실패 후 Shift+Esc로 버리고 종료
  new_case save_failure_discard
  mkdir -p "$T/ro"; printf 'q' >"$T/ro/p.md"
  local as=""
  if [[ "$(id -u)" = 0 ]]; then as="setpriv --reuid=65534 --regid=65534 --clear-groups"; else chmod 444 "$T/ro/p.md"; fi
  AS_USER="$as" start "$T/ro/p.md" || return 1
  typ 'w'
  key ctrl+Return
  sleep 0.6
  alive || { echo "  창이 닫힘"; return 1; }
  key shift+Escape
  wait_exit
  expect_rc 0 && expect_bytes "$T/ro/p.md" 'q'
}

t_load_failure() {   # INT-3 ①: 읽기 실패 → 편집 막음, 닫으면 코드 1, 파일 그대로
  new_case load_failure
  printf 'bad\xff\xfe\n' >"$T/p.md"
  start "$T/p.md" || return 1
  typ 'zzz'
  key ctrl+Return
  wait_exit
  expect_rc 1 && expect_bytes "$T/p.md" 'bad\xff\xfe\n' && expect_quiet || return 1
  [[ "$(hist_count)" = 0 ]] || { echo "  기록이 생김"; return 1; }
}

t_load_failure_signal() {
  new_case load_failure_signal
  printf '\xff' >"$T/p.md"
  start "$T/p.md" || return 1
  kill -TERM "$PID"
  wait_exit
  expect_rc 1 && expect_bytes "$T/p.md" '\xff'
}

t_undo() {   # EDIT-3: 실행 취소. 처음 불러온 내용은 실행 취소로 지워지지 않는다.
  new_case undo
  printf 'base' >"$T/p.md"
  start "$T/p.md" || return 1
  typ ' word'
  key ctrl+z ctrl+z ctrl+z ctrl+z
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'base'
}

t_list_continue() {   # EDIT-7
  new_case list
  : >"$T/p.md"
  start "$T/p.md" || return 1
  typ '- a'; key Return; typ 'b'; key Return; key Return; typ 'c'
  key Return; typ '1. x'; key Return; typ 'y'
  key Return; key Return; typ '- [x] done'; key Return; typ 'next'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '- a\n- b\nc\n1. x\n2. y\n- [x] done\n- [ ] next'
}

t_list_in_code_block() {   # 코드 블록 안에서는 이어쓰지 않음
  new_case list_code
  printf '```\n' >"$T/p.md"
  start "$T/p.md" || return 1
  typ '- a'; key Return; typ 'b'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '```\n- a\nb'
}

t_tab_indent() {   # EDIT-6
  new_case tab
  : >"$T/p.md"
  start "$T/p.md" || return 1
  typ '- a'; key Tab; key Return; typ 'b'; key shift+Tab
  key Return; key Return; typ 'x'; key Tab; typ 'y'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '  - a\n- b\nx  y'
}

t_stdout_mode() {   # INT-10: 인자 없음 → 저장 종료 시 stdout으로
  new_case stdout_mode
  start || return 1
  typ 'piped'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/stdout" 'piped' || return 1
  [[ ! -s "$T/stderr" ]] || { echo "  stderr 출력"; return 1; }
}

t_unknown_options() {   # INT-9
  new_case options
  printf 'o' >"$T/p.md"
  start --wait --theme dark -x "$T/p.md" || return 1
  typ 'k'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'ok' && expect_quiet
}

t_two_instances() {   # INT-2, NON_UNIQUE: 두 번째 실행이 첫 실행에 넘기고 끝나지 않는다
  new_case two
  printf '1' >"$T/a.md"; printf '2' >"$T/b.md"
  start "$T/a.md" || return 1
  local pid_a=$PID wid_a=$WID
  start "$T/b.md" || return 1
  local pid_b=$PID
  sleep 0.5
  kill -0 "$pid_a" && kill -0 "$pid_b" || { echo "  한쪽이 끝남"; return 1; }
  typ 'B'; key ctrl+Return
  wait_exit; expect_rc 0 || return 1
  kill -0 "$pid_a" || { echo "  첫 실행이 같이 끝남"; return 1; }
  PID=$pid_a; xdotool windowfocus --sync "$wid_a"; sleep 0.2
  typ 'A'; key ctrl+Return
  wait_exit; expect_rc 0 || return 1
  expect_bytes "$T/a.md" '1A' && expect_bytes "$T/b.md" '2B'
}

t_history_dedupe() {   # HIST-1: 바로 앞과 같은 내용·빈 내용은 기록하지 않음
  new_case dedupe
  printf 'same' >"$T/p.md"
  start "$T/p.md" || return 1; key ctrl+Return; wait_exit
  start "$T/p.md" || return 1; key ctrl+Return; wait_exit
  [[ "$(hist_count)" = 1 ]] || { echo "  기록 수 $(hist_count)"; return 1; }
  : >"$T/e.md"
  start "$T/e.md" || return 1; key ctrl+Return; wait_exit
  [[ "$(hist_count)" = 1 ]] || { echo "  빈 내용이 기록됨"; return 1; }
}

t_preedit_on_close() {   # EXIT-9 경로 + D32: 조합 중 Ctrl+Enter → 확정 대기 후 닫음. 유니코드 입력 문자열(u…)은 넣지 않는다
  # ibus가 없으므로 GTK 기본 입력기의 유니코드 입력(Ctrl+Shift+U)으로 조합 상태를 만든다.
  # 이 입력기는 reset 때 조합을 확정하지 않고 지운다. 조합 문자열 "uac0"은 글자가 아니라 입력 과정이므로
  # 직접 넣지 않는다 (D32). 다른 입력기의 조합 문자열을 직접 넣는 경로는 여기서 확인할 수 없다 (§6.2 시나리오 4).
  new_case preedit
  printf 'a' >"$T/p.md"
  start "$T/p.md" || return 1
  typ 'b'
  key ctrl+shift+u; typ 'ac0'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'ab' || return 1
  grep -q '조합 중 닫기' "$T/log" || { echo "  조합 상태를 못 봄"; return 1; }
  grep -aq '유니코드 입력 중 문자열' "$T/log" || { echo "  유니코드 입력 문자열 처리 로그 없음"; return 1; }
}

t_preedit_discard() {   # Shift+Esc는 조합 중에도 버리고 종료 (EXIT-4)
  new_case preedit_discard
  printf 'a' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+shift+u; typ 'ac0'
  key shift+Escape
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'a'
}

# --- 라이브 프리뷰 (1b) --------------------------------------------------------
# 좌표는 창 기준 (xdotool --window). 본문 글자는 x=26부터, 14px 줄의 세로 가운데는 y = 65 + 23.5 × 줄 번호
# (Xvfb, 창 관리자 없음, Noto Sans CJK KR 14px 기준. docs/DEV.md "통합 테스트 좌표" 참고).

click_at() { xdotool mousemove --window "$WID" "$1" "$2" click 1; sleep 0.25; }
# 상단 바 버튼 (창 기준, 600px 창). 상단 바 34px(시안 Main)의 세로 가운데와 각 버튼 가운데 x.
# Xvfb는 창 관리자가 없어 GTK가 solid-csd 테두리(위·왼쪽 5px)를 둔다. 바 배치를 바꾸면 다시 잴 것.
BAR_Y=21
TABLE_BTN_X=396   # 표 넣기 버튼 (TBL-6, 파일 버튼 왼쪽)
IMG_BTN_X=468
HIST_BTN_X=504
SET_BTN_X=540
CLOSE_BTN_X=576

# 마지막 태그 상태 로그(LMP_LOG_TAGS)에서 `줄:바이트` 위치의 태그 목록.
tags_at() { grep -a '태그 ' "$T/log" | tail -1 | grep -o "\[$1 '[^']*' \[[^]]*\]" | head -1; }
# tags_over <줄>: 마지막 태그 기록에서 그 줄 0바이트를 덮는 구간(그 줄 또는 앞의 가장 가까운 기록)의 태그.
# 기록은 태그가 바뀌는 곳만 남아 한꺼번에 칠한 줄(접은 코드 블록 가운데, MD-14)은 첫 줄에만 있다.
tags_over() { grep -a '태그 ' "$T/log" | tail -1 | grep -o "\[[0-9]*:[0-9]* '[^']*' \[[^]]*\]" | awk -v l="$1" 'substr($0, 2) + 0 <= l + 0 { r = $0 } END { print r }'; }

PREVIEW_DOC='# 로그인 버그 수정\r\n**세션 만료** 후 *새로고침* ~~하면~~\r\n## 확인할 것\r\n- [x] 재현 절차 정리\r\n- [ ] `auth/middleware.ts`의 토큰\r\n  - 안쪽 [링크](http://x.com)\r\n> 인용\r\n\r\n---\r\n```\r\n# 코드\r\n```\r\n제목\r\n===\r\n| a | b |\r\n|---|---|\r\n| 1 | 2 |\r\n끝'

t_preview_bytes_unchanged() {   # INT-5: 렌더링 상태로 커서를 이리저리 옮기고 닫아도 바이트·수정 시각 그대로
  new_case preview_bytes
  printf -- "$PREVIEW_DOC" >"$T/p.md"
  touch -d '2020-01-01 00:00:00' "$T/p.md"
  local before; before=$(stat -c %Y "$T/p.md")
  start "$T/p.md" || return 1
  key ctrl+Home Down Down Down Down Down Down Down Down Down Down Down Down Down Down Down
  key Up Up Up Up Up shift+Down shift+Down ctrl+End ctrl+Home
  click_at 200 88; click_at 300 138; click_at 100 208
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" "$PREVIEW_DOC" && expect_quiet || return 1
  [[ "$(stat -c %Y "$T/p.md")" = "$before" ]] || { echo "  수정 시각이 바뀜 (다시 썼음)"; return 1; }
}

t_preview_click_position() {   # MD-R6: 렌더링된 줄을 클릭하면 클릭한 글자의 원문 위치로 커서
  new_case preview_click
  printf '**굵게** 일반\n두번째\n' >"$T/p.md"
  start "$T/p.md" || return 1
  click_at 37 65      # 줄 0 '굵'의 오른쪽 절반 (숨긴 ** 뒤)
  typ 'Z'
  click_at 27 88      # 줄 1 '두'의 왼쪽 절반
  typ 'Y'
  click_at 500 65     # 줄 0 끝 오른쪽
  typ 'E'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '**굵Z게** 일반E\nY두번째\n'
}

t_preview_type_after_move() {   # MD-R3: 줄이 원문↔렌더링으로 바뀌어도 커서는 같은 원문 위치
  new_case preview_move
  printf '# 제목\n**굵게** 끝\n' >"$T/p.md"
  start "$T/p.md" || return 1
  key Up End; typ 'X'        # 렌더링된 줄로 올라가 끝에 입력
  key Up End; typ 'Y'
  key Down Down; typ 'Z'     # 원래 마지막 빈 줄
  key Up Home; typ 'H'       # 줄 처음 (원문 상태라 ** 앞)
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '# 제목Y\nH**굵게** 끝X\nZ'
}

t_preview_raw_line() {   # MD-R2: 커서 줄만 원문 기호를 보이고 나머지는 숨김 (태그 상태로 확인)
  new_case preview_raw
  printf '# 제목\n**굵게**\n끝' >"$T/p.md"
  export LMP_LOG_TAGS=1
  start "$T/p.md" || return 1
  local t0 t1
  t0=$(tags_at 0:0); t1=$(tags_at 1:0)
  [[ "$t0" == *lmp-Hidden* && "$t1" == *lmp-Hidden* ]] || { echo "  커서 밖 줄인데 기호가 숨겨지지 않음: $t0 / $t1"; return 1; }
  key ctrl+Home
  t0=$(tags_at 0:0); t1=$(tags_at 1:0)
  [[ "$t0" == *lmp-Syntax* && "$t0" != *lmp-Hidden* ]] || { echo "  커서 줄 기호가 원문 표시가 아님: $t0"; return 1; }
  [[ "$t1" == *lmp-Hidden* ]] || { echo "  다른 줄이 원문으로 남음: $t1"; return 1; }
  key shift+Down       # 선택이 걸친 줄도 원문
  t1=$(tags_at 1:0)
  [[ "$t1" == *lmp-Syntax* ]] || { echo "  선택이 걸친 줄이 원문이 아님: $t1"; return 1; }
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '# 제목\n**굵게**\n끝'
}

t_preview_checkbox_toggle() {   # MD-6: 체크박스 클릭 → [ ]↔[x], 커서는 그대로
  new_case preview_checkbox
  printf -- '- [ ] 할 일\n- [x] 한 일\n끝' >"$T/p.md"
  start "$T/p.md" || return 1
  click_at 33 65       # 줄 0 상자
  click_at 33 88       # 줄 1 상자
  typ 'T'              # 커서는 문서 끝 그대로
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '- [x] 할 일\n- [ ] 한 일\n끝T'
}

t_preview_checkbox_undo() {   # 체크박스 토글은 실행 취소 한 번으로 되돌아간다
  new_case preview_checkbox_undo
  printf -- '- [ ] 할 일\n끝' >"$T/p.md"
  start "$T/p.md" || return 1
  click_at 33 65
  key ctrl+z
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '- [ ] 할 일\n끝'
}

t_preview_typing_markdown() {   # MD-R1·R4: 문법을 치는 중(덜 끝난 상태 포함)에도 입력이 그대로 들어간다
  new_case preview_typing
  : >"$T/p.md"
  start "$T/p.md" || return 1
  typ '# title'; key Return
  typ '**bo'; typ 'ld** and `co'; typ 'de` ~~x~~'; key Return
  typ '```'; key Return; typ '# not'; key Return; typ '```'; key Return
  typ '> q'; key Return; key Return
  typ '- [ ] task'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '# title\n**bold** and `code` ~~x~~\n```\n# not\n```\n> q\n\n- [ ] task'
}

t_preview_undo() {   # EDIT-3: 렌더링 태그가 실행 취소를 방해하지 않음
  new_case preview_undo
  printf 'x' >"$T/p.md"
  start "$T/p.md" || return 1
  typ ' **b** `c`'
  key ctrl+z ctrl+z ctrl+z ctrl+z ctrl+z ctrl+z ctrl+z ctrl+z
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'x'
}

t_preview_preedit() {   # MD-R5 경로: 조합 중에는 다시 칠하지 않고, 조합이 끝나면 칠한다
  # ibus가 없어 GTK 기본 입력기의 유니코드 입력으로 조합 상태만 만든다 (ibus-hangul은 실기기에서).
  new_case preview_preedit
  printf '**굵**\n' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+shift+u; typ 'ac00'
  local n0; n0=$(grep -ac '프리뷰:' "$T/log")
  key space            # 확정 → '가'
  sleep 0.3
  local n1; n1=$(grep -ac '프리뷰:' "$T/log")
  [[ "$n1" -gt "$n0" ]] || { echo "  조합이 끝난 뒤 다시 칠하지 않음"; return 1; }
  typ '*'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '**굵**\n가*'
}


# --- 2단계: 설정·설정 창·안내 줄·X11 배치 ----------------------------------------

t_x11_center() {   # WIN-1 (§6.3): X11에서는 포인터가 있는 모니터 작업 영역 가운데 (Xvfb 1024×768 한 대)
  new_case x11_center
  : >"$T/p.md"
  start "$T/p.md" || return 1
  local g; g=$(win_geom "$WID")
  [[ "$g" = "212 224 600 320" ]] || { echo "  위치·크기 $g (기대 212 224 600 320)"; return 1; }
  grep -q 'X11 배치(매핑 뒤)' "$T/log" || { echo "  배치 로그 없음"; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0
}

t_config_applied() {   # CFG-1/2, EDIT-6/7, HIST-7, SET-5: 설정 파일 값이 편집 창에 반영된다
  new_case config_applied
  write_config <<'EOF'
# 내 설정
[appearance]
font_size = 18
[window]
width = 700
height = 400
remember_size = false
[editing]
list_continuation = false
indent = "tab"
[shortcuts]
save_and_close = "Ctrl+S"
[history]
enabled = false
EOF
  cp "$(config_file)" "$T/config.orig"
  : >"$T/p.md"
  start "$T/p.md" || return 1
  local g; g=$(win_geom "$WID")
  [[ "$g" = "162 184 700 400" ]] || { echo "  위치·크기 $g (기대 162 184 700 400)"; return 1; }
  grep -q 'size: 18' "$T/log" || { echo "  글자 크기 18이 반영되지 않음"; grep '글꼴' "$T/log"; return 1; }
  typ '- a'; key Return; typ 'b'; key Tab
  key ctrl+Return      # 더는 저장 종료가 아니다
  sleep 0.3
  alive || { echo "  Ctrl+Enter로 닫힘 (Ctrl+S로 바꿨는데)"; return 1; }
  key ctrl+s
  wait_exit
  expect_rc 0 || return 1
  # Ctrl+Enter가 줄바꿈을 넣었을 수 있다 (GtkTextView 기본 동작). 앞 6바이트만 비교한다.
  cmp -s <(head -c 6 "$T/p.md") <(printf -- '- a\nb\t') || { echo "  내용: $(od -An -c "$T/p.md" | tr -s ' ') (리스트 이어쓰기 꺼짐·탭 들여쓰기 기대)"; return 1; }
  [[ "$(hist_count)" = 0 ]] || { echo "  기록 남기기를 껐는데 기록 $(hist_count)개"; return 1; }
  cmp -s "$(config_file)" "$T/config.orig" || { echo "  편집 창이 설정 파일을 바꿈"; return 1; }
  expect_quiet
}

t_config_invalid() {   # CFG-1: 잘못된 값은 기본값 + 안내 줄 경고
  new_case config_invalid
  write_config <<'EOF'
[appearance]
theme = "purple"
font_size = "big"
EOF
  printf 'x' >"$T/p.md"
  start "$T/p.md" || return 1
  sleep 0.3
  grep -q '안내 줄 상태: warning' "$T/log" || { echo "  경고 상태가 아님"; return 1; }
  grep -q 'size: 14' "$T/log" || { echo "  기본 글자 크기가 아님"; return 1; }
  typ 'y'; key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'xy'
}

t_config_syntax_error() {   # CFG-1: 문법 오류면 전부 기본값 + 경고, 편집은 그대로
  new_case config_syntax
  write_config <<'EOF'
[appearance
font_size = 20
EOF
  printf 'x' >"$T/p.md"
  start "$T/p.md" || return 1
  sleep 0.3
  grep -q '안내 줄 상태: warning' "$T/log" || { echo "  경고 상태가 아님"; return 1; }
  grep -q '1번째 줄 문법 오류' "$T/log" || { echo "  문법 오류 위치 로그 없음"; return 1; }
  typ 'y'; key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'xy'
}

t_remember_size() {   # WIN-9: 마지막 크기 기억 (위치는 매번 가운데)
  new_case remember_size
  : >"$T/p.md"
  start "$T/p.md" || return 1
  xdotool windowsize "$WID" 700 400; sleep 0.4
  key ctrl+Return; wait_exit; expect_rc 0 || return 1
  local f="$T/home/.local/state/lmp/window-size"
  [[ "$(cat "$f" 2>/dev/null)" = "700x400" ]] || { echo "  기억한 크기: $(cat "$f" 2>/dev/null)"; return 1; }
  start "$T/p.md" || return 1
  local g; g=$(win_geom "$WID")
  [[ "$g" = "162 184 700 400" ]] || { echo "  다시 연 창 $g (기대 162 184 700 400)"; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0
}

t_win2_fit_workarea() {   # WIN-2: 기본 크기가 작업 영역보다 크면 줄인다
  new_case win2
  write_config <<'EOF'
[window]
width = 2000
height = 1500
EOF
  : >"$T/p.md"
  start "$T/p.md" || return 1
  local g; g=$(win_geom "$WID")
  [[ "$g" = "0 0 1024 768" ]] || { echo "  창 $g (기대 0 0 1024 768)"; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0
}

t_hint_no_korean_font() {   # CFG-4: 한글 글꼴이 없으면 안내 줄 경고 (fontconfig 설정으로 한글 글꼴을 뺌)
  new_case no_korean
  cat >"$T/fonts.conf" <<EOF
<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "fonts.dtd">
<fontconfig>
  <dir>/usr/share/fonts/truetype/dejavu</dir>
  <cachedir>$T/fc-cache</cachedir>
</fontconfig>
EOF
  printf 'x' >"$T/p.md"
  EXTRA_ENV="FONTCONFIG_FILE=$T/fonts.conf" start "$T/p.md" || return 1
  sleep 0.3
  grep -q "한글 글꼴 확인 '가': .* → 없음" "$T/log" || { echo "  한글 글꼴 없음을 알아채지 못함"; grep '한글 글꼴' "$T/log"; return 1; }
  grep -q '안내 줄 상태: warning' "$T/log" || { echo "  경고 상태가 아님"; return 1; }
  # 확인은 첫 프레임 뒤에 한다 (NFR-2).
  local lf lc; lf=$(grep -n '첫 프레임' "$T/log" | head -1 | cut -d: -f1); lc=$(grep -n '한글 글꼴 확인' "$T/log" | head -1 | cut -d: -f1)
  [[ "$lc" -gt "$lf" ]] || { echo "  글꼴 확인이 첫 프레임보다 먼저"; return 1; }
  shot hint_warning
  typ 'y'; key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'xy'
}

# 가짜 org.gnome.mutter 스키마 (center-new-windows만)
fake_mutter_schema() {
  mkdir -p "$T/schemas"
  cat >"$T/schemas/org.gnome.mutter.gschema.xml" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<schemalist>
  <schema id="org.gnome.mutter" path="/org/gnome/mutter/">
    <key name="center-new-windows" type="b"><default>false</default><summary>x</summary></key>
  </schema>
</schemalist>
EOF
  glib-compile-schemas "$T/schemas"
}

t_hint_center_info() {   # WIN-11: center-new-windows가 꺼져 있으면 정보 상태 + [명령 복사]
  new_case center_info
  fake_mutter_schema
  printf 'x' >"$T/p.md"
  EXTRA_ENV="GSETTINGS_SCHEMA_DIR=$T/schemas GSETTINGS_BACKEND=memory LMP_CHECK_CENTER=1" start "$T/p.md" || return 1
  sleep 0.3
  grep -q 'center-new-windows: Off' "$T/log" || { echo "  꺼짐을 읽지 못함"; return 1; }
  grep -q '안내 줄 상태: info' "$T/log" || { echo "  정보 상태가 아님"; return 1; }
  shot hint_info
  xdotool mousemove --window "$WID" 553 281 click 1; sleep 0.3
  grep -q '명령을 클립보드에 복사함' "$T/log" || { echo "  [명령 복사]가 눌리지 않음"; return 1; }
  if command -v xclip >/dev/null; then
    [[ "$(xclip -o -selection clipboard)" = "gsettings set org.gnome.mutter center-new-windows true" ]] || { echo "  클립보드 내용 다름"; return 1; }
  fi
  xdotool windowfocus --sync "$WID"; typ 'y'; key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'xy'
}

t_hint_center_on() {   # WIN-11: 켜져 있으면 기본 상태 그대로. 스키마가 없으면 묻지 않는다.
  new_case center_on
  fake_mutter_schema
  mkdir -p "$T/home/.config/glib-2.0/settings"
  printf '[org/gnome/mutter]\ncenter-new-windows=true\n' >"$T/home/.config/glib-2.0/settings/keyfile"
  printf 'x' >"$T/p.md"
  EXTRA_ENV="GSETTINGS_SCHEMA_DIR=$T/schemas GSETTINGS_BACKEND=keyfile LMP_CHECK_CENTER=1" start "$T/p.md" || return 1
  sleep 0.3
  grep -q 'center-new-windows: On' "$T/log" || { echo "  켜짐을 읽지 못함"; grep center "$T/log"; return 1; }
  ! grep -q '안내 줄 상태: info' "$T/log" || { echo "  켜져 있는데 정보 상태"; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0 || return 1
  # 스키마 없는 환경(이 컨테이너)에서는 확인할 수 없음 → 아무것도 안 보임.
  EXTRA_ENV="LMP_CHECK_CENTER=1" start "$T/p.md" || return 1
  sleep 0.3
  grep -q 'center-new-windows: Unknown' "$T/log" || { echo "  스키마 없음 처리"; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0
}

t_hint_center_x11_skip() {   # WIN-11: GNOME이어도 X11이면 center-new-windows를 확인하지 않는다 (X11은 lmp가 직접 가운데에 놓음)
  new_case center_x11_skip
  fake_mutter_schema
  printf 'x' >"$T/p.md"
  EXTRA_ENV="GSETTINGS_SCHEMA_DIR=$T/schemas GSETTINGS_BACKEND=memory XDG_CURRENT_DESKTOP=ubuntu:GNOME" start "$T/p.md" || return 1
  wait_log '시작 뒤 확인' || return 1
  ! grep -aq 'center-new-windows:' "$T/log" || { echo "  X11에서 확인함"; return 1; }
  ! grep -aq '안내 줄 상태: info' "$T/log" || { echo "  정보 상태가 됨"; return 1; }
  typ 'y'; key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'xy'
}

t_update_notice() {   # UPD-5: 첫 화면 뒤 백그라운드 확인 → 정보 상태 + [명령 복사] "lmp update", 3시간에 한 번(상태 파일 0600)
  new_case update_notice
  fr_start "$T/srv" || return 1
  fr_asset "$T/new" 9.9.9; fr_release 9.9.9 "$T/new"
  printf 'x' >"$T/p.md"
  local st="$T/home/.local/state/lmp/update-check.toml"
  EXTRA_ENV="LMP_UPDATE_CHECK=1 LMP_UPDATE_URL=$FR_URL/latest" start "$T/p.md" || return 1
  local i; for i in $(seq 40); do grep -q '업데이트 알림' "$T/log" && break; sleep 0.1; done
  grep -q '업데이트 알림: 새 버전 9.9.9가 있어요' "$T/log" || { echo "  알림 없음"; grep 업데이트 "$T/log"; return 1; }
  grep -q '안내 줄 상태: info' "$T/log" || { echo "  정보 상태가 아님"; return 1; }
  # 첫 프레임 뒤에 확인을 시작한다 (NFR-2): 시작 로그(작업 스레드로 넘기기 직전)가 첫 프레임 로그보다 뒤.
  local f1 s1
  f1=$(grep -n '첫 프레임' "$T/log" | head -1 | cut -d: -f1)
  s1=$(grep -n '업데이트 확인 시작' "$T/log" | head -1 | cut -d: -f1)
  [[ -n "$f1" && -n "$s1" && "$f1" -lt "$s1" ]] || { echo "  첫 프레임($f1)보다 먼저 확인 시작($s1)"; return 1; }
  [[ "$(fr_requests /latest)" == 1 ]] || { echo "  요청 수 $(fr_requests /latest)"; return 1; }
  [[ "$(stat -c %a "$st")" == 600 ]] || { echo "  상태 파일 권한 $(stat -c %a "$st" 2>&1)"; return 1; }
  grep -q '^last_check = [0-9]' "$st" && grep -qx 'notified_version = "9.9.9"' "$st" || { echo "  상태 파일: $(cat "$st")"; return 1; }
  shot update_notice
  xdotool mousemove --window "$WID" 553 281 click 1; sleep 0.3
  grep -q '명령을 클립보드에 복사함' "$T/log" || { echo "  [명령 복사]가 눌리지 않음"; return 1; }
  if command -v xclip >/dev/null; then
    [[ "$(xclip -o -selection clipboard)" = "lmp update" ]] || { echo "  클립보드 내용 다름: $(xclip -o -selection clipboard)"; return 1; }
  fi
  xdotool windowfocus --sync "$WID"; typ 'y'; key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'xy' || return 1
  expect_quiet || return 1
  # 3시간 안의 두 번째 창: 다시 묻지 않고(요청 없음) 같은 버전은 알리지 않는다.
  EXTRA_ENV="LMP_UPDATE_CHECK=1 LMP_UPDATE_URL=$FR_URL/latest" start "$T/p.md" || return 1
  for i in $(seq 20); do [[ "$(grep -c '업데이트 확인: 3시간 안에 이미' "$T/log")" -ge 1 ]] && break; sleep 0.1; done
  grep -q '업데이트 확인: 3시간 안에 이미 확인함$' "$T/log" || { echo "  3시간에 한 번이 아님"; grep 업데이트 "$T/log"; return 1; }
  [[ "$(fr_requests /latest)" == 1 ]] || { echo "  두 번째 창이 또 요청"; return 1; }
  [[ "$(grep -c '업데이트 알림' "$T/log")" == 1 ]] || { echo "  같은 버전을 또 알림"; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0 || return 1
  # 3시간이 지났다(기록을 옛 시각으로): 다시 확인한다. 서버가 응답하지 않으면 3초에 끊고 로그만 (화면은 그대로).
  sed -i 's/^last_check = .*/last_check = 1/; s/^notified_at = .*/notified_at = 1/' "$st"
  fr_route /latest '{"file": "latest.json", "delay": 30}'
  EXTRA_ENV="LMP_UPDATE_CHECK=1 LMP_UPDATE_URL=$FR_URL/latest" start "$T/p.md" || return 1
  local t0=$SECONDS
  for i in $(seq 80); do grep -q '업데이트 확인 실패' "$T/log" && break; sleep 0.1; done
  grep -q '업데이트 확인 실패: GitHub API: 시간 초과' "$T/log" || { echo "  시간 초과 로그 없음"; grep 업데이트 "$T/log" | tail -3; return 1; }
  (( SECONDS - t0 <= 6 )) || { echo "  시간 초과가 늦음 ($((SECONDS - t0))초)"; return 1; }
  [[ "$(grep -c '업데이트 알림' "$T/log")" == 1 ]] || { echo "  실패인데 알림"; return 1; }
  ! grep -q '안내 줄 상태: info' <(sed -n '/업데이트 확인 실패/,$p' "$T/log") || { echo "  실패인데 정보 상태"; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0 || return 1
  expect_quiet || return 1
  # 확인하는 도중에 닫아도 기다리지 않는다 (D42 ②③): 시도 시각은 받기 전에 남았고, 받던 curl은 lmp와 함께 끝나고,
  # 임시 파일(TMPDIR)이 남지 않는다.
  sed -i 's/^last_check = .*/last_check = 1/' "$st"
  mkdir -p "$T/tmp"
  local n before; n=$(fr_requests /latest); before=$(date +%s)
  EXTRA_ENV="LMP_UPDATE_CHECK=1 LMP_UPDATE_URL=$FR_URL/latest TMPDIR=$T/tmp" start "$T/p.md" || return 1
  for i in $(seq 40); do [[ "$(fr_requests /latest)" -gt "$n" ]] && break; sleep 0.05; done
  [[ "$(fr_requests /latest)" -gt "$n" ]] || { echo "  확인 요청이 오지 않음"; return 1; }
  pgrep -f -- "--url $FR_URL/latest" >/dev/null || { echo "  받는 curl이 없음 (시험 전제)"; return 1; }
  t0=$(date +%s%N)
  key ctrl+Return; wait_exit 2; expect_rc 0 || return 1
  (( ($(date +%s%N) - t0) / 1000000 < 1500 )) || { echo "  닫기가 확인을 기다림"; return 1; }
  expect_quiet || return 1
  for i in $(seq 20); do running_curl "$FR_URL/latest" || break; sleep 0.05; done
  ! running_curl "$FR_URL/latest" || { echo "  lmp가 끝났는데 curl이 남음: $(pgrep -af -- "--url $FR_URL/latest")"; return 1; }
  local lc; lc=$(sed -n 's/^last_check = //p' "$st")
  [[ -n "$lc" ]] && (( lc >= before )) || { echo "  확인 도중 닫았는데 시도 시각이 남지 않음: $(cat "$st")"; return 1; }
  [[ -z "$(ls -A "$T/tmp")" ]] || { echo "  임시 파일이 남음: $(ls -A "$T/tmp")"; return 1; }
}

t_update_notice_foreign_link() {   # UPD-5·D47: ~/.local/bin/lmp가 다른 도구(stow 등)의 링크면 lmp update를 권하지 않고 [명령 복사]도 없다
  new_case update_notice_foreign_link
  fr_start "$T/srv" || return 1
  fr_asset "$T/new" 9.9.9; fr_release 9.9.9 "$T/new"
  printf 'x' >"$T/p.md"
  local st="$T/home/.local/state/lmp/update-check.toml" bin="$T/home/.local/bin/lmp" i
  # stow가 만든 것 같은 링크: cargo 설치 폴더가 아닌 곳의 lmp를 가리킨다.
  mkdir -p "$T/stow/lmp/bin" "$T/home/.local/bin"
  cp "$BIN" "$T/stow/lmp/bin/lmp"
  ln -s "$T/stow/lmp/bin/lmp" "$bin"
  # (같은 규칙) lmp update는 이 설치를 받기 전에 거절한다.
  HOME="$T/home" XDG_DATA_HOME="$T/data" LMP_UPDATE_URL="$FR_URL/latest" "$BIN" update --yes </dev/null >"$T/ustdout" 2>"$T/ustderr"; RC=$?
  expect_rc 1 || { cat "$T/ustdout" "$T/ustderr"; return 1; }
  grep -q 'stow' "$T/ustdout" "$T/ustderr" || { echo "  lmp update가 외부 링크라고 말하지 않음"; cat "$T/ustdout" "$T/ustderr"; return 1; }
  [[ -L "$bin" && "$(fr_requests /latest)" == 0 ]] || { echo "  lmp update가 링크를 바꾸거나 확인함"; return 1; }
  # (xclip은 클립보드를 내줄 때까지 남으므로 출력을 닫아 둔다: 테스트 출력 파이프를 붙잡지 않게.)
  if command -v xclip >/dev/null; then printf '그대로' | xclip -selection clipboard >/dev/null 2>&1; fi
  EXTRA_ENV="LMP_UPDATE_CHECK=1 LMP_UPDATE_URL=$FR_URL/latest" start "$T/p.md" || return 1
  for i in $(seq 40); do grep -q '업데이트 알림' "$T/log" && break; sleep 0.1; done
  grep -qx '.*업데이트 알림: 새 버전 9.9.9가 있어요 · 설치한 도구(stow 등)로 업데이트하세요 (명령 없음)' "$T/log" \
    || { echo "  외부 링크 알림 문구가 아님"; grep 업데이트 "$T/log"; return 1; }
  grep -q '안내 줄 상태: info' "$T/log" || { echo "  정보 상태가 아님"; return 1; }
  local pt; pt=$(info_button_point) || { echo "  정보 상태 배치 로그 없음"; grep '안내 줄' "$T/log"; return 1; }
  # 배치가 끝난 뒤 버튼이 실제로 그려졌는지(mapped)를 본 로그.
  grep -q '안내 줄 정보: 명령 복사 버튼 숨김' "$T/log" || { echo "  [명령 복사]가 보임"; grep '안내 줄 정보' "$T/log"; return 1; }
  ! grep -q '명령 복사 버튼 보임' "$T/log" || { echo "  [명령 복사]가 보임"; return 1; }
  shot update_notice_foreign_link
  # 한 줄 배치에서 버튼이 있었을 자리(첫 줄 오른쪽 끝, 세로 가운데)와 두 줄 배치의 자리를 눌러도 아무것도 복사하지 않는다.
  local p
  for p in "$pt" "553 281"; do
    # shellcheck disable=SC2086
    xdotool mousemove --window "$WID" $p click 1; sleep 0.3
  done
  ! grep -q '명령을 클립보드에 복사함\|명령 복사: 복사할 명령이 없음' "$T/log" || { echo "  외부 링크인데 [명령 복사]가 눌림 ($pt)"; return 1; }
  if command -v xclip >/dev/null; then
    [[ "$(xclip -o -selection clipboard)" = "그대로" ]] || { echo "  클립보드가 바뀜: $(xclip -o -selection clipboard)"; return 1; }
  fi
  xdotool windowfocus --sync "$WID"; typ 'y'; key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'xy' || return 1
  expect_quiet || return 1
  [[ "$(fr_requests /latest)" == 1 ]] || { echo "  요청 수 $(fr_requests /latest)"; return 1; }
  # cargo가 설치한 lmp를 가리키는 링크(D44 ③)와 일반 파일은 그대로: lmp update를 권하고 [명령 복사]가 있다.
  mkdir -p "$T/cargo/bin"
  cp "$BIN" "$T/cargo/bin/lmp"
  printf '[v1]\n"lmp 0.1.0 (git+https://github.com/kost0806/let-me-prompt?tag=v0.1.0#ab)" = ["lmp"]\n' >"$T/cargo/.crates.toml"
  local kind
  for kind in cargo_link plain; do
    rm -f "$bin"
    if [[ $kind == cargo_link ]]; then ln -s "$T/cargo/bin/lmp" "$bin"; else cp "$BIN" "$bin"; fi
    mv "$T/log" "$T/log.$kind.before"
    sed -i 's/^last_check = .*/last_check = 1/; s/^notified_at = .*/notified_at = 1/' "$st"
    EXTRA_ENV="LMP_UPDATE_CHECK=1 LMP_UPDATE_URL=$FR_URL/latest" start "$T/p.md" || return 1
    for i in $(seq 40); do grep -q '업데이트 알림' "$T/log" && break; sleep 0.1; done
    grep -qx '.*업데이트 알림: 새 버전 9.9.9가 있어요 (명령 lmp update)' "$T/log" \
      || { echo "  $kind: 알림 문구가 다름"; grep 업데이트 "$T/log"; return 1; }
    pt=$(info_button_point) || { echo "  $kind: 정보 상태 배치 로그 없음"; return 1; }
    grep -q '안내 줄 정보: 명령 복사 버튼 보임' "$T/log" || { echo "  $kind: [명령 복사]가 없음"; return 1; }
    # 같은 방법으로 구한 자리가 실제 버튼을 누른다 (위 외부 링크의 클릭이 빗나간 게 아님을 확인).
    # shellcheck disable=SC2086
    xdotool mousemove --window "$WID" $pt click 1; sleep 0.3
    grep -q '명령을 클립보드에 복사함' "$T/log" || { echo "  $kind: [명령 복사]가 눌리지 않음"; return 1; }
    if command -v xclip >/dev/null; then
      [[ "$(xclip -o -selection clipboard)" = "lmp update" ]] || { echo "  $kind: 클립보드 내용 다름"; return 1; }
    fi
    xdotool windowfocus --sync "$WID"; key ctrl+Return; wait_exit; expect_rc 0 || return 1
    expect_quiet || return 1
  done
}

# info_button_point: 정보 상태 배치 로그("안내 줄 정보: … 첫 줄 x,y,w,h", 창 기준)에서 [명령 복사] 자리(첫 줄 오른쪽 끝에서
# 20px 안, 세로 가운데)를 "X Y"로 출력한다. 버튼이 숨겨져 있어도 보였다면 있었을 자리다. 로그를 2초까지 기다린다.
info_button_point() {
  local i l
  for i in $(seq 40); do
    l=$(grep -o '안내 줄 정보: .* 첫 줄 [0-9]*,[0-9]*,[0-9]*,[0-9]*' "$T/log" | tail -1)
    [[ -n "$l" ]] && break
    sleep 0.05
  done
  [[ -n "$l" ]] || return 1
  local b x y w h; b=${l##* }; IFS=, read -r x y w h <<<"$b"
  echo "$((x + w - 20)) $((y + h / 2))"
}

# running_curl <주소>: 그 주소를 받는 curl이 (좀비가 아니게) 돌고 있나.
running_curl() {
  local p s
  for p in $(pgrep -f -- "--url $1"); do
    s=$(ps -o stat= -p "$p" 2>/dev/null)
    [[ -n "$s" && "$s" != Z* ]] && return 0
  done
  return 1
}

t_update_notice_rate_limit() {   # D56: API가 요청 한도(403)로 답해도 github.com 주소로 확인해 알린다 (까닭은 로그에만)
  new_case update_notice_rate_limit
  fr_start "$T/srv" || return 1
  fr_asset "$T/new" 9.9.9; fr_release 9.9.9 "$T/new"; fr_rate_limit
  printf 'x' >"$T/p.md"
  EXTRA_ENV="LMP_UPDATE_CHECK=1 LMP_UPDATE_URL=$FR_URL/latest" start "$T/p.md" || return 1
  local i; for i in $(seq 40); do grep -q '업데이트 알림' "$T/log" && break; sleep 0.1; done
  grep -q '업데이트 알림: 새 버전 9.9.9가 있어요' "$T/log" || { echo "  알림 없음"; grep 업데이트 "$T/log"; return 1; }
  grep -qF "업데이트 확인: GitHub API로 확인하지 못해 github.com의 최신 릴리스 주소로 확인함: 서버 응답 403 ($FR_URL/latest): GitHub API 요청 한도" "$T/log" \
    || { echo "  다시 확인한 까닭이 로그에 없음"; grep 업데이트 "$T/log"; return 1; }
  [[ "$(fr_requests /latest)" == 1 && "$(fr_requests "$FR_WEB")" == 1 && "$(fr_requests "$FR_ASSET")" == 0 ]] \
    || { echo "  요청 API $(fr_requests /latest), github.com $(fr_requests "$FR_WEB"), 실행 파일 $(fr_requests "$FR_ASSET")"; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0 || return 1
  expect_quiet
}

t_update_no_notice() {   # UPD-5: 최신 버전이 지금 버전과 같거나 낮으면 알리지 않는다 (확인은 하고 기록은 남김)
  new_case update_no_notice
  fr_start "$T/srv" || return 1
  local cur; cur="$("$BIN" --version | sed 's/^lmp //')"
  local st="$T/home/.local/state/lmp/update-check.toml" v i
  printf 'x' >"$T/p.md"
  for v in "$cur" 0.0.1; do
    fr_asset "$T/new" "$v"; fr_release "$v" "$T/new"
    [[ -f "$st" ]] && sed -i 's/^last_check = .*/last_check = 1/' "$st"
    EXTRA_ENV="LMP_UPDATE_CHECK=1 LMP_UPDATE_URL=$FR_URL/latest" start "$T/p.md" || return 1
    for i in $(seq 40); do grep -q "업데이트 확인: 최신 $v " "$T/log" && break; sleep 0.1; done
    grep -q "업데이트 확인: 최신 $v (지금 $cur" "$T/log" || { echo "  확인 로그 없음 ($v)"; grep 업데이트 "$T/log"; return 1; }
    sleep 0.3
    ! grep -q '업데이트 알림' "$T/log" || { echo "  최신($v)이 지금($cur) 이하인데 알림"; return 1; }
    ! grep -q '안내 줄 상태: info' "$T/log" || { echo "  정보 상태 ($v)"; return 1; }
    grep -qx "latest = \"$v\"" "$st" || { echo "  상태 파일: $(cat "$st")"; return 1; }
    ! grep -q '^notified_version' "$st" || { echo "  알렸다고 기록함: $(cat "$st")"; return 1; }
    key ctrl+Return; wait_exit; expect_rc 0 || return 1
    expect_quiet || return 1
  done
  [[ "$(fr_requests /latest)" == 2 ]] || { echo "  요청 수 $(fr_requests /latest)"; return 1; }
}

t_update_state_corrupt() {   # UPD-5·6: 상태 파일이 깨졌거나 읽을 수 없어도 편집 창은 그대로, 확인은 처음처럼
  new_case update_state_corrupt
  fr_start "$T/srv" || return 1
  fr_asset "$T/new" 9.9.9; fr_release 9.9.9 "$T/new"
  local dir="$T/home/.local/state/lmp" st i
  st="$dir/update-check.toml"
  mkdir -p "$dir"
  printf 'last_check = "어제"\n\377\376 [[[ = \nnotified_at = -\n' >"$st"
  printf 'x' >"$T/p.md"
  EXTRA_ENV="LMP_UPDATE_CHECK=1 LMP_UPDATE_URL=$FR_URL/latest" start "$T/p.md" || return 1
  for i in $(seq 40); do grep -q '업데이트 알림' "$T/log" && break; sleep 0.1; done
  grep -q '업데이트 알림: 새 버전 9.9.9가 있어요' "$T/log" || { echo "  깨진 상태 파일에서 알림 없음"; grep 업데이트 "$T/log"; return 1; }
  [[ "$(fr_requests /latest)" == 1 ]] || { echo "  요청 수 $(fr_requests /latest)"; return 1; }
  grep -q '^last_check = [0-9]\+$' "$st" && grep -qx 'notified_version = "9.9.9"' "$st" || { echo "  상태 파일을 다시 쓰지 않음: $(cat -v "$st")"; return 1; }
  [[ "$(stat -c %a "$st")" == 600 ]] || { echo "  상태 파일 권한 $(stat -c %a "$st")"; return 1; }
  xdotool windowfocus --sync "$WID"; typ 'y'; key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'xy' || return 1
  expect_quiet || return 1
  # 상태 파일 자리가 폴더라 읽지도 쓰지도 못함: 확인·알림은 되고 로그만 남는다.
  mv "$st" "$T/state.bak"; mkdir "$st"
  EXTRA_ENV="LMP_UPDATE_CHECK=1 LMP_UPDATE_URL=$FR_URL/latest" start "$T/p.md" || return 1
  for i in $(seq 40); do [[ "$(grep -c '업데이트 알림' "$T/log")" -ge 2 ]] && break; sleep 0.1; done
  [[ "$(grep -c '업데이트 알림' "$T/log")" == 2 ]] || { echo "  읽을 수 없는 상태 파일에서 알림 없음"; grep 업데이트 "$T/log" | tail -3; return 1; }
  grep -q '업데이트 확인 기록을 쓰지 못함' "$T/log" || { echo "  쓰기 실패 로그 없음"; return 1; }
  typ 'z'; key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'xyz' || return 1
  expect_quiet
}

t_update_check_off() {   # UPD-5: [update] check = false, LMP_UPDATE_CHECK=0이면 확인하지 않는다
  new_case update_check_off
  fr_start "$T/srv" || return 1
  fr_asset "$T/new" 9.9.9; fr_release 9.9.9 "$T/new"
  printf 'x' >"$T/p.md"
  write_config <<'EOF2'
[update]
check = false
EOF2
  EXTRA_ENV="LMP_UPDATE_CHECK=1 LMP_UPDATE_URL=$FR_URL/latest" start "$T/p.md" || return 1
  sleep 0.8
  grep -q '업데이트 확인: 설정에서 꺼짐' "$T/log" || { echo "  설정 꺼짐 로그 없음"; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0 || return 1
  write_config </dev/null
  EXTRA_ENV="LMP_UPDATE_URL=$FR_URL/latest" start "$T/p.md" || return 1
  sleep 0.8
  grep -q '업데이트 확인: LMP_UPDATE_CHECK=0이라 끔' "$T/log" || { echo "  환경 변수 꺼짐 로그 없음"; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0 || return 1
  [[ "$(fr_requests /latest)" == 0 ]] || { echo "  꺼져 있는데 요청함"; return 1; }
  [[ ! -e "$T/home/.local/state/lmp/update-check.toml" ]] || { echo "  꺼져 있는데 상태 파일"; return 1; }
  ! grep -q '안내 줄 상태: info' "$T/log" || { echo "  정보 상태"; return 1; }
}

t_settings_window() {   # SET-1/3/4/5/8: 설정 창만 뜨고, 바꾸면 바로 파일에 쓰며 주석·순서를 지킨다
  new_case settings_window
  write_config <<'EOF'
# 내 주석
[appearance]
font_size = 14  # 글자
EOF
  start_settings || return 1
  local g; g=$(win_geom "$SWID")
  [[ "$g" = "212 94 600 580" ]] || { echo "  설정 창 $g (기대 212 94 600 580)"; return 1; }
  shot settings_general
  sclick 530 123                       # 테마: 다크
  cfg_has 'theme = "dark"' || return 1
  grep -q '테마 적용: Dark' "$T/slog" || { echo "  설정 창에 다크가 바로 적용되지 않음"; return 1; }
  sclick 540 276                       # 글자 크기 +
  cfg_has 'font_size = 15  # 글자' || return 1
  sclick 531 327                       # 코드 블록 문법 강조 끄기 (SYN-3)
  cfg_has 'syntax_highlight = false' || return 1
  sclick 540 377                       # 긴 코드 블록 접기 + (MD-14): 30 → 40줄
  cfg_has 'fold_code_lines = 40' || return 1
  sclick 531 521                       # 마지막 크기 기억 끄기 (긴 코드 블록 접기 줄(MD-14)이 생겨 한 줄 아래)
  cfg_has 'remember_size = false' || return 1
  sclick 302 27                        # 편집 페이지
  shot settings_edit
  sclick 531 123                       # 리스트 자동 이어쓰기 끄기
  cfg_has 'list_continuation = false' || return 1
  sclick 531 225                       # @ 파일 경로 자동 완성 끄기 (EDIT-10)
  cfg_has 'path_complete = false' || return 1
  sclick 533 372                       # 버리고 닫기 [변경]
  grep -q '단축키 캡처 시작: DiscardClose' "$T/slog" || { echo "  캡처 상태가 아님"; return 1; }
  shot settings_capture
  key Escape
  grep -q '단축키 거부: Esc 단독은' "$T/slog" || { echo "  Esc 단독을 거부하지 않음"; return 1; }
  key ctrl+Return
  grep -qF "단축키 거부: Ctrl+Enter은(는) 이미 '저장하고 닫기'" "$T/slog" || { echo "  겹치는 조합을 거부하지 않음"; return 1; }
  key ctrl+z
  grep -qF '단축키 거부: Ctrl+Z은(는) 실행 취소' "$T/slog" || { echo "  편집 단축키와 겹침을 거부하지 않음"; return 1; }
  shot settings_capture_rejected
  key ctrl+shift+q
  cfg_has 'discard_and_close = "Ctrl+Shift+Q"' || return 1
  sclick 533 423; key ctrl+h           # 기록 열기 [변경] → Ctrl+H는 찾아 바꾸기라 거부 (D55), 이어서 Ctrl+J
  grep -qF '단축키 거부: Ctrl+H은(는) 찾아 바꾸기와(과) 겹쳐요' "$T/slog" || { echo "  Ctrl+H를 거부하지 않음 (찾아 바꾸기)"; return 1; }
  key ctrl+j
  cfg_has 'open_history = "Ctrl+J"' || return 1
  sclick 533 423; sclick 533 423       # 다시 [변경] → [취소]
  grep -q '단축키 캡처 끝: OpenHistory' "$T/slog" || { echo "  [취소]"; return 1; }
  sclick 360 27                        # 보관 페이지
  sclick 531 123                       # 기록 남기기 끄기
  cfg_has 'enabled = false' || return 1
  sclick 540 174                       # 보관 개수 +
  cfg_has 'limit = 250' || return 1
  [[ "$(head -1 "$(config_file)")" = "# 내 주석" ]] || { echo "  첫 줄 주석이 사라짐"; return 1; }
  sclick 568 27                        # ✕
  local i; for i in $(seq 40); do kill -0 "$SPID" 2>/dev/null || break; sleep 0.05; done
  wait "$SPID"; local src=$?
  [[ "$src" = 0 ]] || { echo "  설정 창 종료 코드 $src"; return 1; }
  [[ ! -s "$T/sstdout" && ! -s "$T/sstderr" ]] || { echo "  설정 창이 터미널에 출력함"; return 1; }
  # 바꾼 설정이 다음 편집 창에 반영된다 (SET-7): Ctrl+Shift+Q = 버리고 닫기, 기록 꺼짐 → 버림은 기록 안 함.
  printf 'orig' >"$T/p.md"
  start "$T/p.md" || return 1
  typ 'zz'; key ctrl+shift+q; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'orig' || return 1
  [[ "$(hist_count)" = 0 ]] || { echo "  기록을 껐는데 버린 내용이 기록됨"; return 1; }
  grep -q 'size: 15' "$T/log" || { echo "  글자 크기 15가 반영되지 않음"; return 1; }
}

# wait_in <파일> <문자열> [횟수]: 파일에 문자열이 나올 때까지 기다린다 (0.05초 × 횟수).
wait_in() { local i; for i in $(seq "${3:-60}"); do grep -aqF -- "$2" "$1" 2>/dev/null && return 0; sleep 0.05; done; echo "  $(basename "$1")에 '$2' 없음"; return 1; }
# px_of <창 id> <x> <y>: 그 창 안 한 점의 색 (rrggbb)
px_of() {
  import -window "$1" "$T/pxw.png" 2>/dev/null
  python3 -c 'import sys; from PIL import Image; print("%02x%02x%02x" % Image.open(sys.argv[1]).convert("RGB").getpixel((int(sys.argv[2]), int(sys.argv[3]))))' "$T/pxw.png" "$2" "$3"
}

t_settings_live() {   # SET-7: 설정 창에서 바꾼 값이 열린 편집 창에 바로 반영된다 (테마·글자 크기·리스트 이어쓰기)
  new_case settings_live
  write_config <<'EOF'
[appearance]
theme = "light"
EOF
  printf '# 제목\n\n```rust\nfn main() {}\n```\n' >"$T/p.md"
  start "$T/p.md" || return 1
  local bg; bg=$(px_of "$WID" 300 200)
  [[ "$bg" = ffffff ]] || { echo "  처음 편집 영역 바탕 $bg (라이트 ffffff 기대)"; return 1; }
  shot live_before
  start_settings || return 1
  sclick 530 123                       # 테마: 다크
  cfg_has 'theme = "dark"' || return 1
  wait_in "$T/log" '테마 적용: Dark' || { echo "  편집 창에 다크가 바로 반영되지 않음"; return 1; }
  sclick 540 276                       # 글자 크기 + (14 → 15)
  cfg_has 'font_size = 15' || return 1
  wait_in "$T/log" 'size: 15' || { echo "  편집 창에 글자 크기 15가 바로 반영되지 않음"; return 1; }
  sclick 302 27                        # 편집 페이지
  sclick 531 123                       # 리스트 자동 이어쓰기 끄기
  cfg_has 'list_continuation = false' || return 1
  wait_in "$T/log" '설정 다시 읽어 반영함' || return 1
  sleep 0.3
  bg=$(px_of "$WID" 300 200)
  [[ "$bg" = 1e1e22 ]] || { echo "  설정 창이 떠 있는 동안 편집 영역 바탕 $bg (다크 1e1e22 기대)"; return 1; }
  shot live_after
  sclick 568 27                        # 설정 창 ✕
  local i; for i in $(seq 40); do kill -0 "$SPID" 2>/dev/null || break; sleep 0.05; done
  xdotool windowfocus --sync "$WID" 2>/dev/null; sleep 0.3
  alive || { echo "  편집 창이 닫힘"; return 1; }
  typ '- a'; key Return; typ 'b'
  key ctrl+Return; wait_exit
  expect_rc 0 || return 1
  expect_bytes "$T/p.md" '# 제목\n\n```rust\nfn main() {}\n```\n- a\nb' || { echo "  (리스트 자동 이어쓰기를 껐으니 b 앞에 '- '가 없어야 함)"; return 1; }
  expect_quiet
}

t_settings_live_file() {   # SET-7: 설정 파일을 직접 고쳐도 열린 편집 창에 반영된다 (단축키·들여쓰기). 문법 오류면 그대로 두고 경고
  new_case settings_live_file
  write_config <<'EOF'
[editing]
indent = "spaces-2"
EOF
  : >"$T/p.md"
  start "$T/p.md" || return 1
  # 편집기처럼 임시 파일에 쓰고 이름을 바꿔 넣는다 (설정 창과 같은 방식).
  printf '[editing]\nindent = "tab"\n[shortcuts]\nsave_and_close = "Ctrl+S"\n' >"$T/home/.config/lmp/.config.toml.new"
  mv "$T/home/.config/lmp/.config.toml.new" "$(config_file)"
  wait_in "$T/log" '설정 다시 읽어 반영함' || return 1
  typ 'a'; key Tab; typ 'b'
  key ctrl+Return; sleep 0.3
  alive || { echo "  Ctrl+Enter로 닫힘 (Ctrl+S로 바꿨는데)"; return 1; }
  # 그 자리에 덮어쓰기 + 문법 오류: 지금 설정을 그대로 두고 안내 줄 경고.
  printf '[editing\n' >"$(config_file)"
  wait_in "$T/log" '바뀐 설정을 반영하지 않았어요' || return 1
  wait_in "$T/log" '안내 줄 상태: warning' || return 1
  key ctrl+s
  wait_exit
  expect_rc 0 || return 1
  # Ctrl+Enter가 줄바꿈을 넣었을 수 있다 (GtkTextView 기본 동작). 앞 3바이트만 비교한다.
  cmp -s <(head -c 3 "$T/p.md") <(printf -- 'a\tb') || { echo "  내용: $(od -An -c "$T/p.md" | tr -s ' ') (탭 들여쓰기 기대)"; return 1; }
  expect_quiet
}

t_settings_close_theme() {   # 설정 창 ✕ 버튼은 시스템 GTK 테마가 다크여도 lmp 테마(라이트)를 따른다
  new_case settings_close_theme
  write_config <<'EOF'
[appearance]
theme = "light"
EOF
  EXTRA_ENV="GTK_THEME=Adwaita:dark" start_settings || return 1
  local c; c=$(px_of "$SWID" 558 27)
  shot settings_close_light
  [[ "$c" = e2e2e7 ]] || { echo "  ✕ 버튼 바탕 $c (라이트 nav_bg e2e2e7 기대)"; return 1; }
  sclick 530 123                       # 테마: 다크
  sleep 0.3
  c=$(px_of "$SWID" 558 27)
  [[ "$c" = 36363c ]] || { echo "  다크로 바꾼 뒤 ✕ 버튼 바탕 $c (다크 nav_bg 36363c 기대)"; return 1; }
  kill "$SPID" 2>/dev/null; wait "$SPID" 2>/dev/null; true
}

CLEAR_Y=503   # 굴린 뒤 [모두 지우기] (창 기준)
t_settings_clear_all() {   # SET-4: [모두 지우기]는 확인 대화상자를 거친다
  new_case clear_all
  mkdir -p "$T/data/lmp/history" "$T/home/.cache/lmp/images"
  printf '{}\nx' >"$T/data/lmp/history/a.entry"; printf '{}\ny' >"$T/data/lmp/history/b.entry"
  head -c 3000 /dev/zero >"$T/home/.cache/lmp/images/1.png"
  # 프로젝트 폴더의 .lmp는 지우지 않는다 (IMG-9).
  mkdir -p "$T/work/.lmp/images"; printf 'x' >"$T/work/.lmp/images/20261101-000000-0001.png"
  pushd "$T/work" >/dev/null; EXTRA_ENV="LMP_SETTINGS_PAGE=storage" start_settings; local r=$?; popd >/dev/null; [[ $r = 0 ]] || return 1
  # 보관 페이지는 창보다 길다 (IMG-9 저장 위치 줄): 맨 아래로 굴린 뒤 누른다.
  xdotool mousemove --window "$SWID" 300 300 click 5 click 5 click 5 click 5; sleep 0.3
  shot settings_clear_scrolled
  sclick 515 "$CLEAR_Y"                # [모두 지우기]
  grep -q '모두 지우기: 확인 대화상자' "$T/slog" || { echo "  대화상자 없음"; return 1; }
  sleep 0.5
  shot settings_clear_dialog
  local dw; dw=$(xdotool search --onlyvisible --pid "$SPID" 2>/dev/null | grep -v "^$SWID$" | tail -1)
  [[ -n "$dw" ]] && xdotool windowfocus --sync "$dw" 2>/dev/null
  key Return                           # 기본 버튼 = [취소]
  grep -q '모두 지우기: 취소' "$T/slog" || { echo "  취소되지 않음"; return 1; }
  [[ "$(ls "$T/data/lmp/history" | wc -l)" = 2 ]] || { echo "  취소했는데 지워짐"; return 1; }
  xdotool windowfocus --sync "$SWID"; sleep 0.2
  sclick 515 "$CLEAR_Y"
  sleep 0.5
  dw=$(xdotool search --onlyvisible --pid "$SPID" 2>/dev/null | grep -v "^$SWID$" | tail -1)
  [[ -n "$dw" ]] && xdotool windowfocus --sync "$dw" 2>/dev/null
  key Tab Return                       # [모두 지우기]
  grep -q '모두 지우기: Ok' "$T/slog" || { echo "  지우지 않음"; tail -3 "$T/slog"; return 1; }
  [[ "$(ls -A "$T/data/lmp/history" | wc -l)" = 0 ]] || { echo "  기록이 남음"; return 1; }
  [[ ! -e "$T/home/.cache/lmp/images" ]] || { echo "  이미지 폴더가 남음"; return 1; }
  [[ -e "$T/work/.lmp/images/20261101-000000-0001.png" ]] || { echo "  프로젝트 폴더의 이미지를 지움"; return 1; }
  kill "$SPID"; wait "$SPID" 2>/dev/null; true
}

t_settings_button_detached() {   # SET-2, D12: 설정 버튼 → 따로 떨어진 프로세스. 편집기 종료에 영향 없음.
  new_case settings_button
  printf 'a' >"$T/p.md"
  start "$T/p.md" || return 1
  xdotool mousemove --window "$WID" "$SET_BTN_X" "$BAR_Y" click 1
  local sp="" i
  for i in $(seq 60); do sp=$(pgrep -f "^$BIN --settings" | head -1); [[ -n "$sp" ]] && break; sleep 0.05; done
  [[ -n "$sp" ]] || { echo "  설정 프로세스가 없음"; return 1; }
  for i in $(seq 60); do xdotool search --onlyvisible --pid "$sp" >/dev/null 2>&1 && break; sleep 0.05; done
  xdotool search --onlyvisible --pid "$sp" >/dev/null 2>&1 || { echo "  설정 창이 뜨지 않음"; return 1; }
  local ppid sid esid; ppid=$(ps -o ppid= -p "$sp" | tr -d ' '); sid=$(ps -o sid= -p "$sp" | tr -d ' '); esid=$(ps -o sid= -p "$PID" | tr -d ' ')
  [[ "$ppid" != "$PID" ]] || { echo "  설정 창이 편집기의 자식임"; return 1; }
  [[ "$sid" = "$sp" && "$sid" != "$esid" ]] || { echo "  세션이 따로가 아님 (sid $sid, 편집기 $esid)"; return 1; }
  # 0은 /dev/null. 1·2는 /dev/null로 받은 뒤 LMP_LOG가 있으면 로그 파일로 돌린다 (stdio::detach_from_terminal).
  # 어느 쪽이든 편집기의 표준 출력·오류(테스트의 stdout/stderr 파일)를 물고 있으면 안 된다.
  local fd tgt; for fd in 0 1 2; do
    tgt=$(readlink "/proc/$sp/fd/$fd")
    [[ "$tgt" = /dev/null || ( "$fd" != 0 && "$tgt" = "$T/log" ) ]] || { echo "  설정 창 fd $fd = $tgt"; return 1; }
  done
  local f; for f in /proc/"$sp"/fd/*; do
    case "$(readlink "$f")" in "$T/stdout"|"$T/stderr") echo "  설정 창이 편집기 출력을 물고 있음 ($f)"; return 1;; esac
  done
  xdotool windowfocus --sync "$WID"; sleep 0.2
  typ 'b'
  local t0; t0=$(date +%s%N)
  key ctrl+Return
  wait_exit 3
  local ms=$(( ($(date +%s%N) - t0) / 1000000 ))
  expect_rc 0 && expect_bytes "$T/p.md" 'ab' && expect_quiet || return 1
  [[ "$ms" -lt 1500 ]] || { echo "  편집기 종료가 늦음 (${ms}ms)"; return 1; }
  kill -0 "$sp" 2>/dev/null || { echo "  편집기를 닫자 설정 창도 닫힘"; return 1; }
  kill "$sp" 2>/dev/null; true
}

t_settings_button_pipe() {   # SET-2: 파이프 모드에서 설정 창이 떠 있어도 편집기가 끝나면 파이프가 닫힌다
  new_case settings_pipe
  mkfifo "$T/fifo"
  cat "$T/fifo" >"$T/piped" & local catpid=$!
  LMP_LOG="$T/log" HOME="$T/home" XDG_DATA_HOME="$T/data" XDG_RUNTIME_DIR="$T" "$BIN" >"$T/fifo" 2>"$T/stderr" &
  PID=$!
  WID=""
  local i; for i in $(seq 100); do WID="$(xdotool search --onlyvisible --pid "$PID" 2>/dev/null | head -1)"; [[ -n "$WID" ]] && break; sleep 0.05; done
  [[ -n "$WID" ]] || { echo "  창이 뜨지 않음"; return 1; }
  for i in $(seq 100); do grep -q '첫 프레임' "$T/log" 2>/dev/null && break; sleep 0.05; done
  xdotool windowfocus --sync "$WID"; sleep 0.3
  xdotool mousemove --window "$WID" "$SET_BTN_X" "$BAR_Y" click 1
  local sp=""; for i in $(seq 60); do sp=$(pgrep -f "^$BIN --settings" | head -1); [[ -n "$sp" ]] && break; sleep 0.05; done
  [[ -n "$sp" ]] || { echo "  설정 프로세스가 없음"; return 1; }
  sleep 0.5
  xdotool windowfocus --sync "$WID"; sleep 0.2
  typ 'piped'; key ctrl+Return
  wait_exit; expect_rc 0 || return 1
  for i in $(seq 40); do kill -0 "$catpid" 2>/dev/null || break; sleep 0.05; done
  if kill -0 "$catpid" 2>/dev/null; then echo "  편집기가 끝났는데 파이프가 안 닫힘 (설정 창이 물고 있음)"; kill "$catpid"; kill "$sp"; return 1; fi
  [[ "$(cat "$T/piped")" = piped ]] || { echo "  파이프 출력: $(cat "$T/piped")"; return 1; }
  kill -0 "$sp" 2>/dev/null || { echo "  설정 창이 같이 닫힘"; return 1; }
  kill "$sp" 2>/dev/null; true
}

# --- 3단계: 표 격자·라이브 프리뷰 결함·설정 창 하나만 ------------------------------

# 창 기준 좌표: 보이는 영역 위 기준 y(LMP_LOG_LINE_Y 로그 값) → 창 y는 +51, 버퍼 x → 창 x는 +5
# (Xvfb, 창 관리자 없음 = solid-csd 테두리 5px, 600×320, 상단 바 34px. 레이아웃을 바꾸면 다시 잴 것.)
WIN_Y0=39
WIN_X0=5
# 마지막 "줄 위치" 로그에서 줄 $1의 y (보이는 영역 위 기준).
line_y() { grep -a '줄 위치 ' "$T/log" | tail -1 | grep -o " $1=[-0-9?]*" | cut -d= -f2; }
# 마지막 "표 격자" 로그의 열 너비 목록 (공백으로).
grid_cols() { grep -a '표 격자' "$T/log" | tail -1 | sed 's/.*열 너비 \[\([^]]*\)\].*/\1/' | tr -d ',' ; }

TABLE_DOC='| 환경 | 결과 |\n|:---|---:|\n| Chrome 131 | 재현됨 |\n| Firefox 133 | **정상** |\n\n끝'

t_table_grid_toggle() {   # TBL-1·2·5, MD-R2: 표는 커서가 들어가도 격자(줄 숨김·접기·자리), 표 밖까지 걸친 선택일 때만 표 전체 원문(칸 맞춤)
  new_case table_toggle
  printf -- "$TABLE_DOC" >"$T/p.md"
  export LMP_LOG_TAGS=1
  start "$T/p.md" || return 1
  local t; t=$(tags_at 0:0)
  [[ "$t" == *lmp-Hidden* && "$t" == *lmp-Collapse* && "$t" == *lmp-blockh-* ]] || { echo "  커서 밖 표가 격자 상태가 아님: $t"; return 1; }
  t=$(tags_at 3:0)
  [[ "$t" == *lmp-Hidden* && "$t" == *lmp-Collapse* && "$t" != *lmp-blockh-* ]] || { echo "  표 아래 줄이 접히지 않음: $t"; return 1; }
  grep -aq '표 격자: 줄 0' "$T/log" || { echo "  격자를 재지 않음"; return 1; }
  key Up Up          # 빈 줄 → 표 마지막 행 첫 칸 (같은 x)
  wait_log '표: ↑ 격자로 들어감 → 3:2' || return 1
  wait_log '격자 편집: 줄 3 칸 (2, 0) "Firefox 133"' || return 1
  t=$(tags_at 0:0)
  [[ "$t" == *lmp-Hidden* && "$t" == *lmp-blockh-* ]] || { echo "  표 안인데 격자가 아님: $t"; return 1; }
  t=$(tags_at 3:0)
  [[ "$t" == *lmp-Hidden* && "$t" != *lmp-Table* ]] || { echo "  커서 행이 원문으로 보임: $t"; return 1; }
  shot table_grid_edit
  # 표 밖(빈 줄)에서 Shift+↑로 표까지 고르면 표 전체 원문 (TBL-2): 선택은 칸 하나로 줄일 수 없다.
  key ctrl+End Up shift+Up
  wait_log '격자 편집: 끝' || return 1
  sleep 0.2
  t=$(tags_at 0:0)
  [[ "$t" == *lmp-Table* && "$t" == *lmp-Syntax* && "$t" != *lmp-Hidden* && "$t" != *lmp-blockh-* ]] || { echo "  표 밖까지 고른 선택인데 첫 행이 원문이 아님: $t"; return 1; }
  t=$(tags_at 1:0)
  [[ "$t" == *lmp-Table* && "$t" == *lmp-Syntax* ]] || { echo "  구분 줄이 원문이 아님: $t"; return 1; }
  # TBL-3: 원문 상태에서 칸 너비를 맞추는 여백 태그 (텍스트는 그대로).
  grep -a '태그 ' "$T/log" | tail -1 | grep -q 'lmp-pad-' || { echo "  칸 맞춤 여백 없음"; return 1; }
  shot table_raw
  key ctrl+End
  t=$(tags_at 0:0)
  [[ "$t" == *lmp-blockh-* ]] || { echo "  선택을 풀었는데 격자로 돌아가지 않음: $t"; return 1; }
  shot table_grid
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" "$TABLE_DOC" && expect_quiet
}

t_table_click_cell() {   # MD-R6: 격자 셀을 누르면 그 글자의 원문 위치로 커서, 표는 원문, 누른 행은 화면에서 그대로
  new_case table_click
  printf -- "$TABLE_DOC" >"$T/p.md"
  export LMP_LOG_LINE_Y=2,3
  start "$T/p.md" || return 1
  local y3 y2 cols w0
  y3=$(line_y 3); y2=$(line_y 2); cols=($(grid_cols)); w0=${cols[0]%.*}
  [[ -n "$y3" && -n "$w0" ]] || { echo "  격자 위치 로그 없음"; return 1; }
  # 셋째 행 첫 칸 글자 왼쪽 ('F' 앞): x = 여백 20 + 테두리 1 + 셀 여백 12 + 2
  click_at $(( WIN_X0 + 35 )) $(( WIN_Y0 + y3 + 13 ))
  grep -aq '블록 클릭 → 3:2$' "$T/log" || { echo "  클릭 위치: $(grep -a '블록 클릭' "$T/log" | tail -1)"; return 1; }
  sleep 0.2
  local after; after=$(line_y 3)
  (( after - y3 <= 2 && y3 - after <= 2 )) || { echo "  누른 행이 화면에서 움직임: $y3 → $after"; return 1; }
  typ 'Z'
  key ctrl+End
  sleep 0.2
  # 둘째 행 둘째 칸 (오른쪽 정렬 '재현됨'의 오른쪽 끝 → '됨' 뒤).
  local x1=$(( WIN_X0 + 20 + 1 + 12 + w0 + 12 + 1 + 12 ))
  cols=($(grid_cols)); local w1=${cols[1]%.*}
  y2=$(line_y 2)
  click_at $(( x1 + w1 - 1 )) $(( WIN_Y0 + y2 + 13 ))
  typ 'Y'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '| 환경 | 결과 |\n|:---|---:|\n| Chrome 131 | 재현됨Y |\n| ZFirefox 133 | **정상** |\n\n끝'
}

t_table_click_big() {   # MD-R6 + G3, D45 ①: 허용하는 가장 큰 격자 표(머리글 포함 200행)의 아래쪽 행을 표 끝이 화면 위쪽에 있을 때 눌러도 누른 행은 화면에서 그대로
  new_case table_click_big
  local R=199 i
  { printf '머리\n\n| 번호 | 값 |\n|---|---|\n'; for i in $(seq "$R"); do printf '| r%d | v%d |\n' "$i" "$i"; done; printf '\n끝1\n끝2\n'; } >"$T/p.md"
  local last=$(( 3 + R )) lines="" k
  for k in $(seq 1 12); do lines+="$(( last - k + 1 )),"; done
  export LMP_LOG_LINE_Y="${lines%,}"
  # 고치기 전에는 미룬 원문 줄을 유휴 칠하기가 언제 칠하느냐에 따라 가끔(약 6번에 1번) 그대로였다: 세 번 띄워 본다.
  local try step ly pick y yy ln after
  for try in 1 2 3; do
    start "$T/p.md" || return 1
    key ctrl+End
    sleep 0.4
    # 휠로 조금씩 올려(커서는 그대로) 표 끝이 화면 위쪽에 오게 한다.
    for step in $(seq 1 30); do
      xdotool mousemove --window "$WID" 300 150 click 4; sleep 0.15
      ly=$(line_y "$last")
      [[ -n "$ly" && "$ly" != "?" ]] && (( ly > 20 )) && break
    done
    sleep 0.3
    pick=""; y=""
    for k in $(seq 1 12); do
      ln=$(( last - k + 1 )); yy=$(line_y "$ln")
      if [[ -n "$yy" && "$yy" != "?" ]] && (( yy > 10 && yy < 200 )); then pick=$ln; y=$yy; break; fi
    done
    [[ -n "$pick" ]] || { echo "  $try: 보이는 행 없음: $(grep -a '줄 위치 ' "$T/log" | tail -1)"; return 1; }
    click_at $(( WIN_X0 + 35 )) $(( WIN_Y0 + y + 13 ))
    grep -a '블록 클릭' "$T/log" | tail -1 | grep -q "→ $pick:2\$" || { echo "  $try: 클릭 위치: $(grep -a '블록 클릭' "$T/log" | tail -1) (기대 $pick:2)"; return 1; }
    sleep 0.8
    after=$(line_y "$pick")
    (( after - y <= 2 && y - after <= 2 )) || { echo "  $try: 누른 행 $pick이 화면에서 움직임: $y → $after"; return 1; }
    kill_case
  done
  unset LMP_LOG_LINE_Y
  return 0
}

t_table_grid_gap() {   # TBL-1·2: 격자 바로 아래(아래 바깥 여백 4px 뒤)에서 다음 줄이 시작한다 — 접은 줄이 빈칸으로 남거나 격자를 덮지 않음 (200행·2행 표; 배율 2, 한글 없는 본문 글꼴)
  new_case table_grid_gap
  local R i after y2 ya h gap dark v sc font
  # 변형: "배율 글꼴". 접은 줄 높이는 배율·대체 글꼴에 따라 줄마다 다르다 (배율 2는 0px, DejaVu Sans 본문의 한글 줄은 대체 글꼴 높이).
  # 높이를 올림으로 잡던 빌드는 배율 2·DejaVu Sans에서 200행 표 뒤 글이 격자를 약 200px 덮었다.
  for v in "1 " "2 " "1 DejaVu Sans"; do
    sc=${v%% *}; font=${v#* }
    rm -rf "$T/home/.config"
    [[ -n "$font" ]] && printf '[appearance]\nfont = "%s"\n' "$font" | write_config
    for R in 199 2; do
      { printf '머리\n\n| 번호 | 값 |\n|---|---|\n'; for i in $(seq "$R"); do printf '| r%d 가 | 값 %d 😀 |\n' "$i" "$i"; done; printf '\n끝\n'; } >"$T/p$R.md"
      after=$(( 4 + R ))   # 표 바로 다음 빈 줄
      export LMP_LOG_LINE_Y="2,$after"
      local n0; n0=$(cat "$T/log" 2>/dev/null | wc -l)
      EXTRA_ENV="GDK_SCALE=$sc" start "$T/p$R.md" || return 1
      # 2행 표는 다음 줄이 첫 화면 안: 처음 그린 프레임부터 자리가 맞아야 한다 (배율·글꼴을 창이 뜬 뒤 알고 다시 재면
      # 그 전 프레임이 틀린 자리로 그려진다). 200행 표의 다음 줄은 첫 화면 밖이라 GTK가 아직 재지 않은 추정 자리다.
      if (( R == 2 )); then
        local first fh f2 fa
        first=$(tail -n +$(( n0 + 1 )) "$T/log" | grep -a '줄 위치 ' | head -1)
        fh=$(tail -n +$(( n0 + 1 )) "$T/log" | grep -a '표 격자: 줄 2 ' | tail -1 | sed 's/.* 높이 \([0-9]*\) .*/\1/')
        f2=$(grep -o " 2=[-0-9]*" <<<"$first" | cut -d= -f2); fa=$(grep -o " $after=[-0-9]*" <<<"$first" | cut -d= -f2)
        [[ "$fh" =~ ^[0-9]+$ && "$f2" =~ ^-?[0-9]+$ && "$fa" =~ ^-?[0-9]+$ ]] || { echo "  배율 $sc '$font': 첫 프레임 위치 로그 없음 ($first, 높이 $fh)"; return 1; }
        gap=$(( fa - (f2 - 6) - fh ))
        (( gap >= -1 && gap <= 2 )) || { echo "  배율 $sc '$font': 처음 그린 프레임에서 격자 아래와 다음 줄 사이 ${gap}px ($first, 높이 $fh)"; return 1; }
      fi
      key ctrl+End
      sleep 0.6
      h=$(grep -a '표 격자: 줄 2 ' "$T/log" | tail -1 | sed 's/.* 높이 \([0-9]*\) .*/\1/')
      y2=$(line_y 2); ya=$(line_y "$after")
      [[ "$h" =~ ^[0-9]+$ && "$y2" =~ ^-?[0-9]+$ && "$ya" =~ ^-?[0-9]+$ ]] || { echo "  배율 $sc '$font' $R행: 위치 로그 없음 (높이 $h, $(grep -a '줄 위치 ' "$T/log" | tail -1))"; return 1; }
      # 창이 뜰 때 아무것도 바뀌지 않았으면 격자를 다시 만들지 않는다 (NFR-2: 표가 많은 문서의 첫 프레임).
      ! tail -n +$(( n0 + 1 )) "$T/log" | grep -aq '다시 잼' || { echo "  배율 $sc '$font' $R행: 시작할 때 접은 줄 높이를 다시 잼: $(tail -n +$(( n0 + 1 )) "$T/log" | grep -a '다시 잼' | head -1)"; return 1; }
      # 격자 위 = 첫 행 y − 위 바깥 여백 6px. 격자 아래 = 격자 위 + 높이(바깥 여백 포함).
      gap=$(( ya - (y2 - 6) - h ))
      (( gap >= -1 && gap <= 2 )) || { echo "  배율 $sc '$font' $R행: 격자 아래와 다음 줄 사이 ${gap}px (격자 첫 행 $y2, 높이 $h, 다음 줄 $ya)"; return 1; }
      # 격자 아래쪽(접은 줄이 있는 자리)도 그려졌는가: 다음 줄 바로 위 40px 띠에 셀 글자(어두운 점)가 있다. 스크린샷은 장치 px.
      import -window "$WID" "$T/g$R.png" 2>/dev/null
      [[ -n "${SHOT_DIR:-}" ]] && cp "$T/g$R.png" "$SHOT_DIR/table_grid_gap_${sc}_${font// /}_$R.png"
      dark=$(python3 - "$T/g$R.png" $(( (WIN_X0 + 20) * sc )) $(( (WIN_Y0 + ya - 40) * sc )) $(( (WIN_Y0 + ya - 6) * sc )) $(( 300 * sc )) <<'PY'
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert("L")
x0, y0, y1, w = int(sys.argv[2]), max(0, int(sys.argv[3])), int(sys.argv[4]), int(sys.argv[5])
print(sum(1 for y in range(y0, y1) for x in range(x0, min(im.width, x0 + w)) if im.getpixel((x, y)) < 110))
PY
)
      (( dark > 20 )) || { echo "  배율 $sc '$font' $R행: 다음 줄 바로 위에 격자가 안 보임 (어두운 점 $dark)"; return 1; }
      key ctrl+Return; wait_exit
      expect_rc 0 || return 1
    done
  done
  unset LMP_LOG_LINE_Y
  expect_quiet
}

t_table_grid_scale_live() {   # TBL-1·2: 창이 뜬 뒤 화면 배율이 바뀌어도(XSETTINGS Gdk/WindowScalingFactor 1 → 2 → 1) 그 뒤 그린 모든 프레임에서 격자 아래 빈칸·겹침 없음, 화면 위에 격자가 있어도 화면이 밀리지 않음
  command -v xsettingsd >/dev/null || { echo "  (xsettingsd가 없어 건너뜀)"; return 77; }
  new_case table_grid_scale_live
  printf 'Gdk/WindowScalingFactor 1\n' >"$T/xs.conf"
  xsettingsd -c "$T/xs.conf" >"$T/xs.log" 2>&1 &
  local xs=$!
  sleep 0.5
  { printf '머리\n\n| 번호 | 값 |\n|---|---|\n'; printf '| r%d 가 | 값 %d 😀 |\n' 1 1 2 2; printf '\n끝\n'; } >"$T/p.md"
  export LMP_LOG_LINE_Y="2,6"
  start "$T/p.md" || { kill "$xs"; return 1; }
  sleep 0.8
  local sc n0 bad w0 w1
  w0=$(xdotool getwindowgeometry "$WID" | sed -n 's/.*Geometry: \([0-9]*\)x.*/\1/p')
  for sc in 2 1; do
    n0=$(wc -l <"$T/log")
    printf 'Gdk/WindowScalingFactor %d\n' "$sc" >"$T/xs.conf"; kill -HUP "$xs"
    sleep 1.5
    # 창(장치 px)이 커지고(화면 너비에서 멈춤) 다시 작아졌는가.
    w1=$(xdotool getwindowgeometry "$WID" | sed -n 's/.*Geometry: \([0-9]*\)x.*/\1/p')
    [[ "$w1" =~ ^[0-9]+$ && "$w0" =~ ^[0-9]+$ ]] && (( sc == 1 ? w1 < w0 : w1 > w0 )) || { echo "  배율 $sc로 바뀌지 않음 (창 너비 $w0 → $w1)"; kill "$xs"; return 1; }
    w0=$w1
    # 바뀐 뒤 프레임마다: 그때까지(바뀌기 전 포함) 마지막 격자 높이로 다음 줄 위 − 격자 아래.
    bad=$(awk -v n0="$n0" '
      /표 격자: 줄 2 / { for (i = 1; i < NF; i++) if ($i == "높이") h = $(i + 1) + 0 }
      /\] 줄 위치 / && NR > n0 { n++; if (h == 0) { print "격자 높이 로그 없음"; exit }; a = b = ""
        for (i = 1; i <= NF; i++) { if ($i ~ /^2=/) a = substr($i, 3) + 0; if ($i ~ /^6=/) b = substr($i, 3) + 0 }
        g = b - (a - 6) - h; if (g < -1 || g > 2) { print "프레임 " n ": 빈칸 " g "px (" $0 ")"; exit } }
      END { if (n == 0) print "프레임 없음" }' "$T/log")
    [[ -z "$bad" ]] || { echo "  배율 $sc: $bad"; kill "$xs"; return 1; }
  done
  key ctrl+Return; wait_exit
  expect_rc 0 || { kill "$xs"; return 1; }
  # 화면 위에 200행 격자가 있을 때: 배율이 바뀌어 격자 행 자리를 다시 잡아도 화면이 밀리지 않는다 (화면 맨 위 글 줄이 프레임마다
  # 그 자리 ±2px). 화면 위 줄을 GTK가 나중에 다시 잴 때마다 위 여백(12px)만큼 미는 보정 탓에, 맞추지 않던 빌드는 바꿀 때마다 36px 밀렸다.
  printf 'Gdk/WindowScalingFactor 1\n' >"$T/xs.conf"; kill -HUP "$xs"; sleep 0.5
  local i k target=$(( 199 + 5 + 40 )) yt y0 f
  { printf '머리\n\n| 번호 | 값 |\n|---|---|\n'; for i in $(seq 199); do printf '| r%d 가 | 값 %d |\n' "$i" "$i"; done; printf '\n'; for i in $(seq 150); do printf '뒤 문단 %d\n' "$i"; done; } >"$T/q.md"
  export LMP_LOG_LINE_Y="$target"
  start "$T/q.md" || { kill "$xs"; return 1; }
  for k in $(seq 1 200); do
    xdotool mousemove --window "$WID" 300 150 click 5; sleep 0.06
    yt=$(line_y "$target")
    [[ "$yt" =~ ^-?[0-9]+$ ]] && (( yt < 60 )) && break
  done
  sleep 0.6
  for sc in 2 1; do
    y0=$(line_y "$target")
    n0=$(wc -l <"$T/log")
    printf 'Gdk/WindowScalingFactor %d\n' "$sc" >"$T/xs.conf"; kill -HUP "$xs"
    sleep 1.5
    grep -aq '다시 잼' <(tail -n +$(( n0 + 1 )) "$T/log") || { echo "  화면 위 격자: 배율 $sc에서 다시 재지 않음"; kill "$xs"; return 1; }
    for f in $(tail -n +$(( n0 + 1 )) "$T/log" | grep -a '줄 위치 ' | grep -o " $target=[-0-9]*" | cut -d= -f2 | uniq); do
      (( f - y0 <= 2 && y0 - f <= 2 )) || { echo "  화면 위 격자: 배율 $sc에서 화면 맨 위 줄 $target이 $y0 → $f"; kill "$xs"; return 1; }
    done
  done
  kill "$xs"
  unset LMP_LOG_LINE_Y
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet
}

t_table_grid_resize() {   # TBL-1·2, EDIT-5: 편집 영역 너비가 바뀌어 격자 행이 다시 감겨도, 바뀐 뒤 그린 모든 프레임에서 격자 아래 빈칸 없고 화면 맨 위 글 줄이 그 자리
  new_case table_grid_resize
  local long='셀 내용 조금 긴 칸 이 칸은 좁은 창에서 줄바꿈된다 셀 내용 조금 긴 칸 이 칸은 좁은 창에서 줄바꿈된다 셀 내용'
  local R=120 i k w n0 bad
  local after=$(( 4 + R )) target=$(( R + 5 + 40 ))
  { printf '머리\n\n| 번호 | 값 |\n|---|---|\n'; for i in $(seq $R); do printf '| r%d | %s %d |\n' "$i" "$long" "$i"; done; printf '\n'; for i in $(seq 150); do printf '뒤 문단 %d\n' "$i"; done; } >"$T/p.md"
  # 1) 표 끝이 화면 안: 다음 줄 위 − 격자 아래가 프레임마다 −1~2px.
  export LMP_LOG_LINE_Y="2,$after"
  start "$T/p.md" || return 1
  key ctrl+Home
  for k in $(seq 1 200); do
    xdotool mousemove --window "$WID" 300 150 click 5; sleep 0.05
    local ya; ya=$(line_y "$after")
    [[ "$ya" =~ ^-?[0-9]+$ ]] && (( ya < 200 )) && break
  done
  sleep 0.6
  for w in 420 900 500; do
    n0=$(wc -l <"$T/log")
    xdotool windowsize "$WID" $w 320; sleep 1.2
    bad=$(awk -v n0="$n0" -v A="$after" '
      /표 격자: 줄 2 / { for (i = 1; i < NF; i++) if ($i == "높이") h = $(i + 1) + 0 }
      /\] 줄 위치 / && NR > n0 { n++; a = b = ""
        for (i = 1; i <= NF; i++) { if ($i ~ /^2=/) a = substr($i, 3) + 0; if ($i ~ ("^" A "=")) b = substr($i, length(A) + 2) + 0 }
        g = b - (a - 6) - h; if (g < -1 || g > 2) { print "프레임 " n ": 빈칸 " g "px (" $0 ")"; exit } }
      END { if (n == 0) print "프레임 없음" }' "$T/log")
    [[ -z "$bad" ]] || { echo "  너비 $w: $bad"; return 1; }
  done
  kill_case
  # 2) 표가 화면 위: 화면 맨 위 글 줄이 너비를 바꿀 때마다 그 자리 ±2px (전에는 바꿀 때마다 12px씩 밀렸다).
  export LMP_LOG_LINE_Y="$target"
  start "$T/p.md" || return 1
  for k in $(seq 1 300); do
    xdotool mousemove --window "$WID" 300 150 click 5; sleep 0.05
    local yt; yt=$(line_y "$target")
    [[ "$yt" =~ ^-?[0-9]+$ ]] && (( yt < 60 )) && break
  done
  sleep 0.6
  local y0 y1
  for w in 420 900 600; do
    y0=$(line_y "$target")
    xdotool windowsize "$WID" $w 320; sleep 1.2
    y1=$(line_y "$target")
    [[ "$y0" =~ ^-?[0-9]+$ && "$y1" =~ ^-?[0-9]+$ ]] && (( y1 - y0 <= 2 && y0 - y1 <= 2 )) || { echo "  너비 $w: 화면 맨 위 줄 $target이 $y0 → $y1"; return 1; }
  done
  unset LMP_LOG_LINE_Y
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet
}

t_table_grid_scale_keys() {   # TBL-1·2 + EDIT: 화면 배율이 바뀐 바로 그 프레임에 Ctrl+End·Ctrl+Home을 눌러도 배율을 안 바꿀 때(GTK 그대로)와 같은 자리
  # 배율이 바뀐 프레임에 접은 줄 높이를 다시 재며 표 줄 태그를 바꾸면, GTK가 미뤄 둔 커서 스크롤을 아직 안 잰 줄(추정 높이)로 계산해
  # 끝 줄이 화면 아래 수천 px에 남았다(Ctrl+End). Ctrl+Home은 화면 맨 위 줄 고정이 키 이동을 덮어 첫 줄이 화면 위 수천 px에 있었다.
  # 기준은 같은 문서에서 배율을 바꾸지 않고 누른 자리다 (GTK는 Ctrl+Home 뒤 위 여백과 줄 위 간격을 가려 첫 줄 y=−1). 키를 배율 변경과
  # 같은 프레임(지연 0)에도, 그 뒤 프레임(30ms)에도 보낸다: 한쪽만 맞추던 빌드는 CI에서 키가 늦게 들어가 13px 달랐다.
  command -v xsettingsd >/dev/null || { echo "  (xsettingsd가 없어 건너뜀)"; return 77; }
  new_case table_grid_scale_keys
  printf 'Gdk/WindowScalingFactor 1\n' >"$T/xs.conf"
  xsettingsd -c "$T/xs.conf" >"$T/xs.log" 2>&1 &
  local xs=$!
  sleep 0.5
  local i j n sc d y e0 h0
  { printf '머리\n\n'; for j in $(seq 5); do printf '| 번호 | 값 |\n|---|---|\n'; for i in $(seq 60); do printf '| r%d 가 | 값 %d |\n' "$i" "$i"; done; printf '\n'; for i in $(seq 30); do printf '글 %d-%d\n' "$j" "$i"; done; printf '\n'; done; printf '마지막 줄\n'; } >"$T/p.md"
  n=$(wc -l <"$T/p.md")
  export LMP_LOG_LINE_Y="0,$(( n - 1 ))"
  start "$T/p.md" || { kill "$xs"; return 1; }
  sleep 0.8
  key ctrl+Home; sleep 1.2
  key ctrl+End; sleep 1.2; e0=$(line_y $(( n - 1 )))
  key ctrl+Home; sleep 1.2; h0=$(line_y 0)
  [[ "$e0" =~ ^-?[0-9]+$ && "$h0" =~ ^-?[0-9]+$ ]] && (( e0 >= 0 && e0 <= 300 && h0 >= -2 && h0 <= 14 )) || { echo "  기준 자리 이상: 끝 줄 $e0, 첫 줄 $h0"; kill "$xs"; return 1; }
  for d in 0 0.03; do
    for sc in 2 1; do
      printf 'Gdk/WindowScalingFactor %d\n' "$sc" >"$T/xs.conf"; kill -HUP "$xs"; sleep "$d"
      xdotool key --delay 0 ctrl+End; sleep 1.2
      y=$(line_y $(( n - 1 )))
      [[ "$y" =~ ^-?[0-9]+$ ]] && (( y - e0 <= 1 && e0 - y <= 1 )) || { echo "  지연 $d 배율 $sc + Ctrl+End: 끝 줄 y=$y (배율 그대로면 $e0)"; kill "$xs"; return 1; }
      printf 'Gdk/WindowScalingFactor %d\n' $(( 3 - sc )) >"$T/xs.conf"; kill -HUP "$xs"; sleep "$d"
      xdotool key --delay 0 ctrl+Home; sleep 1.2
      y=$(line_y 0)
      [[ "$y" =~ ^-?[0-9]+$ ]] && (( y - h0 <= 1 && h0 - y <= 1 )) || { echo "  지연 $d 배율 $(( 3 - sc )) + Ctrl+Home: 첫 줄 y=$y (배율 그대로면 $h0)"; kill "$xs"; return 1; }
    done
  done
  kill "$xs"
  unset LMP_LOG_LINE_Y
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet
}

t_table_grid_plain_keys() {   # TBL-1·2 + EDIT: 표·그림이 없는 문서에서는 커서 키 스크롤을 GTK에 그대로 맡긴다 (따라가기·되돌리기 없음)
  # 키 뒤 화면 밖 커서를 따라가는 조건이 "커서 줄 범위가 바뀜"이던 빌드는 표가 없는 문서에서도 Ctrl+Home·Ctrl+End·맨 위 줄 Up마다
  # 커서를 직접 보이게 해 GTK의 부드러운 스크롤 대신 한 프레임에 뛰었고, 첫 줄이 제목이면 Ctrl+Home 뒤 y가 GTK(−26)와 달리 −1이었다.
  # 따라가기는 표 줄이 격자↔원문으로 바뀔 때만 시작해야 하므로, 여기서는 "커서 보이게" 로그가 한 줄도 없어야 하고 같은 키는 같은 자리다.
  new_case table_grid_plain_keys
  local i n e0 h0 y
  { printf '# 제목 줄\n\n'; for i in $(seq 400); do printf '문단 %d 글자 조금 더 있는 줄 abc def\n' "$i"; done; } >"$T/p.md"
  n=$(wc -l <"$T/p.md")
  export LMP_LOG_LINE_Y="0,$(( n - 1 ))"
  start "$T/p.md" || return 1
  sleep 0.8
  key ctrl+End; sleep 1.2; e0=$(line_y $(( n - 1 )))
  key ctrl+Home; sleep 1.2; h0=$(line_y 0)
  key Down; key Down; key Up; key Up; key Up; sleep 0.6
  key ctrl+End; sleep 1.2; y=$(line_y $(( n - 1 )))
  [[ "$y" == "$e0" ]] || { echo "  두 번째 Ctrl+End: 끝 줄 y=$y (처음 $e0)"; return 1; }
  key Page_Up; sleep 1; key Page_Down; sleep 1
  key ctrl+Home; sleep 1.2; y=$(line_y 0)
  [[ "$y" == "$h0" ]] || { echo "  두 번째 Ctrl+Home: 첫 줄 y=$y (처음 $h0)"; return 1; }
  key shift+ctrl+End; sleep 1.2; y=$(line_y $(( n - 1 )))
  [[ "$y" == "$e0" ]] || { echo "  Shift+Ctrl+End: 끝 줄 y=$y (Ctrl+End $e0)"; return 1; }
  ! grep -aq '커서 보이게' "$T/log" || { echo "  표가 없는데 커서를 직접 보이게 함: $(grep -a '커서 보이게' "$T/log" | head -2 | tr '\n' ' ')"; return 1; }
  unset LMP_LOG_LINE_Y
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet
}

t_table_grid_startup_scrollbar() {   # TBL-1·2, NFR-2: 스크롤 막대가 늘 보이는 설정(Gtk/OverlayScrolling 0)에서 첫 화면 표가 다시 감겨도 창이 그려지고 처음 자리 그대로
  # 막대가 15px를 차지해 편집 영역이 창이 뜨기 전 짐작(590)보다 좁다(575): 창이 뜰 때 보이는 표를 다시 칠한다. 그 프레임의 레이아웃 단계마다
  # 커서 따라가기가 돌던 빌드는 스크롤이 수렴하지 않아 GDK가 배정을 포기했고("layout continuously requested") 창이 크기를 바꿀 때까지 검게
  # 남았다. 그 전 빌드는 창이 93px 내려간 채 떴다. 커서는 문서 끝이지만 GTK 혼자 띄울 때처럼 문서 맨 위가 보여야 한다(첫 줄 y=12).
  command -v xsettingsd >/dev/null || { echo "  (xsettingsd가 없어 건너뜀)"; return 77; }
  new_case table_grid_startup_scrollbar
  printf 'Gtk/OverlayScrolling 0\n' >"$T/xs.conf"
  xsettingsd -c "$T/xs.conf" >"$T/xs.log" 2>&1 &
  local xs=$!
  sleep 0.5
  local long='셀 내용 조금 긴 칸 이 칸은 좁은 창에서 줄바꿈된다 셀 내용 조금 긴 칸 이 칸은 좁은 창에서 줄바꿈된다 셀 내용'
  local i n p0 p1 y
  { printf '머리\n\n| 번호 | 값 |\n|---|---|\n'; for i in $(seq 40); do printf '| r%d | %s %s |\n' "$i" "$long" "$(printf '%*s' $(( i * 2 )) '' | tr ' ' x)"; done; printf '\n'; for i in $(seq 300); do printf '뒤 문단 %d\n' "$i"; done; } >"$T/p.md"
  n=$(wc -l <"$T/p.md")
  export LMP_LOG_LINE_Y="0,$(( n - 1 ))"
  start "$T/p.md" || { kill "$xs"; return 1; }
  sleep 1.5
  grep -aq '너비 575: 보이는 블록' "$T/log" || { echo "  (확인용) 창이 뜰 때 너비가 짐작과 달라 다시 칠하지 않음: $(grep -a '너비 [0-9]*:' "$T/log" | head -1)"; kill "$xs"; return 1; }
  p0=$(grep -ac '\] 줄 위치 ' "$T/log")
  (( p0 > 0 )) || { echo "  창을 그리지 않음 (줄 위치 로그 없음)"; kill "$xs"; return 1; }
  ! grep -aq 'giving up\|without a current allocation' "$T/log" || { echo "  GDK가 배정을 포기함: $(grep -a 'giving up' "$T/log" | head -1)"; kill "$xs"; return 1; }
  y=$(line_y 0)
  [[ "$y" = 12 ]] || { echo "  처음 자리: 첫 줄 y=$y (12여야)"; kill "$xs"; return 1; }
  # 그 뒤에도 그린다 (키 하나에 새 프레임).
  key Up; sleep 0.5
  p1=$(grep -ac '\] 줄 위치 ' "$T/log")
  (( p1 > p0 )) || { echo "  키를 눌러도 그리지 않음"; kill "$xs"; return 1; }
  kill "$xs"
  unset LMP_LOG_LINE_Y
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet
}

t_table_click_tall() {   # MD-R6 + G3, D45 ①: 칸이 여러 줄로 감겨 원문이 아주 긴 200행 표의 아래쪽 행을 표 끝이 화면 위쪽에 있을 때 눌러도 누른 행은 그대로
  # 커서 줄 고정은 표 첫 줄부터 커서 줄까지 한 화면씩 재는데, 걸음 수를 64번으로 묶던 빌드는 여기서 끝까지 닿지 못해 누른 행이 80px쯤 밀렸다.
  # 150단어 칸은 원문 행 하나가 한 화면보다 높다: 한 화면씩만 걷던 빌드는 걸음이 모자라 누른 행이 100px쯤 밀렸다.
  new_case table_click_tall
  local R=199 i long words
  local last=$(( 3 + R )) lines="" k
  for k in $(seq 1 6); do lines+="$(( last - k + 1 )),"; done
  export LMP_LOG_LINE_Y="${lines%,}"
  local try step ly pick y yy ln after f
  for words in 70 150; do
  long=$(printf 'word%d ' $(seq "$words"))
  { printf '머리\n\n| 번호 | 값 |\n|---|---|\n'; for i in $(seq "$R"); do printf '| r%d | %s|\n' "$i" "$long"; done; printf '\n끝1\n끝2\n'; } >"$T/p.md"
  for try in 1 2; do
    start "$T/p.md" || return 1
    # GTK가 화면 밖 줄을 유휴 시간에 다 잴 때까지 기다린다: 재기 전에는 줄 높이를 추정으로 써서 Ctrl+End가 문서 끝까지 가지 못한다
    # (아주 긴 줄바꿈 문단과 같음).
    (( words > 100 )) && sleep 2
    key ctrl+End
    sleep 0.6
    for step in $(seq 1 40); do
      xdotool mousemove --window "$WID" 300 150 click 4; sleep 0.15
      ly=$(line_y "$last")
      [[ -n "$ly" && "$ly" != "?" ]] && (( ly > 20 )) && break
    done
    sleep 0.4
    pick=""; y=""
    for k in $(seq 1 6); do
      ln=$(( last - k + 1 )); yy=$(line_y "$ln")
      if [[ -n "$yy" && "$yy" != "?" ]] && (( yy > 10 && yy < 200 )); then pick=$ln; y=$yy; break; fi
    done
    [[ -n "$pick" ]] || { echo "  $try: 보이는 행 없음: $(grep -a '줄 위치 ' "$T/log" | tail -1)"; return 1; }
    local n0; n0=$(grep -ac '줄 위치 ' "$T/log")
    click_at $(( WIN_X0 + 35 )) $(( WIN_Y0 + y + 13 ))
    grep -a '블록 클릭' "$T/log" | tail -1 | grep -q "→ $pick:" || { echo "  $try: 클릭 위치: $(grep -a '블록 클릭' "$T/log" | tail -1) (기대 줄 $pick)"; return 1; }
    sleep 1.2
    after=$(line_y "$pick")
    (( after - y <= 2 && y - after <= 2 )) || { echo "  ${words}단어 $try: 누른 행 $pick이 화면에서 움직임: $y → $after"; return 1; }
    # 누른 뒤 그린 프레임마다 (표가 원문으로 바뀐 뒤 줄 높이를 다시 재는 동안에도) 그 자리.
    for f in $(grep -a '줄 위치 ' "$T/log" | tail -n +$(( n0 + 1 )) | grep -o " $pick=[-0-9]*" | cut -d= -f2 | uniq); do
      (( f - y <= 2 && y - f <= 2 )) || { echo "  ${words}단어 $try: 누른 뒤 한 프레임에서 행 $pick이 $y → $f"; return 1; }
    done
    kill_case
  done
  done
  unset LMP_LOG_LINE_Y
  return 0
}

t_table_bytes_unchanged() {   # INT-5: 표가 있는 문서(CRLF, BOM)를 격자↔원문으로 오가고 눌러도 저장 바이트·수정 시각 그대로, 실행 취소도 안 건드림
  new_case table_bytes
  local doc='\xef\xbb\xbf앞 문단\r\n\r\n| 가 | 나 | 다 |\r\n|:-:|---|--:|\r\n| `a|b` | \\| | &amp; |\r\n| 아주 긴 셀 내용이 들어가서 창보다 넓어지는 표의 칸 아주 긴 셀 내용이 들어가서 창보다 넓어지는 표의 칸 | x | y |\r\n\r\n> | 인용 | 안 |\r\n> |---|---|\r\n> | 1 | 2 |\r\n\r\n끝'
  printf -- "$doc" >"$T/p.md"
  touch -d '2020-01-01 00:00:00' "$T/p.md"
  local before; before=$(stat -c %Y "$T/p.md")
  start "$T/p.md" || return 1
  key ctrl+Home Down Down Down Down Down Down Down Down Down Down Down Down
  key Up Up Up Up Up Up shift+Down shift+Down ctrl+End
  click_at 100 98; click_at 200 148; click_at 300 188
  key ctrl+z ctrl+z ctrl+End
  grep -aq '너비 제한 Some' "$T/log" || { echo "  넓은 표를 창 너비로 재지 않음"; return 1; }
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" "$doc" && expect_quiet || return 1
  [[ "$(stat -c %Y "$T/p.md")" = "$before" ]] || { echo "  수정 시각이 바뀜 (다시 썼음)"; return 1; }
}

t_table_wide_wraps() {   # EDIT-5: 창보다 넓은 표는 열을 줄이고 셀 글자를 줄바꿈 (가로 스크롤 없음)
  new_case table_wide
  local long; long=$(printf '긴 설명 %.0s' $(seq 40))
  printf '| 이름 | 설명 |\n|---|---|\n| 가 | %s |\n' "$long" >"$T/p.md"
  start "$T/p.md" || return 1
  local cols; cols=($(grid_cols))
  local sum=$(( ${cols[0]%.*} + ${cols[1]%.*} + 2 * 2 * 12 + 3 ))
  local lim; lim=$(grep -a '표 격자' "$T/log" | tail -1 | sed 's/.*너비 제한 Some(\([0-9]*\)).*/\1/')
  [[ "$lim" =~ ^[0-9]+$ ]] || { echo "  너비 제한 없이 그림: $(grep -a '표 격자' "$T/log" | tail -1)"; return 1; }
  (( sum <= lim )) || { echo "  표 너비 $sum > $lim"; return 1; }
  local h; h=$(grep -a '표 격자' "$T/log" | tail -1 | sed 's/.* 높이 \([0-9]*\) .*/\1/')
  (( h > 100 )) || { echo "  줄바꿈된 행 높이가 작음: $h"; return 1; }
  shot table_wide
  key ctrl+Return; wait_exit; expect_rc 0
}

t_strike_bold() {   # 결함 B1: 굵은 한글과 취소선이 겹쳐도 취소선이 그려진다 (화면 픽셀로 확인)
  new_case strike_bold
  printf '**가나 ~~다라마~~ 바사**\n\n끝' >"$T/a.md"
  printf '**가나 다라마 바사**\n\n끝' >"$T/b.md"
  local runs=() f
  for f in a b; do
    start "$T/$f.md" || return 1
    sleep 0.2
    import -window "$WID" "$T/$f.png" 2>/dev/null
    [[ -n "${SHOT_DIR:-}" ]] && cp "$T/$f.png" "$SHOT_DIR/strike_bold_$f.png"
    key ctrl+Return; wait_exit
    # 첫 줄 가운데 띠에서 가장 긴 가로 어두운 선 길이 (글자 획보다 긴 선 = 취소선).
    runs+=("$(python3 - "$T/$f.png" <<'PY'
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert("L")
best = 0
for y in range(54, 72):
    run = 0
    for x in range(20, 300):
        if im.getpixel((x, y)) < 110:
            run += 1; best = max(best, run)
        else:
            run = 0
print(best)
PY
)")
  done
  (( runs[0] >= 30 && runs[0] >= runs[1] + 15 )) || { echo "  취소선이 안 보임 (가장 긴 선: 취소선 ${runs[0]}px, 없을 때 ${runs[1]}px)"; return 1; }
}

t_top_click_no_shift() {   # 결함 B2: 문서 맨 위에서 위쪽 원문 줄이 접혀도 누른 줄이 화면에서 밀리지 않는다
  new_case top_click
  printf '[아주 긴 링크 글자](http://example.com/very/long/path/that/wraps/when/the/line/is/shown/as/raw/text/abc)\n둘째 줄\n셋째 줄\n넷째 줄\n' >"$T/p.md"
  export LMP_LOG_LINE_Y=0,3
  start "$T/p.md" || return 1
  click_at 60 $(( WIN_Y0 + $(line_y 0) + 10 ))    # 첫 줄 → 원문 (두 줄로 늘어남)
  sleep 0.2
  local y3; y3=$(line_y 3)
  click_at 40 $(( WIN_Y0 + y3 + 10 ))             # 넷째 줄 → 첫 줄이 한 줄로 접힘
  sleep 0.3
  local after; after=$(line_y 3)
  (( after - y3 <= 1 && y3 - after <= 1 )) || { echo "  누른 줄이 밀림: $y3 → $after"; grep -a '커서 줄 위치' "$T/log" | tail -2; return 1; }
  grep -aq '위 여백 +[1-9]' "$T/log" || { echo "  위 여백으로 보정하지 않음"; return 1; }
  typ 'Q'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '[아주 긴 링크 글자](http://example.com/very/long/path/that/wraps/when/the/line/is/shown/as/raw/text/abc)\n둘째 줄\n셋째 줄\n넷Q째 줄\n' 2>/dev/null \
    || expect_bytes "$T/p.md" '[아주 긴 링크 글자](http://example.com/very/long/path/that/wraps/when/the/line/is/shown/as/raw/text/abc)\n둘째 줄\n셋째 줄\nQ넷째 줄\n'
}

t_fence_deferred() {   # 결함 B3, NFR-3: 구조가 크게 바뀌는 입력은 보이는 곳만 먼저, 나머지는 유휴 시간에 — 결과는 같아야 한다
  new_case fence_deferred
  printf '[appearance]\nfold_code_lines = 0\n' | write_config   # 끝의 닫지 않은 45줄 블록이 접히지 않게 (MD-14): 이 시험은 미뤄 칠하기만 본다
  # 50줄마다 펜스: 맨 위에 펜스를 열면 아래쪽 펜스의 열고 닫힘이 모두 뒤집힌다 (원문 줄은 맨 위 몇 줄뿐).
  fence_doc() { local i; for i in $(seq 400); do if (( i % 50 == 5 )); then echo '```'; else printf '줄 %d **굵게**\n' "$i"; fi; done; }
  fence_doc >"$T/p.md"
  export LMP_LOG_TAGS=1
  start "$T/p.md" || return 1
  key ctrl+Home
  typ '```'
  sleep 0.5
  grep -aq '프리뷰 나머지' "$T/log" || { echo "  나머지를 유휴 시간에 칠하지 않음"; return 1; }
  local t; t=$(tags_at 399:0)
  [[ "$t" == *lmp-CodeBlock* ]] || { echo "  문서 끝 줄이 코드 블록으로 바뀌지 않음: $t"; return 1; }
  key BackSpace BackSpace BackSpace
  sleep 0.5
  t=$(tags_at 399:0)
  [[ "$t" != *lmp-CodeBlock* ]] || { echo "  펜스를 지웠는데 문서 끝이 코드 블록으로 남음: $t"; return 1; }
  key ctrl+Return
  wait_exit
  expect_rc 0 && cmp -s "$T/p.md" <(fence_doc) || { echo "  내용 다름"; return 1; }
}

t_raw_task_marker() {   # 결함 B4: 원문 줄의 `- [ ]`는 고정폭으로 보인다 (바이트 그대로)
  new_case raw_task
  printf -- '- [ ] 할 일\n끝' >"$T/p.md"
  export LMP_LOG_TAGS=1
  start "$T/p.md" || return 1
  key ctrl+Home
  # 태그 로그는 태그가 바뀌는 자리만 적는다: "- [ ]"까지 한 덩어리로 고정폭, 본문부터는 아님.
  local t; t=$(tags_at 0:0); local t2; t2=$(tags_at 0:5)
  [[ "$t" == *lmp-RawMarker* && -n "$t2" && "$t2" != *lmp-RawMarker* ]] || { echo "  원문 표지가 고정폭이 아님: $(grep -a "태그 " "$T/log" | tail -1 | grep -o "\[0:[0-9]* [^]]*\]")"; return 1; }
  shot raw_task
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '- [ ] 할 일\n끝'
}

t_settings_single() {   # 설정 창은 하나만: 두 번째 실행은 떠 있는 창에 알리고 바로 끝난다. WM_CLASS는 lmp.
  new_case settings_single
  start_settings || return 1
  local wmc; wmc=$(xprop -id "$SWID" WM_CLASS 2>/dev/null)
  [[ "$wmc" == *'"lmp", "lmp"'* ]] || { echo "  WM_CLASS: $wmc"; return 1; }
  [[ -S "$T/lmp/settings.sock" ]] || { echo "  소켓 없음"; return 1; }
  local t0 rc; t0=$(date +%s%N)
  LMP_LOG="$T/slog2" HOME="$T/home" XDG_DATA_HOME="$T/data" XDG_RUNTIME_DIR="$T" timeout 5 "$BIN" --settings >"$T/s2out" 2>&1
  rc=$?
  local ms=$(( ($(date +%s%N) - t0) / 1000000 ))
  [[ $rc = 0 ]] || { echo "  두 번째 실행 종료 코드 $rc"; return 1; }
  (( ms < 1500 )) || { echo "  두 번째 실행이 늦게 끝남 (${ms}ms)"; return 1; }
  grep -aq '이미 떠 있음' "$T/slog2" || { echo "  알리지 않음"; return 1; }
  grep -aq '앞으로 올리기 요청' "$T/slog" || { echo "  떠 있는 창이 요청을 받지 않음"; return 1; }
  [[ "$(xdotool search --onlyvisible --name 'Let Me Prompt' 2>/dev/null | wc -l)" = 1 ]] || { echo "  창이 여러 개"; return 1; }
  [[ ! -s "$T/s2out" ]] || { echo "  출력이 있음"; return 1; }
  # 죽은 프로세스가 남긴 소켓: kill -9 뒤에도 새로 뜬다.
  kill -9 "$SPID"; wait "$SPID" 2>/dev/null
  [[ -S "$T/lmp/settings.sock" ]] || { echo "  (확인용) kill -9 뒤 소켓 파일이 없음"; return 1; }
  start_settings || { echo "  남은 소켓 때문에 새로 뜨지 않음"; return 1; }
  grep -aq '남은 설정 창 소켓을 지움' "$T/slog" || { echo "  남은 소켓을 처리하지 않음"; return 1; }
  kill "$SPID"; wait "$SPID" 2>/dev/null
  [[ ! -e "$T/lmp/settings.sock" ]] || { echo "  정상 종료 뒤 소켓이 남음"; return 1; }
  true
}

t_settings_signals() {   # SET-1: 설정 창은 SIGTERM·SIGINT·SIGHUP에 정상 종료(0)하고 소켓 파일을 지운다
  new_case settings_signals
  local sig num rc i
  for sig in TERM INT HUP; do
    num=$(kill -l "$sig")
    rm -f "$T/slog"
    start_settings || return 1
    [[ -S "$T/lmp/settings.sock" ]] || { echo "  $sig: 소켓 없음"; return 1; }
    kill -"$sig" "$SPID"
    for i in $(seq 100); do kill -0 "$SPID" 2>/dev/null || break; sleep 0.05; done
    if kill -0 "$SPID" 2>/dev/null; then echo "  $sig: 끝나지 않음"; kill -9 "$SPID"; return 1; fi
    wait "$SPID"; rc=$?
    [[ $rc = 0 ]] || { echo "  $sig: 종료 코드 $rc"; return 1; }
    [[ ! -e "$T/lmp/settings.sock" ]] || { echo "  $sig: 소켓이 남음"; return 1; }
    grep -aq "설정 창: 신호 $num 받음, 닫음" "$T/slog" || { echo "  $sig: 신호 로그 없음"; return 1; }
    [[ ! -s "$T/sstdout" && ! -s "$T/sstderr" ]] || { echo "  $sig: 출력이 있음"; return 1; }
  done
}

t_settings_button_once() {   # 설정 버튼을 여러 번 눌러도 설정 창은 하나. 편집 창은 여러 개 뜬다 (WIN-8 app_id 유지).
  new_case settings_once
  printf 'a' >"$T/p.md"
  start "$T/p.md" || return 1
  local e1=$PID w1=$WID
  local i; for i in 1 2 3; do xdotool mousemove --window "$w1" "$SET_BTN_X" "$BAR_Y" click 1; sleep 0.4; done
  local sp=""; for i in $(seq 60); do sp=$(pgrep -f "^$BIN --settings" | head -1); [[ -n "$sp" ]] && break; sleep 0.05; done
  [[ -n "$sp" ]] || { echo "  설정 프로세스가 없음"; return 1; }
  sleep 1
  [[ "$(pgrep -fc "^$BIN --settings")" = 1 ]] || { echo "  설정 프로세스 $(pgrep -fc "^$BIN --settings")개"; return 1; }
  # 편집 창 하나 더 (동시에 둘).
  printf 'b' >"$T/q.md"
  start "$T/q.md" || return 1
  kill -0 "$e1" || { echo "  첫 편집 창이 끝남"; return 1; }
  local wmc; wmc=$(xprop -id "$WID" WM_CLASS 2>/dev/null)
  [[ "$wmc" == *'"lmp", "lmp"'* ]] || { echo "  WM_CLASS: $wmc"; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0 || return 1
  PID=$e1; xdotool windowfocus --sync "$w1"; sleep 0.2; key ctrl+Return; wait_exit; expect_rc 0 || return 1
  kill "$sp" 2>/dev/null; true
}


# --- 4a단계: 기록 패널 (HIST-3~6, HIST-8, HIST-9, D20, D24) ---------------------
# 창 기준 좌표 (600×320, 창 관리자 없음, Noto Sans CJK KR에서 잰 값. 패널 배치를 바꾸면 다시 잴 것)
HIST_BTN=("$HIST_BTN_X" "$BAR_Y")   # 상단 바 기록 버튼
PIN_BTN=(286 255)      # [☆ 고정]
REPLACE_BTN=(419 255)  # [전체 바꾸기]
INSERT_BTN=(517 255)   # [커서 위치에 넣기]
EMPTY_LINK=(315 214)   # 기록 꺼짐 빈 상태의 [설정 열기]
wclick() { xdotool mousemove --window "$WID" "$1" "$2" click 1; sleep 0.35; }

# seed_entry <id 꼬리 4자리> <ms> <closed_by> <pinned true|false> <본문>: 기록 항목을 직접 만든다.
# id 사전순 = 시간순이므로 꼬리만 바꿔 순서를 정한다 (앞부분은 같은 날짜).
seed_entry() {
  local d="$T/data/lmp/history"; mkdir -p "$d"; chmod 700 "$d" "$T/data/lmp"
  local id="20261216T0300${1}000Z-00${1:0:2}"
  printf '{"format":1,"id":"%s","closed_at":"2026-12-16T03:00:00.000Z","closed_at_ms":%s,"file_name":"claude-prompt-%s.md","file_path":"/tmp/claude-prompt-%s.md","closed_by":"%s","trigger":"user","pinned":%s,"images":[],"bytes":%s}\n' \
    "$id" "$2" "$1" "$1" "$3" "$4" "${#5}" >"$d/$id.entry"
  printf '%s' "$5" >>"$d/$id.entry"
  chmod 600 "$d/$id.entry"
  echo "$d/$id.entry"
}
# 두 개: older(10) "first entry", newer(20) "second entry"
seed_two() {
  OLDER=$(seed_entry 10 1797390000000 saved false $'first entry\n')
  NEWER=$(seed_entry 20 1797391000000 discarded false $'# second entry\nbody line\n')
}
panel_opened() { grep -ac '기록 패널 열기' "$T/log"; }
panel_closed() { grep -ac '기록 패널 닫기' "$T/log"; }

t_hist_open_close() {   # HIST-3, HIST-5: Ctrl+R·기록 버튼으로 열고 닫기, 버튼 눌림 표시, 안내 줄 상태
  new_case hist_open_close
  seed_two
  printf 'doc\n' >"$T/p.md"
  start "$T/p.md" || return 1
  grep -aq '기록 패널 열기' "$T/log" && { echo "  시작할 때 기록을 읽음 (HIST-8)"; return 1; }
  key ctrl+r
  [[ "$(panel_opened)" = 1 ]] || { echo "  Ctrl+R로 열리지 않음"; return 1; }
  grep -aq '기록 패널 열기: 2개' "$T/log" || { echo "  기록 수"; grep -a '기록 패널 열기' "$T/log"; return 1; }
  grep -a '안내 줄 상태' "$T/log" | tail -1 | grep -q panel || { echo "  안내 줄이 패널 상태가 아님"; return 1; }
  # 고정 없음 → 최신(second)이 먼저 골라진다.
  grep -a '기록 고름' "$T/log" | tail -1 | grep -q 'second entry' || { echo "  처음 고른 항목"; grep -a '기록 고름' "$T/log" | tail -1; return 1; }
  shot hist_open
  key ctrl+r
  [[ "$(panel_closed)" = 1 ]] || { echo "  Ctrl+R로 닫히지 않음"; return 1; }
  grep -a '안내 줄 상태' "$T/log" | tail -1 | grep -q default || { echo "  안내 줄이 기본으로 돌아오지 않음"; return 1; }
  wclick "${HIST_BTN[@]}"
  [[ "$(panel_opened)" = 2 ]] || { echo "  기록 버튼으로 열리지 않음"; return 1; }
  wclick "${HIST_BTN[@]}"
  [[ "$(panel_closed)" = 2 ]] || { echo "  기록 버튼으로 닫히지 않음"; return 1; }
  # 닫은 뒤 입력은 편집 영역으로.
  typ 'x'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'doc\nx' && expect_quiet
}

t_hist_insert() {   # HIST-4·5: ↑↓로 고르고 Enter = 커서 위치에 넣기, 패널 닫힘, 저장된 파일 내용
  new_case hist_insert
  seed_two
  printf 'start\n' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+r
  key Down          # second → first
  key Up Down       # 위로 갔다 다시 아래로 (끝에서 멈춤 확인은 아래)
  key Down Down     # 마지막에서 더 내려가도 그대로
  grep -a '기록 고름' "$T/log" | tail -1 | grep -q 'first entry' || { echo "  고른 항목"; grep -a '기록 고름' "$T/log" | tail -3; return 1; }
  key Return
  [[ "$(panel_closed)" = 1 ]] || { echo "  넣은 뒤 패널이 닫히지 않음"; return 1; }
  typ 'Z'
  key ctrl+Return
  wait_exit
  # 기록의 끝 줄바꿈도 그대로 들어가고, 그 뒤에 친 글자가 이어진다.
  expect_rc 0 && expect_bytes "$T/p.md" 'start\nfirst entry\nZ' && expect_quiet
}

t_hist_insert_button() {   # HIST-4: [커서 위치에 넣기] 버튼, 선택 영역은 바뀐다, CRLF 문서에는 CRLF로 저장
  new_case hist_insert_button
  seed_two
  printf 'a\r\nb\r\n' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+Home shift+End     # 'a' 선택
  key ctrl+r
  wclick "${INSERT_BTN[@]}"
  [[ "$(panel_closed)" = 1 ]] || { echo "  넣은 뒤 패널이 닫히지 않음"; return 1; }
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '# second entry\r\nbody line\r\n\r\nb\r\n'
}

t_hist_replace_undo() {   # HIST-4: [전체 바꾸기], 실행 취소 한 번으로 원래대로
  new_case hist_replace_undo
  seed_two
  printf 'orig\n' >"$T/p.md"
  start "$T/p.md" || return 1
  typ 'typed'
  key ctrl+r
  wclick "${REPLACE_BTN[@]}"
  [[ "$(panel_closed)" = 1 ]] || { echo "  바꾼 뒤 패널이 닫히지 않음"; return 1; }
  grep -aq '기록 넣기 ReplaceAll' "$T/log" || { echo "  전체 바꾸기 로그 없음"; return 1; }
  key ctrl+z
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'orig\ntyped'
}

t_hist_insert_undo() {   # HIST-4: 커서 위치에 넣기도 실행 취소 한 번으로 (바로 앞에 친 글자는 남음)
  new_case hist_insert_undo
  seed_two
  printf 'orig\n' >"$T/p.md"
  start "$T/p.md" || return 1
  typ 'ab'
  key ctrl+r
  key Return
  key ctrl+z
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'orig\nab'
}

t_hist_replace_saved() {   # HIST-4: 전체 바꾸기 후 저장하면 파일 = 기록 내용
  new_case hist_replace_saved
  seed_two
  printf 'orig\n' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+r Down
  wclick "${REPLACE_BTN[@]}"
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'first entry\n'
}

t_hist_escape_noop() {   # HIST-5, EXIT-3: 패널에서도 Esc는 아무 기능이 없다 (닫지 않음, 검색어 그대로)
  new_case hist_escape
  seed_two
  printf 'keep\n' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+r
  typ 'first'
  key Escape
  sleep 0.5
  key Escape Escape
  alive || { echo "  Esc로 종료됨"; return 1; }
  [[ "$(panel_closed)" = 0 ]] || { echo "  Esc로 패널이 닫힘"; return 1; }
  grep -a '기록 검색' "$T/log" | tail -1 | grep -q '"first": 1/2' || { echo "  검색어가 바뀜"; grep -a '기록 검색' "$T/log" | tail -2; return 1; }
  key Return
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'keep\nfirst entry\n'
}

t_hist_save_close_in_panel() {   # HIST-5: 패널이 열린 채 Ctrl+Enter = 편집 중인 문서 저장 후 종료
  new_case hist_save_in_panel
  seed_two
  printf 'doc\n' >"$T/p.md"
  start "$T/p.md" || return 1
  typ 'edit'
  key ctrl+r
  typ 'sec'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'doc\nedit' && expect_quiet || return 1
  [[ "$(hist_count)" = 3 ]] || { echo "  기록 수 $(hist_count)"; return 1; }
  cmp -s <(hist_body "$(hist_latest)") "$T/p.md" || { echo "  기록 본문이 편집 문서가 아님"; return 1; }
}

t_hist_discard_in_panel() {   # HIST-5: 패널이 열린 채 Shift+Esc = 버리고 종료 (원본 그대로, 버린 내용은 기록)
  new_case hist_discard_in_panel
  seed_two
  printf 'doc\n' >"$T/p.md"
  start "$T/p.md" || return 1
  typ 'lost'
  key ctrl+r
  key shift+Escape
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'doc\n' || return 1
  grep -q '"closed_by":"discarded"' "$(hist_latest)" || { echo "  버림 기록 없음"; return 1; }
  [[ "$(hist_body "$(hist_latest)")" = $'doc\nlost' ]] || { echo "  기록 본문 다름"; return 1; }
}

t_hist_window_close_in_panel() {   # HIST-5: 패널이 열린 채 ✕ = 저장하고 닫기
  new_case hist_close_in_panel
  seed_two
  printf 'doc\n' >"$T/p.md"
  start "$T/p.md" || return 1
  typ 'w'
  key ctrl+r
  xdotool mousemove --window "$WID" "$CLOSE_BTN_X" "$BAR_Y" click 1
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'doc\nw'
}

t_hist_pin() {   # HIST-6: [☆ 고정] → 저장소에 바로 반영, 목록 맨 위로, 정리에서 빠짐
  new_case hist_pin
  seed_two
  printf 'doc\n' >"$T/p.md"
  write_config <<'EOF2'
[history]
limit = 10
EOF2
  start "$T/p.md" || return 1
  key ctrl+r Down
  wclick "${PIN_BTN[@]}"
  grep -q '"pinned":true' "$OLDER" || { echo "  고정이 파일에 없음"; head -1 "$OLDER"; return 1; }
  grep -q '"pinned":false' "$NEWER" || { echo "  다른 항목이 바뀜"; return 1; }
  tail -n +2 "$OLDER" | cmp -s - <(printf 'first entry\n') || { echo "  본문이 바뀜"; return 1; }
  # 고정 항목이 맨 위: 닫았다 다시 열면 처음 골라지는 것이 first.
  key ctrl+r ctrl+r
  grep -a '기록 고름' "$T/log" | tail -1 | grep -q 'first entry' || { echo "  고정 항목이 맨 위가 아님"; return 1; }
  shot hist_pinned
  # 다시 눌러 풀기.
  wclick "${PIN_BTN[@]}"
  grep -q '"pinned":false' "$OLDER" || { echo "  고정 풀기가 파일에 없음"; return 1; }
  wclick "${PIN_BTN[@]}"   # 다시 고정해 두고 정리 확인
  key ctrl+r
  key shift+Escape; wait_exit; expect_rc 0 || return 1
  # 보관 10개: 고정하지 않은 항목 12개를 더 남기면 second는 지워지고 고정한 first는 남는다.
  local i; for i in $(seq 12); do
    printf 'n%s' "$i" >"$T/q.md"; start "$T/q.md" || return 1; typ "$i"; key ctrl+Return; wait_exit
  done
  [[ -f "$OLDER" ]] || { echo "  고정 항목이 정리됨"; return 1; }
  [[ ! -f "$NEWER" ]] || { echo "  고정 안 한 오래된 항목이 남음"; return 1; }
  [[ "$(hist_count)" = 11 ]] || { echo "  기록 수 $(hist_count)"; return 1; }
}

t_hist_search() {   # HIST-3: 제목과 내용 검색, 대소문자 무시, 빈 결과, 결과에서 넣기
  new_case hist_search
  seed_two
  seed_entry 30 1797392000000 saved false $'Third TOPIC\nalpha beta\n' >/dev/null
  printf '' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+r
  typ 'BODY'
  grep -a '기록 검색' "$T/log" | tail -1 | grep -q '"BODY": 1/3' || { echo "  내용 검색"; grep -a '기록 검색' "$T/log" | tail -1; return 1; }
  key ctrl+a BackSpace
  typ 'topic alpha'
  grep -a '기록 검색' "$T/log" | tail -1 | grep -q '"topic alpha": 1/3' || { echo "  여러 낱말 검색"; grep -a '기록 검색' "$T/log" | tail -1; return 1; }
  typ 'zzz'
  grep -a '기록 검색' "$T/log" | tail -1 | grep -q ': 0/3' || { echo "  빈 결과"; return 1; }
  shot hist_noresult
  key Return     # 결과가 없으면 아무것도 넣지 않고 패널도 그대로
  [[ "$(panel_closed)" = 0 ]] || { echo "  빈 결과에서 Enter로 닫힘"; return 1; }
  key BackSpace BackSpace BackSpace BackSpace   # "topic alpha"의 'a'까지 지움 → "topic alph"
  key Return
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'Third TOPIC\nalpha beta\n'
}

t_hist_search_korean() {   # HIST-3: 검색 창에 한글 (xdotool 키심 입력. IME 조합은 §6.2 시나리오 8에서 실기기로)
  new_case hist_search_ko
  seed_two
  seed_entry 30 1797392000000 saved false $'# 로그인 버그 수정\n세션 만료\n' >/dev/null
  printf '' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+r
  local ch; for ch in 세 션; do xdotool type -- "$ch"; sleep 0.3; done
  grep -a '기록 검색' "$T/log" | tail -1 | grep -q '"세션": 1/3' || { echo "  한글 검색"; grep -a '기록 검색' "$T/log" | tail -2; return 1; }
  key Return
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '# 로그인 버그 수정\n세션 만료\n'
}

t_hist_empty() {   # HIST-3: 기록이 없을 때 빈 상태, Enter는 아무것도 안 함
  new_case hist_empty
  printf 'doc' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+r
  grep -aq '기록 패널 열기: 0개' "$T/log" || { echo "  열기 로그"; return 1; }
  shot hist_empty
  key Return Down Up
  key ctrl+r
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'doc'
}

t_hist_disabled() {   # HIST-7, 4a: 기록을 꺼 두면 "기록이 꺼져 있습니다" + [설정 열기] (설정 창 실행 경로)
  new_case hist_disabled
  write_config <<'EOF2'
[history]
enabled = false
EOF2
  printf 'doc' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+r
  grep -aq '기록 패널 열기: 0개' "$T/log" || { echo "  패널이 열리지 않음"; return 1; }
  shot hist_disabled
  wclick "${EMPTY_LINK[@]}"
  local sp="" i
  for i in $(seq 60); do sp=$(pgrep -f "^$BIN --settings" | head -1); [[ -n "$sp" ]] && break; sleep 0.05; done
  [[ -n "$sp" ]] || { echo "  [설정 열기]로 설정 창이 뜨지 않음"; return 1; }
  kill "$sp" 2>/dev/null
  xdotool windowfocus --sync "$WID"; sleep 0.2
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'doc' || return 1
  [[ "$(hist_count)" = 0 ]] || { echo "  기록이 꺼졌는데 남김"; return 1; }
}

t_hist_retry_marks_saved() {   # D20: 저장 실패 → [다시 시도] 성공 → 그 기록 항목의 닫은 방식이 "저장"
  new_case hist_retry
  printf 'ro\n' >"$T/p.md"
  local as=""
  if [[ "$(id -u)" = 0 ]]; then
    chmod 644 "$T/p.md"; as="setpriv --reuid=65534 --regid=65534 --clear-groups"
  else
    chmod 444 "$T/p.md"
  fi
  AS_USER="$as" start "$T/p.md" || return 1
  typ 'more'
  key ctrl+Return
  sleep 0.8
  alive || { echo "  저장 실패인데 창이 닫힘"; return 1; }
  local e; e=$(hist_latest)
  grep -q '"closed_by":"save_failed"' "$e" || { echo "  실패 기록 없음"; return 1; }
  chmod 666 "$T/p.md"
  # [다시 시도] 버튼 (안내 줄 오른쪽).
  local r; r=$(xdotool getwindowgeometry "$WID" | awk '/Geometry/ {split($2,g,"x"); print g[1]-45, g[2]-14}')
  xdotool mousemove --window "$WID" $r click 1
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'ro\nmore' || return 1
  [[ "$(hist_count)" = 1 ]] || { echo "  기록 수 $(hist_count)"; return 1; }
  grep -q '"closed_by":"saved"' "$e" || { echo "  닫은 방식이 저장으로 바뀌지 않음"; head -1 "$e"; return 1; }
  [[ "$(hist_body "$e")" = $'ro\nmore' ]] || { echo "  기록 본문이 바뀜"; return 1; }
  [[ "$(stat -c %a "$e")" = 600 ]] || { echo "  파일 권한 $(stat -c %a "$e")"; return 1; }
}

t_hist_images_meta() {   # HIST-2: 이미지 폴더 아래를 가리키는 이미지 경로만 메타데이터에 (목록의 "이미지 N")
  new_case hist_images
  local img="$T/home/.cache/lmp/images"
  printf '![a](%s/20261216-101010-ab12.png)\n![b](/tmp/other.png)\n![c](<%s/x y.png>)\n' "$img" "$img" >"$T/p.md"
  start "$T/p.md" || return 1
  typ 'x'
  key ctrl+Return
  wait_exit
  expect_rc 0 || return 1
  local want; want=$(printf '"images":["%s/20261216-101010-ab12.png","%s/x y.png"]' "$img" "$img")
  grep -qF "$want" "$(hist_latest)" || { echo "  images 메타데이터"; head -1 "$(hist_latest)"; return 1; }
  # 목록 둘째 줄에 "이미지 2".
  printf 'q' >"$T/q.md"
  start "$T/q.md" || return 1
  key ctrl+r
  shot hist_images
  key ctrl+r shift+Escape; wait_exit
  true
}

t_hist_nav_alt() {   # HIST-9 (P2): Alt+↑/Alt+↓ 패널 없이 바로 이전/다음 기록, 끝까지 내려오면 처음 문서
  new_case hist_nav
  seed_two
  printf 'orig\n' >"$T/p.md"
  start "$T/p.md" || return 1
  key alt+Up          # second
  key alt+Up          # first
  key alt+Up          # 더 없음: 그대로
  key alt+Down        # second
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '# second entry\nbody line\n' || return 1
  printf 'orig\n' >"$T/p.md"
  start "$T/p.md" || return 1
  key alt+Up alt+Down  # 처음 문서로
  typ 'k'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'orig\nk' || return 1
  printf 'orig\n' >"$T/p.md"
  start "$T/p.md" || return 1
  # 앞 실행이 남긴 기록: 최신 "orig\nk", 그다음 second. 두 번 올라간 뒤 실행 취소 한 번 = 한 단계 전.
  key alt+Up alt+Up ctrl+z
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'orig\nk'
}

t_renderer_default() {   # D24: GSK_RENDERER가 없으면 cairo, 있으면 그대로 (편집 창·설정 창 모두)
  new_case renderer
  printf 'a' >"$T/p.md"
  EXTRA_ENV="-u GSK_RENDERER GSK_DEBUG=renderer" start "$T/p.md" || return 1
  grep -aq '렌더러: cairo (기본값 D24)' "$T/log" || { echo "  기본 렌더러 로그"; grep -a '렌더러' "$T/log"; return 1; }
  grep -aq 'GskCairoRenderer' "$T/log" || { echo "  GTK가 cairo 렌더러를 쓰지 않음"; grep -ai 'renderer' "$T/log" | tail -3; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0 || return 1
  log_clean || return 1; : >"$T/log"
  EXTRA_ENV="GSK_RENDERER=gl GSK_DEBUG=renderer" start "$T/p.md" || return 1
  grep -aq '렌더러: gl (사용자 지정)' "$T/log" || { echo "  사용자 지정 렌더러 로그"; grep -a '렌더러' "$T/log"; return 1; }
  grep -aq 'GskCairoRenderer' "$T/log" && { echo "  사용자 지정을 덮어씀"; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0 || return 1
  EXTRA_ENV="-u GSK_RENDERER" start_settings || return 1
  grep -aq '렌더러: cairo (기본값 D24)' "$T/slog" || { echo "  설정 창 렌더러"; grep -a '렌더러' "$T/slog"; return 1; }
  kill "$SPID"; wait "$SPID" 2>/dev/null
  true
}

# GTK가 글자 가운데 위치를 받으면 경고 뒤 abort한다. 그 경고가 로그에 없어야 하고, 안전장치 보정도 없어야 한다.
expect_no_midchar() {
  if grep -aq 'Incorrect byte offset\|gtk_text_byte_begins_utf8_char' "$T/log"; then
    echo "  GTK 글자 가운데 경고:"; grep -a 'Incorrect byte offset' "$T/log" | head -2; return 1
  fi
  if grep -aq '줄 안 위치 보정' "$T/log"; then
    echo "  안전장치가 위치를 보정함 (계산 버그):"; grep -a '줄 안 위치 보정' "$T/log" | head -2; return 1
  fi
}

t_table_code_pipe() {   # 결함: 표 셀 코드 안 `\|` 뒤 한글을 누르면 한 바이트 밀린 위치로 GTK가 abort (MD-R6, NFR-8)
  new_case table_code_pipe
  printf '| `가\\|나다라마바사` | b |\n|---|---|\n| 1 | 2 |\n\n끝' >"$T/p.md"
  cp "$T/p.md" "$T/orig.md"
  export LMP_LOG_LINE_Y=0
  start "$T/p.md" || return 1
  local x y n
  # 셀 글자는 창 x 38부터. 코드 글자 여러 자리를 차례로 누른다 (누를 때마다 표가 원문이 되므로 문서 끝으로 나갔다 온다).
  for x in 50 64 78 92 106 120 134 150; do
    y=$(line_y 0)
    [[ -n "$y" ]] || { echo "  격자 위치 로그 없음"; return 1; }
    click_at "$x" $(( WIN_Y0 + y + 13 ))
    alive || { wait "$PID"; echo "  x=$x 누른 뒤 죽음 (rc=$?)"; return 1; }
    n=$(grep -a '블록 클릭 → 0:' "$T/log" | tail -1 | sed 's/.*0://')
    python3 -c "import sys;l=open(sys.argv[1],'rb').read().split(b'\n')[0];n=int(sys.argv[2]);l[:n].decode();l[n:].decode()" "$T/orig.md" "$n" \
      || { echo "  x=$x → 0:$n 글자 경계 아님"; return 1; }
    key ctrl+End
    sleep 0.2
  done
  # '나' 바로 뒤 글자('다')를 누르고 친다: '다' 앞에 들어가야 한다.
  grep -a '블록 클릭 → 0:' "$T/log" | sed 's/.*0://' | sort -un | tr '\n' ' ' >"$T/hits"
  grep -qw 13 "$T/hits" && { echo "  한글 가운데(0:13)로 감: $(cat "$T/hits")"; return 1; }
  y=$(line_y 0)
  click_at 78 $(( WIN_Y0 + y + 13 ))
  n=$(grep -a '블록 클릭 → 0:' "$T/log" | tail -1 | sed 's/.*0://')
  typ 'Z'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_quiet && expect_no_midchar || return 1
  python3 - "$T/orig.md" "$T/p.md" "$n" <<'PY' || return 1
import sys
o, f, n = open(sys.argv[1], 'rb').read(), open(sys.argv[2], 'rb').read(), int(sys.argv[3])
want = o[:n] + b'Z' + o[n:]
if f != want:
    print("  내용 다름:", f, "기대", want); sys.exit(1)
f.decode()
PY
}

t_lone_cr_enter() {   # 결함: 단독 `\r` 뒤에 Enter로 `\n`이 들어오면 문자열은 `\r\n`이어도 GTK는 두 줄 — 줄 번호가 어긋나 abort (INT-6, NFR-8)
  new_case lone_cr_enter
  printf '가\r가나다라마바사아자차\na**b** c\n끝' >"$T/p.md"
  export LMP_LOG_TAGS=1
  start "$T/p.md" || return 1
  key ctrl+Home Down Home
  typ 'XY'
  key Left Left Return
  typ 'Z'
  sleep 0.3
  alive || { wait "$PID"; echo "  Enter 뒤 죽음 (rc=$?)"; return 1; }
  # 넷째 버퍼 줄 `a**b** c`의 `**`는 렌더링되어 숨어 있어야 한다 (줄 번호가 버퍼와 같음).
  local t; t=$(tags_at 3:1)
  [[ "$t" == *lmp-Hidden* ]] || { echo "  3:1 태그: $t"; return 1; }
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_quiet && expect_no_midchar || return 1
  expect_bytes "$T/p.md" '가\r\nZXY가나다라마바사아자차\na**b** c\n끝'
}

t_lone_cr_delete() {   # 단독 `\r`과 `\n` 사이 글자를 지워 `\r\n`이 붙어도 GTK 줄 그대로 따라간다 (원문 바이트 그대로)
  new_case lone_cr_delete
  printf '가\rX\n나다**굵게** 라\n끝' >"$T/p.md"
  export LMP_LOG_TAGS=1
  start "$T/p.md" || return 1
  key ctrl+Home Down Home Delete
  sleep 0.2
  key Down Down End
  typ '한'
  sleep 0.3
  alive || { wait "$PID"; echo "  죽음 (rc=$?)"; return 1; }
  local t; t=$(tags_at 2:6)
  [[ "$t" == *lmp-Hidden* ]] || { echo "  2:6 태그: $t"; return 1; }
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_quiet && expect_no_midchar || return 1
  expect_bytes "$T/p.md" '가\r\n나다**굵게** 라\n끝한'
}

t_panic_save() {   # NFR-8, INT-3: 패닉 → 원본 저장 + 기록 + 종료 코드 0 (시험용 장치 LMP_TEST_PANIC + F12)
  new_case panic_save
  printf 'p\n' >"$T/p.md"
  EXTRA_ENV="LMP_TEST_PANIC=1" start "$T/p.md" || return 1
  typ '한글abc'
  key F12
  wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" 'p\n한글abc' || return 1
  grep -q '"trigger":"panic"' "$(hist_latest)" || { echo "  기록 trigger: $(head -1 "$(hist_latest)")"; return 1; }
  [[ "$(hist_body "$(hist_latest)")" = $'p\n한글abc' ]] || { echo "  기록 본문 다름"; return 1; }
  grep -aq '패닉 뒤 종료 (종료 코드 0)' "$T/log" || { echo "  로그 없음"; return 1; }
}

t_panic_save_failed() {   # 패닉 + 원본 저장 실패 → 기록에 남기고 종료 코드 2 (INT-3 ②와 같은 취급)
  new_case panic_save_failed
  printf 'ro\n' >"$T/p.md"
  local as=""
  if [[ "$(id -u)" = 0 ]]; then
    chmod 644 "$T/p.md"
    as="setpriv --reuid=65534 --regid=65534 --clear-groups"
  else
    chmod 444 "$T/p.md"
  fi
  EXTRA_ENV="LMP_TEST_PANIC=1" AS_USER="$as" start "$T/p.md" || return 1
  typ 'more'
  key F12
  wait_exit
  expect_rc 2 && expect_quiet && expect_bytes "$T/p.md" 'ro\n' || return 1
  grep -q '"closed_by":"save_failed"' "$(hist_latest)" || { echo "  실패 기록 없음"; return 1; }
  [[ "$(hist_body "$(hist_latest)")" = $'ro\nmore' ]] || { echo "  기록 본문 다름"; return 1; }
}

t_panic_key_off() {   # 시험용 장치는 환경 변수가 없으면 아무 일도 하지 않는다
  new_case panic_key_off
  printf 'q' >"$T/p.md"
  start "$T/p.md" || return 1
  key F12
  typ 'r'
  alive || { echo "  F12에 죽음"; return 1; }
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" 'qr' || return 1
  ! grep -aq '패닉' "$T/log" || { echo "  패닉 로그"; return 1; }
}

# --- 수정 단계 F1: 저장·프로세스 견고성 (D30~D32, 리뷰 1 남은 항목) ------------------------------

drafts_dir() { echo "$T/data/lmp/history/drafts"; }
draft_count() { ls "$(drafts_dir)"/*.draft 2>/dev/null | wc -l; }

t_draft_crash_recover() {   # D30: 입력 뒤 2초 무입력 → 초안, SIGKILL → 다음 실행이 기록(비정상 종료)으로 옮기고 안내
  new_case draft_crash
  printf 'orig\n' >"$T/p.md"
  start "$T/p.md" || return 1
  typ '잃으면 안 되는 글'
  sleep 3
  [[ "$(draft_count)" = 1 ]] || { echo "  초안 수 $(draft_count)"; return 1; }
  local d; d=$(ls "$(drafts_dir)"/*.draft)
  [[ "$(stat -c %a "$(drafts_dir)")" = 700 && "$(stat -c %a "$d")" = 600 ]] || { echo "  초안 권한"; return 1; }
  [[ "$(tail -n +2 "$d")" = $'orig\n잃으면 안 되는 글' ]] || { echo "  초안 본문: $(tail -n +2 "$d")"; return 1; }
  grep -q "\"pid\":$PID" "$d" || { echo "  초안 주인 정보: $(head -1 "$d")"; return 1; }
  kill -KILL "$PID"   # 거두지 않아 좀비로 남은 상태에서도 주인이 없다고 봐야 한다
  sleep 0.3
  [[ "$(hist_count)" = 0 ]] || { echo "  기록 수 $(hist_count)"; return 1; }
  start "$T/p.md" || return 1
  sleep 0.5
  [[ "$(hist_count)" = 1 ]] || { echo "  복구한 기록 수 $(hist_count)"; return 1; }
  grep -q '"closed_by":"crashed"' "$(hist_latest)" || { echo "  닫은 방식: $(head -1 "$(hist_latest)")"; return 1; }
  [[ "$(hist_body "$(hist_latest)")" = $'orig\n잃으면 안 되는 글' ]] || { echo "  기록 본문 다름"; return 1; }
  [[ "$(draft_count)" = 0 ]] || { echo "  옮긴 초안이 남음"; return 1; }
  grep -aq '비정상 종료된 글 1개를 기록에 복구' "$T/log" || { echo "  복구 로그 없음"; return 1; }
  grep -a '안내 줄 상태' "$T/log" | tail -1 | grep -q warning || { echo "  안내 줄이 경고 상태가 아님"; return 1; }
  # 기록 패널: "비정상 종료"로 보이고, 패널을 열면 안내는 내려간다.
  key ctrl+r
  grep -aq '기록 패널 열기: 1개' "$T/log" || { echo "  패널"; return 1; }
  key ctrl+r
  grep -a '안내 줄 상태' "$T/log" | tail -1 | grep -q default || { echo "  안내가 내려가지 않음"; return 1; }
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" 'orig\n' || return 1
  # 다음 실행에서는 안내가 다시 뜨지 않는다.
  start "$T/p.md" || return 1
  sleep 0.5
  [[ "$(grep -ac '비정상 종료된 글' "$T/log")" = 1 ]] || { echo "  안내가 또 뜸"; return 1; }
  key ctrl+Return; wait_exit
}

t_draft_removed_on_exit() {   # D30: 저장·버리기·신호로 정상 종료하면 초안이 남지 않는다
  new_case draft_exit
  printf 'x' >"$T/p.md"
  local how
  for how in save discard term; do
    start "$T/p.md" || return 1
    typ "$how"
    sleep 2.8
    [[ "$(draft_count)" = 1 ]] || { echo "  $how: 초안 수 $(draft_count)"; return 1; }
    case $how in
      save) key ctrl+Return ;;
      discard) key shift+Escape ;;
      term) kill -TERM "$PID" ;;
    esac
    wait_exit
    expect_rc 0 || return 1
    [[ "$(draft_count)" = 0 ]] || { echo "  $how: 종료 뒤 초안이 남음"; return 1; }
  done
  [[ -z "$(ls -A "$(drafts_dir)")" ]] || { echo "  초안 폴더에 남은 파일: $(ls -A "$(drafts_dir)")"; return 1; }
  ! grep -q crashed "$T/data/lmp/history/"*.entry || { echo "  비정상 종료로 기록됨"; return 1; }
}

t_draft_two_windows() {   # D30: 동시에 뜬 두 창은 서로의 초안을 복구하지 않는다
  new_case draft_two
  printf 'a' >"$T/a.md"; printf 'b' >"$T/b.md"
  start "$T/a.md" || return 1
  local pid_a=$PID wid_a=$WID
  typ 'A'
  sleep 2.8
  [[ "$(draft_count)" = 1 ]] || { echo "  A 초안 수 $(draft_count)"; return 1; }
  start "$T/b.md" || return 1
  local pid_b=$PID
  typ 'B'
  sleep 2.8
  [[ "$(draft_count)" = 2 ]] || { echo "  초안 수 $(draft_count) (B가 A의 초안을 가져갔나)"; return 1; }
  [[ "$(hist_count)" = 0 ]] || { echo "  살아 있는 창의 초안을 복구함"; return 1; }
  ! grep -aq '비정상 종료된 글' "$T/log" || { echo "  복구 안내가 뜸"; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0 || return 1
  PID=$pid_a; xdotool windowfocus --sync "$wid_a"; sleep 0.2
  key ctrl+Return; wait_exit; expect_rc 0 || return 1
  [[ "$(draft_count)" = 0 ]] || { echo "  초안이 남음"; return 1; }
  expect_bytes "$T/a.md" 'aA' && expect_bytes "$T/b.md" 'bB' || return 1
  kill -0 "$pid_b" 2>/dev/null && { echo "  B가 아직 있음"; return 1; }
  return 0
}

t_draft_history_off() {   # D30: 기록을 꺼 두면 초안도 쓰지 않는다
  new_case draft_off
  write_config <<'EOF2'
[history]
enabled = false
EOF2
  printf 'x' >"$T/p.md"
  start "$T/p.md" || return 1
  typ 'typed'
  sleep 2.8
  [[ "$(draft_count)" = 0 ]] || { echo "  기록이 꺼졌는데 초안을 씀"; return 1; }
  kill -KILL "$PID"; wait "$PID" 2>/dev/null
  [[ "$(hist_count)" = 0 ]] || { echo "  기록 수 $(hist_count)"; return 1; }
}

t_preedit_signal_during_wait() {   # INT-3 ②: 조합 확정을 기다리는 150ms 사이에 온 신호도 처리한다
  # 저장에 실패하는 파일이라 신호를 버리면 창이 남고(EXIT-10) 신호 종료(코드 2)가 되지 않는다.
  new_case preedit_signal
  printf 'ro' >"$T/p.md"
  local as=""
  if [[ "$(id -u)" = 0 ]]; then chmod 644 "$T/p.md"; as="setpriv --reuid=65534 --regid=65534 --clear-groups"; else chmod 444 "$T/p.md"; fi
  AS_USER="$as" start "$T/p.md" || return 1
  typ 'x'
  key ctrl+shift+u; typ 'ac0'
  xdotool key ctrl+Return; kill -TERM "$PID"
  wait_exit
  expect_rc 2 && expect_bytes "$T/p.md" 'ro' || return 1
  grep -aq '조합 확정 대기 중 신호' "$T/log" || { echo "  대기 중 신호 경로를 안 탐 (신호가 너무 늦었을 수 있음)"; return 1; }
  grep -q '"trigger":"signal"' "$(hist_latest)" || { echo "  기록 trigger: $(head -1 "$(hist_latest)")"; return 1; }
  [[ "$(hist_body "$(hist_latest)")" = 'rox' ]] || { echo "  기록 본문: $(hist_body "$(hist_latest)")"; return 1; }
}

t_std_fds_closed() {   # D32: fd 0·1·2가 닫힌 채 실행돼도 /dev/null로 채우고 정상 동작 (`lmp f 2>&-`)
  new_case std_fds
  printf 'f' >"$T/p.md"
  LMP_LOG="$T/log" HOME="$T/home" XDG_DATA_HOME="$T/data" XDG_RUNTIME_DIR="$T" G_MESSAGES_DEBUG=all \
    "$BIN" "$T/p.md" 0<&- 1>&- 2>&- &
  PID=$!
  WID=""
  local i
  for i in $(seq 100); do WID="$(xdotool search --onlyvisible --pid "$PID" 2>/dev/null | head -1)"; [[ -n "$WID" ]] && break; sleep 0.05; done
  [[ -n "$WID" ]] || { echo "  창이 뜨지 않음"; return 1; }
  for i in $(seq 100); do grep -aq '첫 프레임' "$T/log" 2>/dev/null && break; sleep 0.05; done
  xdotool windowfocus --sync "$WID"; sleep 0.3
  local fd0; fd0=$(readlink "/proc/$PID/fd/0")
  [[ "$fd0" = /dev/null ]] || { echo "  fd 0 = $fd0"; return 1; }
  for i in 1 2; do
    local t; t=$(readlink "/proc/$PID/fd/$i")
    [[ "$t" = /dev/null || "$t" = "$T/log" ]] || { echo "  fd $i = $t"; return 1; }
  done
  typ 'ds'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'fds' || return 1
  [[ "$(hist_body "$(hist_latest)")" = 'fds' ]] || { echo "  기록 본문 다름"; return 1; }
}

t_log_file_private() {   # INT-8: LMP_LOG 파일은 0600으로 만든다. 첫 프레임 로그에 exec 이후 시간(10ms 단위)이 있다
  new_case log_private
  printf 'x' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_quiet || return 1
  local m; m=$(stat -c %a "$T/log"); [[ "$m" = 600 ]] || { echo "  로그 파일 권한 $m"; return 1; }
  grep -aqE '첫 프레임: main 이후 [0-9]+\.[0-9]ms, exec 이후 [0-9]+ms \(10ms 단위\)' "$T/log" ||
    { echo "  첫 프레임 로그: $(grep -a '첫 프레임' "$T/log")"; return 1; }
  # 로그를 열 수 없으면(폴더) fd 1·2는 /dev/null: 호출한 쪽의 출력 파일을 물고 있지 않는다.
  mkdir "$T/logdir"
  LMP_LOG="$T/logdir" HOME="$T/home" XDG_DATA_HOME="$T/data" XDG_RUNTIME_DIR="$T" "$BIN" "$T/p.md" >"$T/stdout" 2>"$T/stderr" &
  PID=$!
  WID=""
  local i; for i in $(seq 100); do WID="$(xdotool search --onlyvisible --pid "$PID" 2>/dev/null | head -1)"; [[ -n "$WID" ]] && break; sleep 0.05; done
  [[ -n "$WID" ]] || { echo "  창이 뜨지 않음"; return 1; }
  local fd; for fd in 1 2; do
    [[ "$(readlink "/proc/$PID/fd/$fd")" = /dev/null ]] || { echo "  fd $fd = $(readlink "/proc/$PID/fd/$fd")"; return 1; }
  done
  sleep 0.5; xdotool windowfocus --sync "$WID"; sleep 0.3
  typ 'y'; key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'xy' && expect_quiet
}

t_write_fail_rollback() {   # D31: 덮는 도중 실패(파일 크기 한도) → 원본 바이트로 되돌림, 버리고 닫기는 원본 그대로 + 0
  # ulimit -f 64(KB)로 그보다 크게 쓰지 못하게 한다 (SIGXFSZ는 무시 → write가 EFBIG). 공간 확보(KEEP_SIZE)는
  # 통과하므로 앞 64KB를 덮은 뒤 실패하고, 원본(10KB)으로 되돌려야 한다. 70KB 문서는 Alt+↑(HIST-9)로 한 번에 넣는다
  # (키를 많이 치면 로그가 한도를 넘는다).
  new_case write_fail
  python3 -c "open('$T/p.md','w').write(('o' * 99 + '\n') * 100)"
  cp "$T/p.md" "$T/orig.md"
  seed_entry 10 1797390000000 saved false "$(python3 -c "print(('N' * 99 + '\n') * 700, end='')")" >/dev/null
  printf '#!/bin/bash\ntrap "" XFSZ\nulimit -f 64\nexec "$@"\n' >"$T/limit.sh"; chmod 755 "$T/limit.sh"
  AS_USER="$T/limit.sh" start "$T/p.md" || return 1
  key alt+Up
  grep -aq '기록 바로 불러오기: Some(0)' "$T/log" || { echo "  큰 문서를 넣지 못함"; return 1; }
  key ctrl+Return
  sleep 0.8
  alive || { echo "  저장 실패인데 창이 닫힘"; return 1; }
  grep -aq '덮는 도중 실패' "$T/log" || { echo "  덮는 도중 실패 경로가 아님: $(grep -a '저장 실패' "$T/log" | tail -1)"; return 1; }
  grep -aq '원본으로 되돌리기: Ok' "$T/log" || { echo "  되돌리지 않음"; return 1; }
  cmp -s "$T/p.md" "$T/orig.md" || { echo "  원본이 바뀜 (크기 $(stat -c %s "$T/p.md"))"; return 1; }
  key shift+Escape
  wait_exit
  expect_rc 0 && cmp -s "$T/p.md" "$T/orig.md" || { echo "  버린 뒤 원본 다름"; return 1; }
}

t_diskfull_untouched() {   # D31: 디스크가 가득 차면 공간 확보에서 실패 → 원본을 건드리지 않음 (root: 작은 tmpfs)
  [[ "$(id -u)" = 0 ]] || { echo "  (root가 아니어서 건너뜀)"; return 77; }
  new_case diskfull
  local sm="$T/small"; mkdir -p "$sm"
  mount -t tmpfs -o size=16k tmpfs "$sm" 2>/dev/null || { echo "  (tmpfs를 마운트하지 못해 건너뜀)"; return 77; }
  python3 -c "
s=('원본 프롬프트 줄입니다 ' * 200).encode()[:4090]
s=s.decode('utf-8','ignore').encode()
open('$sm/p.md','wb').write(s+b'.'*(4095-len(s))+b'\n')"
  head -c 12288 /dev/zero >"$sm/filler" 2>/dev/null
  cp "$sm/p.md" "$T/orig.md"
  start "$sm/p.md" || { umount "$sm"; return 1; }
  key ctrl+Home; typ 'NEWTEXT123'
  key ctrl+Return
  sleep 0.8
  local ok=1
  alive || { echo "  창이 닫힘"; ok=0; }
  cmp -s "$sm/p.md" "$T/orig.md" || { echo "  저장 실패 뒤 원본이 바뀜"; ok=0; }
  key shift+Escape
  wait_exit
  [[ "$RC" = 0 ]] || { echo "  종료 코드 $RC"; ok=0; }
  cmp -s "$sm/p.md" "$T/orig.md" || { echo "  버린 뒤 원본이 바뀜"; ok=0; }
  umount "$sm"
  [[ $ok = 1 ]]
}

t_signal_diskfull_draft() {   # D34 (최종 리뷰 H1): 디스크 가득 + SIGTERM → 원본 저장·기록 모두 실패 → 코드 2, 복구 초안은 남김 → 다음 실행이 "비정상 종료"로 복구
  [[ "$(id -u)" = 0 ]] || { echo "  (root가 아니어서 건너뜀)"; return 77; }
  command -v xclip >/dev/null || { echo "  (xclip이 없어 건너뜀)"; return 77; }
  new_case sigfull_draft
  local sm="$T/small"; mkdir -p "$sm"
  mount -t tmpfs -o size=64k tmpfs "$sm" 2>/dev/null || { echo "  (tmpfs를 마운트하지 못해 건너뜀)"; return 77; }
  # 대상 파일과 기록 폴더(XDG_DATA_HOME)가 모두 작은 tmpfs에 있다. 붙여 넣는 글은 한 페이지(4KB)보다 커서
  # 공간 확보(D31)가 실패하게 한다.
  printf 'orig\n' >"$sm/p.md"
  mkdir -p "$sm/data"
  python3 -c "print(('새로 붙여 넣은 긴 프롬프트 내용 ' * 300)[:2500], end='')" >"$T/clip.txt"
  { printf 'orig\n'; cat "$T/clip.txt"; } >"$T/expected"
  local dd="$sm/data/lmp/history/drafts" ok=1
  EXTRA_ENV="XDG_DATA_HOME=$sm/data" start "$sm/p.md" || { umount "$sm"; return 1; }
  key ctrl+End
  clip_xclip -i "$T/clip.txt"
  key ctrl+v
  clip_stop
  sleep 3   # 2초 무입력 → 복구 초안 (D30)
  [[ "$(ls "$dd"/*.draft 2>/dev/null | wc -l)" = 1 ]] || { echo "  초안이 없음"; ok=0; }
  head -c 200000 /dev/zero >"$sm/filler" 2>/dev/null   # 디스크를 가득 채운다
  kill -TERM "$PID"
  wait_exit
  [[ "$RC" = 2 ]] || { echo "  종료 코드 $RC (기대 2)"; ok=0; }
  expect_bytes "$sm/p.md" 'orig\n' || ok=0
  [[ "$(ls "$sm/data/lmp/history/"*.entry 2>/dev/null | wc -l)" = 0 ]] || { echo "  기록이 생김 (디스크가 가득 차지 않았나)"; ok=0; }
  local d; d=$(ls "$dd"/*.draft 2>/dev/null)
  [[ -n "$d" ]] && cmp -s <(tail -n +2 "$d") "$T/expected" || { echo "  종료 뒤 초안이 없거나 내용이 다름"; ok=0; }
  grep -aq '원본·기록 모두 남기지 못해 복구 초안을 남김' "$T/log" || { echo "  초안을 남긴 로그 없음"; ok=0; }
  # 공간을 비우고 다음 실행: 주인 없는 초안을 "비정상 종료" 기록으로 옮긴다.
  rm -f "$sm/filler"
  if [[ $ok = 1 ]]; then
    EXTRA_ENV="XDG_DATA_HOME=$sm/data" start "$sm/p.md" || { umount "$sm"; return 1; }
    sleep 0.5
    local e; e=$(ls "$sm/data/lmp/history/"*.entry 2>/dev/null)
    [[ "$(echo "$e" | grep -c .)" = 1 ]] || { echo "  복구한 기록 수: $(echo "$e" | grep -c .)"; ok=0; }
    [[ -n "$e" ]] && grep -q '"closed_by":"crashed"' "$e" || { echo "  닫은 방식이 비정상 종료가 아님"; ok=0; }
    [[ -n "$e" ]] && cmp -s <(tail -n +2 "$e") "$T/expected" || { echo "  복구한 본문 다름"; ok=0; }
    grep -aq '비정상 종료된 글 1개를 기록에 복구' "$T/log" || { echo "  복구 안내 없음"; ok=0; }
    key ctrl+Return
    wait_exit
    [[ "$RC" = 0 ]] || { echo "  두 번째 실행 종료 코드 $RC"; ok=0; }
  fi
  kill_case
  umount "$sm"
  [[ $ok = 1 ]]
}

# --- 4b단계: 이미지 (IMG-1~7, MD-12) ---------------------------------------

CLIP="${CLIP_OFFER:-$ROOT/target/release/examples/clip_offer}"
CLIP_PID=""
img_dir() { echo "$T/home/.cache/lmp/images"; }
img_files() { ls "$(img_dir)" 2>/dev/null | grep -v '^\.' ; }
# make_png 파일 가로 세로 [색]
make_png() { convert -size "$2x$3" "xc:${4:-#3584e4}" "$1" 2>/dev/null; }
# 클립보드에 올리고 그대로 둔다 (테스트 끝에 clip_stop). xclip은 형식 하나만, clip_offer는 여러 형식.
clip_xclip() { xclip -quiet -selection clipboard "$@" >/dev/null 2>&1 & CLIP_PID=$!; sleep 0.3; }
clip_multi() {
  [[ -x "$CLIP" ]] || { echo "  clip_offer가 없음 (cargo build --release --example clip_offer)"; return 1; }
  "$CLIP" "$@" >"$T/clip.out" 2>&1 & CLIP_PID=$!
  for _ in $(seq 60); do grep -q ready "$T/clip.out" 2>/dev/null && break; sleep 0.05; done
  sleep 0.2
}
# win_px <x> <y>: 창 안 한 점의 색 (rrggbb)
win_px() {
  import -window "$WID" "$T/px.png" 2>/dev/null
  python3 -c 'import sys; from PIL import Image; print("%02x%02x%02x" % Image.open(sys.argv[1]).convert("RGB").getpixel((int(sys.argv[2]), int(sys.argv[3]))))' "$T/px.png" "$1" "$2"
}
clip_stop() { [[ -n "$CLIP_PID" ]] && kill "$CLIP_PID" 2>/dev/null; wait "$CLIP_PID" 2>/dev/null; CLIP_PID=""; }
wait_log() { local i; for i in $(seq "${2:-60}"); do grep -aq -- "$1" "$T/log" 2>/dev/null && return 0; sleep 0.05; done; echo "  로그에 '$1' 없음"; return 1; }
# 저장된 문서가 이 줄을 갖는지
doc_has_line() { grep -qxF -- "$2" "$1" || { echo "  '$2' 줄 없음:"; sed 's/^/    | /' "$1"; return 1; }; }

t_image_paste() {   # IMG-1·2·6: 클립보드 그림 → PNG 저장(0700/0600) + 커서 자리 링크 + 안내 줄
  new_case image_paste
  printf '설정 화면이 잘려 보여.\n' >"$T/p.md"
  make_png "$T/clip.png" 390 844 || { echo "  convert 실패"; return 1; }
  start "$T/p.md" || return 1
  clip_xclip -t image/png -i "$T/clip.png"
  key ctrl+v
  wait_log '이미지 링크 넣음' || { clip_stop; return 1; }
  clip_stop
  local f; f=$(img_files)
  [[ $(echo "$f" | wc -l) = 1 && "$f" =~ ^[0-9]{8}-[0-9]{6}-[0-9a-f]{4}\.png$ ]] || { echo "  파일 이름: $f"; return 1; }
  local m; m=$(stat -c %a "$(img_dir)"); [[ "$m" = 700 ]] || { echo "  폴더 권한 $m"; return 1; }
  m=$(stat -c %a "$(img_dir)/$f"); [[ "$m" = 600 ]] || { echo "  파일 권한 $m"; return 1; }
  python3 - "$(img_dir)/$f" "$T/clip.png" <<'PY' || { echo "  저장한 그림이 다름"; return 1; }
import sys
from PIL import Image
a, b = (Image.open(p).convert("RGBA") for p in sys.argv[1:3])
sys.exit(0 if a.size == b.size and a.tobytes() == b.tobytes() else 1)
PY
  grep -aq '안내 줄 알림: 이미지를 저장하고 링크를 넣었어요 · 390×844 · ' "$T/log" || { echo "  안내 줄 알림 없음"; grep -a '알림' "$T/log"; return 1; }
  grep -aq '안내 줄 상태: notice' "$T/log" || { echo "  안내 줄 상태가 바뀌지 않음"; return 1; }
  shot image_paste
  # 알림이 보이는 동안 이미지 버튼 강조 (시안 ImagePaste: #e3edfb 바탕).
  local c; c=$(win_px $((IMG_BTN_X - 12)) "$BAR_Y")
  [[ "$c" = e3edfb ]] || { echo "  이미지 버튼 강조 없음 ($c)"; return 1; }
  # 몇 초 뒤 기본 상태로.
  sleep 4.3
  grep -a '안내 줄 상태' "$T/log" | tail -1 | grep -q 'default' || { echo "  알림이 사라지지 않음"; return 1; }
  c=$(win_px $((IMG_BTN_X - 12)) "$BAR_Y")
  [[ "$c" = f6f6f8 ]] || { echo "  알림이 사라진 뒤에도 버튼 색 $c"; return 1; }
  key Return
  typ 'next'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_quiet || return 1
  expect_bytes "$T/p.md" "설정 화면이 잘려 보여.\n![이미지 1]($(img_dir)/$f)\nnext" || return 1
  # 두 번째 붙여넣기는 순번 2 (IMG-2 N).
  start "$T/p.md" || return 1
  clip_xclip -t image/png -i "$T/clip.png"
  key ctrl+End ctrl+v
  wait_log '이미지 링크 넣음' || { clip_stop; return 1; }
  clip_stop
  key ctrl+Return; wait_exit
  tail -1 "$T/p.md" | grep -q '^!\[이미지 2\](/' || { echo "  두 번째 순번:"; tail -2 "$T/p.md"; return 1; }
}

t_image_name_local_time() {   # IMG-2: 파일 이름의 시각은 지역 시각 (TZ를 따름)
  new_case image_local_time
  printf 'x' >"$T/p.md"
  make_png "$T/clip.png" 20 20 || { echo "  convert 실패"; return 1; }
  local before after
  before=$(TZ=KST-9 date +%Y%m%d-%H)
  EXTRA_ENV="TZ=KST-9" start "$T/p.md" || return 1
  clip_xclip -t image/png -i "$T/clip.png"
  key ctrl+v
  wait_log '이미지 링크 넣음' || { clip_stop; return 1; }
  clip_stop
  key ctrl+Return; wait_exit
  expect_rc 0 || return 1
  after=$(TZ=KST-9 date +%Y%m%d-%H)
  local f; f=$(img_files)
  [[ "${f:0:11}" = "$before" || "${f:0:11}" = "$after" ]] || { echo "  파일 이름 $f (KST $before~$after, UTC $(date -u +%Y%m%d-%H))"; return 1; }
}

t_image_paste_text_first() {   # IMG-1: 글자와 그림이 같이 있으면 글자 (오피스 표 복사)
  new_case image_text_first
  printf 'x' >"$T/p.md"
  make_png "$T/clip.png" 20 20 || return 1
  start "$T/p.md" || return 1
  clip_multi --text '표 글자' --png "$T/clip.png" || return 1
  key ctrl+v
  sleep 0.5
  clip_stop
  grep -aq '붙여넣기 형식: .*글자 true, 그림 true' "$T/log" || { echo "  두 형식이 같이 오지 않음:"; grep -a '붙여넣기 형식' "$T/log"; return 1; }
  [[ -z "$(img_files)" ]] || { echo "  이미지를 저장함: $(img_files)"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'x표 글자'
}

t_image_paste_uri_list() {   # IMG-3, FILE-1: 복사한 이미지 파일 → 이미지 폴더로 복사 + 링크, 텍스트 파일은 내용(차례대로), 둘 다 아니면 거절
  new_case image_uri
  printf '' >"$T/p.md"
  mkdir -p "$T/src dir"
  convert -size 64x48 xc:red "$T/src dir/사진 1.jpg" || return 1
  printf 'hello' >"$T/src dir/notes.txt"
  printf 'bin\0ary' >"$T/src dir/data.bin"
  start "$T/p.md" || return 1
  # 이미지 + 텍스트 파일: 놓은 차례대로 (FILE-2).
  clip_xclip -t text/uri-list -i <(printf 'file://%s\r\nfile://%s\r\n' "$(python3 -c 'import urllib.parse,sys;print(urllib.parse.quote(sys.argv[1]))' "$T/src dir/사진 1.jpg")" "$T/src%20dir/notes.txt")
  key ctrl+v
  wait_log '이미지 링크 넣음' || { clip_stop; return 1; }
  clip_stop
  local f; f=$(img_files)
  [[ $(echo "$f" | wc -l) = 1 && "$f" == *.jpg ]] || { echo "  복사한 파일: $f"; return 1; }
  cmp -s "$(img_dir)/$f" "$T/src dir/사진 1.jpg" || { echo "  복사한 내용이 다름"; return 1; }
  [[ "$(stat -c %a "$(img_dir)/$f")" = 600 ]] || { echo "  권한 $(stat -c %a "$(img_dir)/$f")"; return 1; }
  grep -aq '안내 줄 알림: 이미지 1개·파일 내용 1개를 넣었어요' "$T/log" || { echo "  안내:"; grep -a '알림' "$T/log"; return 1; }
  # 원본을 지워도 링크는 이미지 폴더를 가리킨다.
  rm "$T/src dir/사진 1.jpg"
  # 이미지도 텍스트도 아닌 파일만: 거절 안내 (경고 색), 아무것도 넣지 않음.
  clip_xclip -t text/uri-list -i <(printf 'file://%s\r\n' "$T/src%20dir/data.bin")
  key ctrl+v
  wait_log '안내 줄 알림: UTF-8 텍스트나 이미지(PNG·JPEG·GIF·WebP) 파일만 넣을 수 있어요 · data.bin' || { clip_stop; return 1; }
  clip_stop
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" "![이미지 1]($(img_dir)/$f)\n\`$T/src dir/notes.txt\`\n\`\`\`\nhello\n\`\`\`\n"
}

t_image_undo() {   # IMG-6: Ctrl+Z 한 번 = 링크만 지움 (앞서 친 글자·파일은 그대로, 뒤에 친 글자와 합치지 않음)
  new_case image_undo
  printf '앞\n' >"$T/p.md"
  make_png "$T/clip.png" 30 30 || return 1
  start "$T/p.md" || return 1
  typ 'abc'
  clip_xclip -t image/png -i "$T/clip.png"
  key ctrl+v
  wait_log '이미지 링크 넣음' || { clip_stop; return 1; }
  clip_stop
  key ctrl+z
  sleep 0.3
  grep -a '안내 줄 상태' "$T/log" | tail -1 | grep -q 'default' || { echo "  되돌린 뒤에도 알림이 남음"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '앞\nabc' || return 1
  # 붙여 넣은 바로 뒤에 친 글자는 따로 되돌린다 (GTK가 넣기와 합치지 않게).
  start "$T/p.md" || return 1
  clip_xclip -t image/png -i "$T/clip.png"
  key ctrl+v
  wait_log '이미지 링크 넣음' || { clip_stop; return 1; }
  clip_stop
  typ 'x'
  key ctrl+z
  key ctrl+Return; wait_exit
  expect_rc 0 || return 1
  tail -1 "$T/p.md" | grep -q '^!\[이미지 1\](/.*\.png)$' || { echo "  첫 Ctrl+Z가 링크까지 지움:"; cat "$T/p.md"; return 1; }
  [[ -n "$(img_files)" ]] || { echo "  파일까지 지워짐 (IMG-7 정리 때 지울 것)"; return 1; }
}

t_image_thumbnail() {   # IMG-5, MD-12: 커서 밖 썸네일(자리·접기), 커서 줄은 원문 링크, 썸네일 클릭 → 그 줄
  new_case image_thumb
  make_png "$T/a.png" 1280 720 || return 1
  printf "첫 줄\n![이미지 1](%s)\n끝" "$T/a.png" >"$T/p.md"
  cp "$T/p.md" "$T/orig.md"
  export LMP_LOG_TAGS=1
  start "$T/p.md" || return 1
  wait_log '썸네일 반영' || return 1
  sleep 0.2
  local t; t=$(tags_at 1:0)
  [[ "$t" == *lmp-Hidden* && "$t" == *lmp-Collapse* && "$t" == *lmp-blockh-* ]] || { echo "  커서 밖 이미지 줄이 썸네일 상태가 아님: $t"; return 1; }
  local h; h=$(echo "$t" | grep -o 'lmp-blockh-[0-9]*' | grep -o '[0-9]*$')
  [[ "$h" -ge 110 && "$h" -le 124 ]] || { echo "  썸네일 자리 높이 $h"; return 1; }
  grep -aq "썸네일: $T/a.png 1280×720 Png" "$T/log" || { echo "  디코딩 로그 없음"; return 1; }
  # 디코딩은 첫 프레임 뒤에 시작 (NFR-2).
  local nf nd; nf=$(grep -an '첫 프레임' "$T/log" | head -1 | cut -d: -f1); nd=$(grep -an '썸네일 디코딩 시작' "$T/log" | head -1 | cut -d: -f1)
  [[ -n "$nf" && -n "$nd" && "$nd" -gt "$nf" ]] || { echo "  디코딩이 첫 프레임 전에 시작함 ($nf / $nd)"; return 1; }
  shot image_thumb
  # 위로 한 줄 → 이미지 줄 = 원문 링크 (기호 색, 숨김 없음).
  key Up
  t=$(tags_at 1:0)
  [[ "$t" == *lmp-Syntax* && "$t" != *lmp-Hidden* && "$t" != *lmp-blockh-* ]] || { echo "  커서 줄이 원문 링크가 아님: $t"; return 1; }
  shot image_raw
  key Up      # 첫 줄 → 다시 썸네일
  t=$(tags_at 1:0)
  [[ "$t" == *lmp-blockh-* ]] || { echo "  나왔는데 썸네일로 돌아가지 않음: $t"; return 1; }
  # 썸네일 클릭 → 그 줄 처음으로 커서 (MD-R6). 첫 줄 아래 썸네일 가운데쯤.
  click_at 80 128
  grep -aq '블록 클릭 → 1:0' "$T/log" || { echo "  썸네일 클릭이 그 줄로 가지 않음"; grep -a '블록 클릭' "$T/log"; return 1; }
  t=$(tags_at 1:0)
  [[ "$t" == *lmp-Syntax* && "$t" != *lmp-blockh-* ]] || { echo "  클릭 뒤 원문이 아님: $t"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0 && cmp -s "$T/p.md" "$T/orig.md" || { echo "  바이트가 바뀜"; return 1; }
}

t_image_missing() {   # IMG-5: 파일이 없거나 못 읽으면 원문 링크 + "이미지를 찾을 수 없음"
  new_case image_missing
  printf 'not an image' >"$T/bad.png"
  printf "글\n![없음](%s)\n![깨짐](%s)\n끝" "$T/none.png" "$T/bad.png" >"$T/p.md"
  export LMP_LOG_TAGS=1
  start "$T/p.md" || return 1
  wait_log "썸네일 없음: $T/bad.png" || return 1
  sleep 0.3
  local l t
  for l in 1 2; do
    t=$(tags_at $l:0)
    [[ "$t" == *lmp-img-note* && "$t" == *lmp-Syntax* && "$t" != *lmp-Hidden* && "$t" != *lmp-blockh-* ]] || { echo "  줄 $l이 원문 + 안내가 아님: $t"; return 1; }
  done
  shot image_missing
  # 나중에 파일이 생기면 (다시 확인 간격 3초 뒤 그 줄을 다시 칠할 때) 썸네일.
  make_png "$T/none.png" 40 30 || return 1
  sleep 3.2
  key ctrl+Home Down Down Down   # 줄 1을 지나가며 다시 칠하게
  key ctrl+End
  wait_log "썸네일: $T/none.png 40×30" 80 || return 1
  sleep 0.3
  t=$(tags_at 1:0)
  [[ "$t" == *lmp-blockh-* && "$t" != *lmp-img-note* ]] || { echo "  생긴 파일이 썸네일로 바뀌지 않음: $t"; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0
}

t_image_cleanup() {   # IMG-7: 보관 기간이 지난 이미지 삭제, 고정 기록·현재 문서가 참조하는 것과 최근 것은 남김
  new_case image_cleanup
  mkdir -p "$(img_dir)"; chmod 700 "$(img_dir)"
  local D; D=$(img_dir)
  local f
  for f in 20261101-000000-0001.png 20261101-000000-0002.png 20261101-000000-0003.jpg 20261215-000000-0004.png; do printf 'x' >"$D/$f"; done
  printf 'x' >"$D/notes.txt"
  # 고정 기록: lmp로 한 번 남긴 뒤 머리줄 pinned를 true로.
  printf '고정할 글 ![a](%s)\n' "$D/20261101-000000-0002.png" >"$T/old.md"
  start "$T/old.md" || return 1
  key ctrl+Return; wait_exit; expect_rc 0 || return 1
  local e; e=$(hist_latest)
  sed -i '1s/"pinned":false/"pinned":true/' "$e"
  grep -q '"pinned":true' "$e" || { echo "  고정 기록을 만들지 못함"; return 1; }
  # 고정 안 한 기록이 참조하는 것은 지운다 (0001).
  touch -d '10 days ago' "$D/20261101-000000-0001.png" "$D/20261101-000000-0002.png" "$D/20261101-000000-0003.jpg" "$D/notes.txt"
  printf '지금 문서 ![b](%s)\n' "$D/20261101-000000-0003.jpg" >"$T/p.md"
  start "$T/p.md" || return 1
  wait_log '이미지 정리 (보관 7일)' || return 1
  grep -aq 'removed: 1, kept_protected: 2, kept_recent: 1' "$T/log" || { echo "  정리 결과:"; grep -a '이미지 정리' "$T/log" | tail -1; return 1; }
  local nf nc; nf=$(grep -an '첫 프레임' "$T/log" | tail -1 | cut -d: -f1); nc=$(grep -an '이미지 정리' "$T/log" | tail -1 | cut -d: -f1)
  [[ "$nc" -gt "$nf" ]] || { echo "  정리가 첫 프레임 전에 돌았음"; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0 || return 1
  [[ ! -e "$D/20261101-000000-0001.png" ]] || { echo "  오래된 이미지가 남음"; return 1; }
  for f in 20261101-000000-0002.png 20261101-000000-0003.jpg 20261215-000000-0004.png notes.txt; do
    [[ -e "$D/$f" ]] || { echo "  $f가 지워짐"; return 1; }
  done
  # 보관 기간 설정 (30일)이면 아무것도 지우지 않는다.
  touch -d '10 days ago' "$D/20261215-000000-0004.png"
  write_config <<'EOF'
[images]
keep_days = 30
EOF
  printf 'x' >"$T/q.md"
  start "$T/q.md" || return 1
  wait_log '이미지 정리 (보관 30일): Ok(CleanupReport { removed: 0' || return 1
  key ctrl+Return; wait_exit; expect_rc 0
}

t_image_button_dialog() {   # IMG-4: 이미지 버튼 → 파일 선택 창 → 고른 파일을 복사해 링크 (포털 없음: GTK 자체 대화상자)
  new_case image_dialog
  printf '' >"$T/p.md"
  make_png "$T/pick.png" 50 40 || return 1
  start "$T/p.md" || return 1
  xdotool mousemove --window "$WID" "$IMG_BTN_X" "$BAR_Y" click 1
  wait_log '파일 선택 창 열기' || return 1
  local dw=""; for _ in $(seq 60); do dw=$(xdotool search --onlyvisible --pid "$PID" 2>/dev/null | grep -v "^$WID$" | head -1); [[ -n "$dw" ]] && break; sleep 0.1; done
  [[ -n "$dw" ]] || { echo "  파일 선택 창이 뜨지 않음"; return 1; }
  sleep 0.8
  # 한 번에 안 되면 다시 (파일 선택 창의 경로 칸이 늦게 준비될 수 있다).
  local try
  for try in 1 2 3; do
    xdotool windowfocus --sync "$dw" 2>/dev/null; sleep 0.2
    # 경로는 붙여 넣는다 (한 글자씩 치면 자동 완성이 글자 사이에 끼어든다).
    clip_stop; clip_xclip -i <(printf '%s' "$T/pick.png")
    key ctrl+l ctrl+a ctrl+v; sleep 0.6
    key End
    shot image_dialog
    key Return
    for _ in $(seq 40); do grep -aq '이미지 링크 넣음' "$T/log" && break 2; sleep 0.05; done
  done
  clip_stop
  wait_log '이미지 링크 넣음' 20 || return 1
  sleep 0.2
  xdotool windowfocus --sync "$WID" 2>/dev/null; sleep 0.2
  key ctrl+Return; wait_exit
  local f; f=$(img_files)
  [[ "$f" == *.png ]] || { echo "  복사한 파일: $f"; return 1; }
  expect_rc 0 && expect_bytes "$T/p.md" "![이미지 1]($(img_dir)/$f)"
}

# drag_file [--shift] 파일...: 화면 왼쪽 위 drag_source 창에서 끌어 lmp 창 (DROP_X, DROP_Y)(기본 300, 65 = 첫 줄 끝 근처)에 놓는다.
# --shift: Shift를 누른 채 놓는다 (FILE-3 반대 방식).
drag_file() {
  local DS="${DRAG_SOURCE:-$ROOT/target/release/examples/drag_source}" shift_key=""
  [[ "${1:-}" = --shift ]] && { shift_key=1; shift; }
  local g; g=$(win_geom "$WID"); local wx wy; read -r wx wy _ _ <<<"$g"
  local tx=$(( wx + ${DROP_X:-300} )) ty=$(( wy + ${DROP_Y:-65} ))
  "$DS" "$@" >"$T/ds.out" 2>/dev/null & local sp=$!
  for _ in $(seq 60); do grep -q ready "$T/ds.out" 2>/dev/null && break; sleep 0.1; done
  local sw; sw=$(xdotool search --onlyvisible --pid "$sp" | head -1)
  xdotool windowmove "$sw" 0 0; sleep 0.3
  xdotool mousemove 100 60 mousedown 1; sleep 0.2
  local i; for i in 1 2 3 4 5 6 7 8; do xdotool mousemove $(( 100 + (tx - 100) * i / 8 )) $(( 60 + (ty - 60) * i / 8 )); sleep 0.08; done
  sleep 0.3; xdotool mousemove "$tx" "$ty"; sleep 0.3
  [[ -n "$shift_key" ]] && { xdotool keydown shift; sleep 0.3; }
  xdotool mouseup 1; sleep 0.8
  [[ -n "$shift_key" ]] && xdotool keyup shift
  kill "$sp" 2>/dev/null; wait "$sp" 2>/dev/null
}

t_image_drop() {   # IMG-3: 파일을 끌어다 놓으면 이미지 폴더로 복사 + 놓은 자리에 링크, 이미지도 텍스트도 아니면 거절
  new_case image_drop
  local DS="${DRAG_SOURCE:-$ROOT/target/release/examples/drag_source}"
  [[ -x "$DS" ]] || { echo "  drag_source가 없음 (cargo build --release --example drag_source)"; return 1; }
  printf '앞 줄\n뒤 줄' >"$T/p.md"
  make_png "$T/d.png" 64 48 || return 1
  printf 'bin\0ary' >"$T/n.bin"
  start "$T/p.md" || return 1
  drag_file "$T/d.png"
  wait_log '이미지 링크 넣음' || return 1
  grep -aq '끌어다 놓기: 파일 1개' "$T/log" || return 1
  local f; f=$(img_files)
  [[ "$f" == *.png ]] && cmp -s "$(img_dir)/$f" "$T/d.png" || { echo "  복사한 파일: $f"; return 1; }
  drag_file "$T/n.bin"
  wait_log '안내 줄 알림: UTF-8 텍스트나 이미지' || return 1
  [[ $(img_files | wc -l) = 1 ]] || { echo "  이미지가 아닌 파일을 복사함"; return 1; }
  xdotool windowfocus --sync "$WID"; sleep 0.2
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" "앞 줄\n![이미지 1]($(img_dir)/$f)\n뒤 줄"
}

# --- F2: 화면·표 수정 ---------------------------------------------------------

# 마지막 "블록 클릭" 로그의 "줄:바이트".
last_hit() { grep -a '블록 클릭 → ' "$T/log" | tail -1 | sed 's/.*블록 클릭 → //'; }

t_table_indent_first_line() {   # 치명 결함: 원문 표 첫 줄 앞에 공백을 넣어도 칸 맞춤 캐시가 밀린 위치를 쓰지 않는다 (NFR-8)
  # 격자 편집(TBL-5)에서는 줄 맨 앞에 커서를 둘 수 없으므로, 커서가 들어가도 원문으로 보이는 리스트 항목 안 표로 본다.
  new_case table_indent
  printf -- '- | 가나 | b |\n  |---|---|\n  | 가나다라 | c |\n\n소중한 글 끝' >"$T/p.md"
  export LMP_LOG_TAGS=1
  start "$T/p.md" || return 1
  key ctrl+End; typ 'XYZ'
  key ctrl+Home          # 표 첫 줄 맨 앞 → 원문 + 칸 맞춤
  sleep 0.3
  grep -a '태그 ' "$T/log" | tail -1 | grep -q 'lmp-pad-' || { echo "  리스트 항목 안 표가 원문(칸 맞춤)이 아님"; return 1; }
  grep -aq '격자 편집: 줄' "$T/log" && { echo "  리스트 항목 안 표를 격자로 편집함"; return 1; }
  key space; sleep 0.3
  key space; sleep 0.3
  typ '>'; key space; sleep 0.3   # 인용 표로 바뀜
  key BackSpace BackSpace BackSpace BackSpace; sleep 0.3
  alive || { wait "$PID"; echo "  죽음 (rc=$?)"; return 1; }
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_quiet && expect_no_midchar || return 1
  expect_bytes "$T/p.md" '- | 가나 | b |\n  |---|---|\n  | 가나다라 | c |\n\n소중한 글 끝XYZ'
}

TWIN_DOC='  | 가 | b |\n|---|---|\n| 가나다라 | c |\n\n| 가 | b |\n|---|---|\n| 가나다라 | c |\n\n끝'

t_table_twin_prefix() {   # 치명 결함: 접두(첫 줄 들여쓰기)만 다른 같은 표 두 개 — 둘 사이를 오가고 격자를 눌러도 각자의 위치 (MD-R6, TBL-3)
  new_case table_twin
  printf -- "$TWIN_DOC" >"$T/p.md"
  export LMP_LOG_LINE_Y=0,4
  start "$T/p.md" || return 1
  key ctrl+End; typ 'XYZ'
  # 줄 이동으로 둘째 표(원문 + 칸 맞춤) → 첫째 표 → 다시 둘째 표.
  key Up Up; sleep 0.2; key Up Up Up Up; sleep 0.2; key Down Down Down Down; sleep 0.2
  key ctrl+End; sleep 0.3
  # 격자 클릭: 첫 행 첫 칸 '가' 왼쪽 (셀 글자는 창 x 38부터).
  local y; y=$(line_y 4)
  [[ -n "$y" && "$y" != "?" ]] || { echo "  둘째 표 위치 로그 없음"; return 1; }
  click_at 40 $(( WIN_Y0 + y + 13 ))
  [[ "$(last_hit)" = 4:2 ]] || { echo "  둘째 표 클릭 → $(last_hit) (기대 4:2)"; return 1; }
  typ 'Y'
  key ctrl+End; sleep 0.3
  # 표가 원문↔격자로 바뀔 때 커서 줄을 화면에 고정하느라(restore_anchor) 스크롤이 내려가 있을 수 있다
  # (키가 한 프레임에 몇 개 들어가는지에 따라 달라짐). 휠로 맨 위로 올린 뒤 잰다.
  xdotool mousemove --window "$WID" 300 150 click --repeat 6 --delay 30 4; sleep 0.4
  y=$(line_y 0)
  (( y >= 0 )) || { echo "  휠로 올려도 첫째 표가 화면 밖 (y=$y)"; return 1; }
  click_at 40 $(( WIN_Y0 + y + 13 ))
  [[ "$(last_hit)" = 0:4 ]] || { echo "  첫째 표 클릭 → $(last_hit) (기대 0:4)"; return 1; }
  typ 'Z'
  alive || { wait "$PID"; echo "  죽음 (rc=$?)"; return 1; }
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_quiet && expect_no_midchar || return 1
  expect_bytes "$T/p.md" '  | Z가 | b |\n|---|---|\n| 가나다라 | c |\n\n| Y가 | b |\n|---|---|\n| 가나다라 | c |\n\n끝XYZ'
}

t_table_quoted() {   # 치명 결함: `>` 인용 안 표 — 격자 클릭 위치, 원문 칸 맞춤, 바로 뒤 같은 표(인용 아님)와 섞이지 않음
  new_case table_quoted
  printf '> | 가 | b |\n> |---|---|\n> | 가나다라 | c |\n\n| 가 | b |\n|---|---|\n| 가나다라 | c |\n\n끝' >"$T/p.md"
  export LMP_LOG_LINE_Y=0,4
  start "$T/p.md" || return 1
  key ctrl+End; sleep 0.3
  local y x hit ok=""
  y=$(line_y 0)
  [[ -n "$y" && "$y" != "?" ]] || { echo "  인용 표 위치 로그 없음"; return 1; }
  # 인용 표는 왼쪽 여백만큼 오른쪽에 그려진다: 첫 칸 '가'를 찾을 때까지 오른쪽으로.
  for x in 40 48 56 64 72 80; do
    click_at "$x" $(( WIN_Y0 + y + 13 ))
    hit=$(last_hit)
    key ctrl+End; sleep 0.25; y=$(line_y 0)
    [[ "$hit" = 0:4 ]] && { ok=$x; break; }
    [[ "$hit" = 0:* ]] || { echo "  인용 표 클릭 → $hit"; return 1; }
  done
  [[ -n "$ok" ]] || { echo "  인용 표 첫 칸 '가'(0:4)에 닿지 않음 (마지막 $hit)"; return 1; }
  click_at "$ok" $(( WIN_Y0 + y + 13 ))
  typ 'Q'
  key Down Down Down Down; sleep 0.2   # 아래 표로 (원문 + 칸 맞춤)
  key Up Up Up Up; sleep 0.2
  key ctrl+End; sleep 0.3
  y=$(line_y 4)
  click_at 40 $(( WIN_Y0 + y + 13 ))
  [[ "$(last_hit)" = 4:2 ]] || { echo "  아래 표 클릭 → $(last_hit) (기대 4:2)"; return 1; }
  typ 'P'
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_quiet && expect_no_midchar || return 1
  expect_bytes "$T/p.md" '> | Q가 | b |\n> |---|---|\n> | 가나다라 | c |\n\n| P가 | b |\n|---|---|\n| 가나다라 | c |\n\n끝'
}

# 표 도구 막대(TBL-8) 버튼 가운데 "x y" (창 기준): 막대를 놓은 뒤 남는 마지막 '표 도구 막대 버튼' 로그.
tb_btn() {
  grep -a '표 도구 막대 버튼' "$T/log" | tail -1 | grep -o "$1=[0-9-]*,[0-9-]*" | head -1 | cut -d= -f2 | tr ',' ' '
}
# wait_log_count <말> <N>: 로그에 그 말이 N번 이상 나올 때까지 기다린다 (3초).
wait_log_count() {
  local i n
  for i in $(seq 60); do
    n=$(grep -ac -- "$1" "$T/log" 2>/dev/null); (( ${n:-0} >= $2 )) && return 0
    sleep 0.05
  done
  echo "  로그에 '$1'이 $2번 없음 (${n:-0}번)"; return 1
}
# tb_click <버튼 이름> <로그에 기다릴 말>: 막대 버튼을 누르고 그 동작 로그를 기다린다.
tb_click() {
  local p n; n=$(grep -ac "표 도구 $2" "$T/log" 2>/dev/null)
  p=$(tb_btn "$1")
  [[ -n "$p" ]] || { echo "  표 도구 막대 버튼 $1 자리 없음"; return 1; }
  # shellcheck disable=SC2086
  click_at $p
  for _ in $(seq 60); do
    (( $(grep -ac "표 도구 $2" "$T/log") > n )) && { sleep 0.3; return 0; }
    sleep 0.05
  done
  echo "  '$1'($p)를 눌렀는데 '표 도구 $2' 로그 없음"; return 1
}

t_table_insert_button() {   # TBL-6: 상단 바 표 버튼 → 격자 선택기(화살표·Enter, 마우스) → 커서 줄 뒤에 빈 표 (앞뒤 빈 줄), 커서는 첫 머리글 칸
  new_case table_insert_button
  printf '앞 글\n뒤 글\n' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+Home
  click_at "$TABLE_BTN_X" "$BAR_Y"; wait_log '표 넣기 창 열기' || return 1
  key Left Up                       # 처음 3열 × 머리글 + 2행 → 2열 × 머리글 + 1행 (Up은 머리글 줄까지 가지 않는다)
  wait_log '표 넣기 격자: 2열 × 머리글 + 2행' || return 1
  key Up
  wait_log '표 넣기 격자: 2열 × 머리글 + 1행' || return 1
  key Return
  wait_log '표 넣기: 열 2 행 1' || return 1
  wait_log '격자 편집: 줄 2 칸 (0, 0) ""' || return 1   # 넣은 표는 격자 그대로, 커서는 첫 머리글 칸
  typ '이름'; key Tab; typ 'b'
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet || return 1
  expect_bytes "$T/p.md" '앞 글\n\n| 이름 | b |\n| --- | --- |\n|  |  |\n\n뒤 글\n' || return 1
  # 문서 끝 빈 줄(CRLF 문서): 그 줄 자리에 넣고 줄바꿈으로 끝나는 것은 그대로. 지난번에 고른 크기를 기억하지 않는 새 창은 3×2.
  printf '글\r\n' >"$T/p.md"
  start "$T/p.md" || return 1
  click_at "$TABLE_BTN_X" "$BAR_Y"; wait_log '표 넣기 창 열기' || return 1
  click_at "$TABLE_BTN_X" "$BAR_Y"; wait_log '표 넣기 창 닫기' || return 1   # 다시 누르면 닫힘
  click_at "$TABLE_BTN_X" "$BAR_Y"; wait_log_count '표 넣기 창 열기' 2 || return 1
  key Escape                                     # Esc도 창만 닫고 편집 영역으로 (EXIT-3: 편집 창은 닫지 않음)
  wait_log_count '표 넣기 창 닫기' 2 || { echo "  Esc로 창이 닫히지 않음"; return 1; }
  click_at "$TABLE_BTN_X" "$BAR_Y"; wait_log_count '표 넣기 창 열기' 3 || return 1
  key Return; wait_log '표 넣기: 열 3 행 2' || return 1
  [[ $(grep -ac '표 넣기: 열 3 행 2' "$T/log") = 1 ]] || { echo "  두 번 넣음"; return 1; }
  typ 'h'
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet || return 1
  expect_bytes "$T/p.md" '글\r\n\r\n| h |  |  |\r\n| --- | --- | --- |\r\n|  |  |  |\r\n|  |  |  |\r\n' || return 1
  # 마우스: 칸 위로 가져가면 그 크기(머리글 줄도 본문 1행), 누르면 넣는다. 오른쪽·아래 끝 칸으로 가면 격자가 늘어난다.
  printf '글\n' >"$T/p.md"
  log_clean || return 1; rm -f "$T/log"
  start "$T/p.md" || return 1
  click_at "$TABLE_BTN_X" "$BAR_Y"; wait_log '표 넣기 격자 자리' || return 1
  local pw px py pitch
  pw=$(xdotool search --onlyvisible --pid "$PID" 2>/dev/null | grep -v "^$WID$" | head -1)
  [[ -n "$pw" ]] || { echo "  선택기 창(팝오버 표면)이 없음"; return 1; }
  read -r px py pitch < <(grep -a '표 넣기 격자 자리' "$T/log" | tail -1 | sed 's/.*자리: \([0-9-]*\),\([0-9-]*\) 칸 \([0-9]*\).*/\1 \2 \3/')
  [[ -n "$pitch" ]] || { echo "  격자 자리 로그를 읽지 못함"; return 1; }
  xdotool mousemove --window "$pw" $(( px + 7 * pitch + pitch / 2 - 2 )) $(( py + pitch / 2 - 2 )); sleep 0.2   # 맨 오른쪽(8열) 머리글 줄
  wait_log '표 넣기 격자: 8열 × 머리글 + 1행' || return 1
  xdotool mousemove --window "$pw" $(( px + 3 * pitch + pitch / 2 - 2 )) $(( py + 2 * pitch + pitch / 2 - 2 )); sleep 0.2
  wait_log '표 넣기 격자: 4열 × 머리글 + 2행' || return 1
  xdotool click 1
  wait_log '표 넣기: 열 4 행 2' || return 1
  wait_log '표 넣기 창 닫기' || return 1
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet || return 1
  expect_bytes "$T/p.md" '글\n\n|  |  |  |  |\n| --- | --- | --- | --- |\n|  |  |  |  |\n|  |  |  |  |\n'
}

t_table_insert_guard() {   # TBL-6: 코드 블록 안에서는 창을 열지 않고 알림, 기록 패널이 열려 있으면 알림, 넣은 표는 실행 취소 한 번에 지워짐
  new_case table_insert_guard
  printf '```\ncode\n```\n끝' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+Home Down
  click_at "$TABLE_BTN_X" "$BAR_Y"
  wait_log '코드 블록 안이라 창을 열지 않음' || return 1
  wait_log '안내 줄 알림: 코드 블록 안에는 표를 넣을 수 없어요' || return 1
  grep -aq '표 넣기 창 열기' "$T/log" && { echo "  코드 블록 안에서 창을 엶"; return 1; }
  key ctrl+r; wait_log '기록 패널 열기' || return 1
  click_at "$TABLE_BTN_X" "$BAR_Y"
  wait_log '안내 줄 알림: 기록 패널에서는 표를 넣을 수 없어요' || return 1
  key ctrl+r; sleep 0.3
  key ctrl+End
  click_at "$TABLE_BTN_X" "$BAR_Y"; wait_log '표 넣기 창 열기' || return 1
  key Return; wait_log '표 넣기: 열 3 행 2' || return 1
  key ctrl+z; sleep 0.2
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet || return 1
  expect_bytes "$T/p.md" '```\ncode\n```\n끝'
}

t_table_keys() {   # TBL-7: 표 안 Tab·Shift+Tab 칸 이동, 마지막 칸 Tab = 새 행, Enter = 아래에 새 행, 마지막 빈 행 Enter = 표 끝(빈 줄 뒤), 문서 맨 위 표 첫 칸 맨 앞 Enter = 표 위에 빈 줄
  new_case table_keys
  printf '| a | b |\n|---|---|\n| c | d |\n' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+Home Return        # 첫 머리글 칸 맨 앞: 표를 한 줄 아래로 (커서는 그 칸 그대로)
  wait_log '표: 맨 위 표 첫 칸 앞 Enter → 표 위에 빈 줄' || return 1
  key Tab; typ 'X'            # 머리글 둘째 칸 글자 끝
  key Tab; typ 'Y'            # 구분 줄은 건너뛰고 본문 첫 칸
  key shift+Tab; typ 'Z'      # 뒤로: 머리글 마지막 칸
  key Tab Tab Tab; typ 'e'    # 마지막 칸에서 Tab: 새 행 첫 칸
  wait_log '표: 마지막 칸에서 Tab → 새 행' || return 1
  key Return                  # 아래에 새 행
  wait_log '표: Enter → 새 행' || return 1
  key Return                  # 빈 마지막 행: 표 끝
  wait_log '표: 마지막 빈 행에서 Enter → 표 끝' || return 1
  typ '끝'
  key shift+Return; typ 'x'   # Shift+Enter는 그대로 줄바꿈 (표 밖)
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet || return 1
  expect_bytes "$T/p.md" '\n| a | bXZ |\n|---|---|\n| cY | d |\n| e |  |\n\n끝\nx\n' || return 1
  # 표 밖 Tab은 그대로 들여쓰기 (EDIT-6). 칸 안 선택 + Tab은 다음 칸 (숨긴 원문 줄을 들여쓰지 않음),
  # 표 밖까지 걸친 선택 + Tab은 들여쓰기. 맨 위 표가 아니면 첫 칸 맨 앞 Enter도 새 행.
  printf '글\n\n| a | b |\n|---|---|\n\n끝' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+End Home Tab       # "  끝"
  key ctrl+Home Down Down     # 첫 머리글 칸 (↓로 격자에 들어감)
  wait_log '표: ↓ 격자로 들어감 → 2:2' || return 1
  key shift+End Tab; typ 'X'  # "a" 고르고 Tab: 둘째 칸 끝에 X
  key shift+Tab Home Return   # 첫 칸 맨 앞 Enter: 맨 위 표가 아니므로 새 행
  wait_log '표: Enter → 새 행' || return 1
  key ctrl+a Tab
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet || return 1
  expect_bytes "$T/p.md" '  글\n\n  | a | bX |\n  |---|---|\n  |  |  |\n\n    끝'
}

t_table_toolbar() {   # TBL-8: 커서가 표 안이면 표 도구 막대 — 열·행 넣기·지우기, 실행 취소 한 번에 한 동작, 찾기 상자를 열면 숨김
  new_case table_toolbar
  printf '| a | b |\n|---|---|\n| c | d |\n\n끝' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+End
  grep -aq '표 도구 막대: 보임' "$T/log" && { echo "  표 밖인데 막대가 뜸"; return 1; }
  key ctrl+Home
  wait_log '표 도구 막대 버튼' || return 1
  shot table_toolbar
  tb_click 오른쪽에_열 '오른쪽에 열' || return 1; typ 'N'
  tb_click 아래에_행 '아래에 행' || return 1; typ 'R'
  tb_click 위에_행 '위에 행' || return 1; typ 'S'
  tb_click 행_지우기 '행 지우기' || return 1
  tb_click 열_지우기 '열 지우기' || return 1
  key ctrl+z; sleep 0.2       # 열 지우기만 되돌린다
  tb_click 왼쪽에_열 '왼쪽에 열' || return 1; typ 'L'
  key ctrl+f; wait_log '표 도구 막대: 숨김' || return 1
  key Escape; sleep 0.3
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet || return 1
  # 실행 취소는 커서도 열 지우기 전 자리(R 칸)로 되돌리므로 왼쪽에 넣은 열의 그 행 칸에 L이 들어간다.
  expect_bytes "$T/p.md" '|  | a | N | b |\n| --- |---| --- |---|\n| L | R |  |  |\n|  | c |  | d |\n\n끝'
}

t_table_preedit() {   # TBL-7·8 + D43 ③: 조합 중 표 안 Tab·Enter·막대 버튼 → 조합을 먼저 확정(칸에 들어감)한 뒤 이동·새 행
  new_case table_preedit
  printf '| a | b |\n|---|---|\n' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+Home Right   # 첫 칸으로 맞춘 커서 → 'a' 뒤 (격자 편집)
  key dead_acute; sleep 0.2
  key Tab
  wait_log '조합 중 표 키: "´" 먼저 확정' || return 1
  typ 'x'
  key dead_acute; sleep 0.2
  key Return
  wait_log '표: Enter → 새 행' || return 1
  typ 'y'
  wait_log '표 도구 막대 버튼' || return 1
  key dead_acute; sleep 0.2
  tb_click 오른쪽에_열 '오른쪽에 열' || return 1
  grep -aq '조합 중 표 도구: "´" 먼저 확정' "$T/log" || { echo "  막대 버튼이 조합을 먼저 확정하지 않음"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet || return 1
  expect_bytes "$T/p.md" '| a´ |  | bx´ |\n|---| --- |---|\n| y´ |  |  |\n' || return 1
  # 늦게 확정하는 입력기 (GNOME Wayland text-input 흉내, D43 ⑪): 확정이 칸에 한 번만 들어오고 그 뒤에 옮긴다.
  printf '| a | b |\n|---|---|\n' >"$T/p.md"
  log_clean || return 1; rm -f "$T/log"
  EXTRA_ENV="LMP_TEST_LATE_COMMIT_MS=80" start "$T/p.md" || return 1
  key ctrl+Home Right
  key dead_acute; sleep 0.2
  key Tab
  wait_log '조합 확정: 늦게 들어옴' || return 1
  grep -aq '입력기가 확정하지 않아 조합 문자열을 직접 넣음' "$T/log" && { echo "  늦은 확정이 왔는데 직접 넣음"; return 1; }
  typ 'x'
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet || return 1
  expect_bytes "$T/p.md" '| a´ | bx |\n|---|---|\n'
}

# ink_span <창 id> <파일>: 창 왼쪽 띠(x < 80)에서 머리 막대(45px)와 아래 상태 줄(40px)을 뺀 곳의 가장 위 글자와 가장 아래 글자
# (배경보다 어두운 점) 사이 px. 화면 위 여백으로 글 전체가 내려가도 그대로이고, 그 사이 줄이 높아지면 는다.
ink_span() {
  import -window "$1" "$2" 2>/dev/null
  python3 -c 'import sys; from PIL import Image
im = Image.open(sys.argv[1]).convert("L"); w, h = im.size
ys = [y for y in range(45, h - 40) if any(im.getpixel((x, y)) < 128 for x in range(min(80, w)))]
print(ys[-1] - ys[0] if ys else -1)' "$2"
}

t_table_grid_preedit() {   # D67: 격자 편집 중 조합 → 조합 글자까지 넣어 칸을 다시 재고(줄바꿈 없이 늘어남), 숨긴 원문 줄은 높아지지 않는다
  # ibus가 없어 GTK 기본 입력기의 유니코드 입력(Ctrl+Shift+U)으로 조합 상태를 만든다. 음절을 확정하며 다음 조합을 같은 때 보내는
  # 입력기(GNOME Wayland + ibus-hangul: 격자가 사라졌다)는 실기기에서 (docs/CHECKLIST.md C12).
  # 숨긴 줄 높이는 표 위 글(위)과 아래 글(끝) 사이로 잰다: 커서가 표에 들어가면 화면 위 여백이 붙어 글 전체가 내려갈 수 있다.
  new_case table_grid_preedit
  printf '위\n\n| a | b |\n|---|---|\n| c | d |\n\n끝\n' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+Home Down
  sleep 0.3
  local yi y0 y1; yi=$(ink_span "$WID" "$T/init.png")
  key Down
  wait_log '격자 편집: 줄 2 칸 (0, 0) "a"$' || return 1
  key Home
  sleep 0.3
  # 격자 편집 줄의 조합 글자 크기 태그(lmp-grid-ime)는 숨긴 줄 높이를 바꾸지 않는다.
  y0=$(ink_span "$WID" "$T/before.png")
  [[ "$yi" -gt 0 && "$yi" = "$y0" ]] || { echo "  격자 편집을 시작하자 표 위아래 글 사이가 바뀜: $yi → $y0"; return 1; }
  key ctrl+shift+u; typ 'ac00'
  # 조합 중에도 다시 칠한다: 조합 글자로 첫 열이 늘고, 행 높이(표 높이)는 그대로다.
  wait_log '격자 편집: 줄 2 칸 (0, 0) "a" 조합 "uac00" @0' || return 1
  sleep 0.3
  local g0 g1
  g0=$(grep -a '표 격자: 줄 2 ' "$T/log" | head -1 | sed 's/.*열 너비 \[\([0-9.]*\),.*높이 \([0-9]*\).*/\1 \2/')
  g1=$(grep -a '표 격자: 줄 2 ' "$T/log" | tail -1 | sed 's/.*열 너비 \[\([0-9.]*\),.*높이 \([0-9]*\).*/\1 \2/')
  awk -v a="$g0" -v b="$g1" 'BEGIN { split(a, x, " "); split(b, y, " "); exit !(y[1] > x[1] + 20 && y[2] == x[2]) }' \
    || { echo "  조합 중 격자 (열 너비 높이): 처음 $g0, 지금 $g1"; return 1; }
  # GTK 조합 글자(숨긴 줄 위)가 제 크기로 놓이지 않는다: 숨긴 줄이 높아지지 않아 아래 글(끝)이 내려가지 않는다.
  y1=$(ink_span "$WID" "$T/during.png")
  [[ "$y0" = "$y1" ]] || { echo "  조합 중 표 위아래 글 사이가 바뀜: $y0 → $y1"; return 1; }
  key space   # 확정 → '가'
  wait_log '격자 편집: 줄 2 칸 (0, 0) "가a"$' || return 1
  # 본문 칸도 같다.
  key Down End
  wait_log '격자 편집: 줄 4 칸 (1, 0) "c"$' || return 1
  key ctrl+shift+u; typ 'b098'
  wait_log '격자 편집: 줄 4 칸 (1, 0) "c" 조합 "ub098" @1' || return 1
  key space   # 확정 → '나'
  wait_log '격자 편집: 줄 4 칸 (1, 0) "c나"$' || return 1
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet || return 1
  expect_bytes "$T/p.md" '위\n\n| 가a | b |\n|---|---|\n| c나 | d |\n\n끝\n'
}

# area_color <그림> <x0> <y0> <x1> <y1>: 그 네모에서 가장 많은 색 (글자 뒤 바탕색).
area_color() {
  python3 -c 'import sys; from PIL import Image
im = Image.open(sys.argv[1]).convert("RGB").crop(tuple(map(int, sys.argv[2:])))
print("%02x%02x%02x" % max(im.getcolors(im.width * im.height))[1])' "$@"
}

t_table_code_bg() {   # MD-3·MD-8: 표 격자 안 인라인 코드도 본문과 같은 바탕색, 머리글 행에서도 머리글 배경과 구분된다 (밝은·어두운 테마)
  new_case table_code_bg
  printf '`mmmm` 본문\n\n| `head` | 설명 |\n|---|---|\n| `cccc` | 보통 |\n| 보통글자 | 글 |\n\n끝\n' >"$T/p.md"
  local theme y0 y2 y4 y5 body cell plain head headbg
  for theme in light dark; do
    EXTRA_ENV="LMP_LOG_LINE_Y=0,2,4,5" start --theme "$theme" "$T/p.md" || return 1
    key ctrl+End
    sleep 0.3
    y0=$(line_y 0); y2=$(line_y 2); y4=$(line_y 4); y5=$(line_y 5)
    import -window "$WID" "$T/$theme.png" 2>/dev/null
    [[ -n "${SHOT_DIR:-}" ]] && cp "$T/$theme.png" "$SHOT_DIR/table_code_bg_$theme.png"
    # 창 y = 39 + 줄 위치, 본문 글자 x = 25, 첫 칸 글자 x = 38 (네 글자 약 30px).
    body=$(area_color "$T/$theme.png" 26 $((39 + y0 + 5)) 50 $((39 + y0 + 16)))
    head=$(area_color "$T/$theme.png" 39 $((39 + y2 + 9)) 63 $((39 + y2 + 18)))
    headbg=$(area_color "$T/$theme.png" 27 $((39 + y2 + 9)) 36 $((39 + y2 + 18)))
    cell=$(area_color "$T/$theme.png" 39 $((39 + y4 + 9)) 63 $((39 + y4 + 18)))
    plain=$(area_color "$T/$theme.png" 39 $((39 + y5 + 9)) 63 $((39 + y5 + 18)))
    [[ "$body" != "$plain" && "$cell" = "$body" ]] || { echo "  $theme: 본문 코드 바탕 $body, 표 안 코드 바탕 $cell, 보통 칸 $plain"; return 1; }
    [[ "$head" != "$headbg" && "$head" != "$plain" ]] || { echo "  $theme: 머리글 코드 바탕 $head, 머리글 배경 $headbg, 보통 칸 $plain"; return 1; }
    key ctrl+Return; wait_exit
    expect_rc 0 && expect_quiet || return 1
  done
}

t_table_grid_edit() {   # TBL-5, INT-5: 격자 칸 편집 — 칸 글자 안 커서, 화살표 칸·행 넘기, 칸 경계 지우기 멈춤, `|` 이스케이프, Ctrl 단어, ↑·↓로 들고 남
  new_case table_grid_edit
  printf -- "$TABLE_DOC" >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+Home                      # 줄 맨 앞 → 첫 칸 글자 처음으로 맞춤
  wait_log '격자 편집: 커서를 칸 안으로 0:2' || return 1
  key End; typ '|x'                  # "환경\|x": 칸이 나뉘지 않음
  key Right; typ 'A'                 # 다음 칸 처음 → "A결과"
  key Down; typ 'B'                  # 아래 행 같은 칸, 같은 글자 수 → "재B현됨"
  key Home BackSpace                 # 칸 처음 Backspace: 아무것도 지우지 않음
  key End Delete                     # 칸 끝 Delete: 아무것도 지우지 않음
  key Home Left ctrl+BackSpace       # 앞 칸 끝으로 넘어가 단어 지우기 → "Chrome "
  typ '9'
  key Down shift+End; typ '4'        # 아래 행 같은 글자 수("Firefox " 뒤)부터 끝까지 골라 바꿈 → "Firefox 4"
  key Down                           # 마지막 행에서 ↓: 표 아래 줄로
  wait_log '표: 격자 아래로 나감' || return 1
  key Down; typ 'D'
  key Up Up                          # 빈 줄에서 ↑: 표 마지막 행, 같은 x 칸으로
  wait_log '표: ↑ 격자로 들어감 → 3:2' || return 1
  typ 'E'; key ctrl+z                # 실행 취소도 칸 글자만
  alive || { wait "$PID"; echo "  죽음 (rc=$?)"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_no_midchar || return 1
  expect_bytes "$T/p.md" '| 환경\\|x | A결과 |\n|:---|---:|\n| Chrome 9 | 재B현됨 |\n| Firefox 4 | **정상** |\n\nD끝'
}

t_table_grid_paste() {   # TBL-5: 격자 칸에 붙여넣기 — 줄바꿈·탭은 공백, `|`는 `\|` (칸이 나뉘지 않음), 실행 취소 한 번에 지워짐
  new_case table_grid_paste
  printf '| a | b |\n|---|---|\n| c | d |\n\n끝' >"$T/p.md"
  start "$T/p.md" || return 1
  printf 'x|y\nz\tw\n' >"$T/clip.txt"
  clip_xclip -t UTF8_STRING -i "$T/clip.txt"
  key ctrl+Home End                  # 머리글 첫 칸 'a' 뒤
  key ctrl+v
  wait_log '표: 칸에 붙여넣기 ' || { clip_stop; return 1; }
  sleep 0.3
  key Down ctrl+v                    # 본문 첫 칸 'c' 뒤
  wait_log_count '표: 칸에 붙여넣기' 2 || { clip_stop; return 1; }
  sleep 0.3
  key ctrl+z                         # 둘째 붙여넣기만 되돌림
  clip_stop
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet || return 1
  expect_bytes "$T/p.md" '| ax\\|y z w | b |\n|---|---|\n| c | d |\n\n끝'
}

t_table_grid_mouse() {   # TBL-5, MD-R6: 격자 칸 두 번 누르기 = 단어, 세 번 = 칸 글자, 끌기는 누른 칸 안에서 멈춤 — 친 글이 고른 것을 바꿈
  new_case table_grid_mouse
  printf -- "$TABLE_DOC" >"$T/p.md"
  export LMP_LOG_LINE_Y=0,2,3
  start "$T/p.md" || return 1
  local y0 y2 y3
  y0=$(line_y 0); y2=$(line_y 2); y3=$(line_y 3)
  [[ -n "$y0" && "$y0" != "?" && -n "$y3" && "$y3" != "?" ]] || { echo "  격자 위치 로그 없음"; return 1; }
  # 둘째 행 첫 칸 'Chrome' 위에서 두 번 → 단어
  xdotool mousemove --window "$WID" $(( WIN_X0 + 45 )) $(( WIN_Y0 + y2 + 13 )) click --repeat 2 --delay 60 1; sleep 0.3
  wait_log '격자 칸 고르기 (단어): 2:2..8' || return 1
  typ 'Edge'
  # 셋째 행 첫 칸 세 번 → 칸 글자 전체
  xdotool mousemove --window "$WID" $(( WIN_X0 + 45 )) $(( WIN_Y0 + y3 + 13 )) click --repeat 3 --delay 60 1; sleep 0.3
  wait_log '격자 칸 고르기 (칸): 3:2..13' || return 1
  typ 'Safari'
  # 머리글 첫 칸 글자 앞에서 눌러 표 아래까지 끌기 → 누른 칸 글자 끝에서 멈춤
  xdotool mousemove --window "$WID" $(( WIN_X0 + 35 )) $(( WIN_Y0 + y0 + 13 )) mousedown 1; sleep 0.2
  xdotool mousemove --window "$WID" $(( WIN_X0 + 200 )) $(( WIN_Y0 + y2 + 13 )); sleep 0.2
  xdotool mousemove --window "$WID" $(( WIN_X0 + 300 )) $(( WIN_Y0 + y3 + 90 )); sleep 0.2
  xdotool mouseup 1; sleep 0.3
  typ '장비'
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_no_midchar || return 1
  expect_bytes "$T/p.md" '| 장비 | 결과 |\n|:---|---:|\n| Edge 131 | 재현됨 |\n| Safari | **정상** |\n\n끝'
}

t_lone_cr_paste() {   # 결함: `\r`로 끝나는 글을 기존 `\n` 바로 앞에 붙여넣으면 GTK는 `\r`과 `\n`을 다른 줄로 둔다 (INT-6, NFR-8)
  new_case lone_cr_paste
  printf '가\n가나다\n**ab** 끝' >"$T/p.md"
  export LMP_LOG_TAGS=1
  start "$T/p.md" || return 1
  printf 'x\r' >"$T/clip.txt"
  clip_xclip -t UTF8_STRING -i "$T/clip.txt"
  key ctrl+Home End      # 첫 줄 끝 (`\n` 바로 앞)
  key ctrl+v
  sleep 0.4
  clip_stop
  alive || { wait "$PID"; echo "  붙여넣기 뒤 죽음 (rc=$?)"; return 1; }
  # 버퍼 줄: 0 "가x\r", 1 "\n", 2 "가나다", 3 "**ab** 끝" — 넷째 줄의 `**`가 렌더링되어 숨어 있어야 줄 번호가 맞다.
  key ctrl+Home Down Down End; typ '한'
  local t; t=$(tags_at 3:0)
  [[ "$t" == *lmp-Hidden* ]] || { echo "  3:0 태그: $t"; return 1; }
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_quiet && expect_no_midchar || return 1
  expect_bytes "$T/p.md" '가x\r\n가나다한\n**ab** 끝'
}

t_hist_search_preedit_enter() {   # HIST-3·5: 검색 창 조합 중 Enter는 입력기가 확정만 하고(넣지 않음), 조합이 없을 때 Enter가 넣기
  # ibus가 없어 GTK 기본 입력기의 유니코드 입력(Ctrl+Shift+U)으로 조합 상태를 만든다 (preview_preedit과 같은 방법).
  new_case hist_search_preedit
  seed_two
  seed_entry 30 1797392000000 saved false $'# 로그인 버그 수정\n세션 만료\n' >/dev/null
  printf '' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+r
  xdotool type -- "세"; sleep 0.3
  key ctrl+shift+u; typ 'c158'      # '션' 조합 중
  key Return                        # 조합 중 Enter → 입력기가 '션'으로 확정, 넣지 않음
  sleep 0.3
  grep -aq '기록 검색: 조합 중 Enter → 입력기' "$T/log" || { echo "  조합 중 Enter를 입력기에 넘기지 않음"; return 1; }
  [[ "$(panel_closed)" = 0 ]] || { echo "  조합 중 Enter에 패널이 닫힘 (넣기가 먼저 일어남)"; return 1; }
  grep -aq '기록 넣기' "$T/log" && { echo "  조합 중 Enter에 넣음"; return 1; }
  grep -a '기록 검색' "$T/log" | tail -1 | grep -q '"세션": 1/3' || { echo "  확정된 검색어가 아님:"; grep -a '기록 검색' "$T/log" | tail -2; return 1; }
  key Return                        # 조합이 없을 때 Enter = 넣기
  [[ "$(panel_closed)" = 1 ]] || { echo "  두 번째 Enter에 넣지 않음"; return 1; }
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" '# 로그인 버그 수정\n세션 만료\n'
}

t_hist_paste_in_panel() {   # IMG-1 + HIST-3: 패널이 열린 동안 Ctrl+V — 글자는 검색 창에, 그림만 있으면 숨은 문서에 넣지 않고 안내만
  new_case hist_paste_panel
  seed_two
  seed_entry 30 1797392000000 saved false $'# 로그인 버그 수정\n세션 만료\n' >/dev/null
  printf '문서\n' >"$T/p.md"
  make_png "$T/clip.png" 40 30 || { echo "  convert 실패"; return 1; }
  start "$T/p.md" || return 1
  key ctrl+End
  key ctrl+r
  clip_xclip -t image/png -i "$T/clip.png"
  key ctrl+v
  wait_log '안내 줄 알림: 기록 패널에서는 이미지를 넣을 수 없어요' || { clip_stop; return 1; }
  clip_stop
  sleep 0.3
  grep -aq '이미지 링크 넣음' "$T/log" && { echo "  숨은 문서에 이미지 링크를 넣음"; return 1; }
  [[ -z "$(img_files)" ]] || { echo "  이미지를 저장함: $(img_files)"; return 1; }
  [[ "$(panel_closed)" = 0 ]] || { echo "  패널이 닫힘"; return 1; }
  grep -a '기록 검색' "$T/log" | tail -1 | grep -q '"": 3/3' || { echo "  그림 바이트가 검색 창에 붙음:"; grep -a '기록 검색' "$T/log" | tail -1; return 1; }
  # 이미지 버튼도 패널이 열린 동안은 안내만 (파일 선택 창을 띄우지 않음).
  local n; n=$(grep -ac '안내 줄 알림: 기록 패널에서는' "$T/log")
  xdotool mousemove --window "$WID" "$IMG_BTN_X" "$BAR_Y" click 1; sleep 0.4
  [[ "$(grep -ac '안내 줄 알림: 기록 패널에서는' "$T/log")" -gt "$n" ]] || { echo "  이미지 버튼 안내 없음"; return 1; }
  grep -aq '파일 선택 창 열기' "$T/log" && { echo "  파일 선택 창을 띄움"; return 1; }
  # 글자는 검색 창에 붙는다.
  printf '세션' >"$T/clip.txt"
  clip_xclip -t UTF8_STRING -i "$T/clip.txt"
  key ctrl+v
  sleep 0.3
  clip_stop
  grep -a '기록 검색' "$T/log" | tail -1 | grep -q '"세션": 1/3' || { echo "  글자가 검색 창에 붙지 않음:"; grep -a '기록 검색' "$T/log" | tail -1; return 1; }
  key ctrl+r
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" '문서\n'
}

# 약 10MB 그림 (저장·클립보드 전송이 수백 ms 걸린다): 붙인 직후 닫기·패널·기록 바꾸기 (D33)
make_big_png() { convert -size 1920x1080 plasma:fractal "$1" 2>/dev/null; }

t_image_close_wait() {   # D33 (M1): 큰 그림을 붙이고 바로 Ctrl+Enter/신호 → 저장이 끝날 때까지 기다려 링크와 파일이 함께 남는다
  new_case image_close_wait
  make_big_png "$T/big.png" || { echo "  convert 실패"; return 1; }
  local how
  for how in save term; do
    rm -rf "$(img_dir)"
    printf '스크린샷을 보세요:\n' >"$T/p.md"
    start "$T/p.md" || return 1
    clip_xclip -t image/png -i "$T/big.png"
    if [[ $how = save ]]; then xdotool key ctrl+v ctrl+Return; else xdotool key ctrl+v; kill -TERM "$PID"; fi
    wait_exit 8
    clip_stop
    expect_rc 0 || return 1
    grep -aq '이미지 1개 저장을 기다림' "$T/log" || { echo "  ($how) 기다리지 않음 (저장이 너무 빨랐나?)"; return 1; }
    local f; f=$(img_files)
    [[ $(echo "$f" | wc -l) = 1 && -s "$(img_dir)/$f" ]] || { echo "  ($how) 이미지 파일: $f"; return 1; }
    expect_bytes "$T/p.md" "스크린샷을 보세요:\n![이미지 1]($(img_dir)/$f)" || return 1
    grep -q "\"images\":\[\"$(img_dir)/$f\"\]" "$(hist_latest)" || { echo "  ($how) 기록 메타데이터: $(head -1 "$(hist_latest)")"; return 1; }
  done
  # 버리고 닫기는 기다리지 않는다 (원본 그대로).
  printf 'orig\n' >"$T/p.md"
  start "$T/p.md" || return 1
  clip_xclip -t image/png -i "$T/big.png"
  xdotool key ctrl+v shift+Escape
  wait_exit 8
  clip_stop
  expect_rc 0 && expect_bytes "$T/p.md" 'orig\n'
}

t_image_panel_defer() {   # D33 (M3): 붙인 직후 기록 패널을 열면 끝난 저장의 링크는 숨은 문서가 아니라 패널을 닫을 때 넣는다
  new_case image_panel_defer
  make_big_png "$T/big.png" || { echo "  convert 실패"; return 1; }
  printf '본문\n' >"$T/p.md"
  start "$T/p.md" || return 1
  clip_xclip -t image/png -i "$T/big.png"
  xdotool key ctrl+v ctrl+r
  wait_log '이미지 링크는 패널을 닫을 때 넣음' 160 || { clip_stop; return 1; }
  clip_stop
  sleep 0.3
  grep -aq '이미지 링크 넣음' "$T/log" && { echo "  패널이 열린 동안 숨은 문서에 링크를 넣음"; return 1; }
  grep -aq '안내 줄 알림: 이미지를 저장' "$T/log" && { echo "  패널 위에 되돌리기 알림이 뜸"; return 1; }
  [[ "$(panel_closed)" = 0 ]] || { echo "  패널이 닫힘"; return 1; }
  key ctrl+r
  wait_log '이미지 링크 넣음' || return 1
  local f; f=$(img_files)
  # 패널을 닫은 뒤에는 Ctrl+Z 한 번에 링크만 지워진다 (되돌리기 알림이 맞는 자리).
  grep -aq '안내 줄 알림: 이미지를 저장하고 링크를 넣었어요' "$T/log" || { echo "  알림 없음"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" "본문\n![이미지 1]($(img_dir)/$f)" || return 1
  # 패널이 열린 채 Ctrl+Enter: 기다린 뒤 쌓아 둔 링크까지 넣고 저장.
  printf '본문\n' >"$T/p.md"; rm -rf "$(img_dir)"
  start "$T/p.md" || return 1
  clip_xclip -t image/png -i "$T/big.png"
  xdotool key ctrl+v ctrl+r ctrl+Return
  wait_exit 8
  clip_stop
  f=$(img_files)
  expect_rc 0 && expect_bytes "$T/p.md" "본문\n![이미지 1]($(img_dir)/$f)"
}

t_image_doc_replaced() {   # D33 (M3): 저장하는 사이 문서가 통째로 바뀌면(Alt+↑, 패널 넣기) 링크를 엉뚱한 글에 넣지 않고 안내만
  new_case image_doc_replaced
  seed_two
  make_big_png "$T/big.png" || { echo "  convert 실패"; return 1; }
  printf 'orig\n' >"$T/p.md"
  start "$T/p.md" || return 1
  clip_xclip -t image/png -i "$T/big.png"
  xdotool key ctrl+v alt+Up
  wait_log '안내 줄 알림: 문서가 바뀌어서 이미지 링크를 넣지 않았어요' 160 || { clip_stop; return 1; }
  clip_stop
  grep -aq '이미지 링크 넣음' "$T/log" && { echo "  바뀐 문서에 링크를 넣음"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '# second entry\nbody line\n' || return 1
  # 패널에서 기록 넣기 (Enter = 커서 위치에 넣기).
  printf 'orig\n' >"$T/p.md"
  start "$T/p.md" || return 1
  local n; n=$(grep -ac '안내 줄 알림: 문서가 바뀌어서' "$T/log")
  clip_xclip -t image/png -i "$T/big.png"
  xdotool key ctrl+v ctrl+r
  sleep 0.3
  key Return
  for _ in $(seq 160); do [[ "$(grep -ac '안내 줄 알림: 문서가 바뀌어서' "$T/log")" -gt "$n" ]] && break; sleep 0.05; done
  clip_stop
  [[ "$(grep -ac '안내 줄 알림: 문서가 바뀌어서' "$T/log")" -gt "$n" ]] || { echo "  안내 없음"; return 1; }
  [[ "$(grep -ac '이미지 링크 넣음' "$T/log")" = 0 ]] || { echo "  링크를 넣음"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'orig\n# second entry\nbody line\n'
}

t_image_cleanup_drafts() {   # D33 (L1): 이미지 정리는 복구 초안·방금 복구한 기록이 참조하는 이미지를 지우지 않는다
  new_case image_cleanup_drafts
  mkdir -p "$(img_dir)"; chmod 700 "$(img_dir)"
  local D; D=$(img_dir)
  make_png "$D/20261201-101010-abcd.png" 40 30 || return 1
  make_png "$D/20261201-101010-abce.png" 40 30 || return 1
  touch -d '10 days ago' "$D/20261201-101010-abcd.png" "$D/20261201-101010-abce.png"
  local dd; dd=$(drafts_dir); mkdir -p "$dd"; chmod 700 "$T/data/lmp" "$T/data/lmp/history" "$dd"
  printf '{"format":1,"owner":{"pid":999999999,"start_ticks":1,"boot_id":null},"file_path":"/tmp/claude-prompt-x.md","updated_ms":%s,"bytes":10}\n비정상 종료 직전 글\n![이미지 1](%s)\n' \
    "$(( $(date +%s) * 1000 - 8 * 86400000 ))" "$D/20261201-101010-abcd.png" >"$dd/999999999-1.draft"
  printf 'x\n' >"$T/p.md"
  start "$T/p.md" || return 1
  wait_log '이미지 정리 (보관 7일)' || return 1
  grep -aq '비정상 종료된 글 1개를 기록에 복구' "$T/log" || { echo "  복구하지 않음"; return 1; }
  grep -aq 'removed: 1, kept_protected: 1' "$T/log" || { echo "  정리 결과:"; grep -a '이미지 정리' "$T/log"; return 1; }
  [[ -e "$D/20261201-101010-abcd.png" ]] || { echo "  복구한 글의 이미지가 지워짐"; return 1; }
  [[ ! -e "$D/20261201-101010-abce.png" ]] || { echo "  참조 없는 오래된 이미지가 남음"; return 1; }
  local nr nc; nr=$(grep -an '비정상 종료된 글 1개' "$T/log" | cut -d: -f1); nc=$(grep -an '이미지 정리' "$T/log" | tail -1 | cut -d: -f1)
  [[ "$nc" -gt "$nr" ]] || { echo "  정리가 복구보다 먼저"; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0
}

# --- IMG-9 이미지를 프로젝트 폴더(.lmp/images)에 저장 ---
proj_cfg() { write_config <<'EOF2'
[images]
location = "project"
EOF2
}

t_image_project_paste() {   # IMG-9: location = "project" → 작업 폴더/.lmp/images(0700, .gitignore *)에 저장, 절대 경로 링크, 썸네일·기록 메타데이터
  new_case image_project_paste
  proj_cfg
  local W="$T/work"; mkdir -p "$W"
  printf '보고서\n' >"$T/p.md"
  make_png "$T/clip.png" 40 30 || return 1
  pushd "$W" >/dev/null; start "$T/p.md"; local r=$?; popd >/dev/null; [[ $r = 0 ]] || return 1
  grep -aqF "이미지 저장 위치: project $W/.lmp/images" "$T/log" || { echo "  저장 위치 로그:"; grep -a '저장 위치' "$T/log"; return 1; }
  [[ ! -e "$W/.lmp" ]] || { echo "  붙여넣기 전에 .lmp를 만듦"; return 1; }
  clip_xclip -t image/png -i "$T/clip.png"
  key ctrl+End ctrl+v
  wait_log '이미지 링크 넣음' || { clip_stop; return 1; }
  clip_stop
  local P="$W/.lmp/images" f; f=$(ls "$P" 2>/dev/null)
  [[ $(echo "$f" | wc -l) = 1 && "$f" =~ ^[0-9]{8}-[0-9]{6}-[0-9a-f]{4}\.png$ ]] || { echo "  프로젝트 폴더 파일: $f"; return 1; }
  [[ -z "$(img_files)" ]] || { echo "  캐시에도 저장함: $(img_files)"; return 1; }
  local m; m=$(stat -c %a "$W/.lmp"); [[ "$m" = 700 ]] || { echo "  .lmp 권한 $m"; return 1; }
  m=$(stat -c %a "$P"); [[ "$m" = 700 ]] || { echo "  images 권한 $m"; return 1; }
  m=$(stat -c %a "$P/$f"); [[ "$m" = 600 ]] || { echo "  파일 권한 $m"; return 1; }
  expect_bytes "$W/.lmp/.gitignore" '*\n' || return 1
  grep -aq '안내 줄 알림: 이미지를 저장하고 링크를 넣었어요 · 40×30 · [^·]*$' "$T/log" || { echo "  알림:"; grep -a '안내 줄 알림' "$T/log"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet || return 1
  expect_bytes "$T/p.md" "보고서\n![이미지 1]($P/$f)" || return 1
  # HIST-2: 기록 메타데이터 images에 새 위치의 절대 경로.
  head -1 "$(hist_latest)" | grep -qF "\"images\":[\"$P/$f\"]" || { echo "  기록 메타데이터:"; head -1 "$(hist_latest)"; return 1; }
  # 다시 열면 썸네일 (IMG-5), 이미 있는 .lmp/.gitignore는 그대로.
  printf 'mine\n' >"$W/.lmp/.gitignore"
  pushd "$W" >/dev/null; start "$T/p.md"; r=$?; popd >/dev/null; [[ $r = 0 ]] || return 1
  wait_log "썸네일: $P/$f 40×30" || return 1
  key ctrl+Return; wait_exit; expect_rc 0 || return 1
  expect_bytes "$W/.lmp/.gitignore" 'mine\n'
}

t_image_project_fallback() {   # IMG-9: 프로젝트 폴더에 쓸 수 없거나 작업 폴더가 홈이면 캐시 폴더에 저장하고 알림에 적는다
  new_case image_project_fallback
  proj_cfg
  local W="$T/work"; mkdir -p "$W"; printf 'x' >"$W/.lmp"   # .lmp 자리에 파일: 폴더를 만들 수 없다
  printf '' >"$T/p.md"
  make_png "$T/clip.png" 20 20 || return 1
  pushd "$W" >/dev/null; start "$T/p.md"; local r=$?; popd >/dev/null; [[ $r = 0 ]] || return 1
  clip_xclip -t image/png -i "$T/clip.png"
  key ctrl+v
  wait_log '이미지 링크 넣음' || { clip_stop; return 1; }
  clip_stop
  local f; f=$(img_files)
  [[ $(echo "$f" | wc -l) = 1 && -n "$f" ]] || { echo "  캐시에 저장하지 않음: $f"; return 1; }
  grep -aq '이미지 저장 위치: 캐시로 (.*\.lmp' "$T/log" || { echo "  대체 이유 로그 없음"; grep -a '저장 위치' "$T/log"; return 1; }
  grep -aq '안내 줄 알림: 이미지를 저장하고 링크를 넣었어요 · .* · 프로젝트 폴더에 쓸 수 없어 캐시 폴더에 저장했어요' "$T/log" || { echo "  알림:"; grep -a '안내 줄 알림' "$T/log"; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0 || return 1
  expect_bytes "$T/p.md" "![이미지 1]($(img_dir)/$f)" || return 1
  # 작업 폴더가 홈 그 자체: 홈에 .lmp를 만들지 않는다.
  printf '' >"$T/q.md"
  pushd "$T/home" >/dev/null; start "$T/q.md"; r=$?; popd >/dev/null; [[ $r = 0 ]] || return 1
  grep -aq '이미지 저장 위치: 캐시로 (작업 폴더가 홈 폴더)' "$T/log" || { echo "  홈 폴더 로그 없음"; grep -a '저장 위치' "$T/log"; return 1; }
  clip_xclip -t image/png -i "$T/clip.png"
  key ctrl+v
  wait_log '프로젝트 폴더에 쓸 수 없어 캐시' || { clip_stop; return 1; }
  clip_stop
  [[ ! -e "$T/home/.lmp" ]] || { echo "  홈에 .lmp를 만듦"; return 1; }
  [[ $(img_files | wc -l) = 2 ]] || { echo "  캐시 파일: $(img_files)"; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0
}

t_image_project_cleanup() {   # IMG-7·9: 지금 작업 폴더의 .lmp/images도 정리한다 (다른 프로젝트·다른 이름·참조 중인 것은 남김, 폴더·.gitignore 유지)
  new_case image_project_cleanup
  proj_cfg
  local W="$T/work" O="$T/other"
  mkdir -p "$W/.lmp/images" "$O/.lmp/images"; printf '*\n' >"$W/.lmp/.gitignore"
  local P="$W/.lmp/images" f
  for f in 20261101-000000-0001.png 20261101-000000-0002.png notes.png; do printf 'x' >"$P/$f"; done
  printf 'x' >"$O/.lmp/images/20261101-000000-0009.png"
  printf 'x' >"$P/20261215-000000-0003.png"   # 최근
  touch -d '10 days ago' "$P/20261101-000000-0001.png" "$P/20261101-000000-0002.png" "$P/notes.png" "$O/.lmp/images/20261101-000000-0009.png"
  printf '지금 문서 ![a](%s)\n' "$P/20261101-000000-0002.png" >"$T/p.md"
  pushd "$W" >/dev/null; start "$T/p.md"; local r=$?; popd >/dev/null; [[ $r = 0 ]] || return 1
  wait_log "이미지 정리 (보관 7일, $P)" || return 1
  grep -aF "이미지 정리 (보관 7일, $P)" "$T/log" | grep -q 'removed: 1, kept_protected: 1, kept_recent: 1' || { echo "  정리 결과:"; grep -a '이미지 정리' "$T/log"; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0 || return 1
  [[ ! -e "$P/20261101-000000-0001.png" ]] || { echo "  오래된 이미지가 남음"; return 1; }
  for f in "$P/20261101-000000-0002.png" "$P/20261215-000000-0003.png" "$P/notes.png" "$O/.lmp/images/20261101-000000-0009.png" "$W/.lmp/.gitignore"; do
    [[ -e "$f" ]] || { echo "  $f가 지워짐"; return 1; }
  done
  # 위치가 캐시면 프로젝트 폴더는 보지 않는다.
  write_config </dev/null
  touch -d '10 days ago' "$P/20261215-000000-0003.png"
  printf 'y' >"$T/q.md"
  pushd "$W" >/dev/null; start "$T/q.md"; r=$?; popd >/dev/null; [[ $r = 0 ]] || return 1
  for _ in $(seq 60); do [[ "$(grep -ac '이미지 정리 (보관 7일):' "$T/log")" -ge 2 ]] && break; sleep 0.05; done
  [[ "$(grep -acF "이미지 정리 (보관 7일, $P)" "$T/log")" = 1 ]] || { echo "  위치가 캐시인데 프로젝트 폴더 정리 로그"; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0 || return 1
  [[ -e "$P/20261215-000000-0003.png" ]] || { echo "  위치가 캐시인데 프로젝트 폴더를 정리함"; return 1; }
}

t_image_project_settings() {   # IMG-9, SET-3: 설정 창 보관 페이지 "저장 위치"를 바꾸면 config.toml에 써진다
  new_case image_project_settings
  write_config <<'EOF2'
# 내 설정
[images]
keep_days = 7
EOF2
  EXTRA_ENV="LMP_SETTINGS_PAGE=storage" start_settings || return 1
  shot image_project_settings
  sclick 508 322                       # 저장 위치 드롭다운
  sleep 0.3
  shot image_project_settings_open
  key Down Return
  sleep 0.3
  shot image_project_settings_chosen
  cfg_has 'location = "project"' || return 1
  cfg_has 'keep_days = 7' || return 1
  [[ "$(head -1 "$(config_file)")" = "# 내 설정" ]] || { echo "  첫 줄 주석이 사라짐"; return 1; }
  kill "$SPID" 2>/dev/null; wait "$SPID" 2>/dev/null; true
}

# --- M4-A 코드 블록 문법 강조 (MD-11, SYN-1~4) ---
# 찍은 화면의 띠(창 기준 y0..y1, x0..x1)에서 색 #rrggbb에 가까운(거리 < 32) 픽셀 수. 글자 획 가운데는 그 색 그대로다.
color_px() {   # color_px <png> <y0> <y1> <#rrggbb> [x0 x1]
  python3 - "$@" <<'PY'
import sys
from PIL import Image
f, y0, y1, h = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
im = Image.open(f).convert("RGB"); W, H = im.size
x0 = int(sys.argv[5]) if len(sys.argv) > 5 else 0
x1 = int(sys.argv[6]) if len(sys.argv) > 6 else W
t = tuple(int(h[i:i + 2], 16) for i in (1, 3, 5))
n = 0
for y in range(max(0, y0), min(H, y1)):
    for x in range(max(0, x0), min(W, x1)):
        p = im.getpixel((x, y))
        if sum((a - b) ** 2 for a, b in zip(p, t)) < 32 ** 2:
            n += 1
print(n)
PY
}
SYN_KW_LIGHT='#8b3a7e'   # theme::LIGHT.syn_keyword
SYN_KW_DARK='#dd9fd3'    # theme::DARK.syn_keyword
SYN_TEXT_LIGHT='#24242a' # 본문 글자색

# 줄 $1 띠의 색 $2 픽셀 수 (지금 화면, LMP_LOG_LINE_Y에 그 줄이 있어야 함).
line_color_px() {
  local y; y=$(line_y "$1")
  import -window "$WID" "$T/s.png" 2>/dev/null
  color_px "$T/s.png" $(( WIN_Y0 + y )) $(( WIN_Y0 + y + 17 )) "$2" 20 590
}

t_syntax_highlight() {   # SYN-1: 펜스 언어로 키워드를 칠하고, 커서가 블록 안이어도·블록 안을 고쳐도 강조가 남는다
  new_case syntax_highlight
  printf '```rust\nfn main() { let x = 1; } // 주석\n```\n\n끝\n' >"$T/p.md"
  export LMP_LOG_LINE_Y=1 LMP_LOG_TAGS=1
  start --theme light "$T/p.md" || return 1
  key ctrl+End; sleep 0.3
  local n; n=$(line_color_px 1 "$SYN_KW_LIGHT")
  [[ -n "${SHOT_DIR:-}" ]] && cp "$T/s.png" "$SHOT_DIR/syntax_light.png"
  (( n >= 8 )) || { echo "  키워드 색 픽셀 $n개 (강조 안 됨)"; return 1; }
  local t; t=$(tags_at 1:0)
  [[ "$t" == *'lmp-Syn(Keyword)'* ]] || { echo "  fn에 키워드 태그 없음: $t"; return 1; }
  # 블록 안을 누르면 블록 전체가 원문 (MD-R2) — 강조는 그대로.
  click_at 200 $(( WIN_Y0 + $(line_y 1) + 8 ))
  sleep 0.3
  n=$(line_color_px 1 "$SYN_KW_LIGHT")
  (( n >= 8 )) || { echo "  커서가 블록 안일 때 강조가 사라짐 ($n)"; return 1; }
  # 블록 안에서 고치기: 줄 앞에 `pub `을 치면 그 낱말도 키워드 색.
  key Home; typ 'pub '; sleep 0.3
  t=$(tags_at 1:0)
  [[ "$t" == *'lmp-Syn(Keyword)'* ]] || { echo "  고친 뒤 pub에 키워드 태그 없음: $t"; return 1; }
  local n2; n2=$(line_color_px 1 "$SYN_KW_LIGHT")
  (( n2 > n )) || { echo "  고친 뒤 키워드 색이 늘지 않음 ($n → $n2)"; return 1; }
  ! grep -aq '줄 안 위치 보정' "$T/log" || { echo "  위치 보정 로그"; grep -a '줄 안 위치 보정' "$T/log" | head -3; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '```rust\npub fn main() { let x = 1; } // 주석\n```\n\n끝\n'
}

t_syntax_off() {   # SYN-3: `[appearance] syntax_highlight = false`면 코드는 기본 색
  new_case syntax_off
  write_config <<'EOF'
[appearance]
syntax_highlight = false
EOF
  printf '```rust\nfn main() { let x = 1; } // 주석\n```\n\n끝\n' >"$T/p.md"
  export LMP_LOG_LINE_Y=1 LMP_LOG_TAGS=1
  start --theme light "$T/p.md" || return 1
  key ctrl+End; sleep 0.3
  local n t; n=$(line_color_px 1 "$SYN_KW_LIGHT"); t=$(line_color_px 1 "$SYN_TEXT_LIGHT")
  (( n == 0 && t >= 20 )) || { echo "  끔인데 키워드 색 $n개 / 본문 색 $t개"; return 1; }
  ! grep -aq 'lmp-Syn' "$T/log" || { echo "  끔인데 강조 태그가 있음"; return 1; }
  key ctrl+Return; wait_exit; expect_rc 0
}

t_syntax_fence_lang() {   # SYN-1: 펜스 언어를 바꾸면 블록을 다시 칠한다 (모르는 언어 → 색 없음, 다크 테마 색)
  new_case syntax_fence_lang
  printf '```text\ndef f(): return None\n```\n\n끝\n' >"$T/p.md"
  export LMP_LOG_LINE_Y=1 LMP_LOG_TAGS=1
  start --theme dark "$T/p.md" || return 1
  key ctrl+End; sleep 0.3
  local n; n=$(line_color_px 1 "$SYN_KW_DARK")
  (( n == 0 )) || { echo "  모르는 언어인데 키워드 색 $n개"; return 1; }
  key ctrl+Home End BackSpace BackSpace BackSpace BackSpace
  typ 'py'; key ctrl+End; sleep 0.4
  n=$(line_color_px 1 "$SYN_KW_DARK")
  [[ -n "${SHOT_DIR:-}" ]] && cp "$T/s.png" "$SHOT_DIR/syntax_dark.png"
  (( n >= 8 )) || { echo "  py로 바꿨는데 키워드 색 $n개"; return 1; }
  # 다시 모르는 언어로: 색이 빠진다.
  key ctrl+Home End BackSpace BackSpace; typ 'nope'; key ctrl+End; sleep 0.4
  n=$(line_color_px 1 "$SYN_KW_DARK")
  (( n == 0 )) || { echo "  nope로 바꿨는데 키워드 색 $n개"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '```nope\ndef f(): return None\n```\n\n끝\n'
}

t_syntax_long_block() {   # SYN-4: 긴 블록은 보이는 곳만 먼저 칠하고 나머지는 유휴 시간에 — 결과는 같아야 한다
  new_case syntax_long_block
  # 블록 전체(접히는 뒷줄까지)의 강조를 보는 시험: 긴 코드 블록 접기(MD-14)는 끈다 (접기 쪽은 t_code_fold_big_insert).
  printf '[appearance]\nfold_code_lines = 0\n' | write_config
  long_doc() { echo '```c'; local i; for i in $(seq 300); do printf 'int v%d = %d; // 줄 %d\n' "$i" "$i" "$i"; done; echo '```'; }
  long_doc >"$T/p.md"
  export LMP_LOG_TAGS=1
  start "$T/p.md" || return 1
  sleep 0.5
  # 첫 칠하기에서 미룬 화면 밖 줄도 창이 뜬 뒤 칠해진다.
  local t; t=$(tags_at 300:0)
  [[ "$t" == *'lmp-Syn(Type)'* ]] || { echo "  끝 줄(int)이 칠해지지 않음: $t"; return 1; }
  # 블록 맨 위에서 블록 주석을 열면 아래 끝까지 주석 (화면 밖은 유휴 시간에), 지우면 돌아온다.
  key ctrl+Home Down Home; typ '/*'; sleep 0.6
  t=$(tags_at 300:0)
  [[ "$t" == *'lmp-Syn(Comment)'* && "$t" != *'lmp-Syn(Type)'* ]] || { echo "  주석을 열었는데 끝 줄이 주석이 아님: $t"; return 1; }
  key BackSpace BackSpace; sleep 0.6
  t=$(tags_at 300:0)
  [[ "$t" == *'lmp-Syn(Type)'* ]] || { echo "  주석을 지웠는데 끝 줄이 돌아오지 않음: $t"; return 1; }
  ! grep -aq '줄 안 위치 보정' "$T/log" || { echo "  위치 보정 로그"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0 && cmp -s "$T/p.md" <(long_doc) || { echo "  내용 다름"; return 1; }
}

# --- M4-B: 파일 내용 불러오기 (FILE-1~5) -----------------------------------------

FILE_BTN_X=432   # 상단 바 파일 넣기 버튼 (이미지 버튼 왼쪽, 버튼 28px + 간격 8px)
# 클립보드 파일 목록 (text/uri-list) 한 줄씩
clip_uris() { local p u=""; for p in "$@"; do u+="file://$(python3 -c 'import urllib.parse,sys;print(urllib.parse.quote(sys.argv[1]))' "$p")"$'\r\n'; done; clip_xclip -t text/uri-list -i <(printf '%s' "$u"); }
# dialog_pick <경로> <기다릴 로그>: 떠 있는 파일 선택 창(GTK 자체)에 경로를 붙여 넣고 고른다.
dialog_pick() {
  local dw=""; for _ in $(seq 60); do dw=$(xdotool search --onlyvisible --pid "$PID" 2>/dev/null | grep -v "^$WID$" | head -1); [[ -n "$dw" ]] && break; sleep 0.1; done
  [[ -n "$dw" ]] || { echo "  파일 선택 창이 뜨지 않음"; return 1; }
  sleep 0.8
  local try n0; n0=$(grep -ac -- "$2" "$T/log")
  for try in 1 2 3; do
    xdotool windowfocus --sync "$dw" 2>/dev/null; sleep 0.2
    clip_stop; clip_xclip -i <(printf '%s' "$1")
    key ctrl+l ctrl+a ctrl+v; sleep 0.6
    key End
    [[ -n "${DIALOG_SHOT:-}" ]] && shot "$DIALOG_SHOT"
    key Return
    for _ in $(seq 40); do [[ "$(grep -ac -- "$2" "$T/log")" -gt "$n0" ]] && break 2; sleep 0.05; done
  done
  clip_stop
  for _ in $(seq 40); do [[ "$(grep -ac -- "$2" "$T/log")" -gt "$n0" ]] && break; sleep 0.05; done
  [[ "$(grep -ac -- "$2" "$T/log")" -gt "$n0" ]] || { echo "  로그에 '$2' 없음"; return 1; }
  sleep 0.2
  xdotool windowfocus --sync "$WID" 2>/dev/null; sleep 0.2
}

t_file_button_dialog() {   # FILE-1·2·5: [파일 넣기] 버튼 → 파일 선택 창 → 커서 자리에 경로 줄 + 코드 블록, 안내 줄, 버튼 강조
  new_case file_button
  printf '이 코드를 봐 줘:\n' >"$T/p.md"
  printf 'fn main() {\n\tprintln!("hi");  \n}\n' >"$T/main.rs"
  cp "$T/main.rs" "$T/orig.rs"
  start "$T/p.md" || return 1
  shot file_topbar
  xdotool mousemove --window "$WID" "$FILE_BTN_X" "$BAR_Y" click 1
  wait_log '파일 선택 창 열기 (Files, Content)' || return 1
  DIALOG_SHOT=file_dialog dialog_pick "$T/main.rs" '파일 넣음' || return 1
  grep -aq '안내 줄 알림: 파일 내용을 넣었어요 · main.rs · 3줄 · 33B' "$T/log" || { echo "  안내:"; grep -a '알림' "$T/log"; return 1; }
  shot file_inserted
  # 알림이 보이는 동안 파일 버튼 강조 (이미지 버튼은 그대로).
  local c; c=$(win_px $((FILE_BTN_X - 12)) "$BAR_Y")
  [[ "$c" = e3edfb ]] || { echo "  파일 버튼 강조 없음 ($c)"; return 1; }
  c=$(win_px $((IMG_BTN_X - 12)) "$BAR_Y")
  [[ "$c" = f6f6f8 ]] || { echo "  이미지 버튼까지 강조 ($c)"; return 1; }
  typ 'ok'
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet || return 1
  expect_bytes "$T/p.md" "이 코드를 봐 줘:\n\`$T/main.rs\`\n\`\`\`rust\nfn main() {\n\tprintln!(\"hi\");  \n}\n\`\`\`\nok" || return 1
  cmp -s "$T/main.rs" "$T/orig.rs" || { echo "  원본 파일이 바뀜"; return 1; }
}

t_file_shortcut() {   # FILE-1·3: Ctrl+O = 파일 선택 창, Ctrl+Shift+O = 반대 방식(경로만), 줄 가운데면 새 줄, 설정 단축키
  new_case file_shortcut
  printf 'AB' >"$T/p.md"
  printf 'x = 1\n' >"$T/conf.toml"
  mkdir -p "$T/my dir"; printf 'log\n' >"$T/my dir/run.log"
  start "$T/p.md" || return 1
  key Left
  key ctrl+o
  wait_log '파일 선택 창 열기 (Files, Content)' || return 1
  dialog_pick "$T/conf.toml" '파일 넣음' || return 1
  key ctrl+End
  key ctrl+shift+o
  wait_log '파일 선택 창 열기 (Files, Path)' || return 1
  dialog_pick "$T/my dir/run.log" '파일 넣음 (내용 0, 경로 1)' || return 1
  grep -aq '안내 줄 알림: 파일 경로를 넣었어요 · run.log' "$T/log" || { echo "  안내:"; grep -a '알림' "$T/log"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0 || return 1
  expect_bytes "$T/p.md" "A\n\`$T/conf.toml\`\n\`\`\`toml\nx = 1\n\`\`\`\nB @\"$T/my dir/run.log\" " || return 1
  # 설정: 경로만이 기본이면 Ctrl+O가 경로, 단축키를 바꾸면 그 키.
  write_config <<'EOF2'
[shortcuts]
insert_file = "Alt+I"
[files]
insert = "path"
EOF2
  printf '' >"$T/q.md"
  start "$T/q.md" || return 1
  key ctrl+o
  sleep 0.4
  [[ $(grep -ac '파일 선택 창 열기' "$T/log") = 2 ]] || { echo "  바꾼 뒤에도 Ctrl+O가 열림"; return 1; }
  key alt+i
  wait_log '파일 선택 창 열기 (Files, Path)' || return 1
  dialog_pick "$T/conf.toml" '파일 넣음 (내용 0, 경로 1)' || return 1
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/q.md" "@$T/conf.toml "
}

t_file_drop() {   # FILE-1·3: 텍스트 파일을 끌어다 놓으면 놓은 자리에 내용, Shift를 누르고 놓으면 경로만
  new_case file_drop
  local DS="${DRAG_SOURCE:-$ROOT/target/release/examples/drag_source}"
  [[ -x "$DS" ]] || { echo "  drag_source가 없음"; return 1; }
  printf '앞 줄\n뒤 줄' >"$T/p.md"
  printf 'print("a")\n' >"$T/a.py"
  printf '{"k": 1}' >"$T/b.json"
  start "$T/p.md" || return 1
  drag_file "$T/a.py" "$T/b.json"
  wait_log '파일 넣음 (내용 2, 경로 0)' || return 1
  grep -aq '안내 줄 알림: 파일 2개의 내용을 넣었어요 · 2줄 · ' "$T/log" || { echo "  안내:"; grep -a '알림' "$T/log"; return 1; }
  drag_file --shift "$T/a.py"
  wait_log '파일 넣음 (내용 0, 경로 1)' || { grep -a '끌어다 놓기' "$T/log"; return 1; }
  grep -aq '끌어다 놓기: 파일 1개 (Shift)' "$T/log" || return 1
  xdotool windowfocus --sync "$WID"; sleep 0.2
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" "앞 줄 @$T/a.py \n\`$T/a.py\`\n\`\`\`python\nprint(\"a\")\n\`\`\`\n\`$T/b.json\`\n\`\`\`json\n{\"k\": 1}\n\`\`\`\n\n뒤 줄"
}

t_file_paste_uri() {   # FILE-1·3: 복사한 텍스트 파일(text/uri-list) 붙여넣기 = 내용, Ctrl+Shift+V = 경로만, 펜스 길이, 경로 백틱
  # D43 ⑤: 경로 뒤에는 공백 하나 + 커서는 그 뒤 → 이어 붙인 글자("plain")가 참조에 붙지 않는다.
  new_case file_paste
  printf '' >"$T/p.md"
  mkdir -p "$T/a\`b"
  printf 'see:\n```sh\nls\n```\n' >"$T/a\`b/README.md"
  start "$T/p.md" || return 1
  clip_uris "$T/a\`b/README.md"
  key ctrl+v
  wait_log '파일 넣음 (내용 1, 경로 0)' || { clip_stop; return 1; }
  key ctrl+shift+v
  wait_log '파일 넣음 (내용 0, 경로 1)' || { clip_stop; return 1; }
  clip_stop
  # 글자만 있는 클립보드에서 Ctrl+Shift+V는 보통 붙여넣기.
  clip_xclip -i <(printf 'plain')
  key ctrl+shift+v
  sleep 0.4
  clip_stop
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" "\`\`$T/a\`b/README.md\`\`\n\`\`\`\`\nsee:\n\`\`\`sh\nls\n\`\`\`\n\`\`\`\`\n@$T/a\`b/README.md plain"
}

# 안내 줄 동작 버튼 (FILE-4 [경로만 넣기]): 창 오른쪽 아래. 600×320 창에서 잰 값.
FLASH_BTN=(548 302)
t_file_too_big() {   # FILE-4: 크기·줄 수 한도를 넘으면 넣지 않고 "너무 커요" + [경로만 넣기] → 누르면 경로
  new_case file_too_big
  write_config <<'EOF2'
[files]
max_lines = 10
max_bytes = 2048
EOF2
  printf '' >"$T/p.md"
  seq 1 20 >"$T/lines.txt"
  # 한도를 1바이트 넘는 크기: 반올림하면 "2KB (한도 2KB)"가 되므로 올림해서 보인다 (D43).
  head -c 2049 /dev/zero | tr '\0' 'a' >"$T/bytes.txt"
  start "$T/p.md" || return 1
  clip_uris "$T/lines.txt"
  key ctrl+v
  wait_log '안내 줄 알림: 너무 커요 · lines.txt · 20줄 (한도 10줄)' || { clip_stop; return 1; }
  clip_stop
  sleep 0.3
  shot file_too_big
  grep -aq '파일 넣음' "$T/log" && { echo "  너무 큰 파일을 넣음"; return 1; }
  click_at "${FLASH_BTN[@]}"
  wait_log '경로만 넣기: 파일 1개' || return 1
  wait_log '파일 넣음 (내용 0, 경로 1)' || return 1
  clip_uris "$T/bytes.txt"
  key Return ctrl+v
  wait_log '안내 줄 알림: 너무 커요 · bytes.txt · 3KB (한도 2KB)' || { clip_stop; return 1; }
  clip_stop
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" "@$T/lines.txt \n"
}

t_file_reject() {   # FILE-4: NUL·잘못된 UTF-8은 거부 + 안내, FIFO·폴더는 열지 않음 (멈추지 않음)
  new_case file_reject
  printf 'orig\n' >"$T/p.md"
  printf 'a\0b' >"$T/nul.txt"
  printf 'caf\xe9\n' >"$T/latin1.txt"
  mkfifo "$T/pipe"
  start "$T/p.md" || return 1
  local f msg
  for f in nul.txt latin1.txt; do
    clip_uris "$T/$f"
    key ctrl+v
    wait_log "안내 줄 알림: UTF-8 텍스트나 이미지(PNG·JPEG·GIF·WebP) 파일만 넣을 수 있어요 · $f" || { clip_stop; return 1; }
    clip_stop
  done
  clip_uris "$T/pipe" "$T"
  key ctrl+v
  wait_log '안내 줄 알림: 일반 파일만 넣을 수 있어요. 파일 2개를 넣지 않았어요' || { clip_stop; return 1; }
  clip_stop
  key ctrl+Return; wait_exit 3
  expect_rc 0 && expect_bytes "$T/p.md" 'orig\n'
}

t_file_crlf() {   # FILE-2, D19: CRLF 문서에 넣으면 경로 줄·펜스·내용 줄 끝 모두 CRLF, LF 문서에는 CRLF 내용도 LF (탭·후행 공백 그대로)
  new_case file_crlf
  printf 'one\r\ntwo\r\n' >"$T/p.md"
  printf 'a\tb \nc' >"$T/lf.txt"
  printf 'x\r\ny\r\n' >"$T/crlf.txt"
  start "$T/p.md" || return 1
  key ctrl+Home End
  clip_uris "$T/lf.txt"
  key ctrl+v
  wait_log '파일 넣음' || { clip_stop; return 1; }
  clip_stop
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" "one\r\n\`$T/lf.txt\`\r\n\`\`\`\r\na\tb \r\nc\r\n\`\`\`\r\n\r\ntwo\r\n" || return 1
  printf 'one\n' >"$T/q.md"
  start "$T/q.md" || return 1
  clip_uris "$T/crlf.txt"
  key ctrl+v
  wait_log '파일 넣음' || { clip_stop; return 1; }
  clip_stop
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/q.md" "one\n\`$T/crlf.txt\`\n\`\`\`\nx\ny\n\`\`\`\n"
}

t_file_undo() {   # FILE-5: Ctrl+Z 한 번에 넣은 것 전체(파일 여럿)를 되돌림, 뒤에 친 글자와 합치지 않음, 알림 거둠
  new_case file_undo
  printf '앞\n' >"$T/p.md"
  printf '1\n2\n' >"$T/a.txt"; printf '3\n' >"$T/b.txt"
  start "$T/p.md" || return 1
  typ 'abc'
  clip_uris "$T/a.txt" "$T/b.txt"
  key ctrl+v
  wait_log '파일 넣음 (내용 2' || { clip_stop; return 1; }
  key ctrl+z
  sleep 0.3
  grep -a '안내 줄 상태' "$T/log" | tail -1 | grep -q 'default' || { echo "  되돌린 뒤에도 알림이 남음"; return 1; }
  key ctrl+v
  for _ in $(seq 60); do [[ $(grep -ac '파일 넣음' "$T/log") = 2 ]] && break; sleep 0.05; done
  clip_stop
  typ 'x'
  key ctrl+z
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" "앞\nabc\n\`$T/a.txt\`\n\`\`\`\n1\n2\n\`\`\`\n\`$T/b.txt\`\n\`\`\`\n3\n\`\`\`\n"
}

t_file_panel_defer() {   # FILE-4, D33: 기록 패널이 열린 동안 끝난 파일 읽기는 패널을 닫을 때 넣고, 패널에서는 파일 넣기를 막는다
  new_case file_panel
  printf '본문\n' >"$T/p.md"
  printf 'data\n' >"$T/d.txt"
  # 읽기가 패널을 연 뒤에 끝나게 시험용 지연 (텍스트 파일 읽기는 1ms도 안 걸림).
  EXTRA_ENV="LMP_TEST_ATTACH_DELAY_MS=600" start "$T/p.md" || return 1
  clip_uris "$T/d.txt"
  xdotool key ctrl+v ctrl+r
  wait_log '패널을 닫을 때 넣음' 160 || { clip_stop; return 1; }
  clip_stop
  sleep 0.3
  grep -aq '파일 넣음' "$T/log" && { echo "  패널이 열린 동안 숨은 문서에 넣음"; return 1; }
  # 패널에서 Ctrl+O·파일 버튼은 안내만.
  key ctrl+o
  wait_log '안내 줄 알림: 기록 패널에서는 파일을 넣을 수 없어요' || return 1
  grep -aq '파일 선택 창 열기' "$T/log" && { echo "  패널에서 파일 선택 창을 엶"; return 1; }
  key ctrl+r
  wait_log '파일 넣음' || return 1
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" "본문\n\`$T/d.txt\`\n\`\`\`\ndata\n\`\`\`\n"
}

t_file_close_wait() {   # FILE-4, D33: 붙이고 바로 Ctrl+Enter/신호 → 읽기를 기다려 내용까지 저장, 2초를 넘으면 머묾, Shift+Esc는 기다리지 않음
  new_case file_close_wait
  local how
  seq 1 4000 >"$T/n.txt"
  for how in save term; do
    printf '로그:\n' >"$T/p.md"
    EXTRA_ENV="LMP_TEST_ATTACH_DELAY_MS=500" start "$T/p.md" || return 1
    clip_uris "$T/n.txt"
    if [[ $how = save ]]; then xdotool key ctrl+v ctrl+Return; else xdotool key ctrl+v; kill -TERM "$PID"; fi
    wait_exit 8
    clip_stop
    expect_rc 0 || return 1
    grep -aq '이미지 1개 저장을 기다림' "$T/log" || { echo "  ($how) 기다리지 않음"; return 1; }
    expect_bytes "$T/p.md" "로그:\n\`$T/n.txt\`\n\`\`\`\n$(seq -s '\n' 1 4000)\n\`\`\`\n" || return 1
  done
  # 2초 안에 끝나지 않으면 저장 닫기는 닫지 않고 머물며 알린다 (D33). 끝난 뒤 다시 닫으면 내용까지.
  printf '로그:\n' >"$T/p.md"; log_clean || return 1; rm -f "$T/log"
  EXTRA_ENV="LMP_TEST_ATTACH_DELAY_MS=3000" start "$T/p.md" || return 1
  clip_uris "$T/n.txt"
  xdotool key ctrl+v ctrl+Return
  wait_log '안내 줄 알림: 이미지·파일을 넣는 중이에요' 80 || { clip_stop; return 1; }
  alive || { echo "  2초를 넘겼는데 닫힘"; clip_stop; return 1; }
  wait_log '파일 넣음' 60 || { clip_stop; return 1; }
  clip_stop
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" "로그:\n\`$T/n.txt\`\n\`\`\`\n$(seq -s '\n' 1 4000)\n\`\`\`\n" || return 1
  printf 'orig\n' >"$T/p.md"
  EXTRA_ENV="LMP_TEST_ATTACH_DELAY_MS=500" start "$T/p.md" || return 1
  clip_uris "$T/n.txt"
  xdotool key ctrl+v shift+Escape
  wait_exit 8
  clip_stop
  expect_rc 0 && expect_bytes "$T/p.md" 'orig\n'
}

t_file_settings() {   # FILE-3·4, SET-5: 설정 창 편집 페이지의 파일 넣기 단축키 줄과 넣는 방식·한도
  new_case file_settings
  write_config <<'EOF2'
# 내 설정
[files]
max_bytes = 262144
EOF2
  EXTRA_ENV="LMP_SETTINGS_PAGE=edit" start_settings || return 1
  shot file_settings_edit
  sclick 533 474                       # 파일 넣기 [변경]
  grep -q '단축키 캡처 시작: InsertFile' "$T/slog" || { echo "  캡처 상태가 아님"; return 1; }
  key ctrl+r
  grep -qF "단축키 거부: Ctrl+R은(는) 이미 '기록 열기'" "$T/slog" || { echo "  겹치는 조합을 거부하지 않음"; return 1; }
  key ctrl+shift+i
  cfg_has 'insert_file = "Ctrl+Shift+I"' || return 1
  cfg_has 'max_bytes = 262144' || return 1
  [[ "$(head -1 "$(config_file)")" = "# 내 설정" ]] || { echo "  첫 줄 주석이 사라짐"; return 1; }
  kill "$SPID" 2>/dev/null; wait "$SPID" 2>/dev/null
  # 바꾼 단축키와 툴팁이 편집 창에 반영된다 (Ctrl+Shift+I = 파일 선택 창).
  printf '' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+shift+i
  wait_log '파일 선택 창 열기 (Files, Content)' || return 1
  kill_case; return 0
}


# --- M4 리뷰 수정 (D43 ③~⑧): 파일 넣기 ---------------------------------------

t_file_preedit_insert() {   # D43 ③: 조합 중 Ctrl+O·파일 버튼·이미지 버튼·Ctrl+Shift+V → 조합을 먼저 확정하고 그 뒤에 넣는다
  # ibus가 없어 GTK 기본 입력기의 데드 키(´) 조합을 쓴다. 이 입력기는 reset 때 확정하지 않고 지우므로
  # 조합 문자열을 직접 넣는 경로(ime::Settle::finish)가 돈다. 확정하는 입력기(ibus-hangul)는 reset 때 버퍼에 넣는다.
  # 보통 Ctrl+V는 이 입력기가 조합 중에 키를 먹어 붙여넣기까지 오지 않으므로 여기서 못 본다 (창 단축키인 Ctrl+Shift+V로 같은 경로를 본다).
  new_case file_preedit
  printf 'x\n' >"$T/x.txt"
  make_png "$T/i.png" 20 10 || return 1
  local how
  for how in shortcut file_button image_button paste_path; do
    printf 'a' >"$T/p.md"
    start "$T/p.md" || return 1
    typ 'b'
    key dead_acute
    sleep 0.2
    case $how in
      shortcut) key ctrl+o ;;
      file_button) xdotool mousemove --window "$WID" "$FILE_BTN_X" "$BAR_Y" click 1 ;;
      image_button) xdotool mousemove --window "$WID" "$IMG_BTN_X" "$BAR_Y" click 1 ;;
      paste_path) clip_uris "$T/x.txt"; key ctrl+shift+v ;;
    esac
    wait_log '조합 중 넣기: "´" 먼저 확정' || { clip_stop; echo "  ($how)"; return 1; }
    case $how in
      shortcut|file_button) dialog_pick "$T/x.txt" '파일 넣음' || return 1 ;;
      image_button) dialog_pick "$T/i.png" '이미지 링크 넣음' || return 1 ;;
      paste_path) wait_log '파일 넣음' || { clip_stop; return 1; }; clip_stop ;;
    esac
    key ctrl+Return; wait_exit
    expect_rc 0 && expect_quiet || return 1
    if [[ $how = image_button ]]; then
      expect_bytes "$T/p.md" "ab´\n![이미지 1]($(img_dir)/$(img_files | tail -1))" || { echo "  ($how)"; return 1; }
    elif [[ $how = paste_path ]]; then
      expect_bytes "$T/p.md" "ab´ @$T/x.txt " || { echo "  ($how)"; return 1; }
    else
      expect_bytes "$T/p.md" "ab´\n\`$T/x.txt\`\n\`\`\`\nx\n\`\`\`\n" || { echo "  ($how)"; return 1; }
    fi
    log_clean || return 1; rm -f "$T/log"
  done
}

t_file_lone_cr() {   # D43 ④: 단독 CR로만 줄이 끝나는 파일 → 내용 줄 끝도 문서 줄 끝으로, 닫는 펜스가 제 줄에 와서 뒤 글이 코드가 되지 않는다
  new_case file_lone_cr
  printf 'a\rb\rc\r' >"$T/cr.txt"
  export LMP_LOG_TAGS=1
  printf '앞\n뒤' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+Home End
  clip_uris "$T/cr.txt"
  key ctrl+v
  wait_log '파일 넣음' || { clip_stop; return 1; }
  clip_stop
  sleep 0.5
  local t; t=$(tags_at 8:0)
  [[ -n "$t" && "$t" != *lmp-CodeBlock* ]] || { echo "  넣은 블록 뒤 글이 코드 블록이 됨: $t"; return 1; }
  t=$(tags_at 4:0)
  [[ "$t" == *lmp-CodeBlock* ]] || { echo "  넣은 내용이 코드 블록이 아님: $t"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" "앞\n\`$T/cr.txt\`\n\`\`\`\na\nb\nc\n\`\`\`\n\n뒤" || return 1
  # CRLF 문서면 CRLF로.
  printf 'one\r\ntwo\r\n' >"$T/q.md"
  start "$T/q.md" || return 1
  key ctrl+Home End
  clip_uris "$T/cr.txt"
  key ctrl+v
  wait_log '파일 넣음' || { clip_stop; return 1; }
  clip_stop
  key ctrl+Return; wait_exit
  unset LMP_LOG_TAGS
  expect_rc 0 && expect_bytes "$T/q.md" "one\r\n\`$T/cr.txt\`\r\n\`\`\`\r\na\r\nb\r\nc\r\n\`\`\`\r\n\r\ntwo\r\n"
}

t_file_unreadable() {   # D43 ⑤·⑧: 경로만 넣기는 읽을 수 없는(chmod 000) 파일도 메타데이터만 보고 경로로, 내용 넣기는 읽은 것만 넣고 실패 수를 알린다
  new_case file_unreadable
  local as=""
  # root는 권한과 상관없이 읽으므로 nobody로 띄운다.
  [[ "$(id -u)" = 0 ]] && as="setpriv --reuid=65534 --regid=65534 --clear-groups"
  printf '' >"$T/p.md"; chmod 666 "$T/p.md"
  printf 'ok\n' >"$T/ok.txt"; chmod 644 "$T/ok.txt"
  printf 'secret\n' >"$T/secret.txt"; chmod 000 "$T/secret.txt"
  AS_USER="$as" start "$T/p.md" || return 1
  clip_uris "$T/ok.txt" "$T/secret.txt"
  key ctrl+shift+v
  wait_log '안내 줄 알림: 파일 경로 2개를 넣었어요' || { clip_stop; grep -a '넣기 결과' "$T/log"; return 1; }
  key Return
  key ctrl+v
  wait_log '안내 줄 알림: 파일 내용을 넣었어요 · ok.txt · 1줄 · 3B · 1개는 읽지 못해 넣지 않았어요' || { clip_stop; grep -a '넣기 결과' "$T/log"; return 1; }
  clip_stop
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet || return 1
  expect_bytes "$T/p.md" "@$T/ok.txt @$T/secret.txt \n\`$T/ok.txt\`\n\`\`\`\nok\n\`\`\`\n"
}

t_file_drop_url() {   # D43 ⑧: 파일이 아닌 URI(http)만 끌어다 놓으면 받지 않고 기본 동작(글자 놓기)으로 넘긴다
  new_case file_drop_url
  local DS="${DRAG_SOURCE:-$ROOT/target/release/examples/drag_source}"
  [[ -x "$DS" ]] || { echo "  drag_source가 없음"; return 1; }
  printf '앞 줄\n뒤 줄' >"$T/p.md"
  start "$T/p.md" || return 1
  drag_file "http://example.com/page"
  wait_log '로컬 파일이 없는 파일 목록 → 기본 동작' || return 1
  sleep 0.3
  grep -aq '넣기 결과' "$T/log" && { echo "  넣기로 받음:"; grep -a '넣기 결과' "$T/log"; return 1; }
  xdotool windowfocus --sync "$WID"; sleep 0.2
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '앞 줄http://example.com/page\n뒤 줄' || return 1
  # D45 ⑥: 파일과 섞인 목록이면 파일만 넣고, 파일이 아닌 항목은 넣지 않은 수에 센다.
  printf 'ok\n' >"$T/a.txt"
  printf '앞 줄\n뒤 줄' >"$T/p.md"
  start "$T/p.md" || return 1
  drag_file "$T/a.txt" "http://example.com/page"
  wait_log '안내 줄 알림: 파일 내용을 넣었어요 · a.txt · 1줄 · 3B · 넣을 수 없는 파일 1개는 뺐어요' || { grep -a '넣기 결과\|끌어다' "$T/log"; return 1; }
  xdotool windowfocus --sync "$WID"; sleep 0.2
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" "앞 줄\n\`$T/a.txt\`\n\`\`\`\nok\n\`\`\`\n\n뒤 줄"
}

t_file_replace_selection() {   # D43 ⑥: 선택 영역이 있으면 파일·이미지 넣기가 선택을 바꾸고, Ctrl+Z 한 번에 선택했던 글까지 되돌아간다
  new_case file_selection
  printf 'x\n' >"$T/x.txt"
  make_png "$T/clip.png" 20 10 || return 1
  local what undo
  for what in file image; do
    for undo in 0 1; do
      printf 'a SEL b' >"$T/p.md"
      log_clean || return 1; rm -f "$T/log"
      start "$T/p.md" || return 1
      key Home Right Right shift+Right shift+Right shift+Right
      if [[ $what = file ]]; then clip_uris "$T/x.txt"; else clip_xclip -t image/png -i "$T/clip.png"; fi
      key ctrl+v
      wait_log '선택 영역을 넣은 것으로 바꿈' || { clip_stop; echo "  ($what)"; return 1; }
      clip_stop
      [[ $undo = 1 ]] && key ctrl+z
      key ctrl+Return; wait_exit
      expect_rc 0 || return 1
      if [[ $undo = 1 ]]; then
        expect_bytes "$T/p.md" 'a SEL b' || { echo "  ($what) Ctrl+Z 한 번에 되돌아가지 않음"; return 1; }
      elif [[ $what = file ]]; then
        expect_bytes "$T/p.md" "a \n\`$T/x.txt\`\n\`\`\`\nx\n\`\`\`\n b" || return 1
      else
        expect_bytes "$T/p.md" "a \n![이미지 1]($(img_dir)/$(img_files | tail -1))\n b" || return 1
      fi
    done
  done
  # D45 ②: 작업하는 사이 친 글자는 지우지 않는다. 선택 끝에서 친 글자는 범위 밖(선택했던 글은 그대로라 바꿈),
  # 선택 안에 친 글자가 있으면 선택했던 글과 달라 지우지 않고 그 자리에 넣기만 한다.
  local where
  for where in end inside; do
    printf 'a SEL b' >"$T/p.md"
    log_clean || return 1; rm -f "$T/log"
    EXTRA_ENV="LMP_TEST_ATTACH_DELAY_MS=1500" start "$T/p.md" || return 1
    key Home Right Right shift+Right shift+Right shift+Right
    clip_uris "$T/x.txt"
    key ctrl+v
    sleep 0.2
    if [[ $where = end ]]; then key Right; typ 'XYZ'; else key Left Right; typ 'Q'; fi
    wait_log '파일 넣음' 80 || { clip_stop; echo "  ($where)"; return 1; }
    clip_stop
    key ctrl+Return; wait_exit
    expect_rc 0 || return 1
    if [[ $where = end ]]; then
      grep -aq '선택 영역을 넣은 것으로 바꿈' "$T/log" || { echo "  ($where) 선택을 바꾸지 않음"; return 1; }
      expect_bytes "$T/p.md" "a \n\`$T/x.txt\`\n\`\`\`\nx\n\`\`\`\nXYZ b" || { echo "  ($where) 친 글자가 사라짐"; return 1; }
    else
      grep -aq '선택했던 글이 바뀌어 선택을 지우지 않고 넣음' "$T/log" || { echo "  ($where) 로그 없음"; return 1; }
      expect_bytes "$T/p.md" "a \n\`$T/x.txt\`\n\`\`\`\nx\n\`\`\`\nSQEL b" || { echo "  ($where)"; return 1; }
    fi
  done
}

t_file_in_code_block() {   # D43 ⑦: 커서가 펜스 코드 블록 안이면 넣는 블록은 다른 펜스 글자(물결) → 바깥 블록은 원래 자리에서 닫힌다
  new_case file_in_code
  printf 'x = 1\n' >"$T/a.py"
  printf '```text\nA\n```\n뒤\n' >"$T/p.md"
  export LMP_LOG_TAGS=1
  start "$T/p.md" || return 1
  key ctrl+Home Down End
  clip_uris "$T/a.py"
  key ctrl+v
  wait_log "코드 블록 안에 넣음: 바깥 펜스 Some('\`')" || { clip_stop; return 1; }
  clip_stop
  sleep 0.5
  # 0 ```text, 1 A, 2 `경로`, 3 ~~~python, 4 x = 1, 5 ~~~, 6 (빈 줄), 7 ```, 8 뒤
  local t; t=$(tags_at 8:0)
  [[ -n "$t" && "$t" != *lmp-CodeBlock* ]] || { echo "  바깥 블록 뒤 글이 코드가 됨: $t"; return 1; }
  t=$(tags_at 6:0)
  [[ "$t" == *lmp-CodeBlock* ]] || { echo "  바깥 블록이 일찍 닫힘: $t"; return 1; }
  key ctrl+Return; wait_exit
  unset LMP_LOG_TAGS
  expect_rc 0 && expect_bytes "$T/p.md" "\`\`\`text\nA\n\`$T/a.py\`\n~~~python\nx = 1\n~~~\n\n\`\`\`\n뒤\n"
}

t_preedit_late_commit() {   # D43 ⑪: reset 뒤 늦게(비동기로) 확정하는 입력기 → 넣기·기록 패널 열기에서 글자가 두 번 들어가거나 넣은 것 뒤로 가지 않는다
  # 시험용 장치 LMP_TEST_LATE_COMMIT_MS: reset 80ms 뒤 조합 문자열을 입력기 확정처럼 커서 자리에 넣는다 (GNOME Wayland text-input 흉내).
  # GTK 기본 입력기 자체는 reset 때 조합을 지우므로, 들어오는 확정은 이 늦은 확정 하나뿐이다.
  new_case preedit_late
  printf 'x\n' >"$T/x.txt"
  local how
  for how in shortcut paste_path panel; do
    printf 'a' >"$T/p.md"
    log_clean || return 1; rm -f "$T/log"
    EXTRA_ENV="LMP_TEST_LATE_COMMIT_MS=80" start "$T/p.md" || return 1
    typ 'b'
    key dead_acute
    sleep 0.2
    case $how in
      shortcut) key ctrl+o ;;
      paste_path) clip_uris "$T/x.txt"; key ctrl+shift+v ;;
      panel) key ctrl+r ;;
    esac
    wait_log '조합 확정: 늦게 들어옴' || { clip_stop; echo "  ($how)"; return 1; }
    grep -aq '입력기가 확정하지 않아 조합 문자열을 직접 넣음' "$T/log" && { clip_stop; echo "  ($how) 늦은 확정이 왔는데 직접 넣음"; return 1; }
    case $how in
      shortcut) dialog_pick "$T/x.txt" '파일 넣음' || return 1 ;;
      paste_path) wait_log '파일 넣음' || { clip_stop; return 1; }; clip_stop ;;
      panel)
        # D45 ③: 패널(검색 창 포커스)은 확정이 들어온 뒤에 연다.
        wait_log '기록 패널 열기:' || return 1
        local lc lp
        lc=$(grep -an '조합 확정: 늦게 들어옴' "$T/log" | head -1 | cut -d: -f1)
        lp=$(grep -an '기록 패널 열기:' "$T/log" | head -1 | cut -d: -f1)
        (( lc < lp )) || { echo "  확정 전에 패널을 엶 ($lc, $lp)"; return 1; }
        sleep 0.3; key ctrl+r; sleep 0.2 ;;
    esac
    key ctrl+Return; wait_exit
    expect_rc 0 && expect_quiet || return 1
    case $how in
      shortcut) expect_bytes "$T/p.md" "ab´\n\`$T/x.txt\`\n\`\`\`\nx\n\`\`\`\n" || { echo "  ($how)"; return 1; } ;;
      paste_path) expect_bytes "$T/p.md" "ab´ @$T/x.txt " || { echo "  ($how)"; return 1; } ;;
      panel) expect_bytes "$T/p.md" "ab´" || { echo "  ($how)"; return 1; } ;;
    esac
  done
}

t_file_request_during_settle() {   # D45 ④: 확정을 기다리는 중 Ctrl+O 두 번 → 창 하나(두 번째는 무시), 붙여넣기 두 번 → 차례대로 둘 다
  new_case file_request_settle
  printf 'x\n' >"$T/x.txt"
  printf 'a' >"$T/p.md"
  # 늦은 확정 110ms (기다림 150ms 안): 그사이 두 번째 요청이 들어오게.
  EXTRA_ENV="LMP_TEST_LATE_COMMIT_MS=110" start "$T/p.md" || return 1
  typ 'b'
  key dead_acute
  sleep 0.2
  xdotool key --delay 10 ctrl+o ctrl+o
  wait_log '파일 선택 창 열기' || return 1
  sleep 0.6
  [[ $(grep -ac '파일 선택 창 열기' "$T/log") = 1 ]] || { echo "  파일 선택 창을 $(grep -ac '파일 선택 창 열기' "$T/log")번 엶"; return 1; }
  grep -aq '넣기 요청 무시' "$T/log" || { echo "  두 번째 요청을 무시한 로그 없음"; return 1; }
  local wins; wins=$(xdotool search --onlyvisible --pid "$PID" 2>/dev/null | grep -vc "^$WID$")
  [[ "$wins" = 1 ]] || { echo "  다른 창 $wins개"; return 1; }
  dialog_pick "$T/x.txt" '파일 넣음' || return 1
  # 창이 열려 있는 동안·닫힌 뒤: 창이 닫히면 다시 받는다 (무시 상태가 남지 않음).
  key ctrl+o
  wait_log '파일 선택 창 열기 (Files, Content)' || return 1
  [[ $(grep -ac '파일 선택 창 열기' "$T/log") = 2 ]] || { echo "  창을 닫은 뒤 다시 열지 못함"; return 1; }
  local dw; dw=$(xdotool search --onlyvisible --pid "$PID" | grep -v "^$WID$" | head -1)
  xdotool windowfocus --sync "$dw"; sleep 0.3; key Escape; sleep 0.3
  xdotool windowfocus --sync "$WID"; sleep 0.2
  key ctrl+End
  typ 'c'
  key dead_acute
  sleep 0.2
  clip_uris "$T/x.txt"
  xdotool key --delay 10 ctrl+shift+v ctrl+shift+v
  for _ in $(seq 60); do [[ $(grep -ac '파일 넣음' "$T/log") = 3 ]] && break; sleep 0.05; done
  clip_stop
  grep -aq '조합 확정을 기다리는 중: 넣기 요청은 그 뒤에' "$T/log" || { echo "  붙여넣기를 잇지 않음"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet || return 1
  expect_bytes "$T/p.md" "ab´\n\`$T/x.txt\`\n\`\`\`\nx\n\`\`\`\nc´ @$T/x.txt @$T/x.txt "
}

t_file_in_code_closing() {   # D45 ⑤: 펜스 블록 안에 바깥 블록을 닫는 줄이 있는 내용(README의 ```)은 넣지 않고 안내 + [경로만 넣기]
  new_case file_in_code_closing
  printf '# Title\n```bash\nls\n```\ntext\n' >"$T/README.md"
  printf '```rust\nfn a() {}\n```\n뒤\n' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+Home Down End
  clip_uris "$T/README.md"
  key ctrl+v
  wait_log '안내 줄 알림: 코드 블록 안에는 넣을 수 없어요 · README.md · 바깥 블록을 닫는 줄이 있어요' || { clip_stop; grep -a '넣기 결과' "$T/log"; return 1; }
  clip_stop
  sleep 0.3
  grep -aq '파일 넣음' "$T/log" && { echo "  내용을 넣음"; return 1; }
  click_at "${FLASH_BTN[@]}"
  wait_log '파일 넣음 (내용 0, 경로 1)' || return 1
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" "\`\`\`rust\nfn a() {} @$T/README.md \n\`\`\`\n뒤\n"
}

# --- M4 합치기: 파일 넣기가 넣은 코드 블록도 문법 강조 (FILE-2 + SYN-1) ---
t_syntax_inserted_file() {   # 파일 넣기(Ctrl+O)로 들어온 ```python 블록이 칠해진다 (밝은·어두운 테마), 바이트는 넣은 그대로
  new_case syntax_inserted_file
  printf 'def f(x):\n    return None  # 끝\n' >"$T/a.py"
  export LMP_LOG_LINE_Y=2 LMP_LOG_TAGS=1
  local th kw n t
  for th in light dark; do
    printf '' >"$T/p.md"
    if [[ $th = light ]]; then kw=$SYN_KW_LIGHT; else kw=$SYN_KW_DARK; fi
    start --theme "$th" "$T/p.md" || return 1
    key ctrl+o
    wait_log "파일 선택 창 열기 (Files, Content)" || return 1
    dialog_pick "$T/a.py" '파일 넣음' || return 1
    sleep 0.5
    n=$(line_color_px 2 "$kw")
    [[ -n "${SHOT_DIR:-}" ]] && cp "$T/s.png" "$SHOT_DIR/syntax_inserted_$th.png"
    (( n >= 8 )) || { echo "  $th: 넣은 블록의 키워드 색 $n개"; return 1; }
    t=$(tags_at 2:0)
    [[ "$t" == *'lmp-Syn(Keyword)'* ]] || { echo "  $th: def에 키워드 태그 없음: $t"; return 1; }
    key ctrl+Return; wait_exit
    expect_rc 0 || return 1
    expect_bytes "$T/p.md" "\`$T/a.py\`\n\`\`\`python\ndef f(x):\n    return None  # 끝\n\`\`\`\n" || return 1
  done
  unset LMP_LOG_LINE_Y LMP_LOG_TAGS
}

# --- M4 리뷰 수정: 문법 강조 쪽 (D43 ①②, 리뷰 1·2·5·12c) ---
t_git_code_block() {   # INT-11 + SYN-1, D43 ①: 커밋 메시지(한국어 git 템플릿)의 빈 줄에 들여쓴 펜스를 쳐도 죽지 않고, `#` 줄은 강조 없이 주석
  new_case git_code_block
  mkdir -p "$T/.git"
  local m="$T/.git/COMMIT_EDITMSG"
  printf '설치 방법 정리\n\n1. 설치\n\n# 변경 사항에 대한 커밋 메시지를 입력하십시오. '"'"'#'"'"' 문자로 시작하는\n# 줄은 무시되고, 메시지를 입력하지 않으면 커밋이 중지됩니다.\n#\n# 현재 브랜치 main\n' >"$m"
  export LMP_LOG_TAGS=1
  start "$m" || return 1
  key ctrl+Home Down Down Down
  typ '   ```sh'
  sleep 0.4
  alive || { echo "  펜스를 치자 끝남"; return 1; }
  ! grep -aq 'panicked\|패닉' "$T/log" || { echo "  패닉:"; grep -a 'panicked\|패닉' "$T/log" | head -3; return 1; }
  # 주석 줄(5·8번 줄 = 0부터 4·7)은 주석 태그만, 강조 태그 없음.
  local t l
  for l in 4 7; do
    t=$(tags_at "$l:0")
    [[ "$t" == *'lmp-Comment'* && "$t" != *'lmp-Syn('* ]] || { echo "  $l번 줄 주석이 아님: $t"; return 1; }
  done
  # 블록 안(목록 항목 들여쓰기) 코드 줄은 칠한다.
  key Return; typ '   echo "가"'
  sleep 0.4
  t=$(tags_at '4:8')
  [[ "$t" == *'lmp-Syn(Str)'* ]] || { echo "  코드 줄 문자열이 칠해지지 않음: $t"; return 1; }
  key ctrl+Return; wait_exit
  unset LMP_LOG_TAGS
  expect_rc 0 || return 1
  expect_bytes "$m" '설치 방법 정리\n\n1. 설치\n   ```sh\n   echo "가"\n# 변경 사항에 대한 커밋 메시지를 입력하십시오. '"'"'#'"'"' 문자로 시작하는\n# 줄은 무시되고, 메시지를 입력하지 않으면 커밋이 중지됩니다.\n#\n# 현재 브랜치 main\n'
}

t_syntax_big_insert() {   # D43 ②: 큰 파일을 넣어도 지금은 보이는 곳·커서 근처만 칠하고(줄 수 상한) 나머지는 유휴 시간에 — 끝 줄까지 칠해진다
  new_case syntax_big_insert
  # 넣은 블록 끝 줄의 강조까지 보므로 긴 코드 블록 접기(MD-14)는 끈다 (접은 채로 넣기는 t_code_fold_big_insert).
  printf '[files]\nmax_lines = 20000\nmax_bytes = 524288\n[appearance]\nfold_code_lines = 0\n' | write_config
  local i
  for i in $(seq 4000); do printf 'fn f%d() { let s = "줄 %d"; } // 주석\n' "$i" "$i"; done >"$T/big.rs"
  printf '설명:\n\n끝\n' >"$T/p.md"
  export LMP_LOG_TAGS=1
  start "$T/p.md" || return 1
  key ctrl+Home Down
  clip_uris "$T/big.rs"
  # 높이를 재기 전 줄 때문에 보이는 범위가 문서 전체가 되던 것은 넣을 때마다 달랐다 (약 40%): 여러 번 넣는다.
  local try from painted
  for try in 1 2 3 4; do
    from=$(grep -ac . "$T/log")
    key ctrl+v
    wait_log '파일 넣음 (내용 1, 경로 0)' || { clip_stop; return 1; }
    sleep 0.3
    painted=$(tail -n +"$((from + 1))" "$T/log" | awk '/파일 넣음/{f=1} f && /프리뷰:/ {print; exit}' | sed 's/.*다시 칠한 줄 \([0-9]*\)\/.*/\1/')
    [[ -n "$painted" ]] && (( painted <= 400 )) || { clip_stop; echo "  $try번째 넣기: 한 번에 칠한 줄 ${painted:-?} (상한 400)"; return 1; }
    [[ $try -lt 4 ]] && { key ctrl+z; sleep 0.5; }
  done
  clip_stop
  sleep 1.5
  # 넣은 블록의 첫·끝 내용 줄 (0부터): 1번 줄 경로, 2번 펜스, 3~4002 내용, 4003 닫는 펜스.
  local t
  for i in 3 4002; do
    t=$(tags_at "$i:0")
    [[ "$t" == *'lmp-Syn(Keyword)'* ]] || { echo "  $i번 줄 fn이 칠해지지 않음: $t"; return 1; }
  done
  ! grep -aq '줄 안 위치 보정' "$T/log" || { echo "  위치 보정 로그"; return 1; }
  key ctrl+Return; wait_exit
  unset LMP_LOG_TAGS
  expect_rc 0 || return 1
  cmp -s <(sed -n "4,4003p" "$T/p.md") "$T/big.rs" || { echo "  넣은 내용이 다름"; return 1; }
}

t_syntax_startup_top() {   # 리뷰 5: 커서가 문서 끝이어도 창이 뜨기 전 첫 칠하기에서 처음 보일 문서 맨 위의 코드를 강조한다
  new_case syntax_startup_top
  { printf '```rust\nfn main() {}\n```\n'; local i; for i in $(seq 400); do printf '줄 %d\n' "$i"; done; } >"$T/p.md"
  export LMP_LOG_TAGS=1
  start "$T/p.md" || return 1
  unset LMP_LOG_TAGS
  # 첫 태그 기록 = 창이 뜨기 전 첫 칠하기.
  local t; t=$(grep -a '태그 ' "$T/log" | head -1 | grep -o "\[1:0 '[^']*' \[[^]]*\]" | head -1)
  [[ "$t" == *'lmp-Syn(Keyword)'* ]] || { echo "  첫 칠하기에서 맨 위 코드가 강조되지 않음: $t"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0
}

t_syntax_cache_partial_sweep() {   # 리뷰 12c: 중간부터 시작한 훑기가 끝나도 위쪽에 아직 있는 블록의 토큰 캐시는 버리지 않는다
  new_case syntax_cache_partial_sweep
  { printf '```py\ndef a(): pass\n```\n글\n```rust\n'; local i; for i in $(seq 300); do printf 'fn x%d() {}\n' "$i"; done; printf '```\n'; } >"$T/p.md"
  start "$T/p.md" || return 1
  sleep 0.5
  local n0; n0=$(grep -ac '문법 강조: Python' "$T/log")
  [[ "$n0" = 1 ]] || { echo "  시작 뒤 Python 블록 나누기 $n0번"; return 1; }
  # 긴 rust 블록에 들어갔다(원문 줄이 화면 아래로) 나온다 → 보이는 곳 아래부터 훑기 → 끝.
  key ctrl+Home Down Down Down Down; sleep 0.6
  key Up; sleep 0.6
  # 위쪽 Python 블록이 다시 칠해지는 입력 (블록 밖 글자): 캐시가 남아 있으면 다시 나누지 않는다.
  key End; typ 'x'; sleep 0.6
  local n1; n1=$(grep -ac '문법 강조: Python' "$T/log")
  [[ "$n1" = 1 ]] || { echo "  Python 블록을 다시 나눔 ($n1번): 캐시를 버림"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0
}

# --- 안내 줄 글자 수 (WIN-7, D60) ------------------------------------------------
last_count() { grep -a '안내 줄 글자 수: ' "$T/log" | tail -1 | sed 's/.*안내 줄 글자 수: //'; }
# expect_count '3줄 · 12자': 마지막 글자 수 줄이 그것이 될 때까지 기다린다.
expect_count() {
  local i; for i in $(seq 40); do [[ "$(last_count)" = "$1" ]] && return 0; sleep 0.05; done
  echo "  글자 수 기대 '$1', 실제 '$(last_count)'"; return 1
}

t_char_count() {   # WIN-7, D60: 한글·영문 글자 수 (줄바꿈은 빼고 공백은 셈), 치면 바뀜, 선택하면 "(선택 N자)", 천 단위 쉼표
  new_case char_count
  printf '# 제목\n한글 abc\n' >"$T/p.md"
  start "$T/p.md" || return 1
  expect_count '2줄 · 10자' || return 1
  typ 'xy'
  expect_count '3줄 · 12자' || return 1
  key shift+Home
  expect_count '3줄 · 12자 (선택 2자)' || return 1
  key ctrl+a
  expect_count '3줄 · 12자 (선택 12자)' || return 1
  key ctrl+End
  expect_count '3줄 · 12자' || return 1
  key shift+Left shift+Left shift+Left shift+Left   # 줄을 걸친 선택 "c\nxy": 줄바꿈은 세지 않는다
  expect_count '3줄 · 12자 (선택 3자)' || return 1
  key ctrl+End BackSpace
  expect_count '3줄 · 11자' || return 1
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" '# 제목\n한글 abc\nx' || return 1
  # 천 단위 쉼표
  new_case char_count_big
  { printf 'a%.0s' $(seq 1234); printf '\n'; } >"$T/p.md"
  start "$T/p.md" || return 1
  expect_count '1줄 · 1,234자' || return 1
  key shift+Escape; wait_exit; expect_rc 0
}

t_char_count_crlf() {   # WIN-7, D60: CRLF 문서는 \r도 세지 않는다. 지우면 바뀐 부분만 반영
  new_case char_count_crlf
  printf 'a\r\nb\r\n' >"$T/p.md"
  start "$T/p.md" || return 1
  expect_count '2줄 · 2자' || return 1
  typ 'c'; key Return; typ 'd'
  expect_count '4줄 · 4자' || return 1
  key ctrl+a
  expect_count '4줄 · 4자 (선택 4자)' || return 1
  key ctrl+End BackSpace BackSpace   # d와 CRLF 줄바꿈(\r\n 함께)
  expect_count '3줄 · 3자' || return 1
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" 'a\r\nb\r\nc'
}

last_level() { grep -a '안내 줄 글자 수 칸: ' "$T/log" | tail -1 | sed 's/.*안내 줄 글자 수 칸: //'; }
# expect_level '0 (마크다운 · 60줄 · 1,320자)': 마지막 칸 줄이 그것이 될 때까지 기다린다.
expect_level() {
  local i; for i in $(seq 40); do [[ "$(last_level)" = "$1" ]] && return 0; sleep 0.05; done
  echo "  칸 기대 '$1', 실제 '$(last_level)'"; return 1
}
# 마지막 글자 수가 저장된 파일 기준 글자 수(BOM·줄바꿈 뺌)와 같은지. 저장한 뒤 부른다.
expect_count_file() {
  local want got
  want=$(python3 -I -c 'import sys;t=open(sys.argv[1],encoding="utf-8-sig").read();print(len(t)-t.count("\r")-t.count("\n"))' "$T/p.md")
  got=$(last_count | sed -n 's/.*· \([0-9,]*\)자.*/\1/p' | tr -d ,)
  [[ "$want" = "$got" ]] || { echo "  마지막 글자 수 $got, 파일 기준 $want ($(last_count))"; return 1; }
}

t_char_count_states() {   # WIN-7, D60: 찾기·기록 패널을 닫고 기본 상태로 돌아오면 600px 창에서 다시 다 보인다
  new_case char_count_states
  { for _ in $(seq 60); do printf '가나다라마바사아자차카타파하 가나다라마바사\n'; done; } >"$T/p.md"
  start "$T/p.md" || return 1
  expect_level '0 (마크다운 · 60줄 · 1,320자)' || return 1
  key ctrl+f; wait_log '안내 줄 상태: find' || return 1
  key ctrl+f; wait_log '찾기 닫기' || return 1
  sleep 0.3; expect_level '0 (마크다운 · 60줄 · 1,320자)' || return 1
  key ctrl+r; wait_log '안내 줄 상태: panel' || return 1
  key ctrl+r; sleep 0.3
  grep -a '안내 줄 상태' "$T/log" | tail -1 | grep -q default || { echo "  기본 상태로 돌아오지 않음"; return 1; }
  expect_level '0 (마크다운 · 60줄 · 1,320자)' || return 1
  key shift+Escape; wait_exit; expect_rc 0 && expect_quiet
}

t_char_count_indent() {   # WIN-7, D60: 여러 줄을 선택한 채 Tab·Shift+Tab으로 들여쓰면 선택 글자 수도 바뀐다
  new_case char_count_indent
  printf 'a\nb\nc' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+a
  expect_count '3줄 · 3자 (선택 3자)' || return 1
  key Tab
  # 줄마다 공백 2개 (spaces-2). 선택 시작 자리에 넣은 첫 줄 공백은 선택 밖에 남는다 (GTK 표지 자리) → 실제 선택 7자.
  expect_count '3줄 · 9자 (선택 7자)' || return 1
  key shift+Tab
  expect_count '3줄 · 3자 (선택 3자)' || return 1
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_count_file
}

t_char_count_edits() {   # WIN-7, D60: 실행 취소·다시 실행·모두 바꾸기·붙여넣기 뒤에도 글자 수 = 저장된 파일의 글자 수
  new_case char_count_edits
  printf -- '- 하나\r\n- 둘 cat\r\ncat cat\r\n' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+Home End Return; typ 'abc'
  key ctrl+z ctrl+z ctrl+shift+z
  key ctrl+h; wait_log '찾기 열기: 바꾸기' || return 1
  typ 'cat'; key Tab; typ 'dog x'
  click_at "$REPL_ALL_X" "$REPL_ROW_Y"
  wait_log '찾기: 모두 바꾸기' || return 1
  key ctrl+h; sleep 0.2
  key ctrl+End shift+Up ctrl+c End ctrl+v
  key ctrl+Home Delete BackSpace
  sleep 0.3
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_count_file
}

t_char_count_first_frame() {   # WIN-7, D60: 첫 프레임부터 맞는 줄 수·글자 수 (창을 띄우기 전에 문구를 넣는다)
  new_case char_count_first_frame
  printf '# 제목\n한글 abc\n' >"$T/p.md"
  start "$T/p.md" || return 1
  local before; before=$(sed -n '1,/첫 프레임/p' "$T/log")
  grep -aqF '안내 줄 글자 수 칸: 0 (마크다운 · 2줄 · 10자)' <<<"$before" ||
    { echo "  첫 프레임 전에 글자 수 문구가 없음: $(grep -a '안내 줄 글자 수 칸' "$T/log" | head -2)"; return 1; }
  key shift+Escape; wait_exit; expect_rc 0
}

t_char_count_narrow_big() {   # WIN-7, D60: 가장 좁은 창에서 1만 자가 넘는 선택도 숫자가 잘리지 않는다 (만 단위로 줄임)
  new_case char_count_narrow_big
  write_config <<'EOF'
[window]
width = 360
height = 300
remember_size = false
EOF
  python3 -I -c 'import sys
open(sys.argv[1],"w").write(("가"*200+"\n")*600)' "$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+a
  expect_count '600줄 · 120,000자 (선택 120,000자)' || return 1
  sleep 0.3
  shot char_count_narrow_big
  grep -aq '안내 줄 글자 수 칸: .*말줄임' "$T/log" && { echo "  말줄임: $(grep -a '말줄임' "$T/log" | tail -1)"; return 1; }
  [[ "$(last_level)" == *'선택 12'* ]] ||
    { echo "  선택 수가 보이지 않음: $(last_level)"; return 1; }
  key shift+Escape; wait_exit 10; expect_rc 0
}

# 보이는 override-redirect 창(툴팁·팝업) 수.
visible_popups() {
  local n=0 w
  for w in $(xwininfo -root -children 2>/dev/null | awk '/^ +0x/{print $1}'); do
    xwininfo -id "$w" 2>/dev/null | grep -q 'Map State: IsViewable' || continue
    xwininfo -id "$w" 2>/dev/null | grep -q 'Override Redirect State: yes' || continue
    n=$((n + 1))
  done
  echo "$n"
}

t_char_count_tooltip() {   # WIN-7, D60: 버튼 툴팁이 떠 있어도 칸 다시 고르기가 돌지 않고, 키를 치면 툴팁이 내려간다
  command -v xwininfo >/dev/null || return 77
  new_case char_count_tooltip
  printf 'abc\n' >"$T/p.md"
  start "$T/p.md" || return 1
  xdotool mousemove --window "$WID" "$IMG_BTN_X" "$BAR_Y"; sleep 1.5
  [[ "$(visible_popups)" -ge 1 ]] || { echo "  버튼 툴팁이 뜨지 않음 (시험 조건)"; return 1; }
  local n0; n0=$(grep -ac '안내 줄 글자 수 칸 다시 고름' "$T/log")
  sleep 1
  local n1; n1=$(grep -ac '안내 줄 글자 수 칸 다시 고름' "$T/log")
  [[ "$n0" = "$n1" ]] || { echo "  가만히 있는데 칸을 다시 고름 ($n0 → $n1)"; return 1; }
  xdotool key --delay 40 x; sleep 1
  [[ "$(visible_popups)" = 0 ]] || { echo "  키를 친 뒤에도 툴팁이 남음"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" 'abc\nx'
}

t_char_count_tooltip_widen() {   # WIN-7, D60: 좁은 창에서 칸 툴팁(전체 문구)이 뜬 채 창을 넓히면 칸이 다 보이고 툴팁이 내려간다
  command -v xwininfo >/dev/null || return 77
  new_case char_count_tooltip_widen
  write_config <<'EOF'
[window]
width = 360
height = 300
remember_size = false
EOF
  { for _ in $(seq 60); do printf '가나다라마바사아자차카타파하 가나다라마바사\n'; done; } >"$T/p.md"
  start "$T/p.md" || return 1
  expect_level '2 (1,320자)' || return 1
  local h; h=$(win_geom "$WID" | awk '{print $4}')
  xdotool mousemove --window "$WID" 20 $((h - 12)); sleep 1.5
  [[ "$(visible_popups)" -ge 1 ]] || { echo "  칸 툴팁이 뜨지 않음 (시험 조건)"; return 1; }
  xdotool windowsize "$WID" 700 "$h"
  expect_level '0 (마크다운 · 60줄 · 1,320자)' || return 1
  sleep 1
  [[ "$(visible_popups)" = 0 ]] || { echo "  칸이 다 보이는데 툴팁이 남음"; return 1; }
  key shift+Escape; wait_exit; expect_rc 0 && expect_quiet
}

t_char_count_narrow() {   # WIN-7, D60: 좁은 창에서는 글자 수 칸의 문구를 줄여 단축키 칩과 겹치거나 잘리지 않고, 창을 넓히지 않는다
  new_case char_count_narrow
  write_config <<'EOF'
[window]
width = 360
height = 300
remember_size = false
EOF
  { for _ in $(seq 60); do printf '가나다라마바사아자차카타파하 가나다라마바사\n'; done; } >"$T/p.md"
  start "$T/p.md" || return 1
  wait_log '안내 줄 글자 수 칸: [12] ' || return 1   # "마크다운 · "을 뺌 (또는 줄 수까지)
  local g0; g0=$(win_geom "$WID")
  shot char_count_narrow
  key ctrl+a
  expect_count '60줄 · 1,320자 (선택 1,320자)' || return 1
  wait_log '안내 줄 글자 수 칸: [23] ' || return 1   # 선택이 붙으면 더 줄인다
  sleep 0.3
  shot char_count_narrow_sel
  local g1; g1=$(win_geom "$WID")
  [[ "$g0" = "$g1" ]] || { echo "  선택하니 창 크기가 바뀜: $g0 → $g1"; return 1; }
  key ctrl+End
  xdotool windowsize "$WID" 600 400; sleep 0.4
  wait_log '안내 줄 글자 수 칸: 0 (마크다운 · 60줄 · 1,320자)' || return 1   # 기본 크기(600px)에서는 다 보인다
  key ctrl+a
  expect_count '60줄 · 1,320자 (선택 1,320자)' || return 1
  sleep 0.3
  local lv; lv=$(grep -a '안내 줄 글자 수 칸: ' "$T/log" | tail -1)
  [[ "$lv" == *'칸: 0 ('* ]] || { echo "  600px에서 선택 글자 수까지 다 보이지 않음: $lv"; return 1; }
  shot char_count_600
  key shift+Escape; wait_exit; expect_rc 0 && expect_quiet
}

# --- 찾기·바꾸기 상자 (EDIT-9, D55) ---------------------------------------------
# 상자 좌표 (창 기준, 600px 창, 상단 바 버튼과 같은 조건에서 잰 값). 상자는 편집 영역 오른쪽 위에 뜬다. 배치를 바꾸면 다시 잴 것.
FIND_BTN_X=360     # 상단 바 찾기 버튼 (BAR_Y, 표 버튼 왼쪽)
FIND_ROW_Y=57      # 첫 줄: 찾을 글 · Aa · 개수 · ↑ ↓ ×
FIND_AA_X=426
REPL_ROW_Y=86      # 둘째 줄(바꾸기 모드): 바꿀 글 · [바꾸기] · [모두 바꾸기]
REPL_ALL_X=540
last_find() { grep -a '찾기: "' "$T/log" | tail -1; }
# expect_find '"q" 1/3': 마지막 찾기 상태 줄이 그것이 될 때까지 기다린다.
expect_find() {
  local i; for i in $(seq 40); do last_find | grep -qF -- "찾기: $1" && return 0; sleep 0.05; done
  echo "  찾기 상태 기대 '$1', 실제: $(last_find)"; return 1
}

t_find_basic() {   # EDIT-9: Ctrl+F, 대소문자 무시, Enter·Shift+Enter(돌아감), Esc는 아무 일도 없음, Aa, 닫으면 지금 결과가 선택
  new_case find_basic
  printf 'token one\nToken two\nthe token\n' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+Home ctrl+f
  wait_log '찾기 열기: 찾기' || return 1
  wait_log '안내 줄 상태: find' || return 1
  typ 'token'
  expect_find '"token" 1/3' || return 1
  key Return;        expect_find '"token" 2/3' || return 1
  key Return Return; expect_find '"token" 1/3' || return 1   # 끝에서 처음으로
  key shift+Return;  expect_find '"token" 3/3' || return 1   # 처음에서 끝으로
  key Escape; sleep 0.2
  grep -aq '찾기 닫기' "$T/log" && { echo "  Esc에 닫힘 (Esc 단독은 입력기 몫, EXIT-3)"; return 1; }
  click_at "$FIND_AA_X" "$FIND_ROW_Y"   # 대소문자 구분: Token은 빠지고 지금 결과는 그대로
  wait_log '찾기: 대소문자 구분 켬' || return 1
  expect_find '"token" 2/2' || return 1
  key ctrl+f                            # 칸에서 같은 단축키 = 닫기
  wait_log '찾기 닫기' || return 1
  wait_log '안내 줄 상태: default' || return 1
  key ctrl+f                            # 선택(지금 결과)으로 다시 열어도 지금 결과는 그대로 (칸이 PRIMARY를 가져가도)
  wait_log '찾기 열기: 찾기 (선택한 글)' || return 1
  sleep 0.3
  expect_find '"token" 2/2' || return 1
  key ctrl+f; sleep 0.2
  typ 'X'                               # 닫은 뒤 지금 결과가 선택돼 있어 그 자리를 덮어쓴다
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" 'token one\nToken two\nthe X\n'
}

t_find_replace() {   # EDIT-9: Ctrl+H, Tab = 바꿀 글 칸, Enter = 바꾸고 다음, 모두 바꾸기(알림), 칸에서 Ctrl+Z = 문서 되돌리기
  new_case find_replace
  printf 'a cat and a cat\ncat\n' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+Home ctrl+h
  wait_log '찾기 열기: 바꾸기' || return 1
  typ 'cat'; expect_find '"cat" 1/3' || return 1
  key Tab; typ 'dog'
  key shift+Tab Tab                     # 칸을 오가며 글을 모두 골라도(PRIMARY 선택) 문서의 지금 결과는 그대로
  key Return
  wait_log '찾기: 바꾸기 1곳' || return 1
  expect_find '"cat" 1/2' || return 1
  click_at "$REPL_ALL_X" "$REPL_ROW_Y"
  wait_log '찾기: 모두 바꾸기 2곳' || return 1
  wait_log '안내 줄 알림: 2곳을 바꿨어요' || return 1
  expect_find '"cat" 결과 없음' || return 1
  key ctrl+z                            # 모두 바꾸기는 한 번에 되돌린다 (바꾸기 1곳은 남음)
  wait_log '찾기: 칸에서 Ctrl+Z → 문서 되돌리기' || return 1
  expect_find '"cat" 1/2' || return 1      # GTK 되돌리기는 되살린 글을 고른다: 그것이 지금 결과
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" 'a dog and a cat\ncat\n'
}

t_find_covered() {   # EDIT-9: 상자에 가린 결과(첫 줄 오른쪽)는 위 여백을 더해 내리고, 닫으면 여백을 되돌린다
  new_case find_covered
  printf 'The quick brown fox jumps over the lazy dog zzz\nsecond line\nthird zzz\n' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+Home ctrl+f; typ 'zzz'
  expect_find '"zzz" 1/2' || return 1
  wait_log '찾기: 상자에 가린 결과를' || return 1
  key ctrl+f; wait_log '찾기 닫기' || return 1
  key ctrl+f                            # 같은 글(선택)로 다시 열기: 결과를 다시 고르지 않아도 다시 내린다
  wait_log '찾기 열기: 찾기 (선택한 글)' || return 1
  local i n; for i in $(seq 40); do n=$(grep -ac '찾기: 상자에 가린 결과를' "$T/log"); [[ $n -ge 2 ]] && break; sleep 0.05; done
  [[ $n -ge 2 ]] || { echo "  다시 연 뒤 가린 결과를 내리지 않음"; return 1; }
  key ctrl+f; wait_log '찾기 닫기' || return 1
  sleep 0.3
  click_at 12 88                        # 여백을 되돌렸으면 둘째 줄 맨 앞 (안 되돌렸으면 첫 줄)
  typ 'Q'
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" 'The quick brown fox jumps over the lazy dog zzz\nQsecond line\nthird zzz\n'
}

t_find_panel() {   # EDIT-9: 상단 바 찾기 버튼(열고 닫기), 기록 패널을 열면 상자를 닫고, 패널이 열린 동안 Ctrl+F는 아무 일도 없음
  new_case find_panel
  printf 'abc\n' >"$T/p.md"
  start "$T/p.md" || return 1
  click_at "$FIND_BTN_X" "$BAR_Y"; wait_log '찾기 열기: 찾기' || return 1
  click_at "$FIND_BTN_X" "$BAR_Y"; wait_log '찾기 닫기' || return 1
  key ctrl+h; wait_log '찾기 열기: 바꾸기' || return 1
  click_at "$HIST_BTN_X" "$BAR_Y"; wait_log '기록 패널 열기' || return 1
  [[ $(grep -ac '찾기 닫기' "$T/log") = 2 ]] || { echo "  기록 패널을 열 때 찾기 상자를 닫지 않음"; return 1; }
  key ctrl+f; sleep 0.3
  [[ $(grep -ac '찾기 열기' "$T/log") = 2 ]] || { echo "  기록 패널이 열린 동안 찾기가 열림"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" 'abc\n'
}

t_find_preedit_enter() {   # EDIT-9: 찾을 글 칸에서 조합 중 Enter는 입력기가 확정만 하고, 다음 Enter가 다음 결과
  # ibus가 없어 GTK 기본 입력기의 유니코드 입력(Ctrl+Shift+U)으로 조합 상태를 만든다 (hist_search_preedit_enter와 같은 방법).
  new_case find_preedit_enter
  printf '세션 만료\n세션\n' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+Home ctrl+f
  xdotool type -- "세"; sleep 0.3
  key ctrl+shift+u; typ 'c158'          # '션' 조합 중
  key Return
  wait_log '찾기: 조합 중 Enter → 입력기' || return 1
  expect_find '"세션" 1/2' || return 1
  key Return; expect_find '"세션" 2/2' || return 1
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" '세션 만료\n세션\n'
}

t_find_preedit_close() {   # EDIT-9: 칸에서 조합 중 닫기·모드 바꾸기는 조합을 칸에 먼저 확정한 뒤 편집 영역으로 (문서에 새지 않음)
  # 데드 키(´) 조합: GTK 기본 입력기는 reset 때 지우므로 칸에 직접 넣는 길이 돈다.
  new_case find_preedit_close
  printf 'tok one\ntok\n' >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+Home ctrl+f; typ 'tok'
  expect_find '"tok" 1/2' || return 1
  key dead_acute; sleep 0.2
  key ctrl+h                            # 모드 바꾸기 (바꿀 글 칸으로 포커스가 감)
  wait_log '찾기: 조합 중 모드 바꾸기: "´" 먼저 확정' || return 1
  wait_log '찾기: 바꾸기 모드' || return 1
  grep -aq '찾기: 입력기가 확정하지 않아 조합 문자열을 칸에 직접 넣음' "$T/log" || { echo "  조합 문자열을 칸에 넣지 않음"; return 1; }
  expect_find '"tok´" 결과 없음' || return 1
  typ 'x'; key dead_acute; sleep 0.2
  key ctrl+h                            # 닫기
  wait_log '찾기: 조합 중 찾기 닫기: "´" 먼저 확정' || return 1
  wait_log '찾기 닫기' || return 1
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" 'tok one\ntok\n'
}

t_find_preedit_open() {   # EDIT-9: 편집 영역에서 조합 중 Ctrl+F는 조합을 문서에 먼저 확정한 뒤 연다 (D43 ③과 같은 길)
  # GTK 기본 입력기의 데드 키(´) 조합을 쓴다 (file_preedit_insert와 같은 방법: reset 때 지우는 입력기라 직접 넣는 길이 돈다).
  new_case find_preedit_open
  printf 'a' >"$T/p.md"
  start "$T/p.md" || return 1
  typ 'b'
  key dead_acute
  sleep 0.2
  key ctrl+f
  wait_log '조합 중 찾기 열기: "´" 먼저 확정' || return 1
  wait_log '찾기 열기: 찾기' || return 1
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" 'ab´'
}

# --- @ 파일 경로 자동 완성 (EDIT-10, D57) ----------------------------------------

# pc_proj <폴더> <파일...>: 빈 파일들로 작업 폴더를 만든다.
pc_proj() { local d="$1" f; shift; for f in "$@"; do mkdir -p "$d/$(dirname "$f")"; : >"$d/$f"; done; }
# pc_start <작업 폴더> <인자...>: 그 폴더를 작업 폴더로 lmp를 띄운다 (CLI가 프로젝트 루트에서 띄우는 것과 같음).
pc_start() { local d="$1"; shift; pushd "$d" >/dev/null || return 1; start "$@"; local r=$?; popd >/dev/null; return $r; }
log_count() { grep -ac -- "$1" "$T/log" 2>/dev/null; }

t_path_complete_git() {   # EDIT-10: git 저장소에서 @ma → Enter = @src/main.rs + 공백, 실행 취소 뒤에는 안 뜸, 기록 패널이 닫음, Esc 뒤 커서 이동·↑·Enter는 그대로
  new_case path_complete_git
  pc_proj "$T/proj" src/main.rs src/lib.rs docs/guide.md README.md build/out.o
  printf 'build/\n' >"$T/proj/.gitignore"
  git -C "$T/proj" init -q && git -C "$T/proj" add src/lib.rs || { echo "  git init 실패"; return 1; }
  printf 'line1\n' >"$T/p.md"
  pc_start "$T/proj" "$T/p.md" || return 1
  typ 'see @ma'
  wait_log '경로 완성: 모음 git 7개' || return 1   # src/ main.rs lib.rs docs/ guide.md README.md .gitignore (build/는 무시됨)
  wait_log '"ma" 1개' || return 1
  key Return
  wait_log '경로 완성: 넣기 src/main.rs' || return 1
  typ 'x'
  key ctrl+z; key ctrl+z                 # x, 넣기를 차례로 되돌림 → "see @ma". 실행 취소는 친 글자가 아니라 목록을 열지 않는다
  sleep 0.3
  [[ "$(log_count '경로 완성: 열기')" = 1 ]] || { echo "  실행 취소 뒤 목록이 뜸"; return 1; }
  typ 'i'                                # 그 낱말에서 다시 치면 뜬다
  wait_log '경로 완성: 열기 "mai" 1개' || return 1
  local closed; closed=$(log_count '경로 완성: 닫기')
  key ctrl+r                             # 기록 패널이 목록을 닫는다
  wait_log '기록 패널 만듦' || return 1
  [[ "$(log_count '경로 완성: 닫기')" -gt "$closed" ]] || { echo "  기록 패널이 목록을 닫지 않음"; return 1; }
  key ctrl+r
  typ 'n'
  wait_log '경로 완성: 열기 "main" 1개' || return 1
  key Escape                             # 목록만 닫고(EXIT-3) 같은 낱말에서 커서만 옮기면 다시 뜨지 않음
  sleep 0.2
  alive || { echo "  Esc로 창이 닫힘"; return 1; }
  key Left; sleep 0.3
  [[ "$(log_count '경로 완성: 열기')" = 3 ]] || { echo "  Esc 뒤 커서 이동으로 목록이 다시 뜸"; return 1; }
  key Up; typ 'Z'                        # ↑는 줄 이동
  key ctrl+End; key Return; typ 'y'      # Enter는 줄바꿈
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" 'line1Z\nsee @main\ny'
}

t_path_complete_noopen() {   # EDIT-10: 친 글자가 아닌 `@낱말`(시작 문서, Alt+↑ 기록)에서는 뜨지 않음. 낱말 가운데서 넣기, 정확한 파일 경로
  new_case path_complete_noopen
  pc_proj "$T/proj" src/main.rs examples/src/main.rs notes.md
  printf 'fix @src/main.rs' >"$T/p.md"   # Claude Code 프롬프트에 이미 있던 @경로 끝에 커서
  pc_start "$T/proj" "$T/p.md" || return 1
  key Return; typ 'see @notes.md'
  key Escape
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'fix @src/main.rs\nsee @notes.md' || return 1
  local opened; opened=$(log_count '경로 완성: 열기')
  printf 'see @notes.md' >"$T/p.md"
  pc_start "$T/proj" "$T/p.md" || return 1
  key ctrl+End; key Return
  key alt+Up                             # 기록 "fix @src/main.rs\nsee @notes.md" 불러오기: 커서가 @notes.md 끝
  sleep 0.3; key Return; typ 'a'
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'fix @src/main.rs\nsee @notes.md\na' || return 1
  [[ "$(log_count '경로 완성: 열기')" = "$opened" ]] || { echo "  친 글자가 아닌 @낱말에서 목록이 뜸"; return 1; }
  : >"$T/p.md"
  pc_start "$T/proj" "$T/p.md" || return 1
  typ '@src/main.rs'                     # 정확한 경로: 더 긴 examples/src/main.rs로 바뀌지 않는다
  wait_log '"src/main.rs" 2개' || return 1
  key Return
  wait_log '경로 완성: 넣기 src/main.rs' || return 1
  typ '@main.rs'; wait_log '"main.rs" 2개' || return 1
  key Left Left Left                     # 낱말 가운데 "@mai|n.rs"에서 넣어도 뒤 조각까지 바꾼다
  wait_log '"main" 2개' || return 1
  key Return
  typ '@ex'; wait_log '"ex" 3개' || return 1
  xdotool key --delay 0 BackSpace BackSpace BackSpace Return; sleep 0.3   # 몰려 온 키: @ex를 다 지운 뒤 Enter는 줄바꿈 (낡은 목록으로 넣지 않음)
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" '@src/main.rs @src/main.rs \n'
}

t_path_complete_click_preedit() {   # EDIT-10, D43 ③: 조합 중 목록을 누르면 조합을 먼저 끝낸 뒤 넣는다 (Ctrl+Shift+U 유니코드 입력으로 흉내)
  new_case path_complete_click_preedit
  pc_proj "$T/proj" src/main.rs
  : >"$T/p.md"
  pc_start "$T/proj" "$T/p.md" || return 1
  typ '@ma'
  wait_log '"ma" 1개' || return 1
  key ctrl+shift+u; typ '4'              # 조합 중 "u4"
  xdotool mousemove --window "$WID" 100 96 click 1; sleep 0.5   # 첫 줄 (src/main.rs)
  wait_log '조합 중 경로 넣기' || return 1
  wait_log '경로 완성: 넣기 src/main.rs' || return 1
  typ 'z'
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" '@src/main.rs z'
}

t_path_complete_paste() {   # EDIT-10: 붙여넣기(Shift+Insert, Ctrl+Shift+V를 Shift 먼저, 친 뒤 바로 가운데 클릭)로 들어온 @낱말에서는 뜨지 않는다
  new_case path_complete_paste
  pc_proj "$T/proj" src/main.rs
  : >"$T/p.md"
  pc_start "$T/proj" "$T/p.md" || return 1
  printf 'see @src/ma' >"$T/clip.txt"; clip_xclip -i "$T/clip.txt"
  typ 'a '; key shift+Insert; sleep 0.4
  key Return
  typ 'b '; xdotool keydown shift keydown ctrl key v keyup ctrl keyup shift; sleep 0.4
  key Return
  clip_stop
  printf ' @src/ma' | xclip -quiet -selection primary >/dev/null 2>&1 & local P=$!; sleep 0.3
  typ 'c'; xdotool mousemove --window "$WID" 300 120 click 2; sleep 0.5
  kill "$P" 2>/dev/null; wait "$P" 2>/dev/null
  key ctrl+End; key Return; typ 'z'
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet || return 1
  ! grep -aq '경로 완성: 열기' "$T/log" || { echo "  붙여넣기로 목록이 뜸"; grep -a '경로 완성' "$T/log"; return 1; }
  grep -qF 'a see @src/ma' "$T/p.md" && grep -qF 'b see @src/ma' "$T/p.md" && grep -qF 'c @src/ma' "$T/p.md" \
    || { echo "  붙여 넣지 않음:"; cat "$T/p.md"; return 1; }
}

t_path_complete_join() {   # EDIT-10: 줄 합치기(BackSpace·Delete)는 낱말 안을 고친 것이 아니라 열지 않고, 넣기는 줄을 넘지 않으며 문장 부호를 남긴다
  new_case path_complete_join
  pc_proj "$T/proj" src/main.rs Makefile
  printf 'fix @src/main.rs\nabc def\nfix @ma\nxyz\n' >"$T/p.md"
  pc_start "$T/proj" "$T/p.md" || return 1
  key ctrl+Home Down; key BackSpace; sleep 0.3; key Return     # 둘째 줄 처음에서 BackSpace → 합침, Enter는 줄바꿈
  key Down End; key Delete; sleep 0.3; key Return               # 셋째 줄 끝에서 Delete → 합침
  ! grep -aq '경로 완성: 열기' "$T/log" || { echo "  줄 합치기로 목록이 뜸"; return 1; }
  key ctrl+End; typ 'Look at .'; key Left; typ ' @ma'           # "Look at  @ma|." → 마침표는 남는다
  wait_log '"ma" 2개' || return 1
  key Return
  wait_log '경로 완성: 넣기 Makefile' || return 1
  key End; typ ' A , B'; key Left Left Left; typ '@ma'          # 쉼표 앞
  sleep 0.4; key Return
  for _ in $(seq 20); do [[ "$(log_count '경로 완성: 넣기 Makefile')" = 2 ]] && break; sleep 0.05; done
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" 'fix @src/main.rs\nabc def\nfix @ma\nxyz\nLook at  @Makefile . A @Makefile , B'
}

t_path_complete_rest() {   # EDIT-10 (리뷰 3): 넣을 때 커서 뒤는 고른 경로 끝과 겹치는 부분만 바꾸고 붙은 사용자 글(문장 부호·조사)은 남긴다
  new_case path_complete_rest
  pc_proj "$T/proj" src/main.rs Makefile
  printf '(see .)\n@m를 봐\n@sr/main.rs 봐\n' >"$T/p.md"
  pc_start "$T/proj" "$T/p.md" || return 1
  key ctrl+Home End Left Left; typ '@ma'                        # "(see @ma|.)"
  wait_log '"ma" 2개' || return 1
  key Return; wait_log '경로 완성: 넣기 Makefile' || return 1
  key Down Home Right Right; typ 'a'                            # "@ma|를 봐"
  for _ in $(seq 40); do [[ "$(log_count '열기 "ma" 2개')" = 2 ]] && break; sleep 0.05; done
  key Return
  for _ in $(seq 20); do [[ "$(log_count '경로 완성: 넣기 Makefile')" = 2 ]] && break; sleep 0.05; done
  key Down Home Right Right Right; typ 'c'                       # "@src|/main.rs 봐" → 폴더 src/는 "/"만 바꿈
  wait_log '열기 "src"' || return 1
  key Return; wait_log '경로 완성: 넣기 src/' || return 1
  key Escape
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" '(see @Makefile .)\n@Makefile 를 봐\n@src/main.rs 봐\n'
}

t_path_complete_undo_empty() {   # EDIT-10 (리뷰 3): 빈 질의로 넣어도 Ctrl+Z는 뒤에 친 글만, 그다음 넣기만 되돌린다 (앞뒤 입력과 합치지 않음)
  new_case path_complete_undo_empty
  pc_proj "$T/proj" zz.md d/x
  : >"$T/p.md"
  pc_start "$T/proj" "$T/p.md" || return 1
  typ ' @'; wait_log '"" 3개' || return 1
  key Down Down Return; wait_log '경로 완성: 넣기 zz.md' || return 1   # d/, d/x, zz.md 순
  typ 'abc'; key ctrl+z; sleep 0.2                                  # abc만 되돌림
  key Return; typ 'see @'
  for _ in $(seq 40); do [[ "$(log_count '"" 3개')" = 2 ]] && break; sleep 0.05; done
  key Tab; wait_log '경로 완성: 넣기 d/' || return 1
  key Escape; key ctrl+z; sleep 0.2                                 # 넣은 d/만 되돌림 ("see @"는 남음)
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" ' @zz.md \nsee @'
}

t_path_complete_click_dir() {   # EDIT-10: 조합 중 폴더 줄을 누르면 확정 뒤 폴더를 넣고 목록이 그 안을 이어 거른다
  new_case path_complete_click_dir
  pc_proj "$T/proj" src/main.rs
  : >"$T/p.md"
  pc_start "$T/proj" "$T/p.md" || return 1
  typ '@sr'
  wait_log '"sr" 2개' || return 1
  key dead_acute; sleep 0.2
  xdotool mousemove --window "$WID" 100 96 click 1; sleep 0.5   # 첫 줄 (src/)
  wait_log '경로 완성: 넣기 src/' || return 1
  wait_log '"src/" 1개' || return 1
  key Return
  wait_log '경로 완성: 넣기 src/main.rs' || return 1
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" '@src/main.rs '
}

t_path_complete_git_hang() {   # EDIT-10, INT-2: git이 멈추면 2초 뒤 직접 훑기로 가고, 모으는 중에 닫아도 바로 끝나며 git이 남지 않는다
  new_case path_complete_git_hang
  pc_proj "$T/proj" src/main.rs
  mkdir -p "$T/bin"; printf '#!/bin/sh\nexec sleep 37\n' >"$T/bin/git"; chmod +x "$T/bin/git"
  : >"$T/p.md"
  EXTRA_ENV="PATH=$T/bin:$PATH" pc_start "$T/proj" "$T/p.md" || return 1
  typ '@sr'
  wait_log '경로 완성: 모음 walk 2개' 80 || return 1
  wait_log '"sr" 2개' || return 1
  key Escape; key ctrl+Return; wait_exit
  expect_rc 0 || return 1
  EXTRA_ENV="PATH=$T/bin:$PATH" pc_start "$T/proj" "$T/p.md" || return 1
  key ctrl+End; typ ' @'
  wait_log '경로 완성: 열기 "" (찾는 중)' || return 1
  local t0; t0=$(date +%s%N)
  key ctrl+Return; wait_exit
  expect_rc 0 || return 1
  local ms=$(( ($(date +%s%N) - t0) / 1000000 ))
  [[ "$ms" -lt 1500 ]] || { echo "  닫기가 늦음 (${ms}ms)"; return 1; }
  sleep 0.3
  ! pgrep -f 'sleep 37' >/dev/null || { echo "  git이 남음"; pkill -f 'sleep 37'; return 1; }
}

t_path_complete_dir() {   # EDIT-10: git이 아닌 폴더(직접 훑기)에서 Tab으로 폴더를 넣으면 목록이 열린 채 그 안을 거르고, ↓(돎)·마우스로 고른다
  new_case path_complete_dir
  pc_proj "$T/proj" src/main.rs src/util.rs notes.md node_modules/x/y.js .hidden/z.md
  : >"$T/p.md"
  pc_start "$T/proj" "$T/p.md" || return 1
  typ '- (@sr'
  wait_log '경로 완성: 모음 walk 4개' || return 1
  wait_log '"sr" 3개' || return 1
  key Tab                                # 들여쓰기가 아니라 넣기
  wait_log '경로 완성: 넣기 src/' || return 1
  wait_log '경로 완성: 거르기 "src/" 2개' || return 1
  shot path_complete_dir
  key Down; key Down                     # 끝에서 처음으로 돈다
  # 둘째 줄(src/util.rs)을 누른다 (창 기준 좌표, 600px 창: 목록은 커서 줄 아래, 줄 높이 24px. 배치를 바꾸면 다시 잴 것).
  xdotool mousemove --window "$WID" 100 120 click 1; sleep 0.3
  wait_log '경로 완성: 넣기 src/util.rs' || return 1
  typ ')'
  key Return; typ 'b'                    # 목록이 닫혔으니 Enter는 리스트 이어쓰기
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" '- (@src/util.rs )\n- b'
}

t_path_complete_code() {   # EDIT-10: 코드 블록(펜스)·인라인 코드 안과 이메일에서는 뜨지 않는다
  new_case path_complete_code
  pc_proj "$T/proj" src/main.rs
  printf '```\n' >"$T/p.md"
  pc_start "$T/proj" "$T/p.md" || return 1
  typ '@sr'; key Return
  typ 'a `@sr'; key Return
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" '```\n@sr\na `@sr\n' || return 1
  printf 'x\n' >"$T/p.md"
  pc_start "$T/proj" "$T/p.md" || return 1
  typ 'mail a@sr b `@sr`'; key Return
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'x\nmail a@sr b `@sr`\n' || return 1
  printf 'ab @ma\n' >"$T/p.md"           # 같은 줄 앞에 백틱을 넣어 인라인 코드가 된 `@` (리뷰 8: 낡은 판단 쓰지 않기)
  pc_start "$T/proj" "$T/p.md" || return 1
  key ctrl+Home; typ '`'; key End; typ 'x'; key Return
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '`ab @max\n\n' || return 1
  ! grep -aq '경로 완성: 열기' "$T/log" || { echo "  코드 안에서 목록이 뜸"; return 1; }
  ! grep -aq '경로 완성: 모음' "$T/log" || { echo "  쓰지 않는데 목록을 모음"; return 1; }
}

t_path_complete_preedit() {   # EDIT-10: 조합 중에는 목록이 키를 받지 않는다 (Enter는 입력기 먼저, 확정한 글자로 다시 거름)
  # GTK 기본 입력기의 데드 키(´) 조합 (find_preedit_open과 같은 방법).
  new_case path_complete_preedit
  pc_proj "$T/proj" src/main.rs
  : >"$T/p.md"
  pc_start "$T/proj" "$T/p.md" || return 1
  typ '@sr'
  wait_log '"sr" 2개' || return 1
  key dead_acute
  sleep 0.2
  key Return
  sleep 0.3
  ! grep -aq '경로 완성: 넣기' "$T/log" || { echo "  조합 중 Enter로 넣음"; return 1; }
  key space                              # 이 입력기는 조합 중 Enter를 먹고 조합을 이어 간다. Space로 ´ 확정
  wait_log '경로 완성: 닫기' || return 1     # 확정한 글자로 다시 거름: "sr´"에 맞는 것 없음
  key BackSpace
  wait_log '경로 완성: 열기 "sr" 2개' || return 1
  key Return; key Return                 # src/ → 그 안의 main.rs
  wait_log '경로 완성: 넣기 src/main.rs' || return 1
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && expect_bytes "$T/p.md" '@src/main.rs '
}

t_path_complete_scrolled() {   # EDIT-10: `@` 줄이 스크롤로 보이는 영역 밖이면 목록을 숨기고 키를 먹지 않는다, 창 크기가 바뀌면 다시 놓는다
  new_case path_complete_scrolled
  pc_proj "$T/proj" src/main.rs
  local i; : >"$T/p.md"; for i in $(seq 40); do printf 'line %s\n' "$i" >>"$T/p.md"; done
  pc_start "$T/proj" "$T/p.md" || return 1
  typ '@sr'
  wait_log '"sr" 2개' || return 1
  xdotool mousemove --window "$WID" 300 150 click 4 click 4 click 4 click 4 click 4; sleep 0.4
  shot path_complete_scrolled
  key Return                             # 목록이 숨었으니 줄바꿈
  ! grep -aq '경로 완성: 넣기' "$T/log" || { echo "  숨은 목록이 Enter를 먹음"; return 1; }
  key BackSpace; typ 'c'                 # 다시 보이는 자리에서 치면 뜬다
  wait_log '"src" 2개' || return 1
  xdotool windowsize "$WID" 420 300; sleep 0.5
  shot path_complete_resized
  key Return
  wait_log '경로 완성: 넣기 src/' || return 1
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet || return 1
  [[ "$(tail -c 5 "$T/p.md")" = '@src/' ]] || { echo "  끝: $(tail -c 20 "$T/p.md" | od -c | head -2)"; return 1; }
}

t_path_complete_off() {   # EDIT-10: 설정으로 끔, git 커밋 메시지(INT-11), 작업 폴더가 홈이면 뜨지 않는다
  new_case path_complete_off
  pc_proj "$T/proj" src/main.rs
  write_config <<'EOF2'
[editing]
path_complete = false
EOF2
  : >"$T/p.md"
  pc_start "$T/proj" "$T/p.md" || return 1
  typ '@sr'; key Return; typ 'a'
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '@sr\na' || return 1
  rm -f "$(config_file)"
  : >"$T/COMMIT_EDITMSG"
  pc_start "$T/proj" "$T/COMMIT_EDITMSG" || return 1
  typ '@sr'; key Return; typ 'a'
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/COMMIT_EDITMSG" '@sr\na' || return 1
  ! grep -aq '경로 완성' "$T/log" || { echo "  꺼졌는데 경로 완성이 돎"; return 1; }
  pc_proj "$T/home" a.md
  : >"$T/p.md"
  pc_start "$T/home" "$T/p.md" || return 1
  typ '@a'; key Return
  wait_log '경로 완성: 작업 폴더가 없거나 너무 넓어' || return 1
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '@a\n' || return 1
  ! grep -aq '경로 완성: 열기' "$T/log" || { echo "  홈 폴더에서 목록이 뜸"; return 1; }
}

# --- 긴 코드 블록 접기 (MD-14, D59) ------------------------------------------------

# fold_doc <내용 줄 수>: 첫 줄, ```rust 블록(내용 N줄), 닫는 펜스, 끝 줄 (끝 줄바꿈 없음). 내용 줄마다 고유 낱말 needleK.
fold_doc() { local i; printf '로그를 보고 고쳐 줘\n```rust\n'; for i in $(seq "$1"); do printf 'let v%d = %d; // needle%d 줄\n' "$i" "$i" "$i"; done; printf '```\n이 부분을 먼저 봐 줘'; }

t_code_fold_basic() {   # MD-14: 커서 밖 긴 블록은 앞 5줄 + 막대, 막대 클릭 → 숨은 첫 줄로 커서·펼침(그 자리 그대로), 밖으로 나가면 다시 접힘, 바이트 그대로
  new_case code_fold_basic
  fold_doc 100 >"$T/p.md"
  cp "$T/p.md" "$T/orig.md"
  export LMP_LOG_TAGS=1 LMP_LOG_LINE_Y=6,7,102,103
  start "$T/p.md" || return 1
  sleep 0.4
  # 줄 1 여는 펜스, 2~101 내용, 102 닫는 펜스, 103 끝 줄. 접는 줄 = 7..103 (숨은 내용 95줄).
  grep -aq '코드 접기: 줄 1 숨김 95줄 (접은 줄 7..103)' "$T/log" || { echo "  접기 로그 없음: $(grep -a '코드 접기' "$T/log" | tail -2)"; return 1; }
  local t; t=$(tags_at 6:0)
  [[ "$t" != *lmp-Hidden* && "$t" == *lmp-CodeBlock* ]] || { echo "  보이는 다섯째 줄이 숨음: $t"; return 1; }
  grep -a '태그 ' "$T/log" | tail -1 | grep -q '\[6:[0-9]* [^]]*lmp-Syn(' || { echo "  보이는 다섯째 줄에 강조 없음"; return 1; }
  t=$(tags_at 7:0)
  [[ "$t" == *lmp-Hidden* && "$t" == *lmp-Collapse* && "$t" == *lmp-blockh-* && "$t" != *'lmp-Syn('* ]] || { echo "  숨은 첫 줄이 막대 상태가 아님: $t"; return 1; }
  grep -a '태그 ' "$T/log" | tail -1 | grep -q '\[\(7\|[1-9][0-9]\):[0-9]* [^]]*lmp-Syn(' && { echo "  접은 줄에 강조 태그"; return 1; }
  t=$(tags_at 102:0)
  [[ "$t" == *lmp-Hidden* && "$t" != *lmp-blockh-* ]] || { echo "  닫는 펜스가 접히지 않음: $t"; return 1; }
  local y6 y7 y103; y6=$(line_y 6); y7=$(line_y 7); y103=$(line_y 103)
  [[ -n "$y7" && -n "$y103" && "$y103" != "?" ]] || { echo "  줄 위치 로그 없음"; return 1; }
  # 막대는 한 줄 높이(본문 14px에 26px): 아래 줄은 막대 바로 아래에서 시작한다 (접은 줄이 빈칸으로 남지 않음).
  (( y103 - y7 >= 24 && y103 - y7 <= 30 && y7 - y6 >= 12 && y7 - y6 <= 24 )) || { echo "  막대 자리: 줄 6=$y6 7=$y7 103=$y103"; return 1; }
  shot code_fold
  # 막대 클릭 → 숨은 첫 줄(7) 처음으로 커서, 블록 전체 원문, 그 줄은 막대가 있던 자리에.
  click_at $(( WIN_X0 + 80 )) $(( WIN_Y0 + y7 + 13 ))
  grep -aq '코드 접기 막대 클릭 → 7:0$' "$T/log" || { echo "  막대 클릭: $(grep -a '막대 클릭\|블록 클릭' "$T/log" | tail -1)"; return 1; }
  sleep 0.4
  t=$(tags_at 7:0)
  [[ "$t" != *lmp-Hidden* && "$t" != *lmp-blockh-* && "$t" == *lmp-CodeBlock* ]] || { echo "  클릭 뒤 펼쳐지지 않음: $t"; return 1; }
  local a7; a7=$(line_y 7)
  (( a7 - y7 <= 2 && y7 - a7 <= 2 )) || { echo "  펼친 줄이 화면에서 움직임: $y7 → $a7"; return 1; }
  shot code_fold_open
  # 블록 밖(끝 줄)으로 → 다시 접힌다 (접힘 상태를 따로 기억하지 않음).
  key ctrl+End; sleep 0.4
  t=$(tags_at 7:0)
  [[ "$t" == *lmp-blockh-* ]] || { echo "  밖으로 나갔는데 접히지 않음: $t"; return 1; }
  ! grep -aq '줄 안 위치 보정' "$T/log" || { echo "  위치 보정 로그"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0 && expect_quiet && cmp -s "$T/p.md" "$T/orig.md" || { echo "  바이트가 바뀜"; return 1; }
}

t_code_fold_up_down() {   # MD-14 + MD-R3: 아래에서 ↑로 들어오면 펼치고(커서 줄 그대로), 블록을 지나 아래로 나가면 접는다(커서 줄 그대로)
  new_case code_fold_up_down
  { fold_doc 100; printf '\n뒤 1\n뒤 2'; } >"$T/p.md"
  cp "$T/p.md" "$T/orig.md"
  export LMP_LOG_TAGS=1 LMP_LOG_LINE_Y=7,102,103,104
  start "$T/p.md" || return 1
  key ctrl+End Up Up; sleep 0.4    # 줄 103 (블록 바로 아래)
  local t b102 a102 p103 n103
  t=$(tags_at 7:0); [[ "$t" == *lmp-blockh-* ]] || { echo "  처음에 접혀 있지 않음: $t"; return 1; }
  b102=$(line_y 102)
  key Up; sleep 0.5                # 닫는 펜스(102)로 → 펼침
  t=$(tags_at 102:0)
  [[ "$t" != *lmp-Hidden* && "$t" == *lmp-CodeFence* ]] || { echo "  ↑로 들어왔는데 펼쳐지지 않음: $t"; return 1; }
  grep -aq '커서 줄 위치 고정: 줄 102 ' "$T/log" || { echo "  커서 줄 고정 로그 없음"; return 1; }
  a102=$(line_y 102)
  (( a102 - b102 <= 2 && b102 - a102 <= 2 )) || { echo "  들어온 줄이 화면에서 움직임: $b102 → $a102"; return 1; }
  shot code_fold_up
  # 펼친 블록 끝에서 아래로 나가면 접히고, 나간 줄(103)은 화면에서 그대로.
  p103=$(line_y 103)
  key Down; sleep 0.5
  t=$(tags_at 7:0); [[ "$t" == *lmp-blockh-* ]] || { echo "  아래로 나갔는데 접히지 않음: $t"; return 1; }
  n103=$(line_y 103)
  (( n103 - p103 <= 2 && p103 - n103 <= 2 )) || { echo "  나간 줄이 화면에서 움직임: $p103 → $n103"; return 1; }
  ! grep -aq '줄 안 위치 보정' "$T/log" || { echo "  위치 보정 로그"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0 && cmp -s "$T/p.md" "$T/orig.md" || { echo "  바이트가 바뀜"; return 1; }
}

t_code_fold_limits() {   # MD-14: 30줄 이하 블록은 접지 않고 31줄은 접는다, 닫는 펜스 없는 블록도, 설정 0이면 끔
  new_case code_fold_limits
  # 줄: 0 첫 줄, 1 펜스, 2~31 내용, 32 펜스, 33 끝 | 34 빈 | 35 첫 줄, 36 펜스, 37~67, 68 펜스, 69 끝 | 70 빈 | 71 ~~~, 72~111 (닫지 않음), 112 빈
  { fold_doc 30; printf '\n\n'; fold_doc 31; printf '\n\n~~~\n'; seq 40; } >"$T/p.md"
  cp "$T/p.md" "$T/orig.md"
  export LMP_LOG_TAGS=1
  start "$T/p.md" || return 1
  key ctrl+Home; sleep 0.5
  grep -aq '코드 접기: 줄 1 ' "$T/log" && { echo "  30줄 블록을 접음"; return 1; }
  grep -aq '코드 접기: 줄 36 숨김 26줄 (접은 줄 42..69)' "$T/log" || { echo "  31줄 블록: $(grep -a '코드 접기' "$T/log")"; return 1; }
  grep -aq '코드 접기: 줄 71 숨김 35줄 (접은 줄 77..112)' "$T/log" || { echo "  닫지 않은 블록: $(grep -a '코드 접기' "$T/log")"; return 1; }
  local t; t=$(tags_at 7:0); [[ "$t" != *lmp-Hidden* ]] || { echo "  30줄 블록 줄이 숨음: $t"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0 && cmp -s "$T/p.md" "$T/orig.md" || { echo "  바이트가 바뀜"; return 1; }
  # 설정 0 = 끔.
  new_case code_fold_off
  fold_doc 100 >"$T/p.md"
  printf '[appearance]\nfold_code_lines = 0\n' | write_config
  start "$T/p.md" || return 1
  sleep 0.4
  grep -aq '코드 접기' "$T/log" && { echo "  설정 0인데 접음"; return 1; }
  t=$(tags_at 7:0); [[ "$t" != *lmp-Hidden* && "$t" == *lmp-CodeBlock* ]] || { echo "  설정 0인데 숨음: $t"; return 1; }
  key ctrl+Return; wait_exit
  expect_rc 0 && cmp -s "$T/p.md" <(fold_doc 100) || { echo "  바이트가 바뀜"; return 1; }
}

t_code_fold_big_insert() {   # MD-14 + D43 ②: 4,000줄 파일을 넣어 접혀도 지금 칠하는 줄은 상한 안, 가운데 줄은 한꺼번에 숨김
  new_case code_fold_big_insert
  printf '[files]\nmax_lines = 20000\nmax_bytes = 524288\n' | write_config
  local i
  for i in $(seq 4000); do printf 'fn f%d() { let s = "줄 %d"; } // 주석\n' "$i" "$i"; done >"$T/big.rs"
  printf '설명:\n\n끝\n' >"$T/p.md"
  export LMP_LOG_TAGS=1
  start "$T/p.md" || return 1
  key ctrl+Home Down
  clip_uris "$T/big.rs"
  local from painted
  from=$(grep -ac . "$T/log")
  key ctrl+v
  wait_log '파일 넣음 (내용 1, 경로 0)' || { clip_stop; return 1; }
  clip_stop
  wait_log '코드 접기: 줄 2 숨김 3995줄' || return 1
  sleep 1
  painted=$(tail -n +"$((from + 1))" "$T/log" | awk '/파일 넣음/{f=1} f && /프리뷰:/ {print; exit}' | sed 's/.*다시 칠한 줄 \([0-9]*\)\/.*/\1/')
  [[ -n "$painted" ]] && (( painted <= 400 )) || { echo "  한 번에 칠한 줄 ${painted:-?} (상한 400)"; return 1; }
  # 보이는 앞 5줄(3~7)은 강조, 가운데 줄(9~4002)은 강조 없이 invisible 한 덩어리 (태그 기록은 태그가 바뀌는 곳만:
  # 9번 다음이 닫는 펜스 4003), 받침 줄(8)·닫는 펜스(4003)는 숨김+접기.
  local t
  t=$(tags_at 3:0); [[ "$t" == *'lmp-Syn(Keyword)'* ]] || { echo "  3번 줄 강조 없음: $t"; return 1; }
  t=$(tags_at 9:0); [[ "$t" == *lmp-Invisible* && "$t" != *lmp-Syn* ]] || { echo "  9번 줄: $t"; return 1; }
  grep -a '태그 ' "$T/log" | tail -1 | grep -q "\]\[4003:0 '\`' \[[^]]*lmp-Collapse" || { echo "  9~4002번 줄이 한 덩어리가 아님"; return 1; }
  key ctrl+Return; wait_exit
  unset LMP_LOG_TAGS
  expect_rc 0 || return 1
  cmp -s <(sed -n "4,4003p" "$T/p.md") "$T/big.rs" || { echo "  넣은 내용이 다름"; return 1; }
}

fold_quote_doc() { local i; printf '앞 줄\n\n> ```rust\n'; for i in $(seq "$1"); do printf '> let v%d = %d; // 줄 %d\n' "$i" "$i" "$i"; done; printf '> ```\n\n뒤 1\n뒤 2'; }

t_code_fold_quote() {   # MD-14 리뷰 1-1: 인용 안 긴 블록도 블록 밖 입력마다 가운데 줄을 다시 칠하지 않는다
  new_case code_fold_quote
  fold_quote_doc 1000 >"$T/p.md"
  cp "$T/p.md" "$T/orig.md"
  start "$T/p.md" || return 1
  wait_log '코드 접기: 줄 2 숨김 995줄' || return 1
  key ctrl+End; sleep 0.5
  local from; from=$(grep -ac . "$T/log")
  typ 'abcde'; sleep 0.5
  local max; max=$(tail -n +"$((from + 1))" "$T/log" | grep -a '프리뷰:' | sed 's/.*다시 칠한 줄 \([0-9]*\)\/.*/\1/' | sort -n | tail -1)
  [[ -n "$max" ]] && (( max <= 20 )) || { echo "  블록 밖 입력에 다시 칠한 줄 ${max:-?} (20 이하여야)"; return 1; }
  key BackSpace BackSpace BackSpace BackSpace BackSpace; sleep 0.3
  key ctrl+Return; wait_exit
  expect_rc 0 && cmp -s "$T/p.md" "$T/orig.md" || { echo "  바이트가 바뀜"; return 1; }
}

t_code_fold_undo() {   # MD-14 리뷰 1-2: 실행 취소로 커서가 화면 아래 접힌 블록 깊은 곳에 들어가도 커서 줄이 화면에 보인다
  new_case code_fold_undo
  { fold_doc 2000; printf '\n뒤 1\n뒤 2'; } >"$T/p.md"
  cp "$T/p.md" "$T/orig.md"
  export LMP_LOG_LINE_Y=1501
  start "$T/p.md" || return 1
  key ctrl+Home ctrl+f
  wait_log '찾기 열기: 찾기' || return 1
  typ 'needle1500 '; sleep 0.3
  key ctrl+f; wait_log '찾기 닫기' || return 1
  key End; typ 'X'; sleep 0.5
  key ctrl+Home; sleep 0.8
  key ctrl+z; sleep 2
  local y; y=$(line_y 1501)
  unset LMP_LOG_LINE_Y
  [[ "$y" != "?" && -n "$y" ]] && (( y >= 0 && y < 280 )) || { echo "  Ctrl+Z 뒤 커서 줄 y=$y (화면 밖)"; return 1; }
  key ctrl+Return; wait_exit 10
  expect_rc 0 && cmp -s "$T/p.md" "$T/orig.md" || { echo "  바이트가 다름"; return 1; }
}

t_code_fold_word() {   # MD-14 리뷰 1-3: 접힌 블록 아래 줄 맨 앞에서 Ctrl+←·Shift+Ctrl+←는 마지막 내용 줄까지만, 위에서 Ctrl+→는 첫 숨은 줄까지만
  new_case code_fold_word
  { fold_doc 100; printf '\n뒤 1\n뒤 2'; } >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+End Up Up Home; sleep 0.4
  key shift+ctrl+Left; sleep 0.4
  key ctrl+c; sleep 0.2
  local clip; clip=$(xclip -o -selection clipboard 2>/dev/null | wc -l)
  (( clip <= 2 )) || { echo "  Shift+Ctrl+←가 $clip줄을 선택"; return 1; }
  key ctrl+End Up Up Home; sleep 0.4
  key ctrl+Left; sleep 0.4
  typ '@@'; sleep 0.3
  # 선택이 있을 때 Shift 없는 Ctrl+←는 선택 앞끝에서 센다 (리뷰 2-1): 블록 아래 줄 맨 앞에서 Shift+End 뒤.
  key ctrl+End Up Up Home shift+End; sleep 0.4
  key ctrl+Left; sleep 0.4
  typ '%%'
  key ctrl+Return; wait_exit
  local a c; a=$(grep -n '@@' "$T/p.md" | cut -d: -f1); c=$(grep -n '%%' "$T/p.md" | cut -d: -f1)
  [[ "$a" == 102 ]] || { echo "  Ctrl+← 뒤 @@가 $a번째 줄 (102여야)"; return 1; }
  [[ "$c" == 102 ]] || { echo "  선택 뒤 Ctrl+← 뒤 %%가 $c번째 줄 (102여야)"; return 1; }
  # 접힌 채 Ctrl+→: 여는 펜스와 앞 내용 줄·받침 줄에 낱말이 없으면 GTK는 숨은 가운데 줄을 건너 블록 뒤로 갔다.
  # 모든 낱말로 세면 첫 가운데 줄(파일 9번째 줄)의 `let` 끝.
  { printf '앞 글\n```\n'; local i; for i in $(seq 6); do printf '// ----\n'; done
    for i in $(seq 7 100); do printf 'let v%d = %d;\n' "$i" "$i"; done; printf '```\n뒤 글\n'; } >"$T/p.md"
  start "$T/p.md" || return 1
  key ctrl+Home End; sleep 0.4
  key ctrl+Right; sleep 0.4
  typ '##'
  key ctrl+Return; wait_exit
  local b; b=$(grep -n '##' "$T/p.md" | cut -d: -f1)
  [[ "$b" == 9 ]] || { echo "  접힌 채 Ctrl+→ 뒤 ##가 $b번째 줄 (9여야): $(grep '##' "$T/p.md")"; return 1; }
}

t_code_fold_copy() {   # MD-14 리뷰 1-7: Ctrl+A 바로 뒤 Ctrl+C·Ctrl+X도 접힌 줄까지 원문 그대로
  new_case code_fold_copy
  { fold_doc 100; printf '\n뒤 1\n뒤 2\n'; } >"$T/p.md"
  cp "$T/p.md" "$T/orig.md"
  start "$T/p.md" || return 1
  key ctrl+Home; sleep 0.3
  xdotool key --delay 0 ctrl+a ctrl+c; sleep 0.3
  xclip -o -selection clipboard >"$T/clip" 2>/dev/null
  cmp -s "$T/clip" "$T/orig.md" || { echo "  복사한 글 $(wc -l <"$T/clip")줄 (원문 $(wc -l <"$T/orig.md")줄)"; return 1; }
  key ctrl+Home; sleep 0.3
  xdotool key --delay 0 ctrl+a ctrl+x; sleep 0.4
  xclip -o -selection clipboard >"$T/clip" 2>/dev/null
  cmp -s "$T/clip" "$T/orig.md" || { echo "  잘라낸 글 $(wc -l <"$T/clip")줄"; return 1; }
  key ctrl+v; sleep 0.4
  key ctrl+Return; wait_exit
  expect_rc 0 && cmp -s "$T/p.md" "$T/orig.md" || { echo "  잘라내고 붙인 결과가 원문과 다름"; return 1; }
}

t_code_fold_find() {   # MD-14 + EDIT-9: 숨은 줄의 결과로 가면 커서가 들어가 펼쳐지고, 개수는 원문 기준 그대로
  new_case code_fold_find
  fold_doc 100 >"$T/p.md"
  export LMP_LOG_TAGS=1
  start "$T/p.md" || return 1
  key ctrl+Home ctrl+f
  wait_log '찾기 열기: 찾기' || return 1
  typ 'needle80 '
  expect_find '"needle80 " 1/1' || return 1    # 줄 81 (숨은 줄)
  sleep 0.4
  local t; t=$(tags_at 81:0)
  [[ "$t" != *lmp-Hidden* && "$t" == *lmp-CodeBlock* ]] || { echo "  결과로 갔는데 펼쳐지지 않음: $t"; return 1; }
  key ctrl+f; wait_log '찾기 닫기' || return 1
  key ctrl+Home; sleep 0.4
  t=$(tags_over 81); [[ "$t" == *lmp-Invisible* ]] || { echo "  나왔는데 접히지 않음: $t"; return 1; }
  # 결과가 접힌 줄에만 있어도 개수는 원문 기준 (막대에는 "찾은 결과 N개").
  key ctrl+f; wait_log '찾기 열기: 찾기' || return 1
  key ctrl+a; typ 'needle9'
  expect_find '"needle9" 1/11' || return 1   # needle9 (줄 10, 숨음), needle90~99
  key Escape; sleep 0.2
  shot code_fold_find
  key ctrl+f; wait_log '찾기 닫기' || return 1
  key ctrl+Return; wait_exit
  expect_rc 0 && cmp -s "$T/p.md" <(fold_doc 100) || { echo "  바이트가 바뀜"; return 1; }
}

# --- 실제 입력기 (ibus-hangul, fcitx5-hangul, 5a절) ------------------------------
# 입력기 프로그램과 한글 엔진, GTK 4 입력기 모듈이 깔려 있을 때만 돈다 (없으면 77 = 건너뜀).
# 테스트마다 따로 세션 버스(dbus-daemon)와 입력기 프로그램을 띄우고 끝나면 끈다. lmp는 EXTRA_ENV로 그 버스와 GTK 모듈을 받는다.
# 한글 모드로 시작하게 설정한다: ibus는 GSettings(dconf. off-keys=''로 Esc가 영문 전환을 하지 않게)와 `ibus engine hangul`,
# fcitx5는 profile의 DefaultIM과 ShareInputState=All(찾기 칸도 같은 한/영 상태), 창이 뜬 뒤 `fcitx5-remote -o`.
# 두벌식에서 g k s = ㅎ ㅏ ㄴ → 조합 중 "한". ibus·fcitx5 GTK 모듈은 reset 안에서 확정하고 Ctrl을 누르는 순간 확정한다 (Xvfb에서 잼).
IME_BUS=""
IME_PIDS=()

ime_has_module() { compgen -G "/usr/lib*/gtk-4.0/*/immodules/libim-$1.so" >/dev/null || compgen -G "/usr/lib*/*/gtk-4.0/*/immodules/libim-$1.so" >/dev/null; }

# ime_up <ibus|fcitx>: 입력기를 띄우고 EXTRA_ENV를 정한다. 깔려 있지 않으면 77.
ime_up() {
  local im="$1" i
  case "$im" in
    ibus)
      command -v ibus-daemon >/dev/null && command -v ibus >/dev/null && command -v gsettings >/dev/null &&
        [[ -e /usr/share/ibus/component/hangul.xml ]] || { echo "  ibus·ibus-hangul 없음"; return 77; }
      ime_has_module ibus || { echo "  GTK 4 ibus 모듈 없음 (ibus-gtk4)"; return 77; } ;;
    fcitx)
      command -v fcitx5 >/dev/null && command -v fcitx5-remote >/dev/null &&
        [[ -e /usr/share/fcitx5/addon/hangul.conf ]] || { echo "  fcitx5·fcitx5-hangul 없음"; return 77; }
      ime_has_module fcitx5 || { echo "  GTK 4 fcitx5 모듈 없음 (fcitx5-frontend-gtk4)"; return 77; } ;;
  esac
  command -v dbus-daemon >/dev/null || { echo "  dbus-daemon 없음"; return 77; }
  mkdir -p "$T/home/.config"
  # --fork한 버스는 주소·pid를 파일로 받는다 (명령 치환으로 받으면 버스가 그 출력을 쥐고 있어 끝나지 않는다).
  HOME="$T/home" XDG_RUNTIME_DIR="$T" dbus-daemon --session --fork --print-address=3 --print-pid=4 \
    3>"$T/bus.addr" 4>"$T/bus.pid" </dev/null >/dev/null 2>&1 || { echo "  dbus-daemon 실패"; return 1; }
  for i in $(seq 40); do [[ -s "$T/bus.addr" && -s "$T/bus.pid" ]] && break; sleep 0.05; done
  IME_BUS=$(head -1 "$T/bus.addr"); IME_PIDS+=("$(head -1 "$T/bus.pid")")
  [[ -n "$IME_BUS" ]] || { echo "  세션 버스 주소를 못 받음"; return 1; }
  local envs=(HOME="$T/home" XDG_RUNTIME_DIR="$T" DBUS_SESSION_BUS_ADDRESS="$IME_BUS")
  case "$im" in
    ibus)
      local gset=(env "${envs[@]}" GSETTINGS_BACKEND=dconf gsettings set)
      "${gset[@]}" org.freedesktop.ibus.general preload-engines "['hangul']" &&
        "${gset[@]}" org.freedesktop.ibus.engine.hangul initial-input-mode hangul &&
        "${gset[@]}" org.freedesktop.ibus.engine.hangul off-keys "''" || { echo "  gsettings 실패"; return 1; }
      env "${envs[@]}" ibus-daemon -r -n x11 --panel=disable --emoji-extension=disable </dev/null >"$T/im.log" 2>&1 &
      IME_PIDS+=("$!")
      for i in $(seq 60); do env "${envs[@]}" ibus engine hangul >/dev/null 2>&1 && break; sleep 0.1; done
      [[ "$(env "${envs[@]}" ibus engine 2>/dev/null)" = hangul ]] || { echo "  ibus 엔진을 hangul로 못 바꿈"; return 1; }
      EXTRA_ENV="DBUS_SESSION_BUS_ADDRESS=$IME_BUS GTK_IM_MODULE=ibus GTK_A11Y=none" ;;
    fcitx)
      mkdir -p "$T/home/.config/fcitx5"
      printf '%s\n' '[Groups/0]' 'Name=Default' 'Default Layout=us' 'DefaultIM=hangul' '' \
        '[Groups/0/Items/0]' 'Name=keyboard-us' 'Layout=' '' '[Groups/0/Items/1]' 'Name=hangul' 'Layout=' '' \
        '[GroupOrder]' '0=Default' >"$T/home/.config/fcitx5/profile"
      printf '[Behavior]\nShareInputState=All\n' >"$T/home/.config/fcitx5/config"
      env "${envs[@]}" fcitx5 --disable=wayland,waylandim,xim,ibusfrontend,fcitx4,kimpanel,notificationitem,classicui,virtualkeyboard \
        </dev/null >"$T/im.log" 2>&1 &
      IME_PIDS+=("$!")
      for i in $(seq 60); do [[ "$(env "${envs[@]}" fcitx5-remote 2>/dev/null)" = [12] ]] && break; sleep 0.1; done
      [[ "$(env "${envs[@]}" fcitx5-remote 2>/dev/null)" = [12] ]] || { echo "  fcitx5가 뜨지 않음"; return 1; }
      EXTRA_ENV="DBUS_SESSION_BUS_ADDRESS=$IME_BUS GTK_IM_MODULE=fcitx GTK_A11Y=none" ;;
  esac
}

ime_down() {
  [[ -n "$PID" ]] && kill_case
  local p
  for p in "${IME_PIDS[@]}"; do kill "$p" 2>/dev/null; done
  for p in "${IME_PIDS[@]}"; do for _ in $(seq 40); do kill -0 "$p" 2>/dev/null || break; sleep 0.05; done; done
  IME_PIDS=(); EXTRA_ENV=""
}

# ime_start <ibus|fcitx> <파일>: 창을 띄우고 한글 모드로 둔다.
ime_start() {
  start "$2" || return 1
  if [[ "$1" = fcitx ]]; then
    env DBUS_SESSION_BUS_ADDRESS="$IME_BUS" HOME="$T/home" fcitx5-remote -o; sleep 0.3
  fi
}

# ime_type_han: 두벌식 g k s → 조합 중 "한". 처음 조합이 시작되면 lmp가 고른 입력기를 로그에 남긴다.
ime_type_han() {   # ime_type_han <ibus|fcitx>
  xdotool key --delay 80 g k s; sleep 0.4
  local want; [[ "$1" = ibus ]] && want='입력기: ibus (GTK 모듈 ibus)' || want='입력기: fcitx5 (GTK 모듈 fcitx)'
  wait_log "$want" || { echo "  입력기 로그: $(grep -a '입력기:' "$T/log")"; return 1; }
}

ime_no_direct() {   # 입력기가 확정했으므로 조합 문자열을 직접 넣지 않았다
  ! grep -aq '직접 넣음' "$T/log" || { echo "  확정이 오지 않아 직접 넣음: $(grep -a '직접 넣음' "$T/log")"; return 1; }
}

# ime_case <ibus|fcitx> <시나리오 함수>: 입력기를 띄워 시나리오를 돌리고, 결과와 상관없이 끈다.
ime_case() {
  local rc
  new_case "ime_$1_$2"
  ime_up "$1"; rc=$?
  [[ $rc -eq 0 ]] && { "ime_sc_$2" "$1"; rc=$?; }
  [[ $rc -eq 0 ]] || { echo "  입력기 로그 끝:"; tail -3 "$T/im.log" 2>/dev/null | sed 's/^/    | /'; }
  ime_down
  return $rc
}

ime_sc_close_button() {   # EXIT-9: 조합 중 ✕ → reset 안에서 확정된 "한"까지 저장 (직접 넣지 않음)
  : >"$T/p.md"
  ime_start "$1" "$T/p.md" || return 1
  ime_type_han "$1" || return 1
  click_at "$CLOSE_BTN_X" "$BAR_Y"
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '한' || return 1
  wait_log '조합 중 닫기: "한" 확정 시도' || return 1
  ime_no_direct
}

ime_sc_ctrl_enter() {   # EXIT-9: Ctrl을 누르는 순간 입력기가 확정하므로 Ctrl+Enter는 조합 없이 저장
  : >"$T/p.md"
  ime_start "$1" "$T/p.md" || return 1
  ime_type_han "$1" || return 1
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '한' || return 1
  ime_no_direct
}

ime_sc_history_button() {   # D43 ⑪: 조합 중 기록 버튼 → 확정이 reset 안에서 들어온 뒤 패널을 연다
  : >"$T/p.md"
  ime_start "$1" "$T/p.md" || return 1
  ime_type_han "$1" || return 1
  click_at "$HIST_BTN_X" "$BAR_Y"
  wait_log '조합 중 기록 열기: "한" 먼저 확정' || return 1
  wait_log '조합 확정: reset 안에서 들어옴' || return 1
  wait_log '기록 패널 열기' || return 1
  click_at "$HIST_BTN_X" "$BAR_Y"; wait_log '기록 패널 닫기' || return 1   # Esc는 패널을 닫지 않는다 (HIST-5)
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '한' || return 1
  ime_no_direct
}

ime_sc_find_field() {   # EDIT-9: 찾기 칸에서 조합 중 기록 버튼 → 칸에 확정(select_region reset), 문서에는 새지 않음
  printf '한글\n' >"$T/p.md"
  ime_start "$1" "$T/p.md" || return 1
  key ctrl+f; wait_log '찾기 열기: 찾기' || return 1
  if [[ "$1" = fcitx ]]; then env DBUS_SESSION_BUS_ADDRESS="$IME_BUS" HOME="$T/home" fcitx5-remote -o; sleep 0.3; fi
  ime_type_han "$1" || return 1
  click_at "$HIST_BTN_X" "$BAR_Y"
  wait_log '찾기: 조합 중 기록 열기: "한" 먼저 확정' || return 1
  wait_log '찾기: 조합 확정: reset 안에서 들어옴' || return 1
  wait_log '기록 패널 열기' || return 1
  click_at "$HIST_BTN_X" "$BAR_Y"; wait_log '기록 패널 닫기' || return 1   # Esc는 패널을 닫지 않는다 (HIST-5)
  key ctrl+Return
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" '한글\n' || return 1
  ime_no_direct
}

ime_sc_unicode() {   # D71: fcitx5 유니코드 입력 중(U+ac00) ✕ → 그 문자열은 글자가 아니라 넣지 않는다
  printf 'a' >"$T/p.md"
  ime_start "$1" "$T/p.md" || return 1
  xdotool key --delay 80 ctrl+shift+u a c 0 0; sleep 0.4
  wait_log '입력기: fcitx5' || return 1
  click_at "$CLOSE_BTN_X" "$BAR_Y"
  wait_exit
  expect_rc 0 && expect_bytes "$T/p.md" 'a' || return 1
  wait_log '유니코드 입력 중 문자열 "U+ac00"은 넣지 않음' || return 1
}

t_ime_ibus_close_button() { ime_case ibus close_button; }
t_ime_ibus_ctrl_enter() { ime_case ibus ctrl_enter; }
t_ime_ibus_history_button() { ime_case ibus history_button; }
t_ime_ibus_find_field() { ime_case ibus find_field; }
t_ime_fcitx_close_button() { ime_case fcitx close_button; }
t_ime_fcitx_ctrl_enter() { ime_case fcitx ctrl_enter; }
t_ime_fcitx_history_button() { ime_case fcitx history_button; }
t_ime_fcitx_find_field() { ime_case fcitx find_field; }
t_ime_fcitx_unicode() { ime_case fcitx unicode; }

ALL=(save_basic korean inode_mode crlf crlf_backspace bom_no_final_newline unchanged_not_rewritten
  new_file discard escape_noop close_button sigterm sighup sigint save_failure save_failure_discard
  load_failure load_failure_signal undo list_continue list_in_code_block tab_indent stdout_mode
  unknown_options two_instances history_dedupe preedit_on_close preedit_discard
  preview_bytes_unchanged preview_click_position preview_type_after_move preview_raw_line
  preview_checkbox_toggle preview_checkbox_undo preview_typing_markdown preview_undo preview_preedit
  x11_center config_applied config_invalid config_syntax_error remember_size win2_fit_workarea
  hint_no_korean_font hint_center_info hint_center_on hint_center_x11_skip settings_window settings_live settings_live_file settings_close_theme settings_clear_all
  settings_button_detached settings_button_pipe
  table_grid_toggle table_click_cell table_bytes_unchanged table_wide_wraps strike_bold top_click_no_shift
  fence_deferred raw_task_marker settings_single settings_signals settings_button_once
  hist_open_close hist_insert hist_insert_button hist_replace_undo hist_insert_undo hist_replace_saved
  hist_escape_noop hist_save_close_in_panel hist_discard_in_panel hist_window_close_in_panel hist_pin
  hist_search hist_search_korean hist_empty hist_disabled hist_retry_marks_saved hist_images_meta hist_nav_alt renderer_default
  table_code_pipe lone_cr_enter lone_cr_delete panic_save panic_save_failed panic_key_off
  draft_crash_recover draft_removed_on_exit draft_two_windows draft_history_off preedit_signal_during_wait
  std_fds_closed log_file_private write_fail_rollback diskfull_untouched signal_diskfull_draft
  image_paste image_name_local_time image_paste_text_first image_paste_uri_list image_undo image_thumbnail image_missing
  image_cleanup image_button_dialog image_drop
  table_indent_first_line table_twin_prefix table_quoted lone_cr_paste
  table_insert_button table_insert_guard table_keys table_toolbar table_preedit table_grid_preedit table_code_bg
  table_grid_edit table_grid_paste table_grid_mouse
  hist_search_preedit_enter hist_paste_in_panel
  image_close_wait image_panel_defer image_doc_replaced image_cleanup_drafts
  image_project_paste image_project_fallback image_project_cleanup image_project_settings
  syntax_highlight syntax_off syntax_fence_lang syntax_long_block
  file_button_dialog file_shortcut file_drop file_paste_uri file_too_big file_reject file_crlf file_undo
  file_panel_defer file_close_wait file_settings syntax_inserted_file
  file_preedit_insert file_lone_cr file_unreadable file_drop_url file_replace_selection file_in_code_block
  preedit_late_commit file_request_during_settle file_in_code_closing
  git_code_block syntax_big_insert syntax_startup_top syntax_cache_partial_sweep table_click_big table_click_tall table_grid_gap table_grid_scale_live table_grid_scale_keys table_grid_plain_keys table_grid_startup_scrollbar table_grid_resize

  update_notice update_notice_foreign_link update_notice_rate_limit update_check_off update_no_notice update_state_corrupt
  char_count char_count_crlf char_count_narrow char_count_states char_count_indent char_count_edits
  char_count_first_frame char_count_narrow_big char_count_tooltip char_count_tooltip_widen
  find_basic find_replace find_covered find_panel find_preedit_enter find_preedit_open find_preedit_close
  path_complete_git path_complete_noopen path_complete_dir path_complete_code path_complete_preedit path_complete_click_preedit
  path_complete_paste path_complete_join path_complete_rest path_complete_undo_empty path_complete_click_dir path_complete_git_hang path_complete_scrolled path_complete_off
  code_fold_basic code_fold_up_down code_fold_limits code_fold_big_insert code_fold_find code_fold_quote code_fold_undo code_fold_word code_fold_copy
  ime_ibus_close_button ime_ibus_ctrl_enter ime_ibus_history_button ime_ibus_find_field
  ime_fcitx_close_button ime_fcitx_ctrl_enter ime_fcitx_history_button ime_fcitx_find_field ime_fcitx_unicode)

CASES=("$@")
[[ ${#CASES[@]} -eq 0 ]] && CASES=("${ALL[@]}")

SKIP=0
SKIPPED=()
# lmp 로그의 GLib 경고는 도메인과 상관없이(Gtk·Gdk·Gsk·GdkPixbuf·GLib-GIO·도메인 없음 …) 실패로 센다
# (lmp는 GLib 경고를 LMP_LOG로 보내 stderr 검사가 보지 못한다). GLib 형식은 "(lmp:PID): 도메인-WARNING **: …"이다.
# 예: 레이아웃을 4번 되풀이하다 포기한 GDK가 창을 배정 없이 그려 창이 검게 남았다.
# 테스트 중간에 로그를 비우는 테스트는 비우기 전에 log_clean으로 같은 검사를 한다.
# 뺀 것 둘 (둘 다 표 격자 작업 전 빌드부터 나며, 따로 고칠 일):
# - D-Bus 세션 버스가 없는 환경(이 컨테이너: dbus-launch 없음)에서 GTK가 시작할 때 내는 경고, 그리고 같은 까닭으로 파일 고르기 창이
#   설정(GSettings)을 dconf에 쓰지 못하는 "dconf-WARNING … failed to commit changes to dconf: … dbus-launch" (모든 도메인을 보게 되며
#   처음 잡힘: image_button_dialog·file_button_dialog·file_shortcut·file_settings·syntax_inserted_file·file_preedit_insert·
#   preedit_late_commit·file_request_during_settle).
# - "Trying to snapshot GtkGizmo … without a current allocation": 스크롤 막대 안 부품(GtkGizmo)을 배정 전에 그림. 짧은 문서가
#   한 화면을 넘게 될 때(table_bytes_unchanged·table_twin_prefix·write_fail_rollback·syntax_big_insert)뿐 아니라 보통 이동에서도
#   난다: 막대가 늘 보일 때 Ctrl+Home 뒤 휠, 줄바꿈되는 표를 화살표로 지나기, 큰 표 문서에서 Shift+Ctrl+End, Ctrl+A (QA, 이전 빌드도 같음).
#   창 자체(GtkApplicationWindow)가 배정 없이 그려지는 경고는 빼지 않는다.
GTK_WARN_RE='(WARNING|CRITICAL) \*\*:|CRITICAL'
GTK_WARN_OK='Unable to acquire session bus|dconf-WARNING \*\*: [0-9:.]*: failed to commit changes to dconf: Failed to execute child process .dbus-launch.|Trying to snapshot GtkGizmo 0x[0-9a-f]* without a current allocation'
gtk_warnings() {   # gtk_warnings <표시 파일>: 그 뒤에 바뀐 lmp 로그에서 경고 줄
  find "$WORK" -newer "$1" -type f \( -name 'log' -o -name '*log' -o -name '*log[0-9]' -o -name 'log.*' \) -print0 2>/dev/null |
    xargs -0 -r grep -aHE "$GTK_WARN_RE" 2>/dev/null | grep -avE "$GTK_WARN_OK" | grep -av '/xs\.log:' | head -3
}
log_clean() {   # 테스트가 $T/log를 비우기 전에: 지금까지의 GLib 경고를 실패로 (gtk_warnings와 같은 규칙)
  local w
  w=$(grep -aE "$GTK_WARN_RE" "$T/log" 2>/dev/null | grep -avE "$GTK_WARN_OK" | head -3)
  [[ -z "$w" ]] || { echo "  lmp 로그에 GTK/GLib 경고 (로그를 비우기 전): $w"; return 1; }
}
for c in "${CASES[@]}"; do
  # 테스트 함수가 77을 돌려주면 건너뜀(필요한 권한·도구가 없음): 통과로 세지 않고 따로 센다.
  touch "$WORK/.case-start"
  out=$("t_$c" 2>&1); rc=$?
  if [[ $rc -eq 0 ]]; then
    warn=$(gtk_warnings "$WORK/.case-start")
    [[ -z "$warn" ]] || { rc=1; out+="${out:+$'\n'}  lmp 로그에 GTK 경고:"$'\n'"$warn"; }
  fi
  if [[ $rc -eq 0 ]]; then
    PASS=$((PASS + 1)); echo "ok   $c"
  elif [[ $rc -eq 77 ]]; then
    SKIP=$((SKIP + 1)); SKIPPED+=("$c"); echo "skip $c"; [[ -n "$out" ]] && echo "$out"
  else
    FAIL=$((FAIL + 1)); FAILED+=("$c"); echo "FAIL $c"; [[ -n "$out" ]] && echo "$out"
    [[ -f "$WORK/$c/log" ]] && sed 's/^/    log: /' "$WORK/$c/log" | tail -5
    kill_case
  fi
  # 남은 프로세스 정리
  fr_stop_all
  pkill -9 -f "$WORK/lmp" 2>/dev/null
  sleep 0.1
done

echo
echo "통과 $PASS, 실패 $FAIL, 건너뜀 $SKIP"
[[ $SKIP -eq 0 ]] || echo "건너뜀: ${SKIPPED[*]}"
[[ $FAIL -eq 0 ]] || { echo "실패: ${FAILED[*]}"; exit 1; }
