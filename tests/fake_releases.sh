# shellcheck shell=bash
# lmp update 시험용 도우미 (tests/install.sh·tests/integration.sh가 source). 바깥 네트워크에 나가지 않는다:
# 가짜 서버(tests/fake_releases.py)를 127.0.0.1에 띄우고 LMP_UPDATE_URL로 그 주소를 준다.
#
#   fr_start <폴더>                 서버를 띄운다. FR_DIR·FR_URL·FR_PID
#   fr_asset <파일> <버전> [--version 종료 코드]   가짜 lmp 실행 파일 (셸 스크립트 + lmp 표식)
#   fr_release <버전> <자산 파일>   /latest(JSON)와 자산 두 개. 자산 주소는 진짜와 같은 모양(D42 ④):
#                                   $FR_URL/kost0806/let-me-prompt/releases/download/v<버전>/lmp-x86_64-linux(.sha256).
#                                   그 경로를 FR_ASSET·FR_SHA에 둔다 (fr_route·fr_requests에 씀)
#   fr_route <경로> <JSON>          경로 하나를 바꾼다 (예: 302 리다이렉트, 404)
#   fr_requests <경로>              그 경로로 온 요청 수
#   fr_stop_all                     띄운 서버를 모두 끝낸다 (테스트가 하위 셸에서 돌므로 pid는 $WORK/fake-servers.pid에)

fr_start() {
  FR_DIR="$1"
  mkdir -p "$FR_DIR"
  echo '{}' >"$FR_DIR/routes.json"
  : >"$FR_DIR/requests.log"
  rm -f "$FR_DIR/port"
  # 출력은 버린다: 테스트 결과를 받는 $(…)가 서버가 끝날 때까지 기다리지 않게.
  python3 -I "$ROOT/tests/fake_releases.py" "$FR_DIR" >/dev/null 2>&1 &
  FR_PID=$!
  echo "$FR_PID" >>"$WORK/fake-servers.pid"
  local _
  for _ in $(seq 100); do [[ -s "$FR_DIR/port" ]] && break; sleep 0.05; done
  [[ -s "$FR_DIR/port" ]] || { echo "  가짜 서버가 뜨지 않음"; return 1; }
  FR_URL="http://127.0.0.1:$(cat "$FR_DIR/port")"
}

fr_stop_all() {
  local p
  [[ -f "$WORK/fake-servers.pid" ]] || return 0
  while read -r p; do kill "$p" 2>/dev/null; done <"$WORK/fake-servers.pid"
  : >"$WORK/fake-servers.pid"
  return 0
}

# fr_asset <파일> <버전> [--version 종료 코드]: --version은 "lmp <버전>", --install --refresh는 $HOME/fake-lmp.log에 남김.
fr_asset() {
  cat >"$1" <<EOF
#!/bin/sh
# StartupWMClass=lmp (lmp 실행 파일 표식, 시험용 가짜)
echo "\$0 \$*" >>"\$HOME/fake-lmp.log"
case "\$1" in
  --version) echo "lmp $2"; exit ${3:-0} ;;
  --install) echo "Let Me Prompt $2 앱 목록 항목·아이콘 갱신"; echo "  앱 목록 항목: (가짜)"; exit 0 ;;
esac
exit 0
EOF
  chmod 755 "$1"
}

# fr_release <버전> <자산 파일> [JSON의 size] [실행 파일 주소] [sha256 주소]: 주소를 주면 JSON에만 그 값을 쓴다
# (경로 제공은 그대로). 크기·주소가 다른 릴리스 시험용.
fr_release() {
  local ver="$1" asset="$2" size
  FR_ASSET="/kost0806/let-me-prompt/releases/download/v$ver/lmp-x86_64-linux"
  FR_SHA="$FR_ASSET.sha256"
  cp "$asset" "$FR_DIR/asset"
  (cd "$FR_DIR" && sha256sum asset | sed 's/  asset$/  lmp-x86_64-linux/' >asset.sha256)
  size="${3:-$(stat -c %s "$FR_DIR/asset")}"
  cat >"$FR_DIR/latest.json" <<EOF
{"tag_name":"v$ver","name":"Let Me Prompt v$ver","draft":false,"prerelease":false,
 "assets":[{"name":"lmp-x86_64-linux","size":$size,"browser_download_url":"${4:-$FR_URL$FR_ASSET}"},
           {"name":"lmp-x86_64-linux.sha256","size":83,"browser_download_url":"${5:-$FR_URL$FR_SHA}"}]}
EOF
  cat >"$FR_DIR/routes.json" <<EOF
{"/latest": {"file": "latest.json"},
 "$FR_ASSET": {"file": "asset"},
 "$FR_SHA": {"file": "asset.sha256"}}
EOF
}

# fr_route <경로> <JSON 값>
fr_route() {
  python3 -I - "$FR_DIR/routes.json" "$1" "$2" <<'PY'
import json, sys
p, k, v = sys.argv[1], sys.argv[2], sys.argv[3]
r = json.load(open(p))
r[k] = json.loads(v)
json.dump(r, open(p, "w"))
PY
}

fr_requests() { grep -c "^GET $1 " "$FR_DIR/requests.log" 2>/dev/null || true; }
