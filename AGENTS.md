# AGENTS.md

이 저장소에서 일하는 사람과 코딩 에이전트(Claude Code, Codex 등)가 따르는 규칙이다.
제품 설명은 [`README.md`](README.md), 요구사항과 결정 기록은 [`docs/REQUIREMENTS.md`](docs/REQUIREMENTS.md),
구현·검증 방법은 [`docs/DEV.md`](docs/DEV.md), 실기기 확인은 [`docs/CHECKLIST.md`](docs/CHECKLIST.md)에 있다.
문서와 커밋 메시지의 설명은 한국어로 쓴다.

## 커밋 메시지

[Conventional Commits 1.0.0](https://www.conventionalcommits.org/ko/v1.0.0/)을 따른다. PR을 열면 라벨러(`.github/workflows/labeler.yml`)가
PR의 커밋 메시지를 보고 릴리스 라벨을 붙이고, PR을 합치면 그 라벨대로 버전을 올려 자동으로 릴리스한다 (아래 "PR과 릴리스", D51·D52·D53).
그래서 커밋 메시지의 type이 곧 다음 버전을 정한다. 릴리스할지도 정한다: 문서·CI·시험만 바꾼 PR은 릴리스하지 않는다.

```
<type>(<scope>)!: <설명>

<본문>

<꼬리말>
```

- **제목(첫 줄)**: `type`, 괄호 안의 `scope`(생략 가능), 주요 변경이면 `!`, 콜론과 공백 하나, 설명.
  - `type`은 아래 표의 영어 소문자 낱말 가운데 하나.
  - `scope`는 바뀐 곳을 영어 소문자로 (`install`, `editor`, `table`, `update`, `history`, `site`, `release`, `deps` 등).
    숫자와 `.`·`_`·`/`·`-`는 쓸 수 있고, 한글·대문자·빈 괄호는 안 된다.
  - 설명은 한국어로, 무엇을 했는지 짧게 (마침표 없이, 72자 안팎).
- **본문**: 제목 다음 줄은 비운다. 무엇을 왜 바꿨는지, 확인한 방법. 줄을 나눠 써도 된다.
- **꼬리말**: `BREAKING CHANGE: <무엇이 어떻게 호환되지 않는지>`, `Co-Authored-By: …` 같은 `낱말: 값` 줄.

| type | 쓰는 때 | 붙는 라벨 |
| --- | --- | --- |
| `feat` | 사용자가 쓸 수 있는 기능이 새로 생김 | `release:minor` |
| `fix` | 사용자가 겪는 결함을 고침 (프로그램이 보여 주는 글·도움말을 고친 것도) | `release:patch` |
| `perf` | 동작은 같고 더 빠르거나 가벼워짐 | `release:patch` |
| `refactor` | 동작은 같고 코드 구조만 바뀜 | `release:patch` |
| `build` | 빌드·의존성 (Cargo.toml, Cargo.lock, build.rs) | `release:patch` |
| `revert` | 이전 커밋 되돌리기 (`git revert`의 기본 제목 `Revert "…"`도 됨) | `release:patch` |
| `docs` | 저장소 문서만 (README, docs/, 코드 주석, 홍보 페이지 글) | `release:none` |
| `style` | 동작과 상관없는 서식 (rustfmt, 들여쓰기) | `release:none` |
| `test` | 시험만 더하거나 고침 | `release:none` |
| `ci` | GitHub Actions 워크플로와 그 도구 (`.github/`, `tools/`) | `release:none` |
| `chore` | 그 밖의 잡일 (`.gitignore` 등, 릴리스 커밋) | `release:none` |

- **`release:none`**: 내려받는 프로그램이 그대로인 type이다. 이런 커밋만 있는 PR은 합쳐도 릴리스하지 않고,
  다음 릴리스에 함께 들어간다. 프로그램에 들어가는 글(도움말, 오류 문구, `data/`)을 고치면 `docs`가 아니라 `fix`로 쓴다.
  `revert`는 되돌린 커밋의 type이 none이면(`Revert "docs: …"`, `revert: ci: …`) none, 그 밖에는 patch다.
- **주요 변경 → `release:major`**: type 뒤에 `!`를 붙이거나(`feat(install)!: …`) 꼬리말에 `BREAKING CHANGE: …`를 쓰면
  type과 상관없이 major다. 셸 설정 줄, 명령줄 옵션, 설정 파일, 기록·설정 저장 위치처럼 사용자가 손대야 하는 변경일 때만 쓴다.
  1.0 전(0.x)에는 major 라벨이어도 minor만큼 올린다 (0.1.2 → 0.2.0). 1.0.0은 "릴리스 만들기"를 수동 실행해 bump `major`로 낸다.
- 한 커밋에는 한 가지 성격의 변경만 담는다. 기능과 그 기능의 문서·시험은 같은 `feat` 커밋에 넣어도 된다.
- 예:

  ```
  fix(install): Claude Code가 편집하는 동안 대화 화면을 비우지 않게 lmp-notepad 링크

  Claude Code는 VISUAL 이름에 GUI 에디터 이름이 들어 있는지만 본다. …

  Co-Authored-By: …
  ```

  ```
  feat(editor)!: 저장 단축키를 Ctrl+S로 바꿈

  BREAKING CHANGE: Ctrl+Enter는 더 이상 저장하지 않는다. 설정 창의 단축키에서 되돌릴 수 있다.
  ```

- 라벨러가 받지 않는 커밋: 위 표에 없는 type, 대문자 type·scope, 콜론 뒤 공백 없음, 빈 설명, 제목 바로 아래 줄에 붙은 본문.
  `fixup!`·`squash!`·`amend!`는 떼고 그 뒤 제목으로 본다. 합치기 커밋(부모 둘 이상)은 보지 않는다.
  틀렸으면 `git commit --amend`나 `git rebase`로 메시지를 고쳐 다시 push한다.
- 릴리스 커밋은 워크플로가 `chore(release): vX.Y.Z`로 만든다. 손으로 만들지 않는다.

## PR과 릴리스

- PR은 `main`으로 연다. 제목도 커밋과 같은 모양으로 쓴다 (가장 큰 변경의 type. squash로 합치면 이 제목이 `main`의 커밋 메시지가 된다).
- 릴리스 라벨(`release:major`·`release:minor`·`release:patch`·`release:none`)은 라벨러가 PR의 커밋 가운데 가장 큰 자리
  (major > minor > patch > none)로 하나만 붙인다. 손으로 바꾸면 라벨러가 다시 계산해 되돌린다. 다른 자리를 원하면 커밋 메시지를 고친다.
  커밋 메시지가 규칙에 맞지 않으면 라벨을 모두 떼고 "릴리스 라벨" 체크가 실패한다.
  포크에서 온 PR에는 라벨러가 라벨을 붙이지 못한다 (토큰이 읽기 전용). 라벨 없이 합쳐진 PR은 "릴리스 만들기"가 그 PR의
  커밋 메시지로 같은 규칙대로 정한다 (D54).
- PR을 합치면 `main`의 CI가 성공한 뒤 "릴리스 만들기"(`bump.yml`)가 마지막 릴리스 뒤 합쳐진 PR들의 라벨 가운데 가장 큰 자리로
  버전을 올리고 태그를 달아 릴리스를 공개한다. 합치는 것이 공개 확인이다 (D27). 마지막 릴리스 뒤 PR이 모두 `release:none`이면
  릴리스하지 않는다.
- 사용자에게 보이는 변경이면 `docs/releases/next.md`에 릴리스 노트를 쓴다 (한국어 다음 영어, 지난 노트 `docs/releases/v*.md` 참고).
  버전은 합칠 때 정해지므로 버전 자리는 `{{tag}}`로 쓴다 (예: `cargo install … --tag {{tag}} --locked`). 여러 PR이 한 릴리스에
  들어가면 같은 파일에 이어 쓴다. 릴리스 커밋이 채워 `docs/releases/vX.Y.Z.md`로 옮긴다.
- 홍보 페이지(`site/`) 수정도 PR에 넣는다. 릴리스가 공개되면 그 태그의 `site/`가 배포된다. 릴리스하지 않는 PR(`release:none`)만
  합쳤으면 CI가 성공한 뒤 `main`의 `site/`가 바로 배포된다 (마지막 릴리스 뒤 `site/`가 바뀌었을 때). 페이지의 최신 릴리스 번호
  (배지, 바닥글, `--tag vX.Y.Z`)와 `docs/REQUIREMENTS.md` 제목 줄의 "최신 vX.Y.Z"는 릴리스 커밋이 바꾸므로 손대지 않는다.
- 자세한 절차와 실패했을 때 다시 하는 법: [`docs/DEV.md`](docs/DEV.md) "릴리스".

## 바꾸기 전에 확인

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 -I tests/release_version_test.py                       # 릴리스 도구·워크플로 (tools/release_version.py)
python3 -I tools/release_version.py check-notes --dir docs/releases  # next.md가 있으면
cargo build --locked --release --bins --examples && tests/install.sh && tests/integration.sh   # 설치·창 (Xvfb, docs/DEV.md "테스트")
```

워크플로를 고치면 `actionlint`(shellcheck와 함께)로 검사하고, 액션은 커밋 SHA로 고정한다 (docs/DEV.md "워크플로 보안").
