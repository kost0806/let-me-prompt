#!/usr/bin/env bash
# NFR-3 입력 지연 측정: 2,000줄 / 약 100KB 문서에서 키 입력 → 화면 반영 시간.
#
#   cargo build --release && cargo build --release --example bench_doc && tests/perf.sh
#   GSK_RENDERER=ngl tests/perf.sh      # 다른 렌더러
#   PERF_TABLES=50 tests/perf.sh        # 표 50개를 섞은 문서 (TBL-1 격자) + 표 드나들기
#   PERF_HISTORY=1000 tests/perf.sh     # 기록 1,000개를 만들어 두고 기록 패널 열기·검색·고르기도 잰다 (HIST-8)
#   PERF_BIGTABLE=1 tests/perf.sh       # 아주 큰 표(300행×6열, D32)를 붙여 넣고 그 뒤 입력도 잰다 (PERF_BIGTABLE=150x30처럼 크기 지정)
#   PERF_IMAGES=30 tests/perf.sh        # 이미지 줄 30개 (1280×720 PNG 썸네일, IMG-5) + 이미지 드나들기
#   PERF_IMAGES=30 PERF_LINES=300 tests/perf.sh   # 이미지가 빽빽한 짧은 문서 (화면마다 썸네일 여러 개)
#   PERF_CODE=1 tests/perf.sh           # 코드 블록 문서 (SYN-4): 2,000줄짜리 rust 코드 블록 하나, 블록 안에서 입력
#   PERF_CODE=40 tests/perf.sh          # 같은 2,000줄을 언어가 다른 코드 블록 40개로 (rust·python·ts·sh)
#   PERF_CODE=1 PERF_SYNTAX=off tests/perf.sh   # 비교: 문법 강조 끔 ([appearance] syntax_highlight = false)
#   PERF_CODE=1 PERF_FOLD=on tests/perf.sh      # 긴 코드 블록 접기(MD-14)를 켠 채로: 블록이 접혀 Page↓가 블록을 건너 문서 끝
#                                               # (접힌 블록 바로 아래)에서 입력한다. 기본(PERF_FOLD 없음)은 접기를 꺼 블록 안을 잰다.
#
# lmp는 LMP_LOG가 켜져 있으면 키를 받은 때부터 그 뒤 첫 프레임을 다 그린 때(frame clock after-paint)까지를
# "키→프레임"으로, 라이브 프리뷰 다시 칠하기 시간을 "프리뷰:"로 로그에 남긴다. 이 스크립트는 Xvfb에서
# 문서 가운데에 커서를 두고 글자 입력·줄 이동·구조가 바뀌는 입력을 보낸 뒤 그 값을 모아 요약한다.
set -u
# 편집 창의 업데이트 자동 확인(UPD-5)을 끈다: GitHub에 접속하지 않고, 측정을 흔들지 않게.
export LMP_UPDATE_CHECK=0
# 바깥 XDG 설정(GitHub 러너는 XDG_CONFIG_HOME 등을 미리 정해 둠)이 테스트의 HOME 대신 쓰이지 않게 비운다.
# 테스트마다 HOME·XDG_DATA_HOME·XDG_RUNTIME_DIR를 따로 준다.
unset XDG_CONFIG_HOME XDG_CACHE_HOME XDG_STATE_HOME XDG_DATA_HOME XDG_CONFIG_DIRS 2>/dev/null || true
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${LMP_BIN:-$ROOT/target/release/lmp}"
GEN="$ROOT/target/release/examples/bench_doc"
[[ -x "$BIN" && -x "$GEN" ]] || { echo "cargo build --release && cargo build --release --example bench_doc 먼저" >&2; exit 2; }

WORK="$(mktemp -d /tmp/lmp-perf.XXXXXX)"
# shellcheck source=tests/xvfb.sh
. "$ROOT/tests/xvfb.sh"
PID="" XVFB_PID=""
trap '[[ -n "$PID" ]] && { kill "$PID" 2>/dev/null; wait "$PID" 2>/dev/null; }; [[ -n "$XVFB_PID" ]] && kill "$XVFB_PID" 2>/dev/null; rm -rf "$WORK"' EXIT
# 빈 디스플레이 번호에 우리 Xvfb를 띄운다 (DISP·XVFB_PID). 못 띄우면 "[환경 오류]"로 종료 코드 3.
xvfb_start "$WORK" 1024x768x24
export LC_ALL=C.UTF-8 DISPLAY="$DISP" GDK_BACKEND=x11 GSK_RENDERER="${GSK_RENDERER:-cairo}" NO_AT_BRIDGE=1
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY

if [[ "${PERF_IMAGES:-0}" -gt 0 ]]; then
  mkdir -p "$WORK/img"
  for i in $(seq 0 $(( PERF_IMAGES - 1 ))); do
    convert -size 1280x720 "plasma:fractal" -seed "$i" "$WORK/img/img-$i.png" 2>/dev/null || convert -size 1280x720 xc:'#3584e4' "$WORK/img/img-$i.png"
  done
fi
if [[ "${PERF_HISTORY:-0}" -gt 0 ]]; then
  # 기록 항목 (본문 5~40줄, 한글·영어 낱말). 형식은 docs/DEV.md 6절.
  python3 - "$WORK/lmp/history" "$PERF_HISTORY" <<'PY'
import json, os, sys, random, time, datetime
d, n = sys.argv[1], int(sys.argv[2])
os.makedirs(d, mode=0o700, exist_ok=True); os.chmod(os.path.dirname(d), 0o700)
words = "로그인 세션 토큰 만료 리다이렉트 테스트 실패 원인 함수 모듈 정리 리팩터링 타입 응답 오류 처리 버그 수정 문서 번역 README API 서버 캐시 쿼리 성능".split()
r = random.Random(1); base = int(time.time() * 1000)
for i in range(n):
    ms = base - i * 3_600_000
    t = datetime.datetime.fromtimestamp(ms / 1000, datetime.timezone.utc)
    eid = t.strftime("%Y%m%dT%H%M%S") + f"{ms % 1000:03d}Z-{i % 65536:04x}"
    body = "# " + " ".join(r.choice(words) for _ in range(4)) + "\n\n" + "\n".join(
        " ".join(r.choice(words) for _ in range(r.randrange(4, 14))) for _ in range(r.randrange(5, 40))) + "\n"
    meta = {"format": 1, "id": eid, "closed_at": t.isoformat(), "closed_at_ms": ms, "file_name": f"claude-prompt-{i:04x}.md",
            "file_path": None, "closed_by": "saved", "trigger": "user", "pinned": i % 97 == 0, "images": [], "bytes": len(body.encode())}
    with open(os.path.join(d, eid + ".entry"), "wb") as f:
        f.write(json.dumps(meta, ensure_ascii=False).encode() + b"\n" + body.encode())
PY
fi
"$GEN" "${PERF_LINES:-2000}" "${PERF_TABLES:-0}" "${PERF_IMAGES:-0}" "$WORK/img" "${PERF_CODE:-0}" >"$WORK/doc.md"
mkdir -p "$WORK/.config/lmp"
{
  printf '[appearance]\n'
  [[ "${PERF_SYNTAX:-on}" = off ]] && printf 'syntax_highlight = false\n'
  # 코드 블록 문서는 접기를 끄고 블록 안을 잰다 (켜면 2,000줄 블록이 접혀 Page↓가 블록을 건넌다). PERF_FOLD=on이면 켠 채로.
  [[ "${PERF_CODE:-0}" -gt 0 && "${PERF_FOLD:-off}" != on ]] && printf 'fold_code_lines = 0\n'
  true
} >"$WORK/.config/lmp/config.toml"
echo "문서: $(wc -l <"$WORK/doc.md")줄, $(wc -c <"$WORK/doc.md")바이트, 표 ${PERF_TABLES:-0}개, 이미지 ${PERF_IMAGES:-0}개, 코드 블록 ${PERF_CODE:-0}개(강조 ${PERF_SYNTAX:-on}, 접기 $([[ "${PERF_CODE:-0}" -gt 0 && "${PERF_FOLD:-off}" != on ]] && echo off || echo on)), 렌더러 $GSK_RENDERER"
LMP_LOG="$WORK/log" HOME="$WORK" XDG_DATA_HOME="$WORK" XDG_RUNTIME_DIR="$WORK" "$BIN" "$WORK/doc.md" &
PID=$!
for _ in $(seq 100); do WID="$(xdotool search --onlyvisible --pid "$PID" 2>/dev/null | head -1)"; [[ -n "$WID" ]] && break; sleep 0.05; done
for _ in $(seq 100); do grep -q '첫 프레임' "$WORK/log" 2>/dev/null && break; sleep 0.05; done
xdotool windowfocus --sync "$WID"; sleep 0.5
grep -a '프리뷰:' "$WORK/log" | head -1 | sed 's/.*프리뷰:/처음 칠하기:/'
grep -a '첫 프레임' "$WORK/log" | head -1 | sed 's/.*첫 프레임/첫 프레임/'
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
if [[ "${PERF_CODE:-0}" -gt 0 ]]; then
  # SYN-4: 블록 안에서 여러 줄 문자열·주석을 열고 닫기 (아래 줄 전체 상태가 바뀜), 블록 안 스크롤.
  phase "블록 주석 열고 닫기" xdotool key --delay 150 Home slash asterisk BackSpace BackSpace
  phase "따옴표 열고 닫기" xdotool key --delay 150 End quotedbl BackSpace quotedbl BackSpace
  phase "블록 안 Page↓"     xdotool key --delay 80 $(printf 'Page_Down %.0s' $(seq 10))
  # 블록 밖 ↔ 안 (원문 전환, 블록 전체가 원문 줄): 문서 끝(닫는 펜스 아래 빈 줄)에서 위아래로.
  xdotool key ctrl+End; sleep 0.5
  phase "블록 드나들기"      xdotool key --delay 120 Up Up Down Down Up Up Down Down Up Up Down Down
  grep -a '문법 강조:' "$WORK/log" | sed 's/.*강조: [A-Za-z]* \([0-9]*\)줄 \([0-9.]*\)ms/\1 \2/' | awk '{n++; s+=$2; if ($2>m) m=$2} END {if (n) printf "블록 토큰 나누기 %d회 (블록마다 처음·내용이 바뀔 때) 합 %.1fms 최대 %.2fms\n", n, s, m}'
fi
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
if [[ -n "${PERF_BIGTABLE:-}" ]]; then
  # D32: 아주 큰 표(기본 300행 × 6열)를 붙여 넣는다. 격자를 만들지 않고 원문으로 두므로 붙여넣기·그 뒤 입력이 NFR-3 안이어야 한다.
  [[ $PERF_BIGTABLE == 1 ]] && PERF_BIGTABLE=300x6
  IFS=x read -r BT_ROWS BT_COLS <<<"$PERF_BIGTABLE"
  python3 - "$BT_ROWS" "$BT_COLS" >"$WORK/bigtable.md" <<'PY'
import sys
rows, cols = int(sys.argv[1]), int(sys.argv[2])
print("|" + "".join(f" 머리 {c} |" for c in range(cols)))
print("|" + "---|" * cols)
for i in range(1, rows):
    print("|" + "".join(f" 셀 {i}-{c} 값 |" for c in range(cols)))
print()
PY
  echo "큰 표 ${BT_ROWS}행 × ${BT_COLS}열 ($(wc -c <"$WORK/bigtable.md")바이트)"
  xclip -quiet -selection clipboard -t UTF8_STRING -i "$WORK/bigtable.md" >/dev/null 2>&1 & CLIP_PID=$!
  sleep 0.3
  xdotool key ctrl+End Return Return; sleep 0.3   # 문서 끝(닫는 펜스) 뒤 빈 줄 다음 (리스트·문단에 붙으면 표가 아님)
  grids=$(grep -ac '표 격자' "$WORK/log")
  phase "큰 표 붙여넣기"  xdotool key ctrl+v
  kill "$CLIP_PID" 2>/dev/null
  [[ "$(grep -ac '표 격자' "$WORK/log")" = "$grids" ]] || echo "  (큰 표의 격자를 만들었음: D32와 다름)"
  phase "큰 표 밑 입력"   xdotool type --delay 60 -- "abcdefghijklmnopqrstuvwxyz"
  xdotool key --delay 20 $(printf 'Up %.0s' $(seq 40)); sleep 0.5
  phase "큰 표 안 입력"   xdotool type --delay 60 -- "abcdefghijklmnopqrstuvwxyz"
  phase "큰 표 안 줄 이동" xdotool key --delay 60 $(printf 'Down %.0s' $(seq 15)) $(printf 'Up %.0s' $(seq 15))
  # 표를 지나 위로 나간다: 표 첫 줄이 화면에 있고 커서가 밖 → 격자라면 이때 잰다 (D32 전에는 여기서 셀마다 Pango 측정).
  phase "큰 표 위로 나감"  xdotool key --delay 15 $(printf 'Up %.0s' $(seq $(( BT_ROWS + 3 ))))
  [[ "$(grep -ac '표 격자' "$WORK/log")" = "$grids" ]] || echo "  (큰 표의 격자를 만들었음: $(grep -a '표 격자' "$WORK/log" | tail -1 | sed 's/.*표 격자: //' | cut -c1-60))"
  phase "큰 표 위 입력"   xdotool type --delay 60 -- "abcdefghijklmnopqrstuvwxyz"
fi
if [[ "${PERF_HISTORY:-0}" -gt 0 ]]; then
  echo "기록 ${PERF_HISTORY}개"
  # 열기/닫기 10번. 열기 로그 바로 뒤의 첫 "키→프레임"이 그 열기 값 (Ctrl+R을 받은 때 → 패널을 그린 첫 프레임).
  from=$(wc -l <"$WORK/log")
  for _ in $(seq 10); do xdotool key ctrl+r; sleep 0.4; xdotool key ctrl+r; sleep 0.3; done
  tail -n +"$((from + 1))" "$WORK/log" | grep -a '기록 패널 열기' | sed 's/.*열기: /  패널 열기 /' | head -3
  tail -n +"$((from + 1))" "$WORK/log" | awk '/기록 패널 열기/ {want=1; next} want && /키→프레임/ {sub(/.*키→프레임: /, ""); sub(/ms.*/, ""); print; want=0}' >"$WORK/k"
  python3 -c "
import statistics as st
v=sorted(float(x) for x in open('$WORK/k') if x.strip())
print(f'  열기 키→프레임 n={len(v)} 중앙 {st.median(v):.1f} 최대 {v[-1]:.1f}ms' if v else '  열기 값 없음')"
  xdotool key ctrl+r; sleep 0.5
  phase "기록 검색 입력" xdotool type --delay 120 -- "readme api"
  tail -n 200 "$WORK/log" | grep -a '기록 검색 "readme' | tail -3 | sed 's/.*기록 검색/  검색/'
  phase "기록 ↑↓"       xdotool key --delay 60 $(printf 'Down %.0s' $(seq 20)) $(printf 'Up %.0s' $(seq 20))
  xdotool key ctrl+r
fi
kill "$PID" 2>/dev/null
