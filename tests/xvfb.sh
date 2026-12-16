# shellcheck shell=bash
# 테스트용 Xvfb를 빈 디스플레이 번호에 띄운다. tests/integration.sh·perf.sh·theme_portal.sh가 source한다.
#
#   . "$ROOT/tests/xvfb.sh"
#   xvfb_start "$WORK" 1024x768x24     # 성공하면 DISP(":N")와 XVFB_PID를 정한다
#
# 번호를 직접 고르지 않고 `Xvfb -displayfd`로 Xvfb가 빈 번호를 고르게 한다. Xvfb는 연결을 받을 준비가 되면
# 그 번호를 fd에 쓴다. 예전처럼 번호를 무작위로 고르면 동시에 돈 두 실행이 같은 번호를 골라 둘째 Xvfb가
# 뜨지 못하고("server already active"), 대기 루프는 다른 실행의 Xvfb에 붙어 통과해 버렸다.
# 그 Xvfb가 먼저 끝나면 뒤의 테스트가 모두 "창이 뜨지 않음"으로 실패했다.
#
# 띄운 뒤 (1) 우리가 띄운 프로세스가 살아 있는지, (2) 그 번호의 X 소켓을 우리 pid가 열고 있는지,
# (3) 그 번호로 실제로 연결되고 화면 크기가 우리가 준 값인지 확인한다. 하나라도 아니면 "[환경 오류]"를 찍고 XVFB_ENV_ERR(3)으로 끝낸다.
# 테스트 실패(1)·실행 파일 없음(2)과 다른 종료 코드다.
XVFB_ENV_ERR=3

xvfb_fail() {
  echo "[환경 오류] $*" >&2
  echo "[환경 오류] 테스트를 돌리지 않았습니다 (테스트 실패가 아님). Xvfb 로그: ${XVFB_LOG:-없음}" >&2
  [[ -s "${XVFB_LOG:-}" ]] && sed 's/^/    xvfb: /' "$XVFB_LOG" | tail -5 >&2
  exit "$XVFB_ENV_ERR"
}

# xvfb_start <임시 폴더> <화면 WxHxD>
xvfb_start() {
  local dir="$1" screen="$2" numfile="$1/xvfb.display" n=""
  XVFB_LOG="$dir/xvfb.log"
  : >"$numfile"
  Xvfb -displayfd 3 -screen 0 "$screen" -ac -nolisten tcp 3>"$numfile" >"$XVFB_LOG" 2>&1 &
  XVFB_PID=$!
  # 최대 10초: 번호가 쓰이거나 프로세스가 죽을 때까지.
  for _ in $(seq 100); do
    [[ -s "$numfile" ]] && break
    kill -0 "$XVFB_PID" 2>/dev/null || break
    sleep 0.1
  done
  n="$(tr -dc '0-9' <"$numfile")"
  kill -0 "$XVFB_PID" 2>/dev/null || xvfb_fail "Xvfb(pid $XVFB_PID)가 뜨자마자 끝났습니다."
  [[ -n "$n" ]] || xvfb_fail "Xvfb(pid $XVFB_PID)가 10초 안에 디스플레이 번호를 알려 주지 않았습니다."
  DISP=":$n"
  # 그 번호의 서버가 정말 우리 Xvfb인지: -displayfd로 띄우면 잠금 파일(/tmp/.X<N>-lock)을 만들지 않으므로
  # 소켓으로 본다. 클라이언트가 붙는 듣기 소켓(/tmp/.X11-unix/X<N>, 추상 @/tmp/.X11-unix/X<N>)의 inode가
  # 모두 우리 pid가 연 소켓이어야 한다.
  local socks ours="" ino
  socks="$(awk -v a="/tmp/.X11-unix/X$n" -v b="@/tmp/.X11-unix/X$n" '$8 == a || $8 == b { print $7 }' /proc/net/unix 2>/dev/null)"
  [[ -n "$socks" ]] || xvfb_fail "디스플레이 $DISP의 X 소켓을 찾지 못했습니다 (/proc/net/unix)."
  ours="$(find "/proc/$XVFB_PID/fd" -lname 'socket:*' -printf '%l\n' 2>/dev/null | tr -dc '0-9\n')"
  for ino in $socks; do
    grep -qx "$ino" <<<"$ours" ||
      xvfb_fail "디스플레이 $DISP의 X 소켓(inode $ino)을 우리 Xvfb(pid $XVFB_PID)가 아닌 다른 프로세스가 열고 있습니다."
  done
  # 연결이 되고 화면 크기가 우리가 준 값인지.
  local geo
  geo="$(DISPLAY="$DISP" xdotool getdisplaygeometry 2>/dev/null)" ||
    xvfb_fail "Xvfb(pid $XVFB_PID)가 알려 준 디스플레이 $DISP에 연결할 수 없습니다."
  [[ "${geo/ /x}" = "${screen%x*}" ]] ||
    xvfb_fail "디스플레이 $DISP의 화면 크기가 ${geo/ /x}입니다 (우리 Xvfb는 ${screen%x*})."
  kill -0 "$XVFB_PID" 2>/dev/null || xvfb_fail "Xvfb(pid $XVFB_PID)가 연결 확인 중에 끝났습니다."
  echo "Xvfb: 디스플레이 $DISP (pid $XVFB_PID)" >&2
}
