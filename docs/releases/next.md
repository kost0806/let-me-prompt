Let Me Prompt(`lmp`) {{tag}}: `@` 파일 경로 자동 완성, 긴 코드 블록 접기, 글자 수 표시, 이미지를 프로젝트 폴더에 저장하는 설정이 생겼습니다.

## 새 기능
- **`@` 파일 경로 자동 완성**: Claude Code·Codex 입력창처럼 `@`를 치고 글자를 이어 치면 커서 아래에 작업 폴더(lmp를 띄운 폴더,
  보통 프로젝트 루트)의 파일·폴더 목록이 뜹니다.
  - `↑`/`↓`로 고르고 `Enter`·`Tab`으로 넣습니다. `Esc`는 목록만 닫습니다 (창은 그대로).
  - 파일 이름이 친 글자로 시작하는 것이 먼저이고, 대소문자는 가리지 않습니다. `src/ma`처럼 `/`를 넣으면 경로 전체로 찾습니다.
  - 파일을 고르면 `@src/main.rs `(뒤에 공백)가 들어가고, 폴더를 고르면 `@src/`까지 넣고 그 안에서 이어 고릅니다.
    낱말 가운데서 골라도 커서 뒤에 붙은 조사·문장 부호(`@ma|를`, `(@ma|.)`)는 그대로 둡니다. `Ctrl+Z` 한 번에 넣기만 되돌아갑니다.
  - git 저장소면 `git ls-files` 목록(무시한 파일 제외), 아니면 폴더를 직접 훑습니다 (숨은 폴더·`node_modules`·`target` 제외, 2만 개까지).
  - 목록은 그 `@` 낱말을 직접 칠 때만 뜹니다. 이메일(`a@b`), 코드 블록·인라인 코드 안, git 커밋 메시지에서는 뜨지 않습니다.
  - 설정 창 편집 › `@ 파일 경로 자동 완성` 또는 `[editing] path_complete = false`로 끕니다.
- **긴 코드 블록 접기**: 내용이 30줄보다 긴 코드 블록은 커서가 밖에 있을 때 앞 5줄과 "⋯ N줄 더 보기" 막대로 접혀 보입니다.
  커서가 블록에 들어가거나 막대를 누르면 펼쳐지고, 나가면 다시 접힙니다. 화면에서만 접고 파일에 저장되는 내용은 그대로입니다.
  설정 창 일반 › 모양 › 긴 코드 블록 접기, 또는 `[appearance] fold_code_lines = 30`으로 기준 줄 수를 바꿉니다 (0이면 끔).
- **글자 수**: 아래 안내 줄 왼쪽에 `마크다운 · 12줄 · 340자`처럼 줄 수와 글자 수가 보입니다. 공백은 세고 줄바꿈은 세지 않습니다
  (한글 한 글자 = 1자). 글을 선택하면 `(선택 25자)`가 붙습니다. 창이 좁으면 짧게 줄여 보이고, 마우스를 올리면 전체가 보입니다.
- **이미지를 프로젝트 폴더에 저장**: 에이전트가 작업 폴더 밖 파일을 읽지 못하게 막아 두었다면(샌드박스, 읽기 거부 규칙, 컨테이너 안 실행 등)
  설정 창 보관 › 이미지 › 저장 위치를 "프로젝트 폴더"로 바꾸세요 (`[images] location = "project"`). 붙여 넣은 이미지를
  작업 폴더의 `.lmp/images/`에 저장합니다. `.lmp/`를 처음 만들 때 그 안에 `.gitignore`(`*`)를 같이 만들어 git이 무시합니다.
  - 기본은 지금처럼 `~/.cache/lmp/images/`입니다.
  - 작업 폴더가 홈 폴더이거나 쓸 수 없을 때, `.lmp`가 심볼릭 링크이거나 남의 폴더일 때는 캐시 폴더에 저장하고 알림에 적습니다.
  - 보관 기간이 지난 이미지는 그 프로젝트에서 lmp를 다시 띄울 때 지웁니다. 설정 창 [모두 지우기]와 `lmp --uninstall --purge`는
    프로젝트 폴더의 `.lmp`를 지우지 않습니다.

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

Let Me Prompt (`lmp`) {{tag}} adds `@` file path completion, folding of long code blocks, a character count, and an option to save images in the project folder.

- **`@` file path completion**: as in the Claude Code and Codex prompts, typing `@` followed by some letters opens a list of files and folders in the
  working directory (where lmp was started, usually the project root). `↑`/`↓` choose, `Enter` or `Tab` inserts, `Esc` closes only the list.
  Names that start with the typed letters come first, case is ignored, and a `/` (`src/ma`) matches against the whole path. A file goes in as
  `@src/main.rs ` with a trailing space; a folder goes in as `@src/` and the list continues inside it. Text glued after the cursor, such as
  punctuation, is kept, and one `Ctrl+Z` undoes just the insert. In a git repository the list is `git ls-files` (ignored files excluded); otherwise the
  folder is scanned (hidden folders, `node_modules` and `target` skipped, up to 20,000 entries). The list opens only while you type that `@` word, and
  never in email addresses, code blocks, inline code or git commit messages. Turn it off under Settings › Editing or with `[editing] path_complete = false`.
- **Long code blocks fold**: a code block with more than 30 lines of content shows its first 5 lines and a "⋯ N more lines" bar while the cursor is
  outside it. Moving the cursor in or clicking the bar opens it; leaving folds it again. Folding is on screen only; the file keeps every line.
  Change the threshold under Settings › General › Appearance or with `[appearance] fold_code_lines = 30` (0 turns it off).
- **Character count**: the hint bar now reads like `Markdown · 12 lines · 340 chars`. Spaces count, line breaks do not (one Hangul syllable is one
  character). A selection adds `(25 selected)`. In narrow windows the text is shortened, with the full value in a tooltip.
- **Save images in the project folder**: if your agent cannot read files outside its working directory (a sandbox, read-deny rules, running in a
  container), set Settings › Storage › Images › Location to "Project folder" (`[images] location = "project"`). Pasted images then go to `.lmp/images/`
  in the working directory, and `.lmp/` gets a `.gitignore` (`*`) when it is first created. The default is still `~/.cache/lmp/images/`. If the working
  directory is your home folder or not writable, or `.lmp` is a symlink or owned by someone else, images go to the cache folder and a notice says so.
  Expired images are removed the next time lmp starts in that project. [Clear all] in the settings window and `lmp --uninstall --purge` do not remove a
  project's `.lmp`.
- Known limits: `@` completion inserts paths with spaces as they are, so an agent may cut the path at a space. The file list is gathered once, at the
  first `@` in a window; files created later show up in the next window. Input methods that send committed text without key events (such as on-screen
  keyboards) do not open the list. While a folded block is on screen, drawing after each key takes slightly longer with more hidden lines (about 4–5 ms
  for a 2,000-line block), and moving the cursor into or out of a very long block can take about 50 ms once. Screen readers skip folded lines.
