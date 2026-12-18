Let Me Prompt(`lmp`) {{tag}}: Claude Code에서 편집하는 동안 대화 화면이 사라지던 문제를 고친 버전입니다.

v0.1.0·v0.1.1에서는 `lmp update`로 올린 뒤 **`lmp --install`을 한 번 더 실행**하세요 (셸 설정의 `VISUAL` 줄을 바꿉니다).

## 고친 것
- **Claude Code에서 `Ctrl+G` 동안 화면이 비던 문제**: Claude Code는 에디터 이름을 보고 GUI 에디터인지 정하는데,
  `lmp`는 터미널 에디터로 보여 창을 닫을 때까지 대화 화면을 지웠습니다. 이제 `lmp --install`이 `lmp`를 가리키는 링크
  `~/.local/bin/lmp-notepad`를 만들고, 셸 설정 줄은 화면이 있을 때 `VISUAL`을 그 링크로 둡니다. VS Code처럼 대화가 그대로 보이고
  입력창 자리에 `Save and close the editor to continue…`가 뜹니다. SSH처럼 화면이 없으면 예전처럼 `lmp`라서 대체 에디터(`vi`)가
  그대로 동작합니다. Codex와 git은 이름과 상관없이 전과 같습니다.
- `lmp update`는 링크를 만들고, 셸 설정에 예전 줄이 있으면 `lmp --install`을 다시 실행하라고 알립니다 (셸 설정은 직접 바꾸지 않음).
  `lmp --install`은 예전 줄을 같은 질문으로 그 자리에서 바꾸고, 표식 사이를 직접 고쳤으면 건드리지 않습니다.
- 셸 설정을 직접 관리하면 줄을 이렇게 바꾸세요 (fish는 README):
  ```sh
  export VISUAL="$HOME/.local/bin/lmp"
  if [ -n "$WAYLAND_DISPLAY$DISPLAY" ]; then VISUAL="$HOME/.local/bin/lmp-notepad"; fi
  ```

## 설치
새로 설치할 때는 v0.1.1과 같습니다.
```sh
# 받은 실행 파일 확인 (빌드 출처 증명)
gh attestation verify lmp-x86_64-linux --repo kost0806/popup-editor
chmod +x lmp-x86_64-linux && ./lmp-x86_64-linux --install
```
소스 설치: `cargo install --git https://github.com/kost0806/popup-editor --tag {{tag}} --locked && lmp --install`

요구 사항: x86_64 리눅스, 시스템 GTK 4.14 이상, glibc 2.34 이상. `lmp update`에는 `curl` 또는 `wget`이 필요합니다.

## 알려진 제한
- GNOME Wayland + ibus-hangul 실기기 확인이 아직 끝나지 않았습니다 (자동 시험은 Xvfb/X11에서 함).
- Claude Code의 GUI 에디터 판별은 Claude Code가 정한 것이라 바뀔 수 있습니다. 바뀌면 편집·저장은 그대로 되고 화면만 예전처럼 가려집니다.
- 문법 강조는 직접 만든 가벼운 토크나이저라 정규식 리터럴·중첩 heredoc 같은 복잡한 문법은 색이 틀릴 수 있습니다.
- 표가 있는 문서에서 `Ctrl+End` 뒤 첫 `PageUp`이 가끔 스크롤하지 않습니다 (한 번 더 누르면 됩니다).

---

Let Me Prompt (`lmp`) {{tag}} keeps the Claude Code conversation on screen while you edit. Upgrade with `lmp update`, then run `lmp --install` once more to update the `VISUAL` line in your shell config.

- Claude Code decides from the editor's file name whether it is a GUI editor; `lmp` looked like a terminal editor, so Claude Code cleared its screen until the window closed. `lmp --install` now creates `~/.local/bin/lmp-notepad` (a link to `lmp`) and the shell line points `VISUAL` at it when a display is available, so the conversation stays visible with "Save and close the editor to continue…". Without a display (SSH) `VISUAL` stays `lmp`, so the fallback editor still gets the terminal. Codex and git behave as before.
- `lmp update` creates the link and tells you to rerun `lmp --install` if your shell config has the old line; `lmp --install` replaces the old line in place and leaves hand-edited blocks alone.
