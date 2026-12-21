Let Me Prompt(`lmp`) {{tag}}: 표 안 인라인 코드에 배경이 없던 것을 고친 버전입니다.

## 고친 것
- **표 안 인라인 코드에 배경이 없던 것**: 표 칸에 `` `코드` ``를 쓰면 고정폭 글꼴만 적용되고 본문과 달리 배경이 보이지 않았습니다.
  이제 표 칸과 머리글에서도 본문과 같은 배경이 보입니다.
- **코드만 있는 칸의 글자가 옆 칸보다 위에 있던 것**: `` `src/main.rs` ``처럼 코드만 있는 칸은 글자가 옆 칸보다 3px쯤 떠 보였습니다.
  이제 같은 행의 글자가 한 줄에 맞습니다.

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

Let Me Prompt (`lmp`) {{tag}} fixes inline code inside tables.

- Inline code in a table cell used the monospace font but had no background, unlike inline code in body text. Table cells and
  header cells now show the same background.
- Text in cells that contain only code sat about 3px higher than the cells next to it. Text in a row now shares one baseline.
