Let Me Prompt(`lmp`) {{tag}}: 표를 버튼 하나로 넣고, 행·열을 키와 막대로 늘리고 줄이는 버전입니다.

## 바뀐 것
- **표 삽입**: 상단 바에 표 버튼이 생겼습니다 (찾기 버튼과 파일 삽입 버튼 사이). 누르면 열 수(머리글 칸, 1~20)와
  행 수(머리글 아래 행, 1~50)를 고르는 작은 창이 뜨고, `Enter`나 [삽입]으로 빈 표가 들어갑니다.
  - 창이 열리면 열 칸이 선택돼 있어 바로 숫자를 칠 수 있습니다. `Tab`으로 행 칸에 갑니다. 처음 값은 열 3 · 행 2이고, 같은 창에서 다시 열면 마지막에 넣은 크기입니다.
  - 빈 줄이면 그 자리에, 글이 있는 줄이면 줄을 나누지 않고 그 줄 다음에 빈 줄을 두고 넣습니다 (앞뒤 글과 빈 줄 하나로 떨어뜨려 표가 문단에 붙지 않게).
    커서는 첫 머리글 칸에 갑니다.
  - 코드 블록 안에서는 넣지 않고 상태 표시줄에 알립니다.
- **표 안 키**: 커서가 표 안에 있으면
  - `Tab` 다음 칸, `Shift+Tab` 이전 칸. 마지막 칸에서 `Tab`을 누르면 빈 행이 더해지고 그 첫 칸으로 갑니다.
  - `Enter` 커서 행 아래에 빈 행. 마지막 행이 비어 있으면 `Enter`가 표를 끝내고 아래 줄로 갑니다 (리스트의 빈 항목에서 `Enter`처럼).
  - 머리글 줄 맨 앞의 `Enter`는 지금처럼 줄을 띄웁니다 (표 위에 글을 쓸 때).
  - 한글을 조합하는 중에 눌러도 그 글자를 먼저 확정한 뒤 옮깁니다.
- **표 도구 막대**: 커서가 표 안에 있으면 표 머리글 오른쪽에 작은 막대가 뜹니다. 위·아래에 행 넣기, 왼쪽·오른쪽에 열 넣기,
  행 지우기, 열 지우기를 버튼 하나로 합니다.
  - 버튼이 포커스를 가져가지 않아 누른 뒤 바로 이어 칠 수 있고, 조합 중인 한글도 끊기지 않습니다.
  - 머리글 줄에서는 위에 행 넣기·행 지우기가, 열이 하나뿐이면 열 지우기가 흐립니다. 찾기 상자가 열린 동안에는 숨습니다.
- 표 넣기·키·막대의 동작은 모두 `Ctrl+Z` 한 번에 되돌아가고, 바뀐 칸 말고 다른 칸의 글자와 간격은 그대로 둡니다.
- 상단 바 찾기 버튼이 표 버튼 자리만큼 왼쪽으로 옮겨졌습니다.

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
- 리스트 항목 안 표(`- | a |`)에서는 표 안 키와 표 도구 막대가 동작하지 않습니다 (`Tab`은 들여쓰기). 열을 넣고 빼도 다른 칸의 간격은
  맞추지 않습니다 (화면에서는 지금처럼 열이 맞춰 보입니다). 표 넣기 단축키는 아직 없습니다.
- `@` 경로 자동 완성은 경로에 공백이 있어도 그대로 넣으므로 에이전트가 공백에서 경로를 끊을 수 있습니다. 목록은 창을 연 뒤 처음 `@`를 칠 때
  한 번 모으므로, 그 뒤 새로 만든 파일은 다음 창부터 보입니다. 키 입력 없이 확정 글자만 보내는 일부 입력기(화면 키보드 등)로 친 `@`에서는
  목록이 뜨지 않습니다.
- 접힌 코드 블록이 화면에 보이는 동안에는 키를 누른 뒤 화면을 그리는 시간이 숨은 줄 수에 따라 조금 늘어납니다
  (2,000줄 블록에서 4~5ms 정도). 아주 긴 블록에 커서가 드나들 때는 한 번 그리는 데 50ms쯤 걸릴 수 있습니다.
  스크린 리더는 접힌 줄을 읽지 않습니다.
- github.com 주소로 업데이트를 확인했을 때는 릴리스가 알리는 실행 파일 크기를 모르므로, 받는 크기 한도가 그 크기가 아니라 256MiB입니다.
- 찾기는 글자 그대로만 찾습니다 (정규식·낱말 단위·선택 안에서만 찾기는 없음). 원문에서 찾으므로 `**굵게**`처럼 기호가 사이에 있으면
  화면에 보이는 글과 다르게 맞을 수 있습니다.
- GNOME Wayland + ibus-hangul 실기기 확인이 아직 끝나지 않았습니다 (자동 시험은 Xvfb/X11에서 함).
- Claude Code의 GUI 에디터 판별은 Claude Code가 정한 것이라 바뀔 수 있습니다. 바뀌면 편집·저장은 그대로 되고 화면만 예전처럼 가려집니다.
- 문법 강조는 직접 만든 가벼운 토크나이저라 정규식 리터럴·중첩 heredoc 같은 복잡한 문법은 색이 틀릴 수 있습니다.
- 표가 있는 문서에서 `Ctrl+End` 뒤 첫 `PageUp`이 가끔 스크롤하지 않습니다 (한 번 더 누르면 됩니다).

---

Let Me Prompt (`lmp`) {{tag}} makes tables easy to insert and edit.

- **Insert table**: a new table button in the top bar (between the find and insert-file buttons) opens a small popup where you pick
  the number of columns (header cells, 1–20) and body rows (1–50); `Enter` or [삽입] inserts an empty table. The column field is
  selected when the popup opens, so you can type a number right away. On a line with text the table goes after that line, separated
  by a blank line, and the cursor lands in the first header cell. Inside a code block it is refused with a notice.
- **Keys inside a table**: `Tab` / `Shift+Tab` move to the next / previous cell (`Tab` in the last cell adds a row), `Enter` adds a
  row below, and `Enter` on an empty last row ends the table. Korean composition is committed first.
- **Table toolbar**: while the cursor is in a table, a small bar next to the header row adds rows above/below, columns left/right,
  and deletes the current row or column. Its buttons never take keyboard focus, so you can keep typing.
- Every table action is undone with a single `Ctrl+Z`, and only the affected cells change in the file.
