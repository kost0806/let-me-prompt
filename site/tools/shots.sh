#!/usr/bin/env bash
# 홍보 페이지(site/)에 쓰는 스크린샷과 데모 영상을 실제 lmp 창으로 다시 찍는다.
#
#   cargo build --release && site/tools/shots.sh            # site/img/ 에 저장
#   site/tools/shots.sh main history                        # 일부만 (main, history, image, syntax, file, find, mention, demo, og)
#   LMP_BIN=target/debug/lmp OUT=/tmp/shots site/tools/shots.sh
#   KEEP=1 site/tools/shots.sh                               # 임시 폴더(원본 캡처 포함)를 지우지 않음
#
# 필요한 것: Xvfb, xdotool, xclip(file 장면), git(mention 장면), ImageMagick(import·convert), ffmpeg(libx264·libvpx-vp9·libwebp), 한글 글꼴(Noto Sans CJK).
# tests/integration.sh와 같이 GDK_BACKEND=x11로 Xvfb에 띄우고, GDK_SCALE=2로 찍어 HiDPI용 2배 이미지를 만든 뒤
# 절반으로 줄인 1배 이미지도 만든다. 창 관리자가 없어서 GTK가 창 둘레에 그리는 4px 틀은 잘라 낸다.
set -euo pipefail
unset XDG_CONFIG_HOME XDG_CACHE_HOME XDG_STATE_HOME XDG_DATA_HOME XDG_CONFIG_DIRS 2>/dev/null || true

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BIN="${LMP_BIN:-$ROOT/target/release/lmp}"
[[ "$BIN" = /* ]] || BIN="$ROOT/$BIN"
OUT="${OUT:-$ROOT/site/img}"
[[ -x "$BIN" ]] || { echo "실행 파일이 없습니다: $BIN (cargo build --release 먼저)" >&2; exit 2; }
for t in Xvfb xdotool import convert ffmpeg; do
  command -v "$t" >/dev/null || { echo "필요한 프로그램이 없습니다: $t" >&2; exit 2; }
done
mkdir -p "$OUT"

# 창 크기(논리 px). 상단 바 높이 등 화면이 바뀌면 여기와 아래 문서만 고치고 다시 찍는다.
WIN_W="${WIN_W:-640}"
WIN_H="${WIN_H:-520}"
SCALE=2
FRAME=$(( 4 * SCALE ))   # 창 관리자 없는 X11에서 GTK가 그리는 바깥 틀 (잘라 냄)
BORDER=$(( 1 * SCALE ))  # 그 안쪽 1px 창 테두리 (잘라 냄). 화면이 바뀌면 KEEP=1로 원본(*.raw.png)을 보고 고친다.

# shellcheck source=tests/xvfb.sh
. "$ROOT/tests/xvfb.sh"

WORK="$(mktemp -d /tmp/lmp-shots.XXXXXX)"
XVFB_PID=""
PID=""
FAKE_HOME=""   # image·file·mention 장면이 만든 /home/you* (끝나면 지움)
CLIP_PID=""    # file 장면의 xclip (클립보드 주인)
cleanup() {
  [[ -n "$PID" ]] && kill "$PID" 2>/dev/null || true
  [[ -n "$CLIP_PID" ]] && kill "$CLIP_PID" 2>/dev/null || true
  [[ -n "$FAKE_HOME" && -d "$FAKE_HOME" ]] && rm -rf "$FAKE_HOME"
  [[ -n "$XVFB_PID" ]] && kill "$XVFB_PID" 2>/dev/null || true
  [[ -n "${KEEP:-}" ]] && echo "임시 폴더: $WORK" || rm -rf "$WORK"
}
trap cleanup EXIT
# 빈 디스플레이 번호는 Xvfb가 고른다 (-displayfd, tests/xvfb.sh). DISP와 XVFB_PID를 정한다.
xvfb_start "$WORK" 1600x1200x24

export LC_ALL=C.UTF-8
export DISPLAY="$DISP" GDK_BACKEND=x11 GSK_RENDERER=cairo NO_AT_BRIDGE=1 GDK_SCALE=$SCALE
export LMP_UPDATE_CHECK=0   # 찍는 동안 새 버전 알림이 뜨지 않게 (UPD-5)
unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY GTK_THEME

T=""
WID=""

# new_case <이름>: 빈 HOME·기록 폴더와 창 크기 설정.
new_case() {
  T="$WORK/$1"
  mkdir -p "$T/home/.config/lmp" "$T/data"
  printf '[window]\nwidth = %s\nheight = %s\n' "$WIN_W" "$WIN_H" >"$T/home/.config/lmp/config.toml"
}

# start <인자...>: lmp를 띄우고 첫 프레임까지 기다린 뒤 포커스를 준다.
start() {
  LMP_LOG="$T/log" HOME="${CASE_HOME:-$T/home}" XDG_DATA_HOME="$T/data" XDG_RUNTIME_DIR="$T" \
    "$BIN" "$@" >"$T/stdout" 2>"$T/stderr" &
  PID=$!
  WID=""
  for _ in $(seq 100); do
    WID="$(xdotool search --onlyvisible --pid "$PID" 2>/dev/null | head -1)" || true
    [[ -n "$WID" ]] && break
    sleep 0.05
  done
  [[ -n "$WID" ]] || { echo "창이 뜨지 않음" >&2; exit 1; }
  for _ in $(seq 100); do
    grep -q '첫 프레임' "$T/log" 2>/dev/null && break
    sleep 0.05
  done
  xdotool windowmove "$WID" 40 40
  xdotool windowfocus --sync "$WID" 2>/dev/null || true
  sleep 0.4
}

stop() { kill -9 "$PID" 2>/dev/null || true; wait "$PID" 2>/dev/null || true; PID=""; }

key() { xdotool key --delay 40 "$@"; sleep 0.2; }

# shot <이름>: 창을 찍어 <이름>@2x.webp(2배)와 <이름>.webp(1배)로 저장.
shot() {
  sleep 0.5
  local raw="$T/$1.raw.png"
  import -window "$WID" "$raw"
  # 바깥 틀(FRAME)과, 창 관리자가 없을 때 보이는 네 변의 테두리(BORDER)를 잘라 낸다. 둥근 모서리·테두리는 페이지 CSS가 그린다.
  convert "$raw" -shave "$(( FRAME + BORDER ))x$(( FRAME + BORDER ))" +repage "$T/$1.png"
  convert "$T/$1.png" -quality 90 -define webp:method=6 "$OUT/$1@2x.webp"
  convert "$T/$1.png" -filter Lanczos -resize 50% -quality 92 -define webp:method=6 "$OUT/$1.webp"
  echo "  $1: $(identify -format '%wx%h' "$OUT/$1@2x.webp") $(du -h "$OUT/$1@2x.webp" | cut -f1) / $(du -h "$OUT/$1.webp" | cut -f1)"
}

# 라이브 프리뷰용 문서: 제목, 굵게, 체크박스, 인라인 코드, 코드 블록, 표.
write_doc() {
  cat >"$1" <<'EOF'
# 로그인 버그 수정

**세션 만료** 후 새로고침하면 무한 리다이렉트가 생겨. 원인을 찾아 고쳐 줘.

## 확인할 것

- [x] 재현 절차 정리
- [ ] `auth/middleware.ts`의 토큰 만료 검사
- [ ] 새로고침 때 *쿠키* 갱신 순서

```ts
if (isExpired(token)) return redirect("/login");
```

| 환경 | 결과 |
|---|---|
| Chrome 131 | 재현됨 |
| Firefox 133 | 정상 |
EOF
}

# --- 장면 ----------------------------------------------------------------------

# 라이브 프리뷰 (밝은·어두운). 커서는 셋째 줄(굵게)에 두어 원문 기호가 보이게 한다.
s_main() {
  local theme
  for theme in light dark; do
    new_case "main_$theme"
    write_doc "$T/claude-prompt-8f3a.md"
    start --theme "$theme" "$T/claude-prompt-8f3a.md"
    key ctrl+Home Down Down End
    shot "preview-$theme"
    stop
  done
}

# seed_entry <id 꼬리 2자리> <몇 분 전> <closed_by> <pinned> <본문>: 기록 항목을 직접 만든다 (형식: src/history.rs).
seed_entry() {
  local d="$T/data/lmp/history"; mkdir -p "$d"; chmod 700 "$T/data/lmp" "$d"
  local ms=$(( $(date +%s) * 1000 - $2 * 60000 ))
  local iso; iso="$(date -u -d "@$(( ms / 1000 ))" +%Y-%m-%dT%H:%M:%S.000Z)"
  local id; id="$(date -u -d "@$(( ms / 1000 ))" +%Y%m%dT%H%M%S000Z)-00$1"
  printf '{"format":1,"id":"%s","closed_at":"%s","closed_at_ms":%s,"file_name":"claude-prompt-%s.md","file_path":"/tmp/claude-prompt-%s.md","closed_by":"%s","trigger":"user","pinned":%s,"images":[],"bytes":%s}\n' \
    "$id" "$iso" "$ms" "$1" "$1" "$3" "$4" "$(printf '%s' "$5" | wc -c)" >"$d/$id.entry"
  printf '%s' "$5" >>"$d/$id.entry"
  chmod 600 "$d/$id.entry"
}

# 기록 패널 (Ctrl+R).
s_history() {
  local theme
  for theme in light dark; do
    new_case "history_$theme"
    seed_entry 11 4000 saved true $'# 커밋 메시지 규칙\n\n- 제목은 한 줄, 50자 이내\n- 본문에는 **왜** 바꿨는지\n'
    seed_entry 12 1500 saved false $'## 리뷰 부탁\n\n`src/parser.rs`의 표 인식 부분만 봐 줘. 성능보다 정확성이 먼저야.\n'
    seed_entry 13 190 discarded false $'테스트가 왜 실패하는지 로그부터 같이 보자.\n'
    seed_entry 14 25 saved false $'# 로그인 버그 수정\n\n**세션 만료** 후 새로고침하면 무한 리다이렉트가 생겨. 원인을 찾아 고쳐 줘.\n\n## 확인할 것\n\n- [x] 재현 절차 정리\n- [ ] `auth/middleware.ts`의 토큰 만료 검사\n'
    printf '' >"$T/claude-prompt-c41d.md"
    start --theme "$theme" "$T/claude-prompt-c41d.md"
    key ctrl+r
    sleep 0.4
    shot "history-$theme"
    stop
  done
}

# 이미지 썸네일 (IMG-5): 붙여넣은 이미지 줄은 썸네일로, 커서가 있는 줄은 원문 링크로 보인다.
make_sample_images() {
  local d="$1"; mkdir -p "$d"; chmod 700 "$d"
  # 1: 브라우저 오류 화면 비슷한 그림
  convert -size 960x540 xc:'#ffffff' \
    -fill '#f1f3f4' -draw 'rectangle 0,0 960,56' -fill '#ffffff' -draw 'roundrectangle 120,12 840,44 16,16' \
    -fill '#5f6368' -font Noto-Sans-CJK-KR -pointsize 18 -annotate +140+35 'localhost:3000/dashboard' \
    -fill '#dadce0' -draw 'circle 30,28 38,28' -draw 'circle 58,28 66,28' -draw 'circle 86,28 94,28' \
    -fill '#5f6368' -draw 'roundrectangle 120,140 184,204 10,10' -fill '#ffffff' -draw 'rectangle 148,152 156,180' -draw 'rectangle 148,188 156,196' \
    -fill '#202124' -font Noto-Sans-CJK-KR-Bold -pointsize 34 -annotate +120+270 '이 페이지가 작동하지 않습니다' \
    -fill '#5f6368' -font Noto-Sans-CJK-KR -pointsize 22 -annotate +120+320 'localhost에서 리디렉션한 횟수가 너무 많습니다.' \
    -fill '#5f6368' -font JetBrains-Mono-Regular -pointsize 18 -annotate +120+370 'ERR_TOO_MANY_REDIRECTS' \
    -fill '#1a73e8' -draw 'roundrectangle 120,420 280,468 8,8' -fill '#ffffff' -font Noto-Sans-CJK-KR-Bold -pointsize 20 -annotate +158+452 '새로고침' \
    "$d/20261216-101010-ab12.png"
  # 2: 개발자 도구 콘솔 비슷한 그림
  convert -size 960x360 xc:'#202124' \
    -fill '#292a2d' -draw 'rectangle 0,0 960,44' -fill '#9aa0a6' -font JetBrains-Mono-Regular -pointsize 17 -annotate +20+29 'Console   Network   Application' \
    -fill '#f28b82' -annotate +20+90 'GET /dashboard 302 -> /login' \
    -fill '#f28b82' -annotate +20+130 'GET /login 302 -> /dashboard' \
    -fill '#fdd663' -annotate +20+170 '[auth] token expired at 10:09:58, refresh skipped' \
    -fill '#f28b82' -annotate +20+210 'GET /dashboard 302 -> /login   (x20)' \
    -fill '#9aa0a6' -annotate +20+260 '> document.cookie' \
    -fill '#8ab4f8' -annotate +20+300 '"session=; refresh=eyJhbGciOi..."' \
    "$d/20261216-101205-c3d4.png"
  chmod 600 "$d"/*.png
}

# pick_fake_home: 원문 링크·경로 줄에 찍기용 임시 경로가 보이지 않게, 사용자 폴더처럼 보이는 짧은 HOME(/home/you)을 고른다.
# 이미 있는 폴더는 건드리지 않고 다른 이름을 고른다. 끝나면(cleanup) 지운다.
pick_fake_home() {
  local n=""
  while [[ -e "/home/you$n" ]]; do n=$(( ${n:-1} + 1 )); done
  FAKE_HOME="/home/you$n"
  mkdir -p "$FAKE_HOME"
}

s_image() {
  local theme dir
  pick_fake_home
  for theme in light dark; do
    new_case "image_$theme"
    rm -rf "$FAKE_HOME"; mkdir -p "$FAKE_HOME/.config"
    cp -r "$T/home/.config/lmp" "$FAKE_HOME/.config/"
    CASE_HOME="$FAKE_HOME"
    dir="$FAKE_HOME/.cache/lmp/images"
    make_sample_images "$dir"
    printf '%s\n' '# 새로고침 무한 리다이렉트' '' '새로고침하면 이 화면이 나와.' '' \
      "![이미지 1]($dir/20261216-101010-ab12.png)" '' '콘솔에는 이렇게 찍혀. 원인을 찾아 고쳐 줘.' '' \
      "![이미지 2]($dir/20261216-101205-c3d4.png)" >"$T/claude-prompt-2b9e.md"
    start --theme "$theme" "$T/claude-prompt-2b9e.md"
    key ctrl+End Up End   # 마지막 이미지 줄에 커서 → 그 줄만 원문 링크
    sleep 0.8   # 썸네일은 따로 디코딩한다 (IMG-5)
    shot "image-$theme"
    stop
    CASE_HOME=""
  done
  rm -rf "$FAKE_HOME"; FAKE_HOME=""
}

# 코드 블록 문법 강조 (SYN-1~3): 언어가 다른 블록 셋. 커서는 셋째 줄(인라인 코드)에 두어 블록이 모두 렌더링된 모양으로 보이게 한다.
s_syntax() {
  local theme
  for theme in light dark; do
    new_case "syntax_$theme"
    cat >"$T/claude-prompt-7d1c.md" <<'EOF'
## 재시도 간격 바꾸기

`backoff`가 시도할 때마다 두 배가 되게 고쳐 줘.

```rust
/// 다음 재시도까지 기다릴 시간 (밀리초)
fn backoff(attempt: u32, base: u64) -> Duration {
    let ms = base.saturating_mul(2_u64.pow(attempt));
    Duration::from_millis(ms.min(30_000))
}
```

```toml
[retry]
max_attempts = 5   # 0이면 끔
base_ms = 200
```

```sh
cargo test retry || echo "실패: $?"   # 고친 뒤 확인
```
EOF
    start --theme "$theme" "$T/claude-prompt-7d1c.md"
    key ctrl+Home Down Down End
    shot "syntax-$theme"
    stop
  done
}

# clip_files <파일...>: 파일 관리자에서 복사한 것처럼 클립보드에 파일 목록(text/uri-list)을 올린다.
# xclip은 앞에서 돌려(-quiet) PID를 잡아 두고, 다음 복사·끝날 때 끈다.
clip_files() {
  if [[ -n "$CLIP_PID" ]]; then kill "$CLIP_PID" 2>/dev/null || true; wait "$CLIP_PID" 2>/dev/null || true; fi
  local f list=""
  for f in "$@"; do list+="file://$f"$'\r\n'; done
  printf '%s' "$list" | xclip -quiet -selection clipboard -t text/uri-list >/dev/null 2>&1 &
  CLIP_PID=$!
  sleep 0.3
}

# 파일 넣기 (FILE-1~5): 복사한 파일을 붙여 넣는다. Ctrl+Shift+V는 경로만(@/경로), Ctrl+V는 경로 줄 + 내용 코드 블록.
# 넣은 직후(안내 줄에 파일 이름·줄 수·크기가 보이는 4초 안에) 찍는다.
s_file() {
  command -v xclip >/dev/null || { echo "  file: xclip이 없어 건너뜀"; return 0; }
  local theme proj
  pick_fake_home
  for theme in light dark; do
    new_case "file_$theme"
    rm -rf "$FAKE_HOME"; mkdir -p "$FAKE_HOME/.config"
    cp -r "$T/home/.config/lmp" "$FAKE_HOME/.config/"
    CASE_HOME="$FAKE_HOME"
    proj="$FAKE_HOME/project"
    mkdir -p "$proj/src"
    printf '%s\n' '[retry]' 'max_attempts = 5' 'base_ms = 200' >"$proj/retry.toml"
    cat >"$proj/src/retry.py" <<'EOF'
import time

def call_with_retry(fn, max_attempts=5, base_ms=200):
    attempt = 0
    while True:
        try:
            return fn()
        except TimeoutError:
            if attempt >= max_attempts:
                raise
            time.sleep(base_ms * 2 ** attempt / 1000)
EOF
    printf '' >"$T/claude-prompt-e05a.md"
    start --theme "$theme" "$T/claude-prompt-e05a.md"
    xdotool type --delay 30 -- '## 재시도가 끝나지 않아'; key Return Return
    xdotool type --delay 30 -- '설정은 '
    clip_files "$proj/retry.toml"; key ctrl+shift+v
    sleep 0.4
    xdotool type --delay 30 -- '그대로야. 아래 함수가 왜 멈추지 않는지 봐 줘.'; key Return Return
    clip_files "$proj/src/retry.py"; key ctrl+v
    shot "file-$theme"
    stop
    CASE_HOME=""
  done
  kill "$CLIP_PID" 2>/dev/null || true; wait "$CLIP_PID" 2>/dev/null || true; CLIP_PID=""
  rm -rf "$FAKE_HOME"; FAKE_HOME=""
}

# 찾기·바꾸기 (EDIT-9): 오른쪽 위 상자, 원문에서 찾은 결과(굵게·목록·표 칸 안)는 노란 배경, 지금 결과는 선택 색.
# 찾을 글 "만료"를 치고 Tab으로 바꿀 글 칸에 "기한"을 친 바꾸기 모드에서 찍는다 (아직 바꾸지 않음).
s_find() {
  local theme
  for theme in light dark; do
    new_case "find_$theme"
    cat >"$T/claude-prompt-3c8e.md" <<'EOF'
# 로그인 버그 수정

**세션 만료** 후 새로고침하면 무한 리다이렉트가 생겨. 만료된 토큰을 지우지 않는 것 같아.

## 확인할 것

- [x] 재현 절차 정리
- [ ] `auth/middleware.ts`의 토큰 만료 검사
- [ ] 새로고침 때 *쿠키* 갱신 순서

| 환경 | 결과 |
|---|---|
| Chrome 131 | 만료 뒤 재현됨 |
| Firefox 133 | 정상 |
EOF
    start --theme "$theme" "$T/claude-prompt-3c8e.md"
    key ctrl+Home ctrl+h
    xdotool type --delay 80 -- '만료'; sleep 0.3
    key Tab
    xdotool type --delay 80 -- '기한'; sleep 0.3
    shot "find-$theme"
    stop
  done
}

# `@` 경로 자동 완성 (EDIT-10): git 저장소인 프로젝트 폴더를 작업 폴더로 띄우고, 프롬프트를 쓰다 `@src/ma`까지 친 상태.
# 목록은 `git ls-files` 목록에서 경로가 src/ma로 시작하는 파일·폴더 (폴더 부분은 흐린 색, 첫 줄이 골라져 있음).
s_mention() {
  command -v git >/dev/null || { echo "  mention: git이 없어 건너뜀"; return 0; }
  local theme proj f
  pick_fake_home
  for theme in light dark; do
    new_case "mention_$theme"
    rm -rf "$FAKE_HOME"; mkdir -p "$FAKE_HOME/.config"
    cp -r "$T/home/.config/lmp" "$FAKE_HOME/.config/"
    CASE_HOME="$FAKE_HOME"
    proj="$FAKE_HOME/mailer"
    for f in Cargo.toml README.md .gitignore src/main.rs src/macros.rs src/manifest.rs src/map.rs \
      src/mail/mod.rs src/mail/retry.rs src/mail/smtp.rs src/config.rs src/queue.rs tests/retry.rs; do
      mkdir -p "$(dirname "$proj/$f")"; printf '// %s\n' "$f" >"$proj/$f"
    done
    printf 'target/\n' >"$proj/.gitignore"
    git -C "$proj" init -q
    printf '' >"$T/claude-prompt-9a4f.md"
    pushd "$proj" >/dev/null   # lmp의 작업 폴더 = 프로젝트 폴더 (CLI가 물려주는 것과 같게)
    start --theme "$theme" "$T/claude-prompt-9a4f.md"
    popd >/dev/null
    xdotool type --delay 30 -- '## 메일 발송 재시도'; key Return Return
    xdotool type --delay 30 -- '시간 초과로 실패하면 재시도하게 고쳐 줘. 진입점은 '
    xdotool type --delay 80 -- '@src/ma'
    sleep 0.6   # 처음 `@`에서 목록을 모은다 (git ls-files)
    shot "mention-$theme"
    stop
    CASE_HOME=""
  done
  rm -rf "$FAKE_HOME"; FAKE_HOME=""
}

# 데모 영상: 빈 문서에 한글 마크다운을 치면 줄을 떠날 때마다 렌더링된 모양으로 바뀐다.
s_demo() {
  local theme
  for theme in light dark; do demo_one "$theme"; done
}

demo_one() {
  local theme="$1"
  new_case "demo_$theme"
  printf '' >"$T/claude-prompt-5e27.md"
  start --theme "$theme" "$T/claude-prompt-5e27.md"
  local geo x y w h
  geo="$(xdotool getwindowgeometry "$WID")"
  x=$(awk '/Position/ {split($2,p,","); print p[1]}' <<<"$geo"); y=$(awk '/Position/ {split($2,p,","); print p[2]}' <<<"$geo")
  w=$(awk '/Geometry/ {split($2,g,"x"); print g[1]}' <<<"$geo"); h=$(awk '/Geometry/ {split($2,g,"x"); print g[2]}' <<<"$geo")
  x=$(( x + FRAME )); y=$(( y + FRAME )); w=$(( w - 2 * FRAME )); h=$(( h - 2 * FRAME ))
  ffmpeg -loglevel error -y -f x11grab -draw_mouse 0 -framerate 30 -video_size "${w}x${h}" -i "${DISP}+${x},${y}" \
    -c:v libx264rgb -crf 0 -preset ultrafast "$T/demo.mkv" &
  local ff=$!
  sleep 0.8
  typ() { xdotool type --delay 55 -- "$1"; sleep 0.1; }
  typ '# 검색 기능 추가'; key Return Return
  typ '**자동 완성**은 입력이 멈추고 0.3초 뒤에 보여 줘.'; key Return Return
  # 목록 안에서 Enter를 누르면 lmp가 다음 항목 표시("- [ ] ")를 이어 준다. 빈 항목에서 한 번 더 누르면 목록이 끝난다.
  typ '- [ ] 한글 초성 검색'; key Return
  typ '결과는 최대 `10`개'; key Return Return Return
  typ '| 키 | 동작 |'; key Return
  typ '|---|---|'; key Return
  typ '| Enter | 고르기 |'; key Return Return
  sleep 1.6
  kill -INT "$ff"; wait "$ff" 2>/dev/null || true
  stop
  # 네 변의 테두리(BORDER)를 잘라 내고 짝수 크기로 맞춘다.
  local vf="crop=trunc((iw-2*$BORDER)/2)*2:trunc((ih-2*$BORDER)/2)*2:$BORDER:$BORDER,format=yuv420p"
  ffmpeg -loglevel error -y -i "$T/demo.mkv" -vf "$vf" -an -c:v libx264 -preset veryslow -crf 26 -tune stillimage \
    -movflags +faststart "$OUT/demo-$theme.mp4"
  ffmpeg -loglevel error -y -i "$T/demo.mkv" -vf "$vf" -an -c:v libvpx-vp9 -b:v 0 -crf 36 -row-mt 1 -deadline good \
    "$OUT/demo-$theme.webm"
  # 포스터: 마지막 프레임 (2배 해상도 원본에서).
  ffmpeg -loglevel error -y -sseof -0.3 -i "$T/demo.mkv" -vf "${vf%,format=*}" -frames:v 1 -update 1 "$T/demo-last.png"
  convert "$T/demo-last.png" -quality 90 -define webp:method=6 "$OUT/demo-$theme-poster.webp"
  echo "  demo-$theme: $(du -h "$OUT/demo-$theme.mp4" | cut -f1) mp4, $(du -h "$OUT/demo-$theme.webm" | cut -f1) webm, 길이 $(ffprobe -v error -show_entries format=duration -of csv=p=0 "$OUT/demo-$theme.mp4")초"
}

# Open Graph 카드 (1200x630): 왼쪽에 이름·한 줄 소개, 오른쪽에 라이브 프리뷰 창.
s_og() {
  [[ -f "$WORK/main_light/preview-light.png" ]] || { echo "  og: main을 먼저 찍어야 함 (건너뜀)"; return 0; }
  # 앱 아이콘(data/lmp.svg)과 같은 모양을 직접 그린다 (ImageMagick에 SVG 변환기가 없을 수 있어서).
  local ICON_PATH='M3 2.5h10a1.5 1.5 0 0 1 1.5 1.5v6A1.5 1.5 0 0 1 13 11.5H7l-3 2.5v-2.5H3A1.5 1.5 0 0 1 1.5 10V4A1.5 1.5 0 0 1 3 2.5z'
  local w h
  convert "$WORK/main_light/preview-light.png" -filter Lanczos -resize x500 "$WORK/og-src.png"
  w=$(identify -format '%w' "$WORK/og-src.png"); h=$(identify -format '%h' "$WORK/og-src.png")
  convert -size "${w}x${h}" xc:black -fill white -draw "roundrectangle 0,0,$(( w - 1 )),$(( h - 1 )),10,10" "$WORK/og-mask.png"
  convert "$WORK/og-src.png" "$WORK/og-mask.png" -alpha off -compose CopyOpacity -composite \
    \( +clone -background '#000000' -shadow 28x14+0+8 \) +swap -background none -compose over -layers merge +repage "$WORK/og-win.png"
  convert -size 1200x630 xc:'#dedee4' \
    "$WORK/og-win.png" -gravity east -geometry +24+0 -composite \
    \( -size 96x96 xc:none -draw "scale 6,6 fill '#f6f6f8' roundrectangle 0,0,15.9,15.9,3.5,3.5" \
       -draw "scale 6,6 fill '#ffffff' stroke '#2b2b31' stroke-width 1.1 stroke-linejoin round path '$ICON_PATH'" \
       -draw "scale 6,6 fill none stroke '#1c71d8' stroke-width 1.6 stroke-linecap round line 8,5 8,9" \) \
    -gravity northwest -geometry +64+130 -composite \
    -fill '#24242a' -font Noto-Sans-CJK-KR-Bold -pointsize 46 -annotate +64+270 'Let Me Prompt' \
    -fill '#1c71d8' -font Noto-Sans-CJK-KR-Bold -pointsize 28 -annotate +66+362 'lmp' \
    -fill '#45454d' -font Noto-Sans-CJK-KR -pointsize 26 -annotate +64+418 '터미널 에이전트를 위한' \
    -annotate +64+458 '팝업 마크다운 에디터' \
    -strip -define png:compression-level=9 PNG24:"$OUT/og.png"
  echo "  og: $(identify -format '%wx%h' "$OUT/og.png") $(du -h "$OUT/og.png" | cut -f1)"
}

SCENES=("$@")
[[ ${#SCENES[@]} -gt 0 ]] || SCENES=(main history image syntax file find mention demo og)
for s in "${SCENES[@]}"; do
  echo "$s"
  "s_$s"
done
