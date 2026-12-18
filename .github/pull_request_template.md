<!--
커밋 메시지는 Conventional Commits(`<type>(<scope>)!: <설명>`)로 씁니다 (AGENTS.md). PR 제목도 같은 모양으로.
라벨러가 커밋을 보고 릴리스 라벨을 하나 붙이고(주요 변경 release:major, feat release:minor,
fix·perf·refactor·build·revert release:patch, docs·style·test·ci·chore release:none),
합치면 그 자리만큼 버전을 올려 자동으로 릴리스합니다. release:none이면 릴리스하지 않고, 1.0 전에는 major도 minor만큼 올립니다.
라벨은 손으로 바꾸지 말고 커밋 메시지를 고치세요. 포크 PR처럼 라벨이 없이 합쳐지면 커밋 메시지로 정합니다.
사용자에게 보이는 변경이면 docs/releases/next.md에 릴리스 노트를 적습니다. 버전 자리는 {{tag}}.
홍보 페이지(site/) 수정도 이 PR에 넣으면 릴리스가 공개될 때(release:none이면 합친 뒤 바로) 함께 올라갑니다.
-->

## 변경

## 확인

- [ ] `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`
- [ ] 필요하면 `tests/install.sh`, `tests/integration.sh`, 실기기 `docs/CHECKLIST.md`
