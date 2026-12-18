Let Me Prompt(`lmp`) {{tag}}: 프록시·회사망에서 `lmp update`가 403으로 실패하던 문제를 고친 버전입니다.

## 고친 것
- **`lmp update`가 "서버 응답 403"으로 멈추던 문제**: GitHub API는 인증 없는 요청을 IP마다 시간당 60번까지만 받습니다.
  여럿이 한 IP를 쓰는 프록시·회사망에서는 이 한도를 금방 넘어 "새 버전을 확인하지 못했습니다: 서버 응답 403"으로 멈췄습니다.
  이제 API가 403·429 같은 오류로 답하면, API가 아닌 `https://github.com/kost0806/let-me-prompt/releases/latest`가 넘겨 주는 태그로
  최신 버전을 다시 확인합니다. 실행 파일은 지금처럼 그 태그의 릴리스에서 받고 sha256·빌드 출처 증명·`--version`으로 확인합니다.
  `lmp update`는 API가 거절한 까닭(요청 한도일 수 있음)과 github.com 주소로 확인했다는 것을 알려 줍니다. 토큰은 필요 없습니다.
- 편집 창의 새 버전 알림(하루 한 번)도 같은 방법으로 확인합니다.

이전 버전은 이 길이 없으므로, 프록시 뒤에서 `lmp update`가 403으로 멈추면 한 시간쯤 뒤 다시 하거나 이번 한 번만 아래 "설치"대로 받으세요.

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
- github.com 주소로 확인했을 때는 릴리스가 알리는 실행 파일 크기를 모르므로, 받는 크기 한도가 그 크기가 아니라 256MiB입니다 (sha256 확인은 같습니다).
- 찾기는 글자 그대로만 찾습니다 (정규식·낱말 단위·선택 안에서만 찾기는 없음). 원문에서 찾으므로 `**굵게**`처럼 기호가 사이에 있으면
  화면에 보이는 글과 다르게 맞을 수 있습니다.
- GNOME Wayland + ibus-hangul 실기기 확인이 아직 끝나지 않았습니다 (자동 시험은 Xvfb/X11에서 함).
- Claude Code의 GUI 에디터 판별은 Claude Code가 정한 것이라 바뀔 수 있습니다. 바뀌면 편집·저장은 그대로 되고 화면만 예전처럼 가려집니다.
- 문법 강조는 직접 만든 가벼운 토크나이저라 정규식 리터럴·중첩 heredoc 같은 복잡한 문법은 색이 틀릴 수 있습니다.
- 표가 있는 문서에서 `Ctrl+End` 뒤 첫 `PageUp`이 가끔 스크롤하지 않습니다 (한 번 더 누르면 됩니다).

---

Let Me Prompt (`lmp`) {{tag}} fixes `lmp update` failing with 403 behind proxies and corporate networks.

- The GitHub API allows 60 unauthenticated requests per hour per IP, so behind a proxy that many people share, `lmp update` stopped with
  "server response 403". When the API answers with an error such as 403 or 429, lmp now finds the latest tag through
  `https://github.com/kost0806/let-me-prompt/releases/latest`, which is not part of the API and has no such limit. The binary is downloaded from
  that release as before and checked with sha256, build provenance and `--version`. `lmp update` says why the API was skipped (likely the rate limit).
  No token is needed.
- The editor's daily new-version check uses the same fallback.
- Older versions do not have this fallback: if `lmp update` stops with 403 behind a proxy, try again in about an hour or install this release once with the commands above.
- Known limit: after the github.com fallback the binary size announced by the release is unknown, so the download limit is 256 MiB instead (the sha256 check is unchanged).
