Let Me Prompt(`lmp`) {{tag}}: 표를 원문 대신 격자에서 바로 고치고 칸을 골라 넣으며, 설정 창에서 바꾼 값이 열려 있는 편집 창에 바로 반영되는 버전입니다.

## 바뀐 것
- **표를 격자에서 편집**: 커서가 표 안에 들어가도 표가 원문(`| a | b |`)으로 바뀌지 않습니다. 격자 그대로 칸 안에서 칩니다.
  - 고치는 칸만 기호까지 원문 글자(`**굵게**`)로 보이고, 커서·선택·조합 중인 한글이 그 칸 안에 그려집니다. 파일에는 친 글자만 바뀝니다.
  - `←`·`→`는 칸 끝에서 옆 칸으로, `↑`·`↓`는 위·아래 행의 같은 칸으로 가고, 첫 행 위·마지막 행 아래에서는 표 밖으로 나갑니다.
    표 밖에서 `↑`·`↓`로 들어오면 같은 자리의 칸으로 갑니다. `Home`·`End`는 칸의 처음·끝, `Shift`를 더하면 칸 안에서 선택합니다.
  - 칸 처음의 `Backspace`, 칸 끝의 `Delete`는 아무것도 지우지 않아 칸이 합쳐지지 않습니다. `|`를 치거나 붙여넣으면 `\|`로 들어가고,
    여러 줄을 붙여넣으면 한 칸에 이어서 들어갑니다.
  - 마우스로 칸을 누르면 그 글자로, 두 번 누르면 낱말, 세 번 누르면 칸 전체를 고르고, 끌어도 누른 칸 밖으로 넘어가지 않습니다.
  - 표 밖까지 걸쳐 고르면 지금처럼 표 전체가 원문으로 보입니다. 리스트 항목 안 표와 아주 큰 표(200행 넘음)도 원문으로 고칩니다.
- **표 삽입**: 상단 바에 표 버튼이 생겼습니다 (찾기 버튼과 파일 삽입 버튼 사이). 누르면 칸 격자가 뜨고, 마우스를 올려 크기를
  고른 뒤 누르면 빈 표가 들어갑니다. 맨 윗줄이 머리글입니다.
  - 키보드로는 화살표로 크기를 고르고 `Enter`로 넣습니다 (열 1~20, 머리글 아래 행 1~50). 고를수록 격자가 한 칸씩 늘어납니다.
    처음 크기는 열 3 · 행 2이고, 같은 창에서 다시 열면 마지막에 넣은 크기입니다.
  - 빈 줄이면 그 자리에, 글이 있는 줄이면 줄을 나누지 않고 그 줄 다음에 빈 줄을 두고 넣습니다 (앞뒤 글과 빈 줄 하나로 떨어뜨려 표가 문단에 붙지 않게).
    커서는 첫 머리글 칸에 갑니다.
  - 코드 블록 안에서는 넣지 않고 상태 표시줄에 알립니다.
- **표 안 키**: 커서가 표 안에 있으면
  - `Tab` 다음 칸, `Shift+Tab` 이전 칸. 마지막 칸에서 `Tab`을 누르면 빈 행이 더해지고 그 첫 칸으로 갑니다.
  - `Enter` 커서 행 아래에 빈 행. 마지막 행이 비어 있으면 `Enter`가 표를 끝내고 아래 줄로 갑니다 (리스트의 빈 항목에서 `Enter`처럼).
  - 문서 맨 위에 있는 표의 첫 칸 맨 앞에서 `Enter`를 누르면 표 위에 빈 줄이 생깁니다 (표 위에 글을 쓸 때).
  - 한글을 조합하는 중에 눌러도 그 글자를 먼저 확정한 뒤 옮깁니다.
- **표 도구 막대**: 커서가 표 안에 있으면 표 오른쪽에 작은 막대가 뜹니다. 위·아래에 행 넣기, 왼쪽·오른쪽에 열 넣기,
  행 지우기, 열 지우기를 버튼 하나로 합니다.
  - 버튼이 포커스를 가져가지 않아 누른 뒤 바로 이어 칠 수 있고, 조합 중인 한글도 끊기지 않습니다.
  - 머리글 줄에서는 위에 행 넣기·행 지우기가, 열이 하나뿐이면 열 지우기가 흐립니다. 찾기 상자가 열린 동안에는 숨습니다.
- 표 넣기·키·막대·칸 편집은 모두 `Ctrl+Z`로 되돌아가고, 바뀐 칸 말고 다른 칸의 글자와 간격은 그대로 둡니다.
- 상단 바 찾기 버튼이 표 버튼 자리만큼 왼쪽으로 옮겨졌습니다.

## 고친 것
- **설정이 열린 편집 창에 바로 반영**: 설정 창에서 테마나 글꼴을 바꿔도 열려 있는 편집 창은 그대로였고, 편집 창을 다시 띄워야 반영됐습니다.
  이제 편집 창이 설정 파일(`~/.config/lmp/config.toml`)이 바뀌는 것을 보고 곧바로 다시 그립니다. 설정 파일을 직접 고쳐도 같습니다.
  - 바로 바뀌는 것: 테마, 본문·고정폭 글꼴, 글자 크기, 코드 블록 문법 강조, 긴 코드 블록 접기, 리스트 자동 이어쓰기, Tab 키 들여쓰기,
    `@` 파일 경로 자동 완성, 단축키, 파일 삽입 방식·한도, 이미지 저장 위치, 기록 남기기, 보관 개수.
  - 다음에 여는 창부터 바뀌는 것: 기본 창 크기(열려 있는 창 크기는 그대로), 업데이트 확인, 이미지 보관 기간.
  - `lmp --theme dark`처럼 명령줄로 테마를 정해 띄운 창은 설정의 테마를 바꿔도 그대로입니다.
  - 설정 파일에 문법 오류가 생기면 지금 설정을 그대로 두고 상태 표시줄에 알립니다.
- **설정 창 닫기 버튼 색**: 시스템 GTK 테마가 다크면 설정 창을 라이트 테마로 두어도 오른쪽 위 ✕ 버튼만 어둡게 남던 것을 고쳤습니다.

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
- 리스트 항목 안 표(`- | a |`)는 격자에서 고치지 않고, 표 안 키와 표 도구 막대도 동작하지 않습니다 (`Tab`은 들여쓰기). 열을 넣고 빼도
  다른 칸의 간격은 맞추지 않습니다. 표 넣기 단축키는 아직 없습니다. 격자 칸 안 글자는 스크린 리더가 읽지 않습니다.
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

Let Me Prompt (`lmp`) {{tag}} lets you edit tables right in the grid, insert them by picking cells, and applies settings changes to open editor windows right away.

- **Edit tables in the grid**: moving the cursor into a table no longer turns it into raw `| a | b |` text. You type inside the cell;
  only that cell shows its raw text (`**bold**`), with the caret, selection and Korean composition drawn in it. Only the typed
  characters change in the file. Arrow keys cross cells and rows and leave the table at its edges, `Home`/`End` go to the cell's
  start/end, `Backspace`/`Delete` stop at the cell edge so cells never merge, and a typed or pasted `|` becomes `\|`. Double-click
  selects a word and triple-click the whole cell. A selection reaching outside the table still shows the whole table as raw text,
  and tables inside list items or with more than 200 rows are still edited as raw text.
- **Insert table**: a new table button in the top bar (between the find and insert-file buttons) opens a grid of cells; hover to
  pick the size (the top row is the header) and click to insert an empty table. With the keyboard, use the arrow keys and `Enter`
  (1–20 columns, 1–50 body rows). On a line with text the table goes after that line, separated by a blank line, and the cursor
  lands in the first header cell. Inside a code block it is refused with a notice.
- **Keys inside a table**: `Tab` / `Shift+Tab` move to the next / previous cell (`Tab` in the last cell adds a row), `Enter` adds a
  row below, and `Enter` on an empty last row ends the table. `Enter` at the very start of a table that begins the document adds
  an empty line above it. Korean composition is committed first.
- **Table toolbar**: while the cursor is in a table, a small bar next to it adds rows above/below, columns left/right,
  and deletes the current row or column. Its buttons never take keyboard focus, so you can keep typing.
- Every table action is undone with `Ctrl+Z`, and only the affected cells change in the file.

- Changing the theme, fonts or other options in the settings window used to leave already-open editor windows unchanged
  until they were reopened. Editor windows now watch `~/.config/lmp/config.toml` and redraw as soon as it changes,
  including hand edits. The default window size, update checks and image retention still take effect from the next window.
  A window started with `--theme` keeps that theme. If the file has a syntax error, the current settings stay and the status bar says so.
- The close (✕) button in the settings window now follows the chosen theme. With a dark system GTK theme it stayed dark
  even when the settings window was set to light.
