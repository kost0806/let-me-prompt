<!--
커밋 메시지는 Conventional Commits(`<type>(<scope>)!: <설명>`)로 씁니다 (AGENTS.md). PR 제목도 같은 모양으로.
라벨러가 커밋을 보고 릴리스 라벨을 하나 붙이고(주요 변경 release:major, feat release:minor, 그 밖 release:patch),
합치면 그 자리만큼 버전을 올려 자동으로 릴리스합니다. 라벨은 손으로 바꾸지 말고 커밋 메시지를 고치세요.
사용자에게 보이는 변경이면 docs/releases/next.md에 릴리스 노트를 적습니다. 버전 자리는 {{tag}}.
홍보 페이지(site/) 수정도 이 PR에 넣으면 릴리스가 공개될 때 함께 올라갑니다.
-->

## 변경

## 확인

- [ ] `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`
- [ ] 필요하면 `tests/install.sh`, `tests/integration.sh`, 실기기 `docs/CHECKLIST.md`
