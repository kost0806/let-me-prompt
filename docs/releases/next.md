Let Me Prompt(`lmp`) {{tag}}: 저장소 이름이 바뀐 뒤 `lmp update`가 새 버전을 받지 못하던 문제를 고친 버전입니다.

**미리 빌드한 실행 파일로 설치한 v0.1.2 이하는 `lmp update`로 올릴 수 없습니다.** 이번 한 번만 아래 "설치"대로 직접 받아
`--install`하세요 (설정·기록은 그대로입니다). 그 뒤로는 `lmp update`가 됩니다.
소스(cargo)로 설치했으면 `lmp update`가 옛 주소로 `cargo install`을 실행하고 GitHub가 새 주소로 넘겨 줍니다.
실패하면 아래 소스 설치 명령을 쓰세요.

## 고친 것
- **`lmp update`가 멈추던 문제**: 저장소 이름이 `kost0806/popup-editor`에서 `kost0806/let-me-prompt`로 바뀌어, 릴리스가 알리는
  실행 파일 주소와 빌드 출처 증명에 새 이름이 들어갑니다. `lmp`는 옛 이름의 주소만 받아들여
  "릴리스의 lmp-x86_64-linux 주소가 이 저장소·태그의 것이 아닙니다"로 멈췄습니다 (v0.1.1에서 v0.1.2로 올릴 때부터).
  이제 확인 주소, 실행 파일 주소 검사, 빌드 출처 증명(`--repo kost0806/let-me-prompt`), 소스 설치 주소가 모두 새 이름을 씁니다.
- 홈페이지 주소가 https://kost0806.github.io/let-me-prompt/ 로 바뀌었습니다.

## 설치
```sh
curl -fLO https://github.com/kost0806/let-me-prompt/releases/download/{{tag}}/lmp-x86_64-linux
curl -fLO https://github.com/kost0806/let-me-prompt/releases/download/{{tag}}/lmp-x86_64-linux.sha256
gh attestation verify lmp-x86_64-linux --repo kost0806/let-me-prompt   # 빌드 출처 증명
sha256sum -c lmp-x86_64-linux.sha256
chmod +x lmp-x86_64-linux && ./lmp-x86_64-linux --install
```
소스 설치: `cargo install --git https://github.com/kost0806/let-me-prompt --tag {{tag}} --locked && lmp --install`

요구 사항: x86_64 리눅스, 시스템 GTK 4.14 이상, glibc 2.34 이상. `lmp update`에는 `curl` 또는 `wget`이 필요합니다.

## 알려진 제한
- GNOME Wayland + ibus-hangul 실기기 확인이 아직 끝나지 않았습니다 (자동 시험은 Xvfb/X11에서 함).
- Claude Code의 GUI 에디터 판별은 Claude Code가 정한 것이라 바뀔 수 있습니다. 바뀌면 편집·저장은 그대로 되고 화면만 예전처럼 가려집니다.
- 문법 강조는 직접 만든 가벼운 토크나이저라 정규식 리터럴·중첩 heredoc 같은 복잡한 문법은 색이 틀릴 수 있습니다.
- 표가 있는 문서에서 `Ctrl+End` 뒤 첫 `PageUp`이 가끔 스크롤하지 않습니다 (한 번 더 누르면 됩니다).

---

Let Me Prompt (`lmp`) {{tag}} fixes `lmp update` after the repository was renamed from `kost0806/popup-editor` to `kost0806/let-me-prompt`.

- **If you installed the prebuilt binary, v0.1.2 and earlier cannot update with `lmp update`.** Download {{tag}} once with the commands above and run `./lmp-x86_64-linux --install` (settings and history are kept). `lmp update` works again after that. Source (cargo) installs run `cargo install` with the old URL, which GitHub redirects; if that fails, use the source install command above.
- Release asset URLs and build provenance now carry the new name, so older versions stopped with "the asset URL is not from this repository and tag" (since v0.1.1 → v0.1.2). The update check, asset URL check, attestation (`--repo kost0806/let-me-prompt`) and source install URL now all use the new name.
- The homepage moved to https://kost0806.github.io/let-me-prompt/.
