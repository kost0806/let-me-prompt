<!--
릴리스 종류 라벨을 정확히 하나 붙이세요: release:major · release:minor · release:patch
합치면 그 자리만큼 버전을 올려 자동으로 릴리스합니다 (docs/DEV.md "릴리스", D51). 라벨이 없으면 "릴리스 종류" 체크가 실패합니다.
사용자에게 보이는 변경이면 docs/releases/next.md에 릴리스 노트를 적습니다. 버전은 머지 때 정해지므로 {{tag}}로 씁니다.
홍보 페이지(site/) 수정도 이 PR에 넣으면 릴리스가 공개될 때 함께 올라갑니다.
-->

## 변경

## 확인

- [ ] `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`
- [ ] 필요하면 `tests/install.sh`, `tests/integration.sh`, 실기기 `docs/CHECKLIST.md`
