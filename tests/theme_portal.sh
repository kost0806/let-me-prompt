#!/usr/bin/env bash
# 시스템 라이트/다크 따라가기(CFG-3) 테스트: 가짜 포털(examples/fake_portal.rs)을 띄운
# 세션 버스 안에서 lmp를 실행하고, 로그로 적용된 테마를 확인한다.
#
#   cargo build --release --example fake_portal && cargo build --release
#   tests/theme_portal.sh
set -u
# 편집 창의 업데이트 자동 확인(UPD-5)을 끈다: GitHub에 접속하지 않고, 측정을 흔들지 않게.
export LMP_UPDATE_CHECK=0
# 바깥 XDG 설정(GitHub 러너는 XDG_CONFIG_HOME 등을 미리 정해 둠)이 테스트의 HOME 대신 쓰이지 않게 비운다.
# 테스트마다 HOME·XDG_DATA_HOME·XDG_RUNTIME_DIR를 따로 준다.
unset XDG_CONFIG_HOME XDG_CACHE_HOME XDG_STATE_HOME XDG_DATA_HOME XDG_CONFIG_DIRS 2>/dev/null || true
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${LMP_BIN:-$ROOT/target/release/lmp}"
PORTAL="$ROOT/target/release/examples/fake_portal"
[[ -x "$BIN" && -x "$PORTAL" ]] || { echo "빌드 먼저: cargo build --release --example fake_portal && cargo build --release" >&2; exit 2; }

if [[ -z "${LMP_IN_BUS:-}" ]]; then
  exec env LMP_IN_BUS=1 dbus-run-session -- "$0" "$@"
fi

W="$(mktemp -d /tmp/lmp-theme.XXXXXX)"
# shellcheck source=tests/xvfb.sh
. "$ROOT/tests/xvfb.sh"
XVFB_PID=""
trap '[[ -n "$XVFB_PID" ]] && kill "$XVFB_PID" 2>/dev/null; pkill -P $$ 2>/dev/null; rm -rf "$W"' EXIT
# 빈 디스플레이 번호에 우리 Xvfb를 띄운다 (DISP·XVFB_PID). 못 띄우면 "[환경 오류]"로 종료 코드 3.
xvfb_start "$W" 800x600x24
export DISPLAY="$DISP" GDK_BACKEND=x11 GSK_RENDERER=cairo NO_AT_BRIDGE=1

# 처음엔 다크(1), 1.5초 뒤 라이트(2)로 바뀐다.
"$PORTAL" 1 1500 2 >"$W/portal.out" &
for _ in $(seq 50); do grep -q ready "$W/portal.out" 2>/dev/null && break; sleep 0.1; done

printf 'x' >"$W/p.md"
LMP_LOG="$W/log" XDG_DATA_HOME="$W/data" "$BIN" "$W/p.md" >"$W/out" 2>"$W/err" &
P=$!
sleep 1.0
grep -q '테마 적용: Dark' "$W/log" && D=1 || D=0
sleep 1.5
grep -q 'changed 2' "$W/portal.out" && C=1 || C=0
tail -1 "$W/log" >/dev/null
L=$(grep '테마 적용' "$W/log" | tail -1)
kill -TERM $P; wait $P; RC=$?
echo "로그:"; grep -E '테마|첫 프레임' "$W/log" | sed 's/^/  /'
FAIL=0
[[ $D = 1 ]] && echo "ok   포털 다크 값을 읽어 다크 적용" || { echo "FAIL 다크 적용 안 됨"; FAIL=1; }
[[ $C = 1 && "$L" == *Light ]] && echo "ok   SettingChanged로 라이트로 바뀜" || { echo "FAIL 바뀜 신호 반영 안 됨"; FAIL=1; }
[[ $RC = 0 && ! -s "$W/out" && ! -s "$W/err" ]] && echo "ok   종료 코드 0, 터미널 출력 없음" || { echo "FAIL rc=$RC 또는 출력 있음"; FAIL=1; }
exit $FAIL
