#!/usr/bin/env bash
# NFR-3 입력 지연 측정: 2,000줄 / 약 100KB 문서에서 키 입력 → 화면 반영 시간.
#
#   cargo build --release && cargo build --release --example bench_doc && tests/perf.sh
#   GSK_RENDERER=ngl tests/perf.sh      # 다른 렌더러
#   PERF_TABLES=50 tests/perf.sh        # 표 50개를 섞은 문서 (TBL-1 격자) + 표 드나들기
#   PERF_IMAGES=30 tests/perf.sh        # 이미지 줄 30개 (1280×720 PNG 썸네일, IMG-5) + 이미지 드나들기
#   PERF_IMAGES=30 PERF_LINES=300 tests/perf.sh   # 이미지가 빽빽한 짧은 문서 (화면마다 썸네일 여러 개)
#
# lmp는 LMP_LOG가 켜져 있으면 키를 받은 때부터 그 뒤 첫 프레임을 다 그린 때(frame clock after-paint)까지를
# "키→프레임"으로, 라이브 프리뷰 다시 칠하기 시간을 "프리뷰:"로 로그에 남긴다. 이 스크립트는 Xvfb에서
# 문서 가운데에 커서를 두고 글자 입력·줄 이동·구조가 바뀌는 입력을 보낸 뒤 그 값을 모아 요약한다.
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${LMP_BIN:-$ROOT/target/release/lmp}"
GEN="$ROOT/target/release/examples/bench_doc"
[[ -x "$BIN" && -x "$GEN" ]] || { echo "cargo build --release && cargo build --release --example bench_doc 먼저" >&2; exit 2; }

WORK="$(mktemp -d /tmp/lmp-perf.XXXXXX)"
DISP=":$(( 500 + RANDOM % 400 ))"
Xvfb "$DISP" -screen 0 1024x768x24 -ac -nolisten tcp >/dev/null 2>&1 &
XVFB_PID=$!
trap 'kill $PID $XVFB_PID 2>/dev/null; rm -rf "$WORK"' EXIT
for _ in $(seq 50); do DISPLAY=$DISP xdotool getdisplaygeometry >/dev/null 2>&1 && break; sleep 0.1; done
export LC_ALL=C.UTF-8 DISPLAY="$DISP" GDK_BACKEND=x11 GSK_RENDERER="${GSK_RENDERER:-cairo}" NO_AT_BRIDGE=1
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY

if [[ "${PERF_IMAGES:-0}" -gt 0 ]]; then
  mkdir -p "$WORK/img"
  for i in $(seq 0 $(( PERF_IMAGES - 1 ))); do
    convert -size 1280x720 "plasma:fractal" -seed "$i" "$WORK/img/img-$i.png" 2>/dev/null || convert -size 1280x720 xc:'#3584e4' "$WORK/img/img-$i.png"
  done
fi
"$GEN" "${PERF_LINES:-2000}" "${PERF_TABLES:-0}" "${PERF_IMAGES:-0}" "$WORK/img" >"$WORK/doc.md"
echo "문서: $(wc -l <"$WORK/doc.md")줄, $(wc -c <"$WORK/doc.md")바이트, 표 ${PERF_TABLES:-0}개, 이미지 ${PERF_IMAGES:-0}개, 렌더러 $GSK_RENDERER"
LMP_LOG="$WORK/log" HOME="$WORK" XDG_DATA_HOME="$WORK" XDG_RUNTIME_DIR="$WORK" "$BIN" "$WORK/doc.md" &
PID=$!
for _ in $(seq 100); do WID="$(xdotool search --onlyvisible --pid "$PID" 2>/dev/null | head -1)"; [[ -n "$WID" ]] && break; sleep 0.05; done
for _ in $(seq 100); do grep -q '첫 프레임' "$WORK/log" 2>/dev/null && break; sleep 0.05; done
xdotool windowfocus --sync "$WID"; sleep 0.5
grep -a '프리뷰:' "$WORK/log" | head -1 | sed 's/.*프리뷰:/처음 칠하기:/'
if [[ "${PERF_IMAGES:-0}" -gt 0 ]]; then
  # 썸네일 디코딩(첫 프레임 뒤, 작업 스레드)이 끝날 때까지 기다린다.
  for _ in $(seq 100); do [[ "$(grep -ac '썸네일:' "$WORK/log")" -ge "$PERF_IMAGES" ]] && break; sleep 0.1; done
fi

phase() {  # phase <이름> <xdotool 인자...>
  local name="$1"; shift
  local from; from=$(wc -l <"$WORK/log")
  "$@"
  sleep 0.5
  tail -n +"$((from + 1))" "$WORK/log" | grep -a '키→프레임' | sed 's/.*키→프레임: \([0-9.]*\)ms/\1/' >"$WORK/k"
  tail -n +"$((from + 1))" "$WORK/log" | grep -a '프리뷰:' | sed 's/.*프리뷰: \([0-9.]*\)ms.*/\1/' >"$WORK/p"
  # 유휴 시간에 나눠 칠한 나머지 (보이는 화면 밖, 키→프레임에는 들어가지 않음).
  local rest; rest=$(tail -n +"$((from + 1))" "$WORK/log" | grep -a '프리뷰 나머지:' | sed 's/.*나머지: \([0-9.]*\)ms.*/\1/' | awk '{s+=$1; if ($1>m) m=$1; n++} END {if (n) printf "유휴 %d회 합 %.1fms 최대 %.1fms", n, s, m}')
  python3 - "$name" "$WORK/k" "$WORK/p" <<'PY'
import sys, statistics as st
name, kf, pf = sys.argv[1:]
def load(f): return sorted(float(x) for x in open(f) if x.strip())
k, p = load(kf), load(pf)
def s(v):
    if not v: return "-"
    p95 = v[min(len(v)-1, int(len(v)*0.95))]
    return f"n={len(v)} 중앙 {st.median(v):.1f} p95 {p95:.1f} 최대 {v[-1]:.1f}ms"
print(f"{name:<16} 키→프레임 {s(k)} | 프리뷰 {s(p)}", end="")
PY
  echo "${rest:+ | $rest}"
}

# 문서 가운데(약 1000줄)로: Ctrl+Home 뒤 Page_Down.
xdotool key ctrl+Home; for _ in $(seq 70); do xdotool key Page_Down; done; sleep 0.5
: 
phase "글자 입력"    xdotool type --delay 60 -- "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwx"
phase "백스페이스"   xdotool key --delay 60 $(printf 'BackSpace %.0s' $(seq 30))
phase "줄 이동 ↓↑"   xdotool key --delay 60 $(printf 'Down %.0s' $(seq 15)) $(printf 'Up %.0s' $(seq 15))
phase "Enter"        xdotool key --delay 80 $(printf 'Return %.0s' $(seq 10))
# 구조가 바뀌는 입력: 줄 앞에 ``` 를 쳐서 아래 문서 전체가 코드 블록이 됐다가 돌아온다 (전체 다시 칠하기).
phase "펜스 열고 닫기" xdotool key --delay 150 Home grave grave grave BackSpace BackSpace BackSpace
if [[ "${PERF_TABLES:-0}" -gt 0 ]]; then
  # 표를 지나가며 원문↔격자 전환 (줄 이동 60회: 표 여러 개에 들어갔다 나온다).
  phase "표 드나들기 ↓"  xdotool key --delay 60 $(printf 'Down %.0s' $(seq 60))
  phase "표 드나들기 ↑"  xdotool key --delay 60 $(printf 'Up %.0s' $(seq 60))
fi
if [[ "${PERF_IMAGES:-0}" -gt 0 ]]; then
  grep -a '썸네일:' "$WORK/log" | sed 's/.*(\([0-9.]*\)ms)/\1/' | awk '{s+=$1; if ($1>m) m=$1; n++} END {if (n) printf "썸네일 디코딩 %d개 (작업 스레드) 합 %.0fms 최대 %.1fms\n", n, s, m}'
  phase "이미지 드나들기 ↓"  xdotool key --delay 60 $(printf 'Down %.0s' $(seq 60))
  phase "이미지 드나들기 ↑"  xdotool key --delay 60 $(printf 'Up %.0s' $(seq 60))
fi
kill "$PID" 2>/dev/null
