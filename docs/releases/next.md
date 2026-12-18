Let Me Prompt(`lmp`) {{tag}}: 찾기·바꾸기가 생겼습니다.

## 새 기능
- **찾기 `Ctrl+F` · 찾아 바꾸기 `Ctrl+H`**: 편집 영역 오른쪽 위에 상자가 뜹니다 (상단 바의 돋보기 버튼으로도 열고 닫습니다).
  - 렌더링된 모양이 아니라 파일에 저장되는 마크다운 원문에서 찾습니다. 기본은 대소문자를 가리지 않고, `Aa`를 누르면 가립니다.
    한 줄을 선택한 채 열면 그 글로 찾습니다.
  - `Enter` 다음, `Shift+Enter` 이전 (끝에서 처음으로 돕니다). 개수는 `2/5`처럼 보입니다.
  - 다른 결과는 노란 배경으로 칠합니다 (격자로 보이는 표 칸 안에서도). 지금 결과는 선택 상태로 보이고 그 줄은 원문으로 펼쳐집니다.
    지금 결과가 상자에 가리면 상자 아래로 내립니다.
  - 바꾸기: `Tab`으로 바꿀 글 칸에 가서 `Enter`를 누르면 바꾸고 다음 결과로 갑니다. [모두 바꾸기] 뒤 안내 줄에 "N곳을 바꿨어요"가 뜨고
    `Ctrl+Z` 한 번에 모두 되돌아갑니다 (칸에 커서가 있어도).
  - 같은 단축키를 한 번 더 누르면 닫힙니다. `Esc`로는 닫히지 않습니다 (실수로 닫히지 않게 하는 `Esc` 규칙 그대로).
  - 한글을 조합하는 중에 `Enter`를 누르면 확정만 하고, 다음 `Enter`가 다음 결과로 갑니다.
- 설정 창에서 `Ctrl+H`를 다른 동작의 단축키로 새로 정할 수 없습니다. 예전 설정 파일에 이미 `Ctrl+H`를 쓰고 있었다면 그 동작이 그대로 먼저입니다.

## 설치
```sh
curl -fLO https://github.com/kost0806/let-me-prompt/releases/download/{{tag}}/lmp-x86_64-linux
curl -fLO https://github.com/kost0806/let-me-prompt/releases/download/{{tag}}/lmp-x86_64-linux.sha256
gh attestation verify lmp-x86_64-linux --repo kost0806/let-me-prompt   # 빌드 출처 증명
sha256sum -c lmp-x86_64-linux.sha256
chmod +x lmp-x86_64-linux && ./lmp-x86_64-linux --install
```
v0.1.3 이상이면 `lmp update`로 올릴 수 있습니다.
소스 설치: `cargo install --git https://github.com/kost0806/let-me-prompt --tag {{tag}} --locked && lmp --install`

요구 사항: x86_64 리눅스, 시스템 GTK 4.14 이상, glibc 2.34 이상. `lmp update`에는 `curl` 또는 `wget`이 필요합니다.

## 알려진 제한
- 찾기는 글자 그대로만 찾습니다 (정규식·낱말 단위·선택 안에서만 찾기는 없음). 원문에서 찾으므로 `**굵게**`처럼 기호가 사이에 있으면
  화면에 보이는 글과 다르게 맞을 수 있습니다.
- 상자는 지금 결과만 비켜 갑니다. 상자 밑의 다른 글은 가려질 수 있습니다.
- GNOME Wayland + ibus-hangul 실기기 확인이 아직 끝나지 않았습니다 (자동 시험은 Xvfb/X11에서 함).
- Claude Code의 GUI 에디터 판별은 Claude Code가 정한 것이라 바뀔 수 있습니다. 바뀌면 편집·저장은 그대로 되고 화면만 예전처럼 가려집니다.
- 문법 강조는 직접 만든 가벼운 토크나이저라 정규식 리터럴·중첩 heredoc 같은 복잡한 문법은 색이 틀릴 수 있습니다.
- 표가 있는 문서에서 `Ctrl+End` 뒤 첫 `PageUp`이 가끔 스크롤하지 않습니다 (한 번 더 누르면 됩니다).

---

Let Me Prompt (`lmp`) {{tag}} adds find and replace.

- **Find `Ctrl+F` and replace `Ctrl+H`**: a box opens at the top right of the editor (the magnifier button in the top bar opens and closes it too).
  It searches the markdown source that is saved to the file, not the rendered text. Matching ignores case by default; `Aa` makes it case-sensitive.
  Opening it with a one-line selection searches for that text.
- `Enter` goes to the next match and `Shift+Enter` to the previous one, wrapping around; the count reads like `2/5`. Other matches get a yellow
  background (inside table grids too); the current match is shown as the selection and its line opens as source. A current match hidden under the box is scrolled below it.
- Replace: `Tab` moves to the replacement field, where `Enter` replaces and moves on. After [Replace all] the hint bar shows how many places changed,
  and one `Ctrl+Z` undoes all of them, even with the cursor in the box.
- Pressing the same shortcut again closes the box. `Esc` does not (so it never closes anything by accident). While composing Hangul, `Enter` only commits the syllable.
- The settings window no longer lets you assign `Ctrl+H` to another action. If an existing config file already uses `Ctrl+H`, that action still wins.
- Known limits: plain-text matching only (no regex, whole word or in-selection search); because it searches the source, matches can differ from the
  rendered text where markup sits in between. The box only moves the current match out of the way; other text under it can be covered.
