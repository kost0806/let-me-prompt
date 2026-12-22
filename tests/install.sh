#!/usr/bin/env bash
# 설치·삭제(INS-1~5)와 화면 없을 때 대체 에디터(INS-6) 통합 테스트.
#
#   cargo build --release && tests/install.sh        # target/release/lmp
#   LMP_BIN=target/debug/lmp tests/install.sh
#   tests/install.sh install_yes purge               # 일부만
#
# 화면이 필요 없다 (설치 모드는 DISPLAY 값만 보고 연결하지 않는다). 모든 테스트는 임시 HOME·XDG_* 폴더에서
# 돌고, 진짜 홈 폴더와 셸 설정은 건드리지 않는다. 가짜 gsettings·vi·대체 에디터를 PATH 앞에 둔다.
# 대화형 질문 테스트는 util-linux `script`로 의사 터미널을 만든다 (없으면 그 테스트만 건너뜀).
# 테스트 함수가 77을 돌려주면 "건너뜀"으로 따로 센다 (통과로 세지 않는다).
set -u
# 바깥 XDG 설정(GitHub 러너는 XDG_CONFIG_HOME 등을 미리 정해 둠)이 테스트의 HOME 대신 쓰이지 않게 비운다.
unset XDG_CONFIG_HOME XDG_CACHE_HOME XDG_STATE_HOME XDG_DATA_HOME XDG_CONFIG_DIRS 2>/dev/null || true
# 시험은 GitHub에 접속하지 않는다: 편집 창 자동 확인(UPD-5)을 끄고, 업데이트 시험은 가짜 서버(LMP_UPDATE_URL)만 쓴다.
export LMP_UPDATE_CHECK=0
unset LMP_UPDATE_URL 2>/dev/null || true

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${LMP_BIN:-$ROOT/target/release/lmp}"
[[ "$BIN" = /* ]] || BIN="$ROOT/$BIN"
if [[ ! -x "$BIN" ]]; then
  echo "실행 파일이 없습니다: $BIN (cargo build --release 먼저)" >&2
  exit 2
fi

WORK="$(mktemp -d /tmp/lmp-ins.XXXXXX)"
# shellcheck source=tests/fake_releases.sh
. "$ROOT/tests/fake_releases.sh"
trap 'fr_stop_all; [[ -n "${KEEP:-}" ]] || rm -rf "$WORK"' EXIT
export LC_ALL=C.UTF-8

PASS=0
FAIL=0
FAILED=()
T=""
RC=""

# new_case <이름>: 빈 홈과 가짜 명령 폴더를 만든다.
new_case() {
  T="$WORK/$1"
  mkdir -p "$T/home" "$T/fake"
  : >"$T/gsettings.log"
  # 가짜 gsettings: get은 $T/center 값(기본 false), set은 기록만.
  cat >"$T/fake/gsettings" <<EOF
#!/bin/sh
echo "\$*" >>"$T/gsettings.log"
case "\$1" in
  get) cat "$T/center" 2>/dev/null || echo false ;;
  set) echo "\$4" >"$T/center" ;;
esac
EOF
  chmod +x "$T/fake/gsettings"
}

# lmp_env <명령...>: 임시 환경에서 실행. HOME, SHELL(TSHELL, 기본 bash), DISPLAY(TDISPLAY, 기본 :99 — 연결하지 않음),
# XDG_CURRENT_DESKTOP(TDESKTOP, 기본 GNOME), PATH(TPATH, 기본 가짜 명령 + /usr/bin:/bin), 그 밖은 EXTRA 배열 ("K=V").
# run_lmp <인자...>: lmp를 실행 (표준 입력은 호출한 쪽 것). RC에 종료 코드, 출력은 $T/out·$T/err.
lmp_env() {
  ${TEXEC:-} env -i PATH="${TPATH:-$T/fake:/usr/bin:/bin}" HOME="$T/home" SHELL="${TSHELL:-/bin/bash}" \
    LC_ALL=C.UTF-8 ${TDISPLAY-DISPLAY=:99} XDG_CURRENT_DESKTOP="${TDESKTOP:-ubuntu:GNOME}" \
    LMP_UPDATE_CHECK="$LMP_UPDATE_CHECK" "${EXTRA[@]}" "$@"
}
EXTRA=()
run_lmp() {
  lmp_env "$BIN" "$@" >"$T/out" 2>"$T/err"
  RC=$?
}

fail() { echo "  $*"; return 1; }
expect_rc() { [[ "$RC" == "$1" ]] || { fail "종료 코드 기대 $1, 실제 $RC"; sed 's/^/    | /' "$T/out" "$T/err" | head -30; return 1; }; }
expect_out() { grep -qF -- "$1" "$T/out" || { fail "출력에 없음: $1"; sed 's/^/    | /' "$T/out" | head -40; return 1; }; }
count_in() { grep -cF -- "$2" "$1" 2>/dev/null || true; }
# expect_lines <줄...>: 출력에 그 줄들이 그 순서로 이어서 있다.
expect_lines() {
  local want out; want=$(printf '%s\n' "$@"); out=$(cat "$T/out")
  [[ "$out" == *"$want"* ]] || { fail "출력에 이어진 줄이 없음:"; printf '%s\n' "$@" | sed 's/^/    + /'; sed 's/^/    | /' "$T/out" | head -40; return 1; }
}
mode_of() { stat -c %a "$1"; }

DESK="home/.local/share/applications/lmp.desktop"
ICON="home/.local/share/icons/hicolor/scalable/apps/lmp.svg"
LBIN="home/.local/bin/lmp"
GLINK="home/.local/bin/lmp-notepad"
# D50: 화면이 있을 때만 VISUAL을 Claude Code가 GUI 에디터로 알아보는 이름의 링크로 바꾸는 줄.
GUI_BASH='if [ -n "$WAYLAND_DISPLAY$DISPLAY" ]; then VISUAL="$HOME/.local/bin/lmp-notepad"; fi'
GUI_FISH='if test -n "$WAYLAND_DISPLAY$DISPLAY"; set -gx VISUAL "$HOME/.local/bin/lmp-notepad"; end'
OLD_BASH='export VISUAL="$HOME/.local/bin/lmp"'

# bash_visual <rc 파일> [환경 K=V...]: 그 rc를 읽은 bash의 VISUAL 값.
bash_visual() {
  local rc="$1"; shift
  env -i HOME="$T/home" "$@" bash -c '. "$0"; echo "$VISUAL"' "$rc"
}

# --- 설치 -------------------------------------------------------------------------

# INS-1·2·3·5: --yes로 전부.
t_install_yes() {
  new_case install_yes
  printf 'alias ll="ls -l"\n' >"$T/home/.bashrc"
  run_lmp --install --yes </dev/null
  expect_rc 0 || return 1
  [[ -x "$T/$LBIN" ]] || fail "실행 파일 없음" || return 1
  [[ "$(mode_of "$T/$LBIN")" == 755 ]] || fail "실행 파일 권한 $(mode_of "$T/$LBIN")" || return 1
  cmp -s "$BIN" "$T/$LBIN" || fail "실행 파일 내용 다름" || return 1
  [[ "$(mode_of "$T/$DESK")" == 644 ]] || fail ".desktop 권한" || return 1
  grep -qx "Exec=$T/home/.local/bin/lmp --settings" "$T/$DESK" || { fail "Exec 줄 다름: $(grep Exec "$T/$DESK")"; return 1; }
  grep -qx "StartupWMClass=lmp" "$T/$DESK" || fail "StartupWMClass 없음" || return 1
  cmp -s "$ROOT/data/lmp.svg" "$T/$ICON" || fail "아이콘 다름" || return 1
  # 임시 파일이 남지 않음.
  [[ -z "$(find "$T/home" -name '*.lmp-tmp.*')" ]] || fail "임시 파일 남음" || return 1
  # INS-3
  [[ "$(count_in "$T/home/.bashrc" '# >>> lmp (Let Me Prompt) >>>')" == 1 ]] || fail "bashrc 블록 수" || return 1
  grep -qxF 'export VISUAL="$HOME/.local/bin/lmp"' "$T/home/.bashrc" || fail "VISUAL 줄 없음" || return 1
  head -1 "$T/home/.bashrc" | grep -qF 'alias ll' || fail "기존 줄이 사라짐" || return 1
  expect_out "alias claude='VISUAL=\"\$HOME/.local/bin/lmp\" claude'" || return 1
  expect_out "git" || return 1
  # INS-2: 꺼져 있던 값을 켰다.
  grep -qx "set org.gnome.mutter center-new-windows true" "$T/gsettings.log" || fail "gsettings set 안 함" || return 1
  # INS-5
  expect_out "GTK 4." || return 1
  # D50: lmp-notepad → lmp 상대 링크, 화면이 있을 때만 VISUAL이 그 링크.
  [[ -L "$T/$GLINK" && "$(readlink "$T/$GLINK")" == lmp ]] || fail "링크 없음: $(ls -l "$T/$GLINK" 2>&1)" || return 1
  grep -qxF "$GUI_BASH" "$T/home/.bashrc" || fail "화면 줄 없음: $(cat "$T/home/.bashrc")" || return 1
  expect_out "lmp-notepad → lmp" || return 1
  # 설치한 VISUAL 줄이 실제 셸에서 그 경로가 되는지 (화면 판단은 fallback::has_display와 같게).
  local spec v want
  for spec in "lmp|" "lmp|DISPLAY=" "lmp|DISPLAY= WAYLAND_DISPLAY=" \
    "gui|DISPLAY=:1" "gui|WAYLAND_DISPLAY=wayland-0" "gui|DISPLAY= WAYLAND_DISPLAY=w"; do
    v="${spec#*|}"; want="$T/$LBIN"; [[ "${spec%%|*}" == gui ]] && want="$T/$GLINK"
    # shellcheck disable=SC2086
    [[ "$(bash_visual "$T/home/.bashrc" $v)" == "$want" ]] || fail "bash에서 VISUAL 값 다름 ($v): $(bash_visual "$T/home/.bashrc" $v)" || return 1
  done
  # 링크로 실행해도 이 lmp다.
  [[ "$("$T/$GLINK" --version)" == "$("$BIN" --version)" ]] || fail "링크로 실행되지 않음" || return 1
  # 첫 셸이 끝나도 상태가 0 (프롬프트에 실패로 보이지 않게).
  env -i HOME="$T/home" bash -c '. "$HOME/.bashrc"' || fail "bashrc 끝 상태가 0이 아님" || return 1
  # stderr는 비어 있어야 한다.
  [[ ! -s "$T/err" ]] || fail "stderr: $(head -3 "$T/err")"
}

# 두 번 실행해도 중복 없음, 설치한 실행 파일로 다시 실행하면 복사를 건너뜀.
t_install_twice() {
  new_case install_twice
  run_lmp --install --yes </dev/null; expect_rc 0 || return 1
  cp "$T/home/.bashrc" "$T/bashrc.1"
  run_lmp --install --yes </dev/null; expect_rc 0 || return 1
  cmp -s "$T/bashrc.1" "$T/home/.bashrc" || fail "두 번째에 bashrc가 바뀜" || return 1
  expect_out "이미 있습니다" || return 1
  # 켜져 있으면 묻지 않고 상태만.
  expect_out "켜져 있음" || return 1
  [[ "$(count_in "$T/gsettings.log" 'set ')" == 1 ]] || fail "gsettings set이 두 번" || return 1
  local before; before=$(stat -c %i "$T/$LBIN")
  lmp_env "$T/$LBIN" --install --yes </dev/null >"$T/out" 2>"$T/err"; RC=$?
  expect_rc 0 || return 1
  expect_out "이미 이 위치에서 실행 중" || return 1
  [[ "$(stat -c %i "$T/$LBIN")" == "$before" ]] || fail "실행 파일을 다시 씀"
}

# 표준 입력이 파이프면 묻지 않는다 (y를 보내도 아니요).
t_noninteractive() {
  new_case noninteractive
  printf 'x=1\n' >"$T/home/.bashrc"
  printf 'y\ny\ny\n' | lmp_env "$BIN" --install >"$T/out" 2>"$T/err"; RC=$?
  expect_rc 0 || return 1
  expect_out "묻지 않음" || return 1
  [[ "$(cat "$T/home/.bashrc")" == "x=1" ]] || fail "bashrc가 바뀜" || return 1
  ! grep -q '^set' "$T/gsettings.log" || fail "gsettings set 실행됨" || return 1
  expect_out "gsettings set org.gnome.mutter center-new-windows true" || return 1
  expect_out 'export VISUAL="$HOME/.local/bin/lmp"' || return 1
  [[ -x "$T/$LBIN" ]] || fail "실행 파일은 설치되어야 함"
}

# 터미널에서 묻는다: GNOME은 기본 N(빈 줄), 셸은 y.
t_interactive() {
  command -v script >/dev/null || { echo "  (script 없음: 건너뜀)"; return 77; }
  new_case interactive
  # 의사 터미널에 미리 넣은 답: 빈 줄(center-new-windows: 기본 아니요), y(셸).
  { sleep 1; printf '\n'; sleep 0.5; printf 'y\n'; sleep 1; } \
    | lmp_env script -qec "$BIN --install" /dev/null >"$T/out" 2>"$T/err"; RC=$?
  expect_rc 0 || return 1
  expect_out "켤까요? [y/N]" || return 1
  expect_out "추가할까요? [y/N]" || return 1
  ! grep -q '^set' "$T/gsettings.log" || fail "기본 N인데 gsettings set 실행됨" || return 1
  grep -qxF 'export VISUAL="$HOME/.local/bin/lmp"' "$T/home/.bashrc" || fail "y인데 bashrc에 없음"
}

# --no-shell --no-gnome
t_no_shell_no_gnome() {
  new_case no_shell
  run_lmp --install --yes --no-shell --no-gnome </dev/null
  expect_rc 0 || return 1
  [[ ! -e "$T/home/.bashrc" ]] || fail "bashrc를 만듦" || return 1
  [[ ! -s "$T/gsettings.log" ]] || fail "gsettings를 부름" || return 1
  expect_out "--no-shell" || return 1
  expect_out 'export VISUAL' || return 1
  [[ -x "$T/$LBIN" ]] || fail "실행 파일 없음"
}

# GNOME이 아니면 gsettings를 부르지 않는다. gsettings가 없으면 안내만.
t_gnome_paths() {
  new_case gnome_paths
  TDESKTOP=KDE run_lmp --install --yes --no-shell </dev/null
  expect_rc 0 || return 1
  [[ ! -s "$T/gsettings.log" ]] || fail "GNOME 아닌데 gsettings 부름" || return 1
  # gsettings가 PATH에 없음 (가짜 폴더 빼고, /usr/bin도 빼고 필요한 것만).
  mkdir -p "$T/nogs"; ln -sf /bin/sh "$T/nogs/sh"
  TPATH="$T/nogs" run_lmp --install --yes --no-shell </dev/null
  expect_rc 0 || return 1
  expect_out "확인하지 못했습니다" || return 1
}

# zsh(ZDOTDIR)와 fish(conf.d 파일), XDG_DATA_HOME·XDG_CONFIG_HOME.
t_zsh_fish_xdg() {
  new_case zsh_fish
  mkdir -p "$T/zdot"
  TSHELL=/usr/bin/zsh EXTRA=("ZDOTDIR=$T/zdot" "XDG_DATA_HOME=$T/xdata" "XDG_CONFIG_HOME=$T/xconf"); run_lmp --install --yes </dev/null
  expect_rc 0 || return 1
  grep -qxF 'export VISUAL="$HOME/.local/bin/lmp"' "$T/zdot/.zshrc" || fail "zshrc에 없음" || return 1
  grep -qxF "$GUI_BASH" "$T/zdot/.zshrc" || fail "zshrc에 화면 줄 없음" || return 1
  if command -v zsh >/dev/null; then
    [[ "$(env -i HOME="$T/home" ZDOTDIR="$T/zdot" DISPLAY=:1 zsh -ic 'echo $VISUAL' 2>/dev/null)" == "$T/$GLINK" ]] || fail "zsh VISUAL (화면)" || return 1
    [[ "$(env -i HOME="$T/home" ZDOTDIR="$T/zdot" zsh -ic 'echo $VISUAL' 2>/dev/null)" == "$T/$LBIN" ]] || fail "zsh VISUAL (화면 없음)" || return 1
  fi
  [[ -f "$T/xdata/applications/lmp.desktop" ]] || fail "XDG_DATA_HOME 무시" || return 1
  [[ -f "$T/xdata/icons/hicolor/scalable/apps/lmp.svg" ]] || fail "아이콘 XDG_DATA_HOME 무시" || return 1
  [[ ! -e "$T/$DESK" ]] || fail "기본 위치에도 설치함" || return 1
  TSHELL=/usr/bin/fish EXTRA=("XDG_CONFIG_HOME=$T/xconf"); run_lmp --install --yes </dev/null
  expect_rc 0 || return 1
  grep -qxF 'set -gx VISUAL "$HOME/.local/bin/lmp"' "$T/xconf/fish/conf.d/lmp.fish" || fail "fish 파일 없음" || return 1
  grep -qxF "$GUI_FISH" "$T/xconf/fish/conf.d/lmp.fish" || fail "fish 화면 줄 없음" || return 1
  if command -v fish >/dev/null; then
    [[ "$(env -i HOME="$T/home" XDG_CONFIG_HOME="$T/xconf" fish -c 'echo $VISUAL')" == "$T/home/.local/bin/lmp" ]] || fail "fish VISUAL" || return 1
    [[ "$(env -i HOME="$T/home" XDG_CONFIG_HOME="$T/xconf" WAYLAND_DISPLAY=w fish -c 'echo $VISUAL')" == "$T/$GLINK" ]] || fail "fish VISUAL (화면)" || return 1
    [[ "$(env -i HOME="$T/home" XDG_CONFIG_HOME="$T/xconf" DISPLAY= fish -c 'echo $VISUAL')" == "$T/home/.local/bin/lmp" ]] || fail "fish VISUAL (빈 DISPLAY)" || return 1
  fi
  # 삭제: zshrc 블록, fish 파일 통째로.
  EXTRA=("ZDOTDIR=$T/zdot" "XDG_DATA_HOME=$T/xdata" "XDG_CONFIG_HOME=$T/xconf"); run_lmp --uninstall </dev/null
  expect_rc 0 || return 1
  [[ ! -s "$T/zdot/.zshrc" ]] || fail "zshrc 블록 남음: $(cat "$T/zdot/.zshrc")" || return 1
  [[ ! -e "$T/xconf/fish/conf.d/lmp.fish" ]] || fail "fish 파일 남음" || return 1
  [[ ! -e "$T/xdata/applications/lmp.desktop" ]] || fail ".desktop 남음"
}

# D36: 셸 설정 파일이 심볼릭 링크(stow 등)면 링크는 그대로 두고 가리키는 파일을 고친다. 하드 링크는 inode 그대로.
t_shell_rc_symlink() {
  new_case shell_rc_symlink
  mkdir -p "$T/home/dotfiles/bash" "$T/home/dotfiles/zsh" "$T/zdot"
  printf 'alias ll="ls -l"\n' >"$T/home/dotfiles/bash/.bashrc"
  printf 'setopt autocd\n' >"$T/home/dotfiles/zsh/.zshrc"
  chmod 600 "$T/home/dotfiles/zsh/.zshrc"
  ln -s dotfiles/bash/.bashrc "$T/home/.bashrc"
  ln -s "$T/home/dotfiles/zsh/.zshrc" "$T/zdot/.zshrc"
  ln "$T/home/dotfiles/bash/.bashrc" "$T/home/dotfiles/bashrc.hard"
  local ino; ino=$(stat -c %i "$T/home/dotfiles/bash/.bashrc")
  # (함수 앞 TSHELL=…·EXTRA=(…)는 남으므로 경우마다 명시한다.)
  TSHELL=/bin/bash; EXTRA=(); run_lmp --install --yes </dev/null; expect_rc 0 || return 1
  TSHELL=/usr/bin/zsh; EXTRA=("ZDOTDIR=$T/zdot"); run_lmp --install --yes </dev/null; expect_rc 0 || return 1
  [[ -L "$T/home/.bashrc" && "$(readlink "$T/home/.bashrc")" == dotfiles/bash/.bashrc ]] || fail ".bashrc 링크가 바뀜" || return 1
  [[ -L "$T/zdot/.zshrc" ]] || fail ".zshrc 링크가 일반 파일이 됨" || return 1
  grep -qxF 'export VISUAL="$HOME/.local/bin/lmp"' "$T/home/dotfiles/bash/.bashrc" || fail "실제 bashrc에 없음" || return 1
  grep -qxF 'export VISUAL="$HOME/.local/bin/lmp"' "$T/home/dotfiles/zsh/.zshrc" || fail "실제 zshrc에 없음" || return 1
  head -1 "$T/home/dotfiles/zsh/.zshrc" | grep -qxF 'setopt autocd' || fail "기존 zshrc 줄이 사라짐" || return 1
  [[ "$(mode_of "$T/home/dotfiles/zsh/.zshrc")" == 600 ]] || fail "zshrc 권한 $(mode_of "$T/home/dotfiles/zsh/.zshrc")" || return 1
  # 하드 링크가 있는 파일: inode 그대로, 다른 이름에도 같은 내용.
  [[ "$(stat -c %i "$T/home/dotfiles/bash/.bashrc")" == "$ino" ]] || fail "bashrc inode가 바뀜" || return 1
  cmp -s "$T/home/dotfiles/bash/.bashrc" "$T/home/dotfiles/bashrc.hard" || fail "하드 링크가 끊김" || return 1
  [[ -z "$(find "$T/home" "$T/zdot" -name '*.lmp-tmp.*')" ]] || fail "임시 파일 남음" || return 1
  # 삭제도 링크를 따라 실제 파일에서 블록만 지운다.
  TSHELL=/bin/bash; EXTRA=(); run_lmp --uninstall </dev/null; expect_rc 0 || return 1
  TSHELL=/usr/bin/zsh; EXTRA=("ZDOTDIR=$T/zdot"); run_lmp --uninstall </dev/null; expect_rc 0 || return 1
  [[ -L "$T/home/.bashrc" && -L "$T/zdot/.zshrc" ]] || fail "삭제 뒤 링크가 바뀜" || return 1
  [[ "$(cat "$T/home/dotfiles/bash/.bashrc")" == 'alias ll="ls -l"' ]] || fail "bashrc 원래대로가 아님: $(cat -A "$T/home/dotfiles/bash/.bashrc")" || return 1
  [[ "$(cat "$T/home/dotfiles/zsh/.zshrc")" == 'setopt autocd' ]] || fail "zshrc 원래대로가 아님" || return 1
  # 끊긴 링크: 고치지 않고(실패 안내) 링크도, 가리키는 자리도 그대로.
  rm "$T/home/.bashrc"; ln -s dotfiles/missing/.bashrc "$T/home/.bashrc"
  TSHELL=/bin/bash; EXTRA=(); run_lmp --install --yes </dev/null
  [[ -L "$T/home/.bashrc" && ! -e "$T/home/dotfiles/missing" ]] || fail "끊긴 링크를 바꿈" || return 1
  expect_out "가리키는 파일이 없습니다" || return 1
  unset TSHELL
}

# ~/.local/bin/lmp가 다른 프로그램(LAMMPS)이면 덮어쓰지도 지우지도 않는다.
t_foreign_binary() {
  new_case foreign
  mkdir -p "$T/home/.local/bin"
  printf '#!/bin/sh\necho LAMMPS\n' >"$T/$LBIN"; chmod 755 "$T/$LBIN"
  cp "$T/$LBIN" "$T/lammps"
  run_lmp --install --yes </dev/null
  expect_rc 1 || return 1
  expect_out "LAMMPS" || return 1
  cmp -s "$T/lammps" "$T/$LBIN" || fail "LAMMPS를 덮어씀" || return 1
  [[ ! -e "$T/home/.bashrc" ]] || fail "실패했는데 bashrc를 고침" || return 1
  [[ ! -e "$T/$GLINK" && ! -L "$T/$GLINK" ]] || fail "LAMMPS를 가리키는 링크를 만듦" || return 1
  run_lmp --uninstall </dev/null
  cmp -s "$T/lammps" "$T/$LBIN" || fail "LAMMPS를 지움"
}

# D50: 예전 버전(v0.1.x)이 넣은 한 줄 블록은 같은 질문으로 그 자리에서 바꾼다. 손으로 고친 블록은 그대로.
t_shell_upgrade() {
  new_case shell_upgrade
  mkdir -p "$T/home/.local/bin"
  printf 'a=1\n\n# >>> lmp (Let Me Prompt) >>>\n%s\n# <<< lmp (Let Me Prompt) <<<\nexport VISUAL=vim\n' "$OLD_BASH" >"$T/home/.bashrc"
  chmod 600 "$T/home/.bashrc"
  cp "$T/home/.bashrc" "$T/bashrc.old"
  # 터미널이 아니면 묻지 않고 그대로 (링크는 만든다).
  run_lmp --install </dev/null; expect_rc 0 || return 1
  cmp -s "$T/bashrc.old" "$T/home/.bashrc" || fail "묻지 않고 바꿈" || return 1
  expect_out "예전 버전이 넣은 줄" || return 1
  [[ -L "$T/$GLINK" ]] || fail "링크 없음" || return 1
  # --yes: 그 자리에서 바꾼다 (블록 뒤 사용자 줄이 여전히 뒤에 있어 VISUAL=vim이 이긴다).
  run_lmp --install --yes </dev/null; expect_rc 0 || return 1
  expect_out "바꿨습니다" || return 1
  local want
  want="$(printf 'a=1\n\n# >>> lmp (Let Me Prompt) >>>\n%s\n%s\n%s\n# <<< lmp (Let Me Prompt) <<<\nexport VISUAL=vim\n' \
    "$OLD_BASH" "$(grep -F '# 화면이 있으면' "$T/home/.bashrc")" "$GUI_BASH")"
  [[ "$(cat "$T/home/.bashrc")" == "$want" ]] || { fail "바꾼 내용 다름:"; cat -A "$T/home/.bashrc" | sed 's/^/    | /'; return 1; }
  [[ "$(mode_of "$T/home/.bashrc")" == 600 ]] || fail "권한 $(mode_of "$T/home/.bashrc")" || return 1
  [[ "$(bash_visual "$T/home/.bashrc" DISPLAY=:1)" == vim ]] || fail "블록 뒤 줄이 앞으로 옴" || return 1
  # 다시 실행하면 건너뛴다.
  run_lmp --install --yes </dev/null; expect_rc 0 || return 1
  expect_out "이미 있습니다" || return 1
  # 손으로 고친 블록: 건드리지 않고 알린다. 삭제는 여전히 표식 사이만.
  printf '# >>> lmp (Let Me Prompt) >>>\nexport VISUAL="$HOME/bin/lmp"\n# <<< lmp (Let Me Prompt) <<<\n' >"$T/home/.bashrc"
  cp "$T/home/.bashrc" "$T/bashrc.edited"
  run_lmp --install --yes </dev/null; expect_rc 0 || return 1
  cmp -s "$T/bashrc.edited" "$T/home/.bashrc" || fail "고친 블록을 바꿈" || return 1
  expect_out "직접 고친 것 같아" || return 1
  run_lmp --uninstall </dev/null; expect_rc 0 || return 1
  [[ ! -s "$T/home/.bashrc" ]] || fail "블록 남음: $(cat "$T/home/.bashrc")"
}

# D50: 링크 자리에 다른 파일이 있으면 두고, VISUAL은 예전처럼 lmp 한 줄. 삭제도 그 파일을 두고.
t_gui_link_other() {
  new_case gui_link_other
  mkdir -p "$T/home/.local/bin"
  printf '#!/bin/sh\necho mine\n' >"$T/$GLINK"; chmod 755 "$T/$GLINK"
  cp "$T/$GLINK" "$T/mine"
  run_lmp --install --yes </dev/null; expect_rc 0 || return 1
  cmp -s "$T/mine" "$T/$GLINK" || fail "다른 파일을 덮어씀" || return 1
  expect_out "만들지 않은 파일" || return 1
  grep -qxF "$OLD_BASH" "$T/home/.bashrc" || fail "VISUAL 줄 없음" || return 1
  ! grep -qF 'lmp-notepad' "$T/home/.bashrc" || fail "쓸 수 없는 링크 이름을 넣음" || return 1
  [[ "$(bash_visual "$T/home/.bashrc" DISPLAY=:1)" == "$T/$LBIN" ]] || fail "VISUAL 값" || return 1
  run_lmp --uninstall </dev/null; expect_rc 0 || return 1
  cmp -s "$T/mine" "$T/$GLINK" || fail "다른 파일을 지움" || return 1
  expect_out "만든 링크가 아니라서" || return 1
  # 다른 곳을 가리키는 링크도 그대로.
  rm "$T/$GLINK"; ln -s /usr/bin/true "$T/$GLINK"
  run_lmp --install --yes --no-shell </dev/null; expect_rc 0 || return 1
  run_lmp --uninstall </dev/null; expect_rc 0 || return 1
  [[ "$(readlink "$T/$GLINK")" == /usr/bin/true ]] || fail "다른 링크를 바꾸거나 지움"
}

# D50: lmp update가 부르는 갱신 모드는 링크를 만들고, 셸 설정의 예전 줄은 바꾸지 않고 lmp --install을 안내한다.
t_refresh_gui_link() {
  new_case refresh_gui_link
  mkdir -p "$T/home/.local/bin"
  cp "$BIN" "$T/$LBIN"
  printf '# >>> lmp (Let Me Prompt) >>>\n%s\n# <<< lmp (Let Me Prompt) <<<\n' "$OLD_BASH" >"$T/home/.bashrc"
  cp "$T/home/.bashrc" "$T/bashrc.old"
  lmp_env "$T/$LBIN" --install --refresh </dev/null >"$T/out" 2>"$T/err"; RC=$?
  expect_rc 0 || return 1
  [[ -L "$T/$GLINK" && "$(readlink "$T/$GLINK")" == lmp ]] || fail "링크 없음" || return 1
  cmp -s "$T/bashrc.old" "$T/home/.bashrc" || fail "갱신 모드가 셸 설정을 바꿈" || return 1
  expect_out "lmp --install" || return 1
  expect_out "예전 것" || return 1
  # 새 줄이면 안내하지 않는다.
  run_lmp --install --yes </dev/null; expect_rc 0 || return 1
  lmp_env "$T/$LBIN" --install --refresh </dev/null >"$T/out" 2>"$T/err"; RC=$?
  expect_rc 0 || return 1
  ! grep -qF "예전 것" "$T/out" || fail "새 줄인데 안내함" || return 1
  [[ ! -s "$T/err" ]] || fail "stderr: $(head -3 "$T/err")"
}

# --- 삭제 -------------------------------------------------------------------------

# INS-4: 설치한 것만 정확히 지운다. 셸 설정은 원래 바이트 그대로.
t_uninstall() {
  new_case uninstall
  printf 'alias ll="ls -l"\nexport VISUAL=vim\n' >"$T/home/.bashrc"
  cp "$T/home/.bashrc" "$T/bashrc.orig"
  mkdir -p "$T/home/.local/share/lmp/history" "$T/home/.config/lmp" "$T/home/.local/share/applications"
  echo keep >"$T/home/.local/share/lmp/history/x.entry"
  echo other >"$T/home/.local/share/applications/other.desktop"
  run_lmp --install --yes </dev/null; expect_rc 0 || return 1
  expect_out "VISUAL을 정하는 다른 줄" || return 1
  printf '# user line after\n' >>"$T/home/.bashrc"
  : >"$T/gsettings.log"
  run_lmp --uninstall </dev/null
  expect_rc 0 || return 1
  [[ ! -e "$T/$LBIN" && ! -e "$T/$DESK" && ! -e "$T/$ICON" ]] || fail "파일이 남음" || return 1
  [[ ! -L "$T/$GLINK" ]] || fail "링크가 남음" || return 1
  expect_out "Claude Code용 링크" || return 1
  cmp -s "$T/home/.bashrc" <(cat "$T/bashrc.orig"; printf '# user line after\n') \
    || { fail "bashrc가 원래대로가 아님:"; cat -A "$T/home/.bashrc" | sed 's/^/    | /'; return 1; }
  [[ -f "$T/home/.local/share/lmp/history/x.entry" ]] || fail "--purge 없이 기록을 지움" || return 1
  [[ -f "$T/home/.local/share/applications/other.desktop" ]] || fail "다른 .desktop을 지움" || return 1
  expect_out "--purge" || return 1
  expect_out "center-new-windows false" || return 1
  [[ ! -s "$T/gsettings.log" ]] || fail "삭제가 gsettings를 바꿈" || return 1
  # 두 번째 삭제도 성공 (지울 것 없음).
  run_lmp --uninstall </dev/null; expect_rc 0
}

# --purge: 목록을 보여 주고, 터미널이 아니면 --yes 없이는 지우지 않는다.
t_purge() {
  new_case purge
  local cache="$T/xcache" state="$T/home/.local/state"
  mkdir -p "$T/home/.local/share/lmp/history" "$cache/lmp/images" "$T/home/.config/lmp" "$state/lmp" \
    "$T/home/.local/share/other" "$cache/other"
  echo a >"$T/home/.local/share/lmp/history/a.entry"
  echo b >"$cache/lmp/images/b.png"
  echo c >"$T/home/.config/lmp/config.toml"
  echo d >"$state/lmp/window"
  EXTRA=("XDG_CACHE_HOME=$cache"); run_lmp --install --yes --no-shell </dev/null; expect_rc 0 || return 1
  EXTRA=("XDG_CACHE_HOME=$cache"); run_lmp --uninstall --purge </dev/null
  expect_rc 0 || return 1
  # shellcheck disable=SC2088  # 출력의 ~ 표기를 그대로 찾는다
  expect_out "~/.local/share/lmp" || return 1
  expect_out "$cache/lmp" || return 1
  # shellcheck disable=SC2088
  expect_out "~/.config/lmp" || return 1
  # shellcheck disable=SC2088
  expect_out "~/.local/state/lmp" || return 1
  expect_out "묻지 않음" || return 1
  [[ -f "$T/home/.local/share/lmp/history/a.entry" ]] || fail "확인 없이 지움" || return 1
  [[ ! -e "$T/$LBIN" ]] || fail "실행 파일은 지워야 함" || return 1
  EXTRA=("XDG_CACHE_HOME=$cache"); run_lmp --uninstall --purge --yes </dev/null
  expect_rc 0 || return 1
  for d in "$T/home/.local/share/lmp" "$cache/lmp" "$T/home/.config/lmp" "$state/lmp"; do
    [[ ! -e "$d" ]] || fail "남음: $d" || return 1
  done
  [[ -d "$T/home/.local/share/other" && -d "$cache/other" ]] || fail "다른 폴더를 지움"
}

# --- 도움말·옵션 ------------------------------------------------------------------

t_help_version() {
  new_case help
  run_lmp --help; expect_rc 0 || return 1
  for o in --install --uninstall --yes --no-shell --no-gnome --purge LMP_FALLBACK_EDITOR update --check --rollback LMP_UPDATE_CHECK; do
    expect_out "$o" || return 1
  done
  run_lmp --version; expect_rc 0 || return 1
  grep -qE '^lmp [0-9]+\.[0-9]+\.[0-9]+$' "$T/out" || fail "버전 형식: $(cat "$T/out")" || return 1
  run_lmp --install --bogus </dev/null; expect_rc 2 || return 1
  grep -qF -- "--bogus" "$T/err" || fail "오류 문구 없음" || return 1
  [[ ! -e "$T/$LBIN" ]] || fail "잘못된 옵션인데 설치함" || return 1
  run_lmp --install --purge </dev/null; expect_rc 2
}

# --- 화면 없을 때 (INS-6) --------------------------------------------------------

# 가짜 에디터: 인자·pid·부모 pid를 남기고, 받은 종료 코드로 끝난다.
make_editor() {
  cat >"$1" <<EOF
#!/bin/sh
{ echo "pid=\$\$ ppid=\$PPID"; for a in "\$@"; do echo "arg=\$a"; done; } >>"$T/editor.log"
sleep "\${FE_SLEEP:-0}"
exit "\${FE_RC:-0}"
EOF
  chmod +x "$1"
}

t_fallback_exec() {
  new_case fallback_exec
  make_editor "$T/fake/myedit"
  : >"$T/editor.log"
  # 인자가 들어 있는 LMP_FALLBACK_EDITOR, lmp 전용 옵션은 넘기지 않고 파일만.
  # TEXEC=exec: 백그라운드 subshell이 곧 lmp가 되게 해서 $!가 lmp의 pid.
  TDISPLAY="" EXTRA=("LMP_FALLBACK_EDITOR=myedit --wait" "FE_RC=7" "FE_SLEEP=1")
  TEXEC="exec" lmp_env "$BIN" --theme dark "$T/a b.md" +3 >"$T/out" 2>"$T/err" &
  local pid=$!
  sleep 0.5
  # exec: 같은 pid가 이제 lmp가 아니다 (sh 또는 에디터). lmp 프로세스가 남아 있지 않다.
  local exe; exe=$(readlink "/proc/$pid/exe" 2>/dev/null)
  wait "$pid"; RC=$?
  expect_rc 7 || return 1
  [[ -n "$exe" && "$exe" != *lmp* ]] || fail "pid $pid가 아직 lmp (exe=$exe): exec가 아님" || return 1
  grep -qx "arg=--wait" "$T/editor.log" || fail "에디터 인자 없음: $(cat "$T/editor.log")" || return 1
  grep -qx "arg=$T/a b.md" "$T/editor.log" || fail "파일 인자 다름: $(cat "$T/editor.log")" || return 1
  [[ "$(grep -c '^arg=' "$T/editor.log")" == 2 ]] || fail "인자 수 다름: $(cat "$T/editor.log")" || return 1
  # 에디터가 lmp의 pid 자체이거나 그 자식 (sh가 포크한 경우). 중간에 lmp가 끼지 않는다.
  grep -qE "^pid=$pid |ppid=$pid\$" "$T/editor.log" || fail "프로세스 관계: $(head -1 "$T/editor.log"), lmp pid $pid" || return 1
  [[ ! -s "$T/out" && ! -s "$T/err" ]] || fail "터미널 출력 있음"
}

# LMP_FALLBACK_EDITOR가 없으면 vi.
t_fallback_vi() {
  new_case fallback_vi
  make_editor "$T/fake/vi"
  : >"$T/editor.log"
  TDISPLAY="" EXTRA=("FE_RC=3"); run_lmp "$T/p.md"
  expect_rc 3 || return 1
  grep -qx "arg=$T/p.md" "$T/editor.log" || fail "vi 인자: $(cat "$T/editor.log")" || return 1
  # DISPLAY·WAYLAND_DISPLAY가 빈 문자열이어도 화면 없음.
  : >"$T/editor.log"
  TDISPLAY="DISPLAY= WAYLAND_DISPLAY=" EXTRA=("FE_RC=0"); run_lmp -- -dash.md
  expect_rc 0 || return 1
  grep -qx "arg=./-dash.md" "$T/editor.log" || fail "대시 파일: $(cat "$T/editor.log")"
}

# 대체 에디터가 다시 lmp를 부르면 설정한 에디터 대신 vi로 끝난다 (무한 반복 없음).
t_fallback_loop() {
  new_case fallback_loop
  make_editor "$T/fake/vi"
  : >"$T/editor.log"
  # 1) LMP_FALLBACK_EDITOR=lmp 자신 (exec 반복)
  TDISPLAY="" EXTRA=("LMP_FALLBACK_EDITOR=$BIN" "FE_RC=5"); lmp_env timeout 10 "$BIN" "$T/f.md" >"$T/out" 2>"$T/err"; RC=$?
  expect_rc 5 || return 1
  [[ "$(grep -c '^pid=' "$T/editor.log")" == 1 ]] || fail "vi 실행 횟수: $(cat "$T/editor.log")" || return 1
  grep -qx "arg=$T/f.md" "$T/editor.log" || fail "인자: $(cat "$T/editor.log")" || return 1
  # 2) lmp를 포크해서 부르는 감싼 스크립트
  : >"$T/editor.log"
  printf '#!/bin/sh\n"%s" "$@"\nexit $?\n' "$BIN" >"$T/fake/wrap"; chmod +x "$T/fake/wrap"
  TDISPLAY="" EXTRA=("LMP_FALLBACK_EDITOR=wrap" "FE_RC=6"); lmp_env timeout 10 "$BIN" "$T/g.md" >"$T/out" 2>"$T/err"; RC=$?
  expect_rc 6 || return 1
  [[ "$(grep -c '^pid=' "$T/editor.log")" == 1 ]] || fail "vi 실행 횟수: $(cat "$T/editor.log")"
  # 3) 정상적인 한 단계 더 (vi 안에서 git commit): 표식이 있어도 pid가 달라 설정한 에디터를 쓴다.
  : >"$T/editor.log"
  make_editor "$T/fake/myedit"
  TDISPLAY="" EXTRA=("LMP_FALLBACK_EDITOR=myedit" "LMP_FALLBACK_PID=1" "LMP_FALLBACK_DEPTH=1"); run_lmp "$T/h.md"
  expect_rc 0 || return 1
  grep -qx "arg=$T/h.md" "$T/editor.log" || fail "중첩 실행: $(cat "$T/editor.log")"
}

# 화면이 없을 때 --settings·파일 없는 모드는 짧은 오류, --uninstall·--help는 동작 (--install은 t_headless_install).
t_headless_modes() {
  new_case headless
  for args in "--settings" ""; do
    # shellcheck disable=SC2086
    TDISPLAY="" run_lmp $args </dev/null
    expect_rc 1 || return 1
    grep -q "화면이 없" "$T/err" || fail "오류 문구 없음 ($args): $(cat "$T/err")" || return 1
    [[ "$(wc -l <"$T/err")" -le 1 ]] || fail "오류가 김" || return 1
  done
  TDISPLAY="" run_lmp --help; expect_rc 0 || return 1
  run_lmp --install --yes --no-shell --no-gnome </dev/null; expect_rc 0 || return 1
  TDISPLAY="" run_lmp --uninstall </dev/null; expect_rc 0 || return 1
  [[ ! -e "$T/$LBIN" ]] || fail "화면 없이 삭제가 안 됨"
}

# D29: 화면이 없어도(SSH) 설치한다. gsettings는 묻지도 실행하지도 않고 한 줄 알림만.
t_headless_install() {
  new_case headless_install
  TDISPLAY="" run_lmp --install --yes </dev/null
  expect_rc 0 || return 1
  [[ -x "$T/$LBIN" ]] || fail "실행 파일 없음" || return 1
  [[ -f "$T/$DESK" ]] || fail ".desktop 없음" || return 1
  grep -qxF 'export VISUAL="$HOME/.local/bin/lmp"' "$T/home/.bashrc" || fail "VISUAL 줄 없음" || return 1
  [[ ! -s "$T/gsettings.log" ]] || fail "화면 없이 gsettings를 실행함: $(cat "$T/gsettings.log")" || return 1
  [[ "$(count_in "$T/out" '화면이 없어')" == 1 ]] || fail "건너뜀 알림이 한 줄이 아님" || return 1
  expect_out "gsettings set org.gnome.mutter center-new-windows true" || return 1
  [[ ! -s "$T/err" ]] || fail "stderr: $(head -3 "$T/err")" || return 1
  # 대화형이어도 묻지 않는다 (--no-gnome이 아니어도).
  TDISPLAY="DISPLAY= WAYLAND_DISPLAY=" run_lmp --install --no-shell </dev/null
  expect_rc 0 || return 1
  [[ ! -s "$T/gsettings.log" ]] || fail "gsettings 실행" || return 1
  # --no-gnome이면 알림도 없다.
  TDISPLAY="" run_lmp --install --yes --no-gnome --no-shell </dev/null
  expect_rc 0 || return 1
  ! grep -qF '화면이 없어' "$T/out" || fail "--no-gnome인데 알림"
}

# --- 업데이트 (UPD-1~4, D37) -------------------------------------------------------
# 모두 가짜 서버(tests/fake_releases.py, 127.0.0.1)만 쓴다. 가짜 새 버전은 셸 스크립트(fr_asset)라 --version이 9.9.9.

REC="home/.local/share/lmp/install.toml"
PREV="home/.local/share/lmp/lmp.prev"
CUR_VER="$("$BIN" --version | sed 's/^lmp //')"

# upd_case <이름> [방식]: 설치해 두고 설치 기록의 방식을 바꾼다 (기본 release: 이 빌드는 소스 빌드라 기록이 cargo).
# PATH는 가짜 명령 + curl만: 러너에 있는 진짜 gh(GitHub에 접속)·cargo가 끼지 않게 한다.
upd_case() {
  new_case "$1"
  mkdir -p "$T/sys"; ln -s "$(command -v curl)" "$T/sys/curl"
  TPATH="$T/fake:$T/sys"
  EXTRA=(); run_lmp --install --yes --no-shell --no-gnome </dev/null
  expect_rc 0 || return 1
  sed -i "s/^method = .*/method = \"${2:-release}\"/" "$T/$REC"
  fr_start "$T/srv" || return 1
  EXTRA=("LMP_UPDATE_URL=$FR_URL/latest")
}

# expect_success: 9.9.9로 바꾼 lmp update --yes의 출력 전체 (D62: 지금 버전, 진행 단계, 결과만). 시험 서버 주소는 URL로 본다.
expect_success() {
  local want got
  want=$(printf '%s\n' "Let Me Prompt 업데이트 (지금 $CUR_VER)" \
    "  확인 주소: URL/latest (LMP_UPDATE_URL 시험용)" \
    "  최신 버전 확인 중… 9.9.9" \
    "  업데이트할까요? ($CUR_VER → 9.9.9) [y/N] y (--yes)" \
    "  받는 중…" \
    "  설치 중…" \
    "업데이트 성공: $CUR_VER → 9.9.9" \
    "되돌리려면: lmp update --rollback")
  got=$(sed "s#$FR_URL#URL#g" "$T/out")
  [[ "$got" == "$want" ]] || { fail "성공 출력이 다름 (- 기대, + 실제)"; diff <(echo "$want") <(echo "$got") | sed 's/^/    /'; return 1; }
}

# no_attestation_note: 건너뛰거나 확인한 빌드 출처 증명을 알리지 않는다 (D62).
no_attestation_note() { ! grep -qF "출처 증명" "$T/out" || fail "출처 증명을 알림: $(grep -F "출처 증명" "$T/out")"; }

# running <pid>: 프로세스가 돌고 있나. 끝났지만 거둬지지 않은 좀비(부모가 끝나 init에 넘어간 자식)는 끝난 것으로 본다
# (kill -0은 좀비에도 성공한다).
running() { local s; s=$(ps -o stat= -p "$1" 2>/dev/null); [[ -n "$s" && "$s" != Z* ]]; }

no_tmp_left() { [[ -z "$(find "$T/home" -name '*.lmp-tmp.*')" ]] || fail "임시 파일 남음: $(find "$T/home" -name '*.lmp-tmp.*')"; }

# UPD-2: --install이 설치 기록을 남기고, --uninstall이 지운다. 기록이 없거나 모르는 키가 있어도 동작 (UPD-6).
t_install_record() {
  new_case install_record
  run_lmp --install --yes --no-shell --no-gnome </dev/null; expect_rc 0 || return 1
  grep -qx 'method = "cargo"  # release | cargo' "$T/$REC" || fail "방식: $(cat "$T/$REC")" || return 1
  grep -qx "version = \"$CUR_VER\"" "$T/$REC" || fail "버전: $(cat "$T/$REC")" || return 1
  grep -qx "path = \"$T/home/.local/bin/lmp\"" "$T/$REC" || fail "경로: $(cat "$T/$REC")" || return 1
  [[ "$(mode_of "$T/home/.local/share/lmp")" == 700 ]] || fail "폴더 권한 $(mode_of "$T/home/.local/share/lmp")" || return 1
  expect_out "설치 기록" || return 1
  # 모르는 키가 있는 기록, 기록 없음: 둘 다 확인은 된다 (시험 서버: 최신).
  fr_start "$T/srv" || return 1
  fr_asset "$T/new" "$CUR_VER"; fr_release "$CUR_VER" "$T/new"
  printf 'future_key = 1\nmethod = "release"\n[later]\nx = "y"\n' >"$T/$REC"
  EXTRA=("LMP_UPDATE_URL=$FR_URL/latest"); run_lmp update </dev/null
  expect_rc 0 || return 1
  ! grep -qF "설치 방식" "$T/out" || fail "실패하지 않았는데 설치 방식을 알림 (D62)" || return 1
  # 설치 방식과 그 근거는 업데이트가 실패할 때 알린다 (D62): sha256이 틀린 새 버전. PATH에 cargo는 없다.
  mkdir -p "$T/sys"; ln -sf "$(command -v curl)" "$T/sys/curl"
  fr_asset "$T/new" 9.9.9; fr_release 9.9.9 "$T/new"
  printf '%064d  lmp-x86_64-linux\n' 0 >"$T/srv/asset.sha256"
  TPATH="$T/fake:$T/sys" run_lmp update --yes </dev/null
  expect_rc 1 || return 1
  expect_out "  설치 방식: GitHub Releases 실행 파일 (설치 기록" || return 1
  mv "$T/$REC" "$T/rec.bak"
  run_lmp update --check </dev/null; expect_rc 0 || return 1
  TPATH="$T/fake:$T/sys" run_lmp update --yes </dev/null
  expect_rc 1 || return 1
  expect_out "(설치 기록이 없어 짐작" || return 1
  run_lmp --install --yes --no-shell --no-gnome </dev/null; expect_rc 0 || return 1
  echo old >"$T/$PREV"
  EXTRA=(); run_lmp --uninstall </dev/null; expect_rc 0 || return 1
  [[ ! -e "$T/$REC" && ! -e "$T/$PREV" ]] || fail "설치 기록·이전 실행 파일이 남음" || return 1
  [[ ! -e "$T/home/.local/share/lmp" ]] || fail "빈 데이터 폴더가 남음"
}

# 이미 최신: 바꾸지 않고 0. --check도 0. 화면 없이(SSH) 동작. 요청 머리글 (UPD-3).
t_update_latest() {
  upd_case update_latest || return 1
  fr_asset "$T/new" "$CUR_VER"; fr_release "$CUR_VER" "$T/new"
  cp "$T/$LBIN" "$T/before"
  TDISPLAY="" run_lmp update --yes </dev/null
  expect_rc 0 || return 1
  expect_out "이미 최신 버전입니다." || return 1
  cmp -s "$T/before" "$T/$LBIN" || fail "실행 파일이 바뀜" || return 1
  [[ ! -e "$T/$PREV" ]] || fail "lmp.prev를 만듦" || return 1
  [[ "$(fr_requests "$FR_ASSET")" == 0 ]] || fail "최신인데 받음" || return 1
  grep -qF "GET /latest ua=lmp/$CUR_VER accept=application/vnd.github+json" "$T/srv/requests.log" \
    || fail "요청 머리글: $(cat "$T/srv/requests.log")" || return 1
  TDISPLAY="" run_lmp --update --check </dev/null; expect_rc 0 || return 1
  expect_out "이미 최신 버전입니다." || return 1
  [[ ! -s "$T/err" ]] || fail "stderr: $(head -3 "$T/err")"
}

# 새 버전: 받기 → sha256 → --version → lmp.prev → 교체 → 새 실행 파일로 --install --refresh. --check는 알리기만.
t_update_replace() {
  upd_case update_replace || return 1
  fr_asset "$T/new" 9.9.9; fr_release 9.9.9 "$T/new"
  run_lmp update --check </dev/null; expect_rc 0 || return 1
  expect_out "새 버전이 있습니다: 9.9.9" || return 1
  expect_out "업데이트하려면: lmp update" || return 1
  cmp -s "$BIN" "$T/$LBIN" || fail "--check가 바꿈" || return 1
  local ino; ino=$(stat -c %i "$T/$LBIN")
  run_lmp update --yes </dev/null
  expect_rc 0 || return 1
  cmp -s "$T/new" "$T/$LBIN" || fail "새 실행 파일이 아님" || return 1
  [[ "$(mode_of "$T/$LBIN")" == 755 ]] || fail "권한 $(mode_of "$T/$LBIN")" || return 1
  [[ "$(stat -c %i "$T/$LBIN")" != "$ino" ]] || fail "rename이 아님 (inode 같음)" || return 1
  cmp -s "$BIN" "$T/$PREV" || fail "lmp.prev가 이전 실행 파일이 아님" || return 1
  [[ "$(mode_of "$T/$PREV")" == 700 ]] || fail "lmp.prev 권한 $(mode_of "$T/$PREV")" || return 1
  # D62: 성공하면 지금 버전, 진행 단계, 결과만 (받은 주소·해시·경로·건너뛴 출처 증명은 쓰지 않는다).
  expect_success || return 1
  grep -qF -- "--install --refresh" "$T/home/fake-lmp.log" || fail "새 실행 파일로 갱신하지 않음: $(cat "$T/home/fake-lmp.log")" || return 1
  grep -qF -- "/.local/bin/.lmp.lmp-tmp." "$T/home/fake-lmp.log" || fail "임시 파일로 --version 확인 안 함" || return 1
  no_tmp_left || return 1
  # 셸 설정·gsettings는 건드리지 않는다.
  [[ ! -e "$T/home/.bashrc" ]] || fail "셸 설정을 만듦" || return 1
  [[ ! -s "$T/gsettings.log" ]] || fail "gsettings를 부름" || return 1
  [[ ! -s "$T/err" ]] || fail "stderr: $(head -3 "$T/err")"
}

# sha256이 맞지 않으면 바꾸지 않는다.
t_update_sha_mismatch() {
  upd_case update_sha_mismatch || return 1
  fr_asset "$T/new" 9.9.9; fr_release 9.9.9 "$T/new"
  printf '%064d  lmp-x86_64-linux\n' 0 >"$T/srv/asset.sha256"
  run_lmp update --yes </dev/null
  expect_rc 1 || return 1
  expect_out "sha256이 맞지 않습니다" || return 1
  cmp -s "$BIN" "$T/$LBIN" || fail "바뀜" || return 1
  [[ ! -e "$T/$PREV" ]] || fail "lmp.prev를 만듦" || return 1
  no_tmp_left
}

# 받은 실행 파일의 --version이 실패하거나 버전이 다르면 바꾸지 않는다.
t_update_version_fail() {
  upd_case update_version_fail || return 1
  fr_asset "$T/new" 9.9.9 1; fr_release 9.9.9 "$T/new"
  run_lmp update --yes </dev/null
  expect_rc 1 || return 1
  expect_out "실행되지 않습니다" || return 1
  cmp -s "$BIN" "$T/$LBIN" || fail "바뀜 (실패)" || return 1
  no_tmp_left || return 1
  fr_asset "$T/new" 9.9.8; fr_release 9.9.9 "$T/new"
  run_lmp update --yes </dev/null
  expect_rc 1 || return 1
  expect_out "버전이 9.9.8입니다" || return 1
  cmp -s "$BIN" "$T/$LBIN" || fail "바뀜 (버전 다름)" || return 1
  [[ ! -e "$T/$PREV" ]] || fail "lmp.prev를 만듦" || return 1
  no_tmp_left
}

# 공개 릴리스 없음(404): 1, 그대로.
t_update_no_release() {
  upd_case update_no_release || return 1
  run_lmp update --yes </dev/null
  expect_rc 1 || return 1
  expect_out "공개된 릴리스가 아직 없습니다" || return 1
  run_lmp update --check </dev/null; expect_rc 1 || return 1
  cmp -s "$BIN" "$T/$LBIN" || fail "바뀜"
}

# 리다이렉트가 허용 밖 호스트면 따라가지 않는다. 시험 주소도 loopback http만.
t_update_redirect() {
  upd_case update_redirect || return 1
  fr_asset "$T/new" 9.9.9; fr_release 9.9.9 "$T/new"
  fr_route "$FR_ASSET" '{"status": 302, "location": "https://evil.example.com/lmp"}'
  run_lmp update --yes </dev/null
  expect_rc 1 || return 1
  expect_out "허용하지 않는 주소입니다: https://evil.example.com/lmp" || return 1
  cmp -s "$BIN" "$T/$LBIN" || fail "바뀜" || return 1
  # 허용된 곳(loopback) 안의 리다이렉트는 따라간다.
  fr_route "$FR_ASSET" '{"status": 302, "location": "/dl/real"}'
  fr_route /dl/real '{"file": "asset"}'
  run_lmp update --yes </dev/null
  expect_rc 0 || return 1
  cmp -s "$T/new" "$T/$LBIN" || fail "리다이렉트를 따라 받지 않음" || return 1
  EXTRA=("LMP_UPDATE_URL=http://example.com/latest"); run_lmp update --check </dev/null
  expect_rc 1 || return 1
  expect_out "허용하지 않는 주소입니다: http://example.com/latest" || return 1
  # 127.0.0.2는 loopback이지만 허용 목록 밖: 연결 거절(포트 1)이 아니라 주소 검사로 거절돼야 한다.
  EXTRA=("LMP_UPDATE_URL=http://127.0.0.2:1/latest"); run_lmp update --check </dev/null
  expect_rc 1 || return 1
  expect_out "허용하지 않는 주소입니다: http://127.0.0.2:1/latest"
}

# --rollback: lmp.prev로 되돌리고(바꾼 것은 다시 lmp.prev로), 진짜 lmp로 .desktop을 다시 쓴다.
t_update_rollback() {
  upd_case update_rollback || return 1
  run_lmp update --rollback --yes </dev/null
  expect_rc 1 || return 1
  expect_out "되돌릴 이전 실행 파일이 없습니다" || return 1
  fr_asset "$T/new" 9.9.9; fr_release 9.9.9 "$T/new"
  run_lmp update --yes </dev/null; expect_rc 0 || return 1
  mv "$T/$DESK" "$T/desktop.bak"
  # 묻는데 표준 입력이 터미널이 아니면 아니요.
  run_lmp update --rollback </dev/null
  expect_rc 1 || return 1
  expect_out "묻지 않음" || return 1
  cmp -s "$T/new" "$T/$LBIN" || fail "묻지 않고 되돌림" || return 1
  run_lmp update --rollback --yes </dev/null
  expect_rc 0 || return 1
  expect_out "되돌리기 성공: 9.9.9 → $CUR_VER" || return 1
  cmp -s "$BIN" "$T/$LBIN" || fail "되돌리지 않음" || return 1
  cmp -s "$T/new" "$T/$PREV" || fail "바꾼 것이 lmp.prev로 남지 않음" || return 1
  [[ "$(mode_of "$T/$LBIN")" == 755 ]] || fail "권한" || return 1
  grep -qx "Exec=$T/home/.local/bin/lmp --settings" "$T/$DESK" || fail ".desktop을 다시 쓰지 않음" || return 1
  no_tmp_left
}

# D29: ~/.local/bin/lmp가 lmp가 아니면 받지도 바꾸지도 되돌리지도 않는다.
t_update_foreign() {
  upd_case update_foreign || return 1
  fr_asset "$T/new" 9.9.9; fr_release 9.9.9 "$T/new"
  printf '#!/bin/sh\necho ran >>"$HOME/lammps-ran"\necho LAMMPS\n' >"$T/$LBIN"; cp "$T/$LBIN" "$T/lammps"
  run_lmp update --yes </dev/null
  expect_rc 1 || return 1
  expect_out "LAMMPS" || return 1
  [[ ! -e "$T/home/lammps-ran" ]] || fail "LAMMPS를 실행함 (--version)" || return 1
  cmp -s "$T/lammps" "$T/$LBIN" || fail "LAMMPS를 덮어씀" || return 1
  [[ "$(fr_requests "$FR_ASSET")" == 0 ]] || fail "받기까지 함" || return 1
  cp "$T/new" "$T/$PREV"
  run_lmp update --rollback --yes </dev/null
  expect_rc 1 || return 1
  cmp -s "$T/lammps" "$T/$LBIN" || fail "되돌리기가 LAMMPS를 덮어씀"
}

# D37: 인자가 update 하나이고 현재 폴더에 update 파일이 있으면 그 파일을 편집 (화면이 없으니 대체 에디터로 확인).
t_update_d37() {
  new_case update_d37
  make_editor "$T/fake/vi"; : >"$T/editor.log"
  mkdir -p "$T/cwd"; echo x >"$T/cwd/update"
  (cd "$T/cwd" && TDISPLAY="" EXTRA=() && run_lmp update </dev/null; echo "$RC" >"$T/rc")
  [[ "$(cat "$T/rc")" == 0 ]] || fail "종료 코드 $(cat "$T/rc")" || return 1
  grep -qx "arg=update" "$T/editor.log" || fail "편집하지 않음: $(cat "$T/editor.log")" || return 1
  # --update, 인자가 더 있으면 업데이트 명령 (시험 주소가 잘못이라 바로 실패하지만 편집은 아님).
  : >"$T/editor.log"
  (cd "$T/cwd" && TDISPLAY="" EXTRA=("LMP_UPDATE_URL=http://example.com/x") && run_lmp --update --check </dev/null; echo "$RC" >"$T/rc")
  [[ "$(cat "$T/rc")" == 1 && ! -s "$T/editor.log" ]] || fail "--update가 편집으로 감" || return 1
  (cd "$T/cwd" && TDISPLAY="" EXTRA=("LMP_UPDATE_URL=http://example.com/x") && run_lmp update --check </dev/null; echo "$RC" >"$T/rc")
  [[ "$(cat "$T/rc")" == 1 && ! -s "$T/editor.log" ]] || fail "update --check가 편집으로 감" || return 1
  # 파일이 없으면 update 하나도 업데이트 명령. 잘못된 옵션은 2.
  (cd "$T" && TDISPLAY="" EXTRA=("LMP_UPDATE_URL=http://example.com/x") && run_lmp update </dev/null; echo "$RC" >"$T/rc")
  [[ "$(cat "$T/rc")" == 1 && ! -s "$T/editor.log" ]] || fail "파일이 없는데 편집" || return 1
  EXTRA=(); run_lmp update --bogus </dev/null; expect_rc 2 || return 1
  grep -qF -- "--bogus" "$T/err" || fail "오류 문구 없음" || return 1
  run_lmp update --check --rollback </dev/null; expect_rc 2
}

# fake_cargo <설치할 파일>: --root 폴더(없으면 ~/.cargo)의 bin/lmp에 임시 파일 + rename으로 설치하고 .crates.toml에
# 적는 가짜 cargo. 받은 인자는 $T/cargo.log에.
fake_cargo() {
  cat >"$T/fake/cargo" <<EOS
#!/bin/sh
echo "\$*" >>"$T/cargo.log"
root="\$HOME/.cargo"; prev=""
for a in "\$@"; do [ "\$prev" = --root ] && root="\$a"; prev="\$a"; done
/bin/mkdir -p "\$root/bin" && /bin/cp "$1" "\$root/bin/.lmp.new" && /bin/mv "\$root/bin/.lmp.new" "\$root/bin/lmp" || exit 1
printf '[v1]\\n"lmp 9.9.9 (git+https://github.com/kost0806/let-me-prompt?tag=v9.9.9#0)" = ["lmp"]\\n' >"\$root/.crates.toml"
EOS
  chmod +x "$T/fake/cargo"
  : >"$T/cargo.log"
}

# crates_toml <설치 폴더>: cargo가 그 폴더에 lmp를 설치했다고 적은 .crates.toml. 저장소 이름이 바뀌기 전(popup-editor)에
# 설치한 기록으로 둔다: 그래도 cargo 설치 폴더로 보고, 새 이름 주소로 설치한다 (D54).
crates_toml() {
  printf '[v1]\n"lmp %s (git+https://github.com/kost0806/popup-editor#0)" = ["lmp"]\n' "$CUR_VER" >"$1/.crates.toml"
}

# 소스 설치: cargo install --git … --tag v<최신> --locked --force --root <cargo 설치 폴더> 뒤 ~/.local/bin/lmp를 새 것으로.
# cargo가 없으면 안내. 덮어쓰기 전에 지금 실행 파일을 lmp.prev로 (D42 ⑦). 기록의 방식은 그대로.
t_update_cargo() {
  upd_case update_cargo cargo || return 1
  fr_asset "$T/new" 9.9.9; fr_release 9.9.9 "$T/new"
  run_lmp update --yes </dev/null
  expect_rc 1 || return 1
  expect_out "cargo를 찾을 수 없습니다" || return 1
  fake_cargo "$T/new"
  run_lmp update --yes </dev/null
  expect_rc 0 || return 1
  # ~/.local/bin/lmp는 lmp --install이 복사한 파일이라 cargo 설치 폴더가 아니다: 기본 폴더를 --root로 준다.
  grep -qx "install --git https://github.com/kost0806/let-me-prompt --tag v9.9.9 --locked --force --quiet --root $T/home/.cargo" "$T/cargo.log" \
    || fail "cargo 인자: $(cat "$T/cargo.log")" || return 1
  cmp -s "$T/new" "$T/home/.cargo/bin/lmp" || fail "cargo가 설치한 곳에서 읽지 않음" || return 1
  cmp -s "$T/new" "$T/$LBIN" || fail "설치한 lmp를 바꾸지 않음" || return 1
  cmp -s "$BIN" "$T/$PREV" || fail "lmp.prev 없음" || return 1
  [[ "$(fr_requests "$FR_ASSET")" == 0 ]] || fail "소스 설치인데 실행 파일을 받음" || return 1
  grep -q '^method = "cargo"' "$T/$REC" || fail "기록의 방식이 바뀜: $(cat "$T/$REC")" || return 1
  # CARGO_INSTALL_ROOT를 따른다 (설치한 lmp가 cargo 것이 아니면 기본 폴더 순서).
  cp "$BIN" "$T/$LBIN"; : >"$T/cargo.log"
  EXTRA+=("CARGO_INSTALL_ROOT=$T/croot"); run_lmp update --yes </dev/null
  expect_rc 0 || return 1
  grep -qx "install --git https://github.com/kost0806/let-me-prompt --tag v9.9.9 --locked --force --quiet --root $T/croot" "$T/cargo.log" \
    || fail "CARGO_INSTALL_ROOT: $(cat "$T/cargo.log")" || return 1
  cmp -s "$T/new" "$T/croot/bin/lmp" && cmp -s "$T/new" "$T/$LBIN" || fail "CARGO_INSTALL_ROOT에서 읽지 않음"
}

# ~/.local/bin/lmp가 cargo가 덮어쓸 바로 그 파일 (cargo 설정 install.root = ~/.local과 같은 경우, 리뷰 L7):
# 그 폴더를 --root로 주고, 덮어쓰기 전에 lmp.prev를 남겨 되돌릴 수 있다 (D42 ⑦). cargo가 바꾼 뒤의 실패는
# "지금 버전 그대로"라고 하지 않고 무엇이 바뀌었는지 알린다.
t_update_cargo_inplace() {
  upd_case update_cargo_inplace cargo || return 1
  fr_asset "$T/new" 9.9.9; fr_release 9.9.9 "$T/new"
  crates_toml "$T/home/.local"
  fake_cargo "$T/new"
  run_lmp update --yes </dev/null
  expect_rc 0 || return 1
  grep -qx "install --git https://github.com/kost0806/let-me-prompt --tag v9.9.9 --locked --force --quiet --root $T/home/.local" "$T/cargo.log" \
    || fail "cargo 인자: $(cat "$T/cargo.log")" || return 1
  expect_out "  소스로 빌드 중 (cargo install, 몇 분 걸릴 수 있습니다)…" || return 1
  expect_out "업데이트 성공: $CUR_VER → 9.9.9" || return 1
  cmp -s "$T/new" "$T/$LBIN" || fail "바뀌지 않음" || return 1
  cmp -s "$BIN" "$T/$PREV" || fail "cargo가 덮어쓰기 전 실행 파일이 lmp.prev에 없음" || return 1
  [[ ! -e "$T/home/.cargo/bin/lmp" ]] || fail "다른 곳(~/.cargo)에 설치함" || return 1
  grep -qF -- "--install --refresh" "$T/home/fake-lmp.log" || fail "갱신하지 않음" || return 1
  run_lmp update --rollback --yes </dev/null
  expect_rc 0 || return 1
  cmp -s "$BIN" "$T/$LBIN" || fail "되돌리지 않음" || return 1
  # cargo가 만든 실행 파일의 버전이 다름: cargo가 이미 바꿨다.
  fr_asset "$T/wrong" 9.9.8; fake_cargo "$T/wrong"
  run_lmp update --yes </dev/null
  expect_rc 1 || return 1
  expect_out "버전이 9.9.8입니다" || return 1
  ! grep -qF "그대로 둡니다" "$T/out" || fail "cargo가 바꿨는데 그대로 둔다고 함" || return 1
  expect_out "이미 바뀌었을 수 있습니다" || return 1
  expect_out "lmp update --rollback" || return 1
  # 실패 안내에는 cargo 명령과 --root를 고른 근거, 설치 방식 (D62).
  expect_out "  명령: cargo install --git https://github.com/kost0806/let-me-prompt --tag v9.9.9 --locked --force --quiet --root $T/home/.local" || return 1
  expect_out "  --root: 설치한 lmp가 있는 곳" || return 1
  expect_out "  설치 방식: 소스 설치" || return 1
  cmp -s "$BIN" "$T/$PREV" || fail "lmp.prev가 바꾸기 전 실행 파일이 아님" || return 1
  # cargo install 자체가 실패하면 cargo는 바꾸지 않으므로 그대로라고 한다.
  printf '#!/bin/sh\nexit 101\n' >"$T/fake/cargo"
  run_lmp update --yes </dev/null
  expect_rc 1 || return 1
  expect_out "cargo install이 실패했습니다 (exit status: 101). cargo가 출력한 오류는 위에 있습니다" || return 1
  expect_out "지금 버전(9.9.8)을 그대로 둡니다." || return 1
  cmp -s "$T/wrong" "$T/$LBIN" || fail "cargo가 실패했는데 실행 파일이 바뀜" || return 1
  cmp -s "$BIN" "$T/$PREV" || fail "cargo가 실패했는데 lmp.prev가 바뀜 (그 전 버전으로 되돌릴 수 없음)" || return 1
  no_tmp_left
}

# D44 ④ (재리뷰 낮음 1): cargo 방식의 lmp.prev는 미리 임시 이름으로 써 두고, 실행 파일이 실제로 바뀔 때만 옮긴다.
# 따로 복사한 설치에서 cargo가 다른 버전을 만들어 ~/.local/bin/lmp가 그대로면(e2), cargo 도중 신호로 끝나면(e3)
# 이전 lmp.prev가 그대로 남는다. 신호로 남은 임시 파일은 1시간이 지난 뒤 다음 실행이 지운다 (D44 ⑤).
t_update_cargo_prev() {
  upd_case update_cargo_prev cargo || return 1
  fr_asset "$T/new" 9.9.9; fr_release 9.9.9 "$T/new"
  fr_asset "$T/older" 0.0.1; cp "$T/older" "$T/$PREV"
  local data="$T/home/.local/share/lmp" staged
  # e2: cargo는 됐지만 다른 버전 → ~/.local/bin/lmp 그대로, lmp.prev도 그대로.
  fr_asset "$T/wrong" 9.9.8; fake_cargo "$T/wrong"
  run_lmp update --yes </dev/null
  expect_rc 1 || return 1
  expect_out "버전이 9.9.8입니다" || return 1
  cmp -s "$BIN" "$T/$LBIN" || fail "설치한 실행 파일(~/.local/bin/lmp)이 바뀜" || return 1
  cmp -s "$T/older" "$T/$PREV" || fail "실행 파일이 그대로인데 lmp.prev가 바뀜 (그 전 버전을 잃음)" || return 1
  ! grep -qF "바꾸기 전 실행 파일은" "$T/out" || fail "lmp.prev를 옮기지 않았는데 그렇다고 안내" || return 1
  [[ -z "$(find "$data" -name '.lmp.prev.lmp-tmp.*')" ]] || fail "임시 lmp.prev가 남음" || return 1
  # 교체 직전에 실패 (설치 폴더 쓰기 불가는 update_readonly): cargo 실패도 그대로.
  printf '#!/bin/sh\nexit 101\n' >"$T/fake/cargo"
  run_lmp update --yes </dev/null
  expect_rc 1 || return 1
  expect_out "지금 버전($CUR_VER)을 그대로 둡니다." || return 1
  cmp -s "$T/older" "$T/$PREV" || fail "cargo가 실패했는데 lmp.prev가 바뀜" || return 1
  [[ -z "$(find "$data" -name '.lmp.prev.lmp-tmp.*')" ]] || fail "임시 lmp.prev가 남음" || return 1
  # e3: cargo 도중 lmp가 신호로 끝남 (터미널 Ctrl-C처럼): lmp.prev 그대로, 임시 이름만 남는다.
  printf '#!/bin/sh\nkill -TERM $PPID; sleep 0.2; exit 130\n' >"$T/fake/cargo"
  run_lmp update --yes </dev/null
  [[ "$RC" == 143 ]] || fail "신호로 끝나지 않음 (시험 전제): rc $RC" || return 1
  cmp -s "$T/older" "$T/$PREV" || fail "신호로 끝났는데 lmp.prev가 바뀜" || return 1
  staged=$(find "$data" -name '.lmp.prev.lmp-tmp.*')
  [[ -n "$staged" ]] && cmp -s "$BIN" "$staged" || fail "써 둔 임시 lmp.prev가 없음 (시험 전제): $staged" || return 1
  # 1시간이 안 됐으면 지우지 않고, 지난 뒤에는 지운다.
  run_lmp update --check </dev/null
  expect_rc 0 || return 1
  [[ -e "$staged" ]] || fail "1시간이 안 된 임시 파일을 지움" || return 1
  touch -d '2 hours ago' "$staged"
  run_lmp update --check </dev/null
  expect_rc 0 || return 1
  expect_out "남긴 임시 파일 1개를 지웠습니다" || return 1
  [[ ! -e "$staged" ]] || fail "남은 임시 lmp.prev를 지우지 않음" || return 1
  cmp -s "$T/older" "$T/$PREV" || fail "정리가 lmp.prev를 건드림" || return 1
  # cargo가 되고 버전이 맞으면 교체 직전에 옮긴다.
  fake_cargo "$T/new"
  run_lmp update --yes </dev/null
  expect_rc 0 || return 1
  cmp -s "$T/new" "$T/$LBIN" && cmp -s "$BIN" "$T/$PREV" || fail "바꾼 뒤 lmp.prev가 바꾸기 전 실행 파일이 아님" || return 1
  no_tmp_left
}

# 표준 입력이 터미널이 아니고 --yes가 없으면 묻지 않고 바꾸지 않는다 (1).
t_update_noninteractive() {
  upd_case update_noninteractive || return 1
  fr_asset "$T/new" 9.9.9; fr_release 9.9.9 "$T/new"
  printf 'y\n' | lmp_env "$BIN" update >"$T/out" 2>"$T/err"; RC=$?
  expect_rc 1 || return 1
  expect_out "묻지 않음" || return 1
  expect_out "lmp update --yes" || return 1
  cmp -s "$BIN" "$T/$LBIN" || fail "바뀜"
}

# curl이 없으면 wget으로 (리다이렉트 검사 포함). 둘 다 없으면 안내.
t_update_wget() {
  command -v wget >/dev/null || { echo "  (wget 없음: 건너뜀)"; return 77; }
  upd_case update_wget || return 1
  fr_asset "$T/new" 9.9.9; fr_release 9.9.9 "$T/new"
  mkdir -p "$T/onlywget"; ln -s "$(command -v wget)" "$T/onlywget/wget"
  fr_route "$FR_ASSET" '{"status": 302, "location": "https://evil.example.com/lmp"}'
  TPATH="$T/onlywget" run_lmp update --yes </dev/null
  expect_rc 1 || return 1
  expect_out "허용하지 않는 주소입니다" || return 1
  fr_release 9.9.9 "$T/new"
  TPATH="$T/onlywget" run_lmp update --yes </dev/null
  expect_rc 0 || return 1
  cmp -s "$T/new" "$T/$LBIN" || fail "wget으로 바꾸지 못함" || return 1
  mkdir -p "$T/nonet"
  TPATH="$T/nonet" run_lmp update --check </dev/null
  expect_rc 1 || return 1
  expect_out "curl 또는 wget이 필요합니다"
}

# fake_gh <gh --version의 버전> <attestation verify 종료 코드> [verify 오류 문구]: 받은 인자는 GH_HOST와 함께 $T/gh.log에.
fake_gh() {
  cat >"$T/fake/gh" <<EOS
#!/bin/sh
echo "GH_HOST=\${GH_HOST-} \$*" >>"$T/gh.log"
case "\$1" in --version) echo "gh version $1 (2026-01-01)"; echo "https://github.com/cli/cli/releases/tag/v$1"; exit 0 ;; esac
case "\$1 \$2" in
  "attestation verify") /bin/cat "$T/gh.msg" >&2; exit $2 ;;
esac
exit 99
EOS
  chmod +x "$T/fake/gh"
  printf '%s\n' "${3:-Error: verification failed: no attestations}" >"$T/gh.msg"
  : >"$T/gh.log"
}

# 빌드 출처 증명 (D42 ⑤, D44 ①②, 가짜 gh): --repo + --cert-identity(release.yml@refs/tags/<태그>)로 묶고 호스트는 GH_HOST.
# gh auth status로 미리 판단하지 않는다. gh가 2.49보다 오래됐거나 명령·플래그를 모르면, 또는 인증 정보가 없으면(4)
# 말없이 건너뛴다 (D62: 확인에 성공해도 알리지 않음). 그 밖의 실패(만료된 토큰 등)는 멈추고 gh auth login·
# --skip-attestation을 안내한다. --skip-attestation이면 gh를 부르지 않고, sha256은 그래도 확인한다.
t_update_attestation() {
  upd_case update_attestation || return 1
  mkdir -p "$T/tmp"; EXTRA+=("TMPDIR=$T/tmp")
  fr_asset "$T/new" 9.9.9; fr_release 9.9.9 "$T/new"
  local id="https://github.com/kost0806/let-me-prompt/.github/workflows/release.yml@refs/tags/v9.9.9"
  # 만료된 토큰 (API 401, 종료 코드 1): 멈춘다.
  fake_gh 2.89.0 1 "Error: failed to fetch attestations from kost0806/let-me-prompt: HTTP 401: Bad credentials"
  run_lmp update --yes </dev/null
  expect_rc 1 || return 1
  expect_out "업데이트 실패: 빌드 출처 증명을 확인하지 못했습니다: Error: failed to fetch attestations from kost0806/let-me-prompt: HTTP 401: Bad credentials" || return 1
  expect_out "  명령: gh attestation verify lmp-x86_64-linux --repo kost0806/let-me-prompt --cert-identity $id" || return 1
  expect_out "gh auth login" || return 1
  expect_out "lmp update --skip-attestation" || return 1
  cmp -s "$BIN" "$T/$LBIN" || fail "증명 실패인데 바꿈" || return 1
  [[ ! -e "$T/$PREV" ]] || fail "lmp.prev를 만듦" || return 1
  no_tmp_left || return 1
  [[ -z "$(ls -A "$T/tmp")" ]] || fail "TMPDIR에 남음: $(ls -A "$T/tmp")" || return 1
  grep -qxF "GH_HOST= --version" "$T/gh.log" || fail "gh --version: $(cat "$T/gh.log")" || return 1
  sed -E "s#^(GH_HOST=[^ ]* attestation verify )$T/tmp/lmp-update\.[0-9]+\.[0-9]+\.[0-9]+/#\1TMP/#" "$T/gh.log" \
    | grep -qxF "GH_HOST=github.com attestation verify TMP/lmp-x86_64-linux --repo kost0806/let-me-prompt --cert-identity $id" \
    || fail "gh verify 인자: $(cat "$T/gh.log")" || return 1
  ! grep -qE " auth |--hostname|--signer-workflow|--source-ref" "$T/gh.log" || fail "2.49에 없는 인자·auth status: $(cat "$T/gh.log")" || return 1
  [[ "$(wc -l <"$T/gh.log")" == 2 ]] || fail "gh 호출: $(cat "$T/gh.log")" || return 1
  # 다른 워크플로·태그의 증명 등 그 밖의 실패도 멈춘다.
  fake_gh 2.89.0 1 "Error: verifying with issuer \"sigstore.dev\": no matching certificate identity"
  run_lmp update --yes </dev/null
  expect_rc 1 || return 1
  expect_out "no matching certificate identity" || return 1
  cmp -s "$BIN" "$T/$LBIN" || fail "증명 실패인데 바꿈" || return 1
  # 인증 정보가 아예 없음 (gh 종료 코드 4): 말없이 건너뛰고 바꾼다.
  fake_gh 2.89.0 4 "To get started with GitHub CLI, please run:  gh auth login"
  run_lmp update --yes </dev/null
  expect_rc 0 || return 1
  no_attestation_note || return 1
  cmp -s "$T/new" "$T/$LBIN" || fail "건너뛰고 바꾸지 않음" || return 1
  # 2.49보다 오래된 gh: verify를 부르지 않고 건너뛴다 (sha256은 확인).
  cp "$BIN" "$T/$LBIN"; fake_gh 2.45.0 1
  run_lmp update --yes </dev/null
  expect_rc 0 || return 1
  no_attestation_note || return 1
  ! grep -q "attestation" "$T/gh.log" || fail "오래된 gh로 verify를 부름: $(cat "$T/gh.log")" || return 1
  cmp -s "$T/new" "$T/$LBIN" || fail "건너뛰고 바꾸지 않음" || return 1
  # 버전을 모르는 gh(개발 빌드)가 플래그·명령을 모름: 건너뛴다 (리뷰 재검토 e4).
  local msg
  for msg in "unknown flag: --cert-identity" 'unknown command "attestation" for "gh"'; do
    cp "$BIN" "$T/$LBIN"; fake_gh DEV 1 "$msg"
    run_lmp update --yes </dev/null
    expect_rc 0 || return 1
    no_attestation_note || return 1
    grep -q "attestation verify" "$T/gh.log" || fail "버전을 모르는데 verify를 부르지 않음" || return 1
    cmp -s "$T/new" "$T/$LBIN" || fail "$msg: 건너뛰고 바꾸지 않음" || return 1
  done
  # --skip-attestation: 실패하는 gh도 부르지 않고 바꾼다.
  cp "$BIN" "$T/$LBIN"; fake_gh 2.89.0 1
  run_lmp update --yes --skip-attestation </dev/null
  expect_rc 0 || return 1
  no_attestation_note || return 1
  [[ ! -s "$T/gh.log" ]] || fail "gh를 부름: $(cat "$T/gh.log")" || return 1
  cmp -s "$T/new" "$T/$LBIN" || fail "--skip-attestation인데 바꾸지 않음" || return 1
  # --skip-attestation이어도 sha256은 확인한다.
  cp "$BIN" "$T/$LBIN"
  printf '%064d  lmp-x86_64-linux\n' 0 >"$T/srv/asset.sha256"
  run_lmp update --yes --skip-attestation </dev/null
  expect_rc 1 || return 1
  expect_out "sha256이 맞지 않습니다" || return 1
  cmp -s "$BIN" "$T/$LBIN" || fail "sha256이 틀렸는데 바꿈" || return 1
  # 확인 성공 (2.49 그대로도).
  fr_release 9.9.9 "$T/new"; fake_gh 2.49.0 0
  run_lmp update --yes </dev/null
  expect_rc 0 || return 1
  grep -qF "attestation verify" "$T/gh.log" || fail "확인하지 않음: $(cat "$T/gh.log")" || return 1
  no_attestation_note || return 1
  cmp -s "$T/new" "$T/$LBIN" || fail "바꾸지 않음" || return 1
  [[ -z "$(ls -A "$T/tmp")" ]] || fail "TMPDIR에 남음: $(ls -A "$T/tmp")"
}

# D42 ④ (리뷰 L5): 자산 주소는 이 저장소·이 태그의 것과 정확히 같아야 한다. 시험 모드에서는 같은 경로 모양의
# loopback 주소와 비교한다. 틀리면 받지도 않는다 (실행 파일·sha256 모두).
t_update_asset_url() {
  upd_case update_asset_url || return 1
  fr_asset "$T/new" 9.9.9
  local bad
  for bad in "/attacker/x/releases/download/v9.9.9/lmp-x86_64-linux" \
             "/kost0806/let-me-prompt/releases/download/v9.9.8/lmp-x86_64-linux" \
             "/kost0806/let-me-prompt/releases/download/v9.9.9/lmp-x86_64-linux.exe"; do
    fr_release 9.9.9 "$T/new" "" "$FR_URL$bad"
    fr_route "$bad" '{"file": "asset"}'
    run_lmp update --yes </dev/null
    expect_rc 1 || return 1
    expect_out "릴리스의 lmp-x86_64-linux 주소가 이 저장소·태그의 것이 아닙니다: $FR_URL$bad" || return 1
    [[ "$(fr_requests "$bad")" == 0 && "$(fr_requests "$FR_SHA")" == 0 ]] || fail "받기까지 함 ($bad)" || return 1
    cmp -s "$BIN" "$T/$LBIN" || fail "바뀜 ($bad)" || return 1
  done
  # 다른 호스트(허용 목록 안이어도)를 가리키는 실행 파일 주소.
  fr_release 9.9.9 "$T/new" "" "https://github.com/kost0806/let-me-prompt/releases/download/v9.9.9/lmp-x86_64-linux"
  run_lmp update --yes </dev/null
  expect_rc 1 || return 1
  expect_out "주소가 이 저장소·태그의 것이 아닙니다" || return 1
  # sha256 주소가 다름: 실행 파일도 받지 않는다.
  fr_release 9.9.9 "$T/new" "" "" "$FR_URL/attacker/x/releases/download/v9.9.9/lmp-x86_64-linux.sha256"
  run_lmp update --yes </dev/null
  expect_rc 1 || return 1
  expect_out "릴리스의 lmp-x86_64-linux.sha256 주소가 이 저장소·태그의 것이 아닙니다" || return 1
  [[ "$(fr_requests "$FR_ASSET")" == 0 ]] || fail "sha256 주소가 틀렸는데 실행 파일을 받음" || return 1
  # 맞는 주소면 바꾼다.
  fr_release 9.9.9 "$T/new"
  run_lmp update --yes </dev/null
  expect_rc 0 || return 1
  cmp -s "$T/new" "$T/$LBIN" || fail "맞는 주소인데 바꾸지 않음"
}

# upd_tools: 시험할 HTTP 도구 PATH 목록(UPD_TOOLS). curl(upd_case의 $T/sys)과, 있으면 wget만 있는 폴더.
upd_tools() {
  UPD_TOOLS=("$T/sys")
  if command -v wget >/dev/null; then
    mkdir -p "$T/onlywget"; ln -sf "$(command -v wget)" "$T/onlywget/wget"
    UPD_TOOLS+=("$T/onlywget")
  fi
}

# 서버가 stream_mb 경로로 실제로 보낸 바이트 수 (아직 보내지 않았으면 0).
sent_bytes() { local n; n=$(cat "$T/srv/sent.log" 2>/dev/null); echo "${n:-0}"; }

# D42 ① (리뷰 M1): 받는 크기 한도는 받는 도중에 적용한다 (curl·wget 모두). 확인 응답(JSON)은 2MiB, 실행 파일은
# API가 알린 크기까지. 서버가 Content-Length 없이 200MiB를 보내도 lmp는 한도를 넘자마자 도구를 끝낸다
# (서버가 실제로 보낸 양이 32MiB보다 적은지로 확인: 끝까지 받으면 200MiB). 알린 크기와 받은 크기가 다르면 거절.
t_update_size() {
  upd_case update_size || return 1
  upd_tools
  fr_asset "$T/new" 9.9.9
  local size tp name max=$((32 << 20))
  size=$(stat -c %s "$T/new")
  for tp in "${UPD_TOOLS[@]}"; do
    name=$(ls "$tp")
    # 확인 응답이 끝없이 큼.
    fr_release 9.9.9 "$T/new"; fr_route /latest '{"stream_mb": 200}'; : >"$T/srv/sent.log"
    TPATH="$T/fake:$tp" run_lmp update --check </dev/null
    expect_rc 1 || return 1
    expect_out "응답이 너무 큽니다 (한도 2097152바이트)" || return 1
    (( $(sent_bytes) < max )) || fail "$name: 확인 응답을 끝까지 받음 ($(sent_bytes)바이트)" || return 1
    # 실행 파일이 알린 크기보다 큼 (Content-Length 없음).
    fr_release 9.9.9 "$T/new"; fr_route "$FR_ASSET" '{"stream_mb": 200}'; : >"$T/srv/sent.log"
    TPATH="$T/fake:$tp" run_lmp update --yes </dev/null
    expect_rc 1 || return 1
    expect_out "응답이 너무 큽니다 (한도 ${size}바이트)" || return 1
    (( $(sent_bytes) < max )) || fail "$name: 실행 파일을 끝까지 받음 ($(sent_bytes)바이트)" || return 1
    cmp -s "$BIN" "$T/$LBIN" || fail "$name: 바뀜" || return 1
    # 알린 크기(작음)보다 큰 파일 (Content-Length 있음).
    fr_release 9.9.9 "$T/new" 100
    TPATH="$T/fake:$tp" run_lmp update --yes </dev/null
    expect_rc 1 || return 1
    expect_out "응답이 너무 큽니다 (한도 100바이트)" || return 1
    # 알린 크기보다 작게 옴 (완전한 응답).
    fr_release 9.9.9 "$T/new" $((size + 10))
    TPATH="$T/fake:$tp" run_lmp update --yes </dev/null
    expect_rc 1 || return 1
    expect_out "받은 크기가 다릅니다 (${size}바이트, 릴리스 $((size + 10))바이트)" || return 1
    cmp -s "$BIN" "$T/$LBIN" || fail "$name: 바뀜" || return 1
    [[ ! -e "$T/$PREV" ]] || fail "$name: lmp.prev를 만듦" || return 1
    no_tmp_left || return 1
  done
}

# 잘린 응답(알린 Content-Length보다 짧게 끊김)은 curl·wget 모두 오류 (리뷰 L2: wget은 종료 코드로 안다).
# 확인 응답은 잘린 앞부분만으로도 올바른 JSON이 되게 해서, 도구가 잘림을 알리지 않으면 통과해 버리는 경우를 잡는다.
t_update_truncated() {
  upd_case update_truncated || return 1
  upd_tools
  fr_asset "$T/new" 9.9.9
  local tp name n
  for tp in "${UPD_TOOLS[@]}"; do
    name=$(ls "$tp")
    fr_release 9.9.9 "$T/new"
    n=$(stat -c %s "$T/srv/latest.json")
    head -c 4000 /dev/zero | tr '\0' ' ' >>"$T/srv/latest.json"
    fr_route /latest "{\"file\": \"latest.json\", \"truncate\": $n}"
    TPATH="$T/fake:$tp" run_lmp update --check </dev/null
    expect_rc 1 || return 1
    expect_out "  GitHub API: $name:" || return 1
    fr_release 9.9.9 "$T/new"
    fr_route "$FR_ASSET" '{"file": "asset", "truncate": 100}'
    TPATH="$T/fake:$tp" run_lmp update --yes </dev/null
    expect_rc 1 || return 1
    expect_out "업데이트 실패: 실행 파일을 받지 못했습니다: $name:" || return 1
    expect_out "  주소: $FR_URL$FR_ASSET" || return 1
    cmp -s "$BIN" "$T/$LBIN" || fail "$name: 바뀜" || return 1
  done
}

# D56: GitHub API가 오류 상태 코드(요청 한도의 403·429)로 답하면 API를 쓰지 않는 github.com 주소
# (…/releases/latest → …/releases/tag/<태그>)로 확인하고, 자산은 태그로 만든 주소에서 받아 sha256으로 확인한다 (curl·wget 모두).
# 서버가 답하지 않은 실패(잘린 응답)와 공개 릴리스 없음(404)은 github.com으로 가지 않는다.
# D62: github.com으로 확인에 성공하면 API가 실패한 것은 알리지 않고, 둘 다 실패하면 곳마다 응답·주소와 요청 한도 안내를 쓴다.
t_update_rate_limit() {
  upd_case update_rate_limit || return 1
  upd_tools
  fr_asset "$T/new" 9.9.9
  local tp name rel api
  for tp in "${UPD_TOOLS[@]}"; do
    name=$(ls "$tp")
    fr_release 9.9.9 "$T/new"; fr_rate_limit; : >"$T/srv/requests.log"
    rel="$FR_URL/kost0806/let-me-prompt/releases"
    TPATH="$T/fake:$tp" run_lmp update --check </dev/null
    expect_rc 0 || return 1
    expect_out "새 버전이 있습니다: 9.9.9" || return 1
    ! grep -qE "GitHub API|요청 한도|github\.com" "$T/out" || fail "$name: 확인에 성공했는데 API 실패를 알림" || return 1
    [[ "$(fr_requests /latest)" == 1 && "$(fr_requests "$FR_WEB")" == 1 && "$(fr_requests "$FR_ASSET")" == 0 ]] \
      || fail "$name: 요청 API $(fr_requests /latest), github.com $(fr_requests "$FR_WEB"), 실행 파일 $(fr_requests "$FR_ASSET")" || return 1
    grep -qF "GET $FR_WEB ua=lmp/$CUR_VER accept=text/html" "$T/srv/requests.log" \
      || fail "$name: 요청 머리글: $(cat "$T/srv/requests.log")" || return 1
    # 바꾸기: 태그로 만든 자산 주소, sha256 확인.
    TPATH="$T/fake:$tp" run_lmp update --yes </dev/null
    expect_rc 0 || return 1
    expect_success || return 1
    cmp -s "$T/new" "$T/$LBIN" || fail "$name: 바꾸지 않음" || return 1
    cp "$BIN" "$T/$LBIN"; rm -f "$T/$PREV"
    # 429도 같고, github.com으로 확인해도 sha256이 다르면 바꾸지 않는다.
    fr_rate_limit 429
    echo "0000000000000000000000000000000000000000000000000000000000000000  lmp-x86_64-linux" >"$T/srv/asset.sha256"
    TPATH="$T/fake:$tp" run_lmp update --yes </dev/null
    expect_rc 1 || return 1
    expect_out "업데이트 실패: sha256이 맞지 않습니다" || return 1
    ! grep -qF "요청 한도" "$T/out" || fail "$name: 확인에 성공했는데 요청 한도를 알림" || return 1
    cmp -s "$BIN" "$T/$LBIN" || fail "$name: sha256이 다른데 바꿈" || return 1
    # 공개 릴리스 없음: github.com이 릴리스 목록으로 넘겨 준다.
    fr_release 9.9.9 "$T/new"; fr_rate_limit
    fr_route "$FR_WEB" "{\"status\": 302, \"location\": \"$rel\"}"
    TPATH="$T/fake:$tp" run_lmp update --check </dev/null
    expect_rc 1 || return 1
    expect_out "공개된 릴리스가 아직 없습니다" || return 1
    # 다른 저장소의 태그로 넘겨 주면 받지 않는다.
    fr_route "$FR_WEB" "{\"status\": 302, \"location\": \"$FR_URL/attacker/x/releases/tag/v9.9.9\"}"
    : >"$T/srv/requests.log"
    TPATH="$T/fake:$tp" run_lmp update --yes </dev/null
    expect_rc 1 || return 1
    expect_out "최신 릴리스 주소가 이 저장소의 태그가 아닙니다: $FR_URL/attacker/x/releases/tag/v9.9.9" || return 1
    [[ "$(fr_requests "$FR_ASSET")" == 0 ]] || fail "$name: 받기까지 함" || return 1
    # github.com 주소로도 안 되면 둘 다 알린다.
    fr_route "$FR_WEB" '{"status": 404}'
    TPATH="$T/fake:$tp" run_lmp update --check </dev/null
    expect_rc 1 || return 1
    expect_lines "  최신 버전 확인 중… 실패" \
      "업데이트 확인 실패: 최신 버전을 확인하지 못했습니다" \
      "  GitHub API: 서버 응답 403" \
      "    $FR_URL/latest" \
      "    요청 한도에 걸렸을 수 있습니다. 인증 없는 요청은 IP마다 시간당 60번이라 프록시·회사망처럼" \
      "    여럿이 한 IP를 쓰면 금방 넘습니다. 한 시간 안에 풀리니 잠시 뒤 다시 실행하세요." \
      "  github.com: 서버 응답 404" \
      "    $FR_URL$FR_WEB" || return 1
    ! grep -qF "그대로 둡니다" "$T/out" || fail "$name: 확인만 했는데 그대로 둔다고 함" || return 1
    TPATH="$T/fake:$tp" run_lmp update --yes </dev/null
    expect_rc 1 || return 1
    expect_out "업데이트 실패: 최신 버전을 확인하지 못했습니다" || return 1
    expect_out "지금 버전($CUR_VER)을 그대로 둡니다." || return 1
    # API가 답하지 않은 실패(잘린 응답)와 404(공개 릴리스 없음)는 github.com으로 가지 않는다.
    fr_release 9.9.9 "$T/new"; fr_route /latest '{"file": "latest.json", "truncate": 10}'; : >"$T/srv/requests.log"
    TPATH="$T/fake:$tp" run_lmp update --check </dev/null
    expect_rc 1 || return 1
    expect_out "  GitHub API: $name:" || return 1
    ! grep -qF "github.com:" "$T/out" || fail "$name: 답하지 않은 실패인데 github.com으로 감" || return 1
    fr_route /latest '{"status": 404}'
    TPATH="$T/fake:$tp" run_lmp update --check </dev/null
    expect_rc 1 || return 1
    expect_out "공개된 릴리스가 아직 없습니다" || return 1
    [[ "$(fr_requests "$FR_WEB")" == 0 ]] || fail "$name: 답하지 않은 실패·404인데 github.com으로 감" || return 1
  done
}

# 설치 폴더에 쓸 수 없으면 바꾸지 않는다 (임시 파일·lmp.prev 없음, 1). cargo 방식은 cargo 쪽이 이미 바뀌었으니 그렇게 알린다.
# root는 권한을 무시하므로 nobody로 실행한다.
t_update_readonly() {
  upd_case update_readonly || return 1
  fr_asset "$T/new" 9.9.9; fr_release 9.9.9 "$T/new"
  local as=""
  if [[ "$(id -u)" = 0 ]]; then
    command -v setpriv >/dev/null || { echo "  (setpriv 없음: 건너뜀)"; return 77; }
    chmod 755 "$WORK"; chown -R 65534:65534 "$T"; chown 0:0 "$T/home/.local/bin"; chmod 755 "$T/home/.local/bin"
    as="setpriv --reuid=65534 --regid=65534 --clear-groups"
  else
    chmod 555 "$T/home/.local/bin"
  fi
  TEXEC="$as" run_lmp update --yes </dev/null
  # 폴더 권한을 되돌리기 전에 두 번 다 실행하고, 확인은 뒤에서 (중간에 끝나도 정리할 수 있게).
  local rc1=$RC prev1=no same1=no
  cp "$T/out" "$T/out1"
  [[ -e "$T/$PREV" ]] && prev1=yes
  cmp -s "$BIN" "$T/$LBIN" && same1=yes
  # cargo 방식: cargo 쪽은 바뀌고 설치한 lmp만 그대로.
  sed -i 's/^method = .*/method = "cargo"/' "$T/$REC"
  fake_cargo "$T/new"; chmod 666 "$T/cargo.log"
  TEXEC="$as" run_lmp update --yes </dev/null
  chmod 755 "$T/home/.local/bin"
  [[ "$rc1" == 1 ]] || { fail "종료 코드 기대 1, 실제 $rc1"; sed 's/^/    | /' "$T/out1"; return 1; }
  grep -qF "임시 파일을 만들지 못했습니다" "$T/out1" && grep -qF "지금 버전($CUR_VER)을 그대로 둡니다." "$T/out1" \
    || { fail "release 방식 출력"; sed 's/^/    | /' "$T/out1"; return 1; }
  [[ "$same1" == yes ]] || fail "release 방식이 바꿈" || return 1
  [[ "$prev1" == no ]] || fail "release 방식이 lmp.prev를 만듦" || return 1
  expect_rc 1 || return 1
  expect_out "는 새 버전 9.9.9로 바뀌었고" || return 1
  ! grep -qF "그대로 둡니다" "$T/out" || fail "cargo가 바꿨는데 그대로 둔다고 함" || return 1
  cmp -s "$T/new" "$T/home/.cargo/bin/lmp" || fail "cargo 쪽이 새 것이 아님" || return 1
  cmp -s "$BIN" "$T/$LBIN" || fail "설치한 lmp가 바뀜" || return 1
  no_tmp_left
}

# D42 ⑥ (리뷰 L8), D44 ③⑥: ~/.local/bin/lmp가 다른 도구(stow 등)가 만든 링크면 업데이트·되돌리기는 건드리지 않고 1.
# 묻기 전에(받기 전에) 거절하고, --check는 그 설치를 lmp update로 바꿀 수 없다고 알린다 (0).
# cargo가 설치한 그 lmp를 가리키는 링크는 업데이트(cargo)도 되돌리기도 그 대상 자리에서 바꾸고 링크는 그대로 둔다.
t_update_symlink() {
  upd_case update_symlink || return 1
  fr_asset "$T/new" 9.9.9; fr_release 9.9.9 "$T/new"
  mkdir -p "$T/dotfiles"; mv "$T/$LBIN" "$T/dotfiles/lmp"; ln -s "$T/dotfiles/lmp" "$T/$LBIN"
  run_lmp update --yes </dev/null
  expect_rc 1 || return 1
  expect_out "다른 곳을 가리키는 링크입니다 (→ $T/dotfiles/lmp)" || return 1
  expect_out "stow" || return 1
  [[ -L "$T/$LBIN" && "$(readlink "$T/$LBIN")" == "$T/dotfiles/lmp" ]] || fail "링크가 바뀜" || return 1
  cmp -s "$BIN" "$T/dotfiles/lmp" || fail "링크 대상이 바뀜" || return 1
  [[ "$(fr_requests "$FR_ASSET")" == 0 && "$(fr_requests /latest)" == 0 ]] || fail "확인·받기까지 함" || return 1
  [[ ! -e "$T/$PREV" ]] || fail "lmp.prev를 만듦" || return 1
  # 묻기 전에 거절한다 (--yes 없이: 묻지 않음 안내가 아니라 링크 안내).
  run_lmp update </dev/null
  expect_rc 1 || return 1
  expect_out "다른 곳을 가리키는 링크입니다" || return 1
  ! grep -qF "업데이트할까요" "$T/out" && ! grep -qF "묻지 않고 업데이트하려면" "$T/out" || fail "링크인데 물음" || return 1
  # --check: 새 버전은 알리되 lmp update로 바꿀 수 없다고 한다.
  run_lmp update --check </dev/null
  expect_rc 0 || return 1
  expect_out "새 버전이 있습니다: 9.9.9" || return 1
  expect_out "이 설치는 lmp update로 업데이트할 수 없습니다: ~/.local/bin/lmp가 다른 곳을 가리키는 링크입니다" || return 1
  ! grep -qF "업데이트하려면: lmp update" "$T/out" || fail "--check가 lmp update로 업데이트하라고 함" || return 1
  cp "$T/new" "$T/$PREV"
  run_lmp update --rollback --yes </dev/null
  expect_rc 1 || return 1
  expect_out "다른 곳을 가리키는 링크입니다" || return 1
  [[ -L "$T/$LBIN" ]] && cmp -s "$BIN" "$T/dotfiles/lmp" || fail "되돌리기가 링크를 바꿈" || return 1
  mv "$T/$PREV" "$T/prev.moved"
  # cargo 방식, cargo와 상관없는 링크: cargo를 실행하지도 않는다.
  sed -i 's/^method = .*/method = "cargo"/' "$T/$REC"
  fake_cargo "$T/new"
  run_lmp update --yes </dev/null
  expect_rc 1 || return 1
  expect_out "다른 곳을 가리키는 링크입니다" || return 1
  [[ ! -s "$T/cargo.log" ]] || fail "cargo를 실행함" || return 1
  # cargo가 설치한 lmp를 가리키는 링크.
  mkdir -p "$T/home/.cargo/bin"; cp "$BIN" "$T/home/.cargo/bin/lmp"; crates_toml "$T/home/.cargo"
  ln -sfn "$T/home/.cargo/bin/lmp" "$T/$LBIN"
  run_lmp update --yes </dev/null
  expect_rc 0 || return 1
  expect_out "되돌리려면: lmp update --rollback" || return 1
  [[ -L "$T/$LBIN" && "$(readlink "$T/$LBIN")" == "$T/home/.cargo/bin/lmp" ]] || fail "cargo 링크가 바뀜" || return 1
  cmp -s "$T/new" "$T/home/.cargo/bin/lmp" || fail "cargo 쪽이 새 것이 아님" || return 1
  cmp -s "$BIN" "$T/$PREV" || fail "cargo가 덮어쓰기 전 실행 파일이 lmp.prev에 없음 (D42 ⑦)" || return 1
  # 안내대로 되돌린다 (D44 ③): 링크 대상 자리에서 바꾸고 링크는 그대로, lmp.prev는 되돌리기 전 것.
  run_lmp update --rollback --yes </dev/null
  expect_rc 0 || return 1
  expect_out "되돌리기 성공: 9.9.9 → $CUR_VER" || return 1
  [[ -L "$T/$LBIN" && "$(readlink "$T/$LBIN")" == "$T/home/.cargo/bin/lmp" ]] || fail "되돌리기가 cargo 링크를 바꿈" || return 1
  cmp -s "$BIN" "$T/home/.cargo/bin/lmp" || fail "cargo 쪽을 되돌리지 않음" || return 1
  cmp -s "$T/new" "$T/$PREV" || fail "되돌리기 전 실행 파일이 lmp.prev에 없음" || return 1
  [[ -z "$(find "$T/home" -name '*.lmp-tmp.*')" ]] || fail "임시 파일 남음: $(find "$T/home" -name '*.lmp-tmp.*')"
}

# D42 ⑧ (리뷰 L6): 바꾼 뒤에도 설치 기록의 방식은 그대로. 새 실행 파일의 --install --refresh가 방식을 cargo로 적어도
# (릴리스 빌드에 표시가 빠진 경우) release로 고쳐 둔다. 되돌린 실행 파일(이 빌드)의 --refresh도 기록의 방식을 지킨다.
t_update_keep_method() {
  upd_case update_keep_method || return 1
  cat >"$T/new" <<'EOF'
#!/bin/sh
# StartupWMClass=lmp (시험용 가짜: --refresh가 방식 cargo를 적는다)
case "$1" in
  --version) echo "lmp 9.9.9" ;;
  --install) printf 'method = "cargo"\nversion = "9.9.9"\n' >"$HOME/.local/share/lmp/install.toml"; echo "갱신"; echo "  설치 기록: 방식 cargo" ;;
esac
EOF
  chmod 755 "$T/new"; fr_release 9.9.9 "$T/new"
  run_lmp update --yes </dev/null
  expect_rc 0 || return 1
  ! grep -qF "설치 기록" "$T/out" || fail "새 실행 파일의 갱신 출력·설치 기록 경로를 보여 줌 (D62)" || return 1
  grep -qx 'method = "release"  # release | cargo' "$T/$REC" && grep -qx 'version = "9.9.9"' "$T/$REC" \
    || fail "기록: $(cat "$T/$REC")" || return 1
  run_lmp update --rollback --yes </dev/null
  expect_rc 0 || return 1
  grep -qx 'method = "release"  # release | cargo' "$T/$REC" && grep -qx "version = \"$CUR_VER\"" "$T/$REC" \
    || fail "되돌린 뒤 기록: $(cat "$T/$REC")" || return 1
  # 이 빌드의 --refresh 자체가 기록의 방식을 지킨다 (lmp update가 고쳐 쓰지 않아도).
  run_lmp --install --refresh </dev/null; expect_rc 0 || return 1
  grep -qx 'method = "release"  # release | cargo' "$T/$REC" || fail "이 빌드의 --refresh가 방식을 바꿈: $(cat "$T/$REC")"
}

# D42 ③ (리뷰 L3), D44 ⑤: Ctrl-C 등 신호로 끝난 lmp update가 남긴 임시 파일(설치 폴더의 .lmp.lmp-tmp.<pid>.<n>,
# $TMPDIR/lmp-update.<pid>.<ms>.<n> 0700 폴더)은 다음 실행이 지운다: 만든 프로세스가 끝났고, 내 것이고, 1시간이 지난 것만.
# 확인 중이던 자식(받은 실행 파일의 --version)도 lmp와 함께 끝난다.
t_update_interrupted() {
  upd_case update_interrupted || return 1
  mkdir -p "$T/tmp"; EXTRA+=("TMPDIR=$T/tmp")
  cat >"$T/new" <<'EOF'
#!/bin/sh
# StartupWMClass=lmp (시험용 가짜: --version에서 멈춘다)
case "$1" in --version) echo $$ >"$HOME/version-pid.tmp"; /bin/mv "$HOME/version-pid.tmp" "$HOME/version-pid"; exec /bin/sleep 60 ;; esac
EOF
  chmod 755 "$T/new"; fr_release 9.9.9 "$T/new"
  TEXEC="exec" lmp_env "$BIN" update --yes </dev/null >"$T/out" 2>"$T/err" &
  local pid=$! _ child tmpf f
  for _ in $(seq 200); do [[ -s "$T/home/version-pid" ]] && break; sleep 0.05; done
  child=$(cat "$T/home/version-pid" 2>/dev/null)
  [[ -n "$child" ]] || { kill "$pid"; fail "--version 단계에 오지 않음: $(cat "$T/out")"; return 1; }
  tmpf=""
  for f in "$T/home/.local/bin/.lmp.lmp-tmp.$pid".*; do [[ -f "$f" ]] && tmpf=$f; done
  [[ -n "$tmpf" ]] || { kill "$pid"; fail "교체용 임시 파일이 없음 (시험 전제)"; return 1; }
  # Ctrl-C처럼 신호로 끝낸다. 비대화형 셸의 백그라운드 작업은 SIGINT를 무시한 채 시작하므로, 기본 동작이 같은 SIGTERM.
  kill -TERM "$pid"; wait "$pid"
  for _ in $(seq 20); do running "$child" || break; sleep 0.05; done
  ! running "$child" || { kill "$child"; fail "lmp가 끝났는데 자식(--version)이 남음"; return 1; }
  [[ -e "$tmpf" ]] || fail "신호로 끝났는데 임시 파일이 없음 (시험 전제)" || return 1
  # 끝난 pid의 임시 폴더, 살아 있는 pid(이 시험 셸)의 것, 0700이 아닌 것, 모양이 다른 것.
  mkdir -m 700 "$T/tmp/lmp-update.$pid.1.0" "$T/tmp/lmp-update.$$.1.0" "$T/tmp/lmp-update.$pid.1"
  mkdir -m 755 "$T/tmp/lmp-update.$pid.1.1"
  # 1시간이 안 됐으면 (HOME을 공유하는 다른 컴퓨터에서 진행 중일 수 있음) 아무것도 지우지 않는다.
  run_lmp update --check </dev/null
  expect_rc 0 || return 1
  ! grep -qF "임시 파일" "$T/out" || fail "1시간이 안 된 것을 지움: $(cat "$T/out")" || return 1
  [[ -e "$tmpf" && -d "$T/tmp/lmp-update.$pid.1.0" ]] || fail "1시간이 안 된 임시 파일을 지움" || return 1
  touch -d '2 hours ago' "$tmpf" "$T/tmp"/lmp-update.*
  run_lmp update --check </dev/null
  expect_rc 0 || return 1
  expect_out "남긴 임시 파일 2개를 지웠습니다" || return 1
  [[ ! -e "$tmpf" && ! -e "$T/tmp/lmp-update.$pid.1.0" ]] || fail "남은 임시 파일을 지우지 않음" || return 1
  [[ -d "$T/tmp/lmp-update.$$.1.0" ]] || fail "살아 있는 프로세스의 임시 폴더를 지움" || return 1
  [[ -d "$T/tmp/lmp-update.$pid.1.1" && -d "$T/tmp/lmp-update.$pid.1" ]] || fail "모양·권한이 다른 것을 지움"
}

ALL=(install_yes install_twice noninteractive interactive no_shell_no_gnome gnome_paths zsh_fish_xdg
  shell_rc_symlink foreign_binary shell_upgrade gui_link_other refresh_gui_link uninstall purge help_version
  fallback_exec fallback_vi fallback_loop headless_modes
  headless_install
  install_record update_latest update_replace update_sha_mismatch update_version_fail update_no_release update_redirect
  update_rollback update_foreign update_d37 update_cargo update_noninteractive update_wget update_attestation
  update_cargo_inplace update_cargo_prev update_asset_url update_size update_truncated update_rate_limit update_readonly update_symlink update_keep_method
  update_interrupted)

CASES=("$@")
[[ ${#CASES[@]} -eq 0 ]] && CASES=("${ALL[@]}")

SKIP=0
for c in "${CASES[@]}"; do
  out=$("t_$c" 2>&1); rc=$?
  fr_stop_all
  if [[ $rc -eq 0 ]]; then
    PASS=$((PASS + 1)); echo "ok   $c"
    [[ -n "$out" ]] && echo "$out"
  elif [[ $rc -eq 77 ]]; then
    SKIP=$((SKIP + 1)); echo "skip $c"; [[ -n "$out" ]] && echo "$out"
  else
    FAIL=$((FAIL + 1)); FAILED+=("$c"); echo "FAIL $c"; [[ -n "$out" ]] && echo "$out"
  fi
done

echo
echo "통과 $PASS, 실패 $FAIL, 건너뜀 $SKIP"
[[ $FAIL -eq 0 ]] || { echo "실패: ${FAILED[*]}"; exit 1; }
