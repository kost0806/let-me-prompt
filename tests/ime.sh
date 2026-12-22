#!/usr/bin/env bash
# 실제 입력기(ibus)로 치는 시험: 한국어(hangul)·일본어(kkc)·중국어(libpinyin)·베트남어(Unikey) (D68).
#
#   cargo build --release && tests/ime.sh              # 모두 (4개씩 동시에)
#   LMP_BIN=target/debug/lmp tests/ime.sh zh_close     # 다른 빌드, 일부만
#   IME_LOG=1 tests/ime.sh vi_table                    # 통과해도 lmp 로그를 보인다
#
# 필요한 것: Xvfb, xdotool, dbus-run-session, ibus, ibus-gtk4, 그리고 엔진 ibus-hangul·ibus-kkc·ibus-libpinyin·ibus-unikey.
# 시험마다 Xvfb·세션 버스·ibus-daemon을 따로 띄운다. 없는 엔진의 시험은 건너뛴다.
# tests/integration.sh는 GTK 기본 입력기(유니코드 입력·죽은 키)로 조합을 흉내 낸다. 입력기마다 확정·지우기 신호를 보내는
# 방식이 달라 그것만으로는 알 수 없는 것을 여기서 본다.
set -u
unset XDG_CONFIG_HOME XDG_CACHE_HOME XDG_STATE_HOME XDG_DATA_HOME XDG_CONFIG_DIRS 2>/dev/null || true
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${LMP_BIN:-$ROOT/target/release/lmp}"
[[ "$BIN" = /* ]] || BIN="$ROOT/$BIN"
[[ -x "$BIN" ]] || { echo "실행 파일이 없습니다: $BIN (cargo build --release 먼저)" >&2; exit 2; }
# shellcheck source=tests/xvfb.sh
. "$ROOT/tests/xvfb.sh"

TABLE=$'| a | b |\n|---|---|\n| x | |\n'
# 이름 | 엔진 | 처음 글 | 입력 (`t:글자`는 자판으로 치기, 그 밖은 xdotool 키) | 저장되어야 하는 글
CASES=() ENGINE=() DOC=() KEYS=() WANT=()
case_() { CASES+=("$1"); ENGINE+=("$2"); DOC+=("$3"); KEYS+=("$4"); WANT+=("$5"); }

# 같은 글자를 이어 쳐도 (확정한 글자 = 새 조합 글자) 하나도 빠지지 않는다.
case_ ko_repeat hangul '' 't:zzzzgksrmfzz' 'ㅋㅋㅋㅋ한글ㅋㅋ'
case_ ko_table hangul "$TABLE" 'Up t:zzgks Tab t:rk Return t:sk' $'| a | b |\n|---|---|\n| ㅋㅋ한x | 가|\n| 나 |  |\n'
# 찾아 바꾸기: 조합 중 Tab은 확정하고 바꿀 글 칸으로.
case_ ko_replace hangul $'한글 한글\n' 'ctrl+h t:gksrmf Tab t:rk Return Return' $'가 한글\n'
# 앞 음절을 확정하며 새 조합을 시작한 바로 뒤에도.
case_ ko_replace_split hangul $'한ㄱ 한ㄱ\n' 'ctrl+h t:gksr Tab t:rk Return Return' $'가 한ㄱ\n'
# 조합한 채로 저장하고 닫기.
case_ ja_close kkc '' 't:nihongo space' '日本語'
# 표 칸에서 변환을 확정하는 Enter는 새 행을 만들지 않고, 그다음 Enter가 만든다.
case_ ja_table kkc "$TABLE" 'Up t:nihongo space Return' $'| a | b |\n|---|---|\n| 日本語x | |\n'
case_ ja_table_row kkc "$TABLE" 'Up t:nihongo space Return Return' $'| a | b |\n|---|---|\n| 日本語x | |\n|  |  |\n'
# 확정한 뒤 조합 글자를 지우지 않는 입력기: 두 번 들어가지 않는다.
case_ zh_close libpinyin '' 't:nihao space' '你好'
case_ zh_twice libpinyin '' 't:nihao space t:nihao space' '你好你好'
case_ zh_table libpinyin "$TABLE" 'Up t:nihao Right space' $'| a | b |\n|---|---|\n| 你好x | |\n'
case_ vi_close Unikey '' 't:vieejt' 'việt'
case_ vi_space Unikey '' 't:vieejt space t:naam space' 'việt nâm '
# reset 때 같은 글자를 또 확정하는 입력기 (ibus GTK 모듈 + Unikey).
case_ vi_tab Unikey '' 't:vieejt Tab t:naam' $'việt\tnâm'
case_ vi_table Unikey "$TABLE" 'Up t:vieejt Tab t:naam' $'| a | b |\n|---|---|\n| việtx | nâm|\n'
# 한 줄 칸(찾기 상자)도 편집 영역과 같다: 확정한 뒤 남은 조합 글자가 다음 칸이나 검색어에 또 들어가지 않는다.
case_ zh_replace libpinyin $'你好 你好\n' 'ctrl+h t:nihao space Tab t:ni space Return' $'你 你好\n'
case_ vi_replace Unikey $'việt việt\n' 'ctrl+h t:vieejt Return Tab t:naam Return Return' $'nâm việt\n'

if [[ "${1:-}" = --one ]]; then   # 안에서 쓰는 모드: 세션 버스 안에서 시험 하나 (--one <폴더> <엔진> <입력>)
  T=$2 engine=$3 keys=$4
  ibus-daemon -x -r >"$T/ibus.log" 2>&1 &
  daemon=$!
  trap 'kill $daemon 2>/dev/null' EXIT
  gsettings set org.freedesktop.ibus.engine.hangul initial-input-mode hangul 2>/dev/null
  for _ in $(seq 100); do ibus engine >/dev/null 2>&1 && break; sleep 0.05; done
  for _ in $(seq 40); do
    ibus engine "$engine" 2>>"$T/ibus.log"
    [[ "$(ibus engine 2>/dev/null)" = "$engine" ]] && break
    sleep 0.1
  done
  [[ "$(ibus engine 2>/dev/null)" = "$engine" ]] || { echo "ibus 엔진 $engine이 켜지지 않음"; tail -3 "$T/ibus.log"; exit 1; }
  GTK_IM_MODULE=ibus GDK_BACKEND=x11 GSK_RENDERER=cairo LMP_LOG="$T/log" "$BIN" "$T/p.md" &
  pid=$!
  for _ in $(seq 200); do grep -q '첫 프레임' "$T/log" 2>/dev/null && break; sleep 0.05; done
  win=$(xdotool search --onlyvisible --pid $pid | head -1)
  [[ -n "$win" ]] || { echo "창이 뜨지 않음"; kill $pid; exit 1; }
  xdotool windowfocus --sync "$win"
  sleep 1   # 포커스를 받은 입력 칸이 엔진에 붙을 때까지
  read -ra words <<<"$keys"
  for k in "${words[@]}" ctrl+Return; do
    if [[ "$k" = t:* ]]; then xdotool type --delay 60 -- "${k#t:}"; else xdotool key --delay 60 "$k"; fi
    sleep 0.4
  done
  for _ in $(seq 60); do kill -0 $pid 2>/dev/null || exit 0; sleep 0.05; done
  echo "창이 닫히지 않음"; kill -9 $pid; exit 1
fi

run_case() {   # run_case <번호>: 결과를 $WORK/<이름>/result에
  local i=$1 T="$WORK/${CASES[$1]}" out
  mkdir -p "$T/home" "$T/data" "$T/run"; chmod 700 "$T/run"
  printf '%s' "${DOC[i]}" >"$T/p.md"
  xvfb_start "$T" 900x700x24 2>/dev/null
  out=$(HOME="$T/home" XDG_RUNTIME_DIR="$T/run" XDG_DATA_HOME="$T/data" LC_ALL=C.UTF-8 NO_AT_BRIDGE=1 LMP_UPDATE_CHECK=0 \
    DISPLAY="$DISP" dbus-run-session -- "$0" --one "$T" "${ENGINE[i]}" "${KEYS[i]}" 2>"$T/err") ||
    { printf 'FAIL\n  %s\n' "$out" >"$T/result"; kill "$XVFB_PID"; return; }
  kill "$XVFB_PID"
  if [[ "$(cat "$T/p.md"; echo .)" = "${WANT[i]}." ]]; then
    echo ok >"$T/result"
  else
    printf 'FAIL\n  저장된 글: %q\n  기대한 글: %q\n' "$(cat "$T/p.md"; echo .)" "${WANT[i]}." >"$T/result"
  fi
}

WORK="$(mktemp -d /tmp/lmp-ime.XXXXXX)"
trap 'rm -rf "$WORK"' EXIT
declare -A COMPONENT=([hangul]=hangul [kkc]=kkc [libpinyin]=libpinyin [Unikey]=unikey)
todo=() skip=()
for i in "${!CASES[@]}"; do
  [[ $# -eq 0 || " $* " = *" ${CASES[i]} "* ]] || continue
  if [[ -f "/usr/share/ibus/component/${COMPONENT[${ENGINE[i]}]}.xml" ]]; then todo+=("$i"); else skip+=("${CASES[i]}"); fi
done
for i in "${todo[@]}"; do
  while (( $(jobs -rp | wc -l) >= ${IME_JOBS:-4} )); do wait -n; done
  run_case "$i" &
done
wait
fail=0
for i in "${todo[@]}"; do
  T="$WORK/${CASES[i]}"
  r=$(cat "$T/result" 2>/dev/null || echo "FAIL (결과 없음)")
  echo "${r%%$'\n'*} ${CASES[i]}"
  [[ "$r" = ok ]] || { fail=$((fail + 1)); echo "$r" | tail -n +2; }
  [[ "$r" = ok && -z "${IME_LOG:-}" ]] || grep -aE '조합|격자 편집|표:|찾기' "$T/log" | tail -15 | sed 's/^/    log: /'
done
echo
echo "통과 $((${#todo[@]} - fail)), 실패 $fail, 건너뜀 ${#skip[@]}${skip[*]:+ (${skip[*]})}"
[[ $fail -eq 0 ]]
