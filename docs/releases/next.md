Let Me Prompt(`lmp`) {{tag}}: `lmp --install`과 `lmp update`의 안내에서 필요 없는 말을 줄인 버전입니다.

## 고친 것
- **업데이트 안내**: `lmp update`가 지금 버전, 진행 단계, 결과만 보여 줍니다.

  ```
  Let Me Prompt 업데이트 (지금 0.3.2)
    최신 버전 확인 중… 0.3.3
    업데이트할까요? (0.3.2 → 0.3.3) [y/N] y
    받는 중…
    설치 중…
  업데이트 성공: 0.3.2 → 0.3.3
  되돌리려면: lmp update --rollback
  ```

  - 받은 주소, sha256 값, `lmp.prev`·설치 기록·앱 목록 항목 경로, 설치 방식은 더 이상 보여 주지 않습니다.
  - GitHub API가 요청 한도(403) 등으로 답해도 github.com 주소로 최신 버전을 확인했으면 따로 알리지 않습니다.
  - `gh`가 없거나 로그인하지 않아 건너뛴 빌드 출처 증명도 알리지 않습니다. sha256은 늘 확인하고, 증명 확인이 실패하면 지금처럼 멈춥니다.
  - 소스로 설치했으면 cargo의 진행 출력(`Compiling …`)을 숨기고 오류만 보여 줍니다.
  - 실패하면 `업데이트 실패:` 다음에 무엇이 왜 안 됐는지 줄마다 나눠 알려 줍니다: 물어본 곳(GitHub API, github.com)마다 응답과 주소,
    요청 한도로 보이면 그 설명, 받은 파일 주소, 실행한 cargo·gh 명령, 설치 방식과 그 근거, 지금 버전을 그대로 두었는지.
  - `lmp update --rollback`도 같은 모양입니다 (`되돌리기 성공: 0.3.3 → 0.3.2`).
  - 새 안내는 {{tag}}로 올린 뒤의 `lmp update`부터 나옵니다. {{tag}}로 올리는 이번 업데이트는 지금 설치된 버전의 안내로 나옵니다.
- **설치 안내**: `VISUAL`에 절대 경로를 쓰는 까닭(분자동역학 프로그램 LAMMPS의 실행 파일도 이름이 `lmp`)을 설치할 때마다
  보여 주던 줄을 뺐습니다. LAMMPS가 없는 대부분의 환경에서는 필요 없는 안내였습니다. README와 홍보 페이지의 같은 설명도 뺐습니다.
- `~/.local/bin/lmp`에 실제로 다른 프로그램이 있을 때는 지금처럼 덮어쓰지 않고 멈추며 "LAMMPS의 lmp일 수 있음"이라고 알려 줍니다.
- 셸 설정에 넣는 `VISUAL` 줄은 그대로 절대 경로(`$HOME/.local/bin/lmp`)를 씁니다.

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

Let Me Prompt (`lmp`) {{tag}} trims the output of `lmp --install` and `lmp update`.

- `lmp update` now prints only the current version, progress steps and the result (for example `업데이트 성공: 0.3.2 → 0.3.3`,
  "update succeeded"). It no longer prints download URLs, the sha256 value, paths of `lmp.prev`, the install record or the desktop entry,
  or the install method.
- When the GitHub API refuses (for example a 403 rate limit) but the github.com release page answers, the update goes ahead without
  mentioning the API failure. A skipped build-provenance check (no `gh`, or not logged in) is no longer announced either; sha256 is
  always checked, and a failed provenance check still stops the update.
- Source installs run `cargo install --quiet`, so only cargo's errors are shown instead of every `Compiling …` line.
- On failure, `업데이트 실패:` ("update failed") is followed by one detail per line: each place asked (GitHub API, github.com) with its
  response and URL, a rate-limit explanation when it looks like one, the download URL, the cargo or gh command that ran, the install
  method and why it was chosen, and whether the current version was left in place. `lmp update --rollback` uses the same shape.
- The new output starts with `lmp update` runs after you are on {{tag}}; the update that brings you to {{tag}} still prints the old output.
- The installer no longer explains on every run why the `VISUAL` line uses an absolute path (the LAMMPS molecular dynamics package
  also ships a binary called `lmp`). Most systems have no LAMMPS, so the line was noise. The same remark is gone from the README and the website.
- If `~/.local/bin/lmp` really is another program, the installer still stops without overwriting it and says it may be LAMMPS.
- The `VISUAL` line added to your shell config still uses the absolute path (`$HOME/.local/bin/lmp`).
