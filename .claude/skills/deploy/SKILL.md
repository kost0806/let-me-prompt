---
name: deploy
description: 이 저장소(let-me-prompt)의 지금 작업을 배포한다. main으로 PR을 열고, CI와 릴리스 라벨 체크가 모두 통과하면 squash로 합친다. 합치면 라벨대로 자동 릴리스되므로 그 결과까지 확인해 알린다. 사용자가 "배포해"(배포해줘, 배포하자, 배포 진행해처럼 배포를 시키는 말)라고 할 때만 쓴다. "PR 생성해", "PR 만들어", "PR 올려"처럼 PR만 요청하면 쓰지 않는다. 그때는 PR만 만들고 합치지 않는다.
---

# 배포 (PR → CI 통과 → 합치기 → 자동 릴리스)

이 저장소에서 "배포"는 지금 브랜치의 변경을 PR로 `main`에 합치는 것이다. 합치면 `main`의 CI가 성공한 뒤
"릴리스 만들기"(`bump.yml`)가 라벨대로 버전을 올려 릴리스를 공개한다. 합치는 것이 곧 공개 확인이다 (D27).
사용자가 "배포해"라고 말하면 PR 만들기, CI 기다리기, 합치기를 모두 허락한 것이다. 단계마다 다시 묻지 않는다.

- **"배포해"가 아니면 이 스킬을 쓰지 않는다.** "PR 생성해"·"PR 만들어"에는 PR만 만들고, 붙은 라벨과 합쳤을 때의 버전을 알린 뒤 멈춘다.
- 합치는 대상은 지금 작업한 브랜치의 PR 하나다. 다른 사람의 PR이나 관계없는 PR은 합치지 않는다.
- 규칙은 [`AGENTS.md`](../../../AGENTS.md) "커밋 메시지"·"PR과 릴리스"를 따른다. 자세한 릴리스 절차는 `docs/DEV.md` "릴리스".
- 아래 명령은 `gh api`(REST)로 쓴다. `gh pr`이 막힌 환경에서도 돌아간다. 저장소는 `kost0806/let-me-prompt`, 기본 브랜치는 `main`이다.

## 1. 준비

1. `git status`로 커밋하지 않은 변경을 본다. 이번 작업의 변경이면 성격별로 커밋한다 (한 커밋에 한 가지 type).
   무엇인지 모르는 변경이면 사용자에게 묻는다. `main`에 있으면 작업 브랜치를 만든다.
2. `git fetch origin main`. 브랜치가 `origin/main`보다 뒤처졌으면 `git merge --no-edit origin/main`으로 맞춘다.
3. 커밋 메시지로 릴리스 자리를 미리 계산한다. 라벨러(`labeler.yml`)와 같은 함수다.

   ```sh
   F=$(mktemp)
   git log --format='%H%x00%P%x00%B%x1e' origin/main..HEAD | python3 -I -c 'import json,sys; print(json.dumps([{"sha":h,"parents":len(p.split()),"message":b.rstrip("\n")} for h,p,b in (r.lstrip("\n").split("\0",2) for r in sys.stdin.read().split("\x1e") if r.strip())]))' >"$F"
   python3 -I tools/release_version.py classify-commits --commits-file "$F" --summary-out /dev/stdout
   ```

   마지막 줄이 `major`·`minor`·`patch`·`none` 가운데 하나여야 한다. 규칙에 맞지 않는 커밋이 있으면 `git commit --amend`나
   `git rebase`로 메시지를 고친다 (이미 push한 내 브랜치면 `git push --force-with-lease`).
   - 프로그램에 들어가는 글(화면 문구, 도움말, 오류, `data/`)을 고쳤으면 `docs`가 아니라 `fix`다.
   - `docs`·`style`·`test`·`ci`·`chore`만 있으면 `none`이라 합쳐도 릴리스하지 않는다. 사용자에게 그렇다고 알린다.
4. 사용자에게 보이는 변경이면 `docs/releases/next.md`에 릴리스 노트를 쓴다. 한국어 다음 영어로, 버전 자리는 `{{tag}}`로 쓴다.
   지난 노트 `docs/releases/v*.md`를 참고한다. 그 뒤 `python3 -I tools/release_version.py check-notes --dir docs/releases`.
5. `AGENTS.md` "바꾸기 전에 확인"의 검사를 돌린다. `cargo fmt --check`, clippy, `cargo test --locked`는 늘 돌린다.
   설치·업데이트 코드를 바꿨으면 `tests/install.sh`, 창·편집기를 바꿨으면 `tests/integration.sh`도 돌린다.
   릴리스 도구를 바꿨으면 `tests/release_version_test.py`, 워크플로를 바꿨으면 `actionlint`도 돌린다.
   실패하면 고친 뒤 다음으로 넘어간다.

## 2. PR 만들기

1. `git push -u origin <브랜치>`.
2. 이 브랜치로 열린 PR이 있으면 그것을 쓴다:
   `gh api "repos/kost0806/let-me-prompt/pulls?head=kost0806:<브랜치>&state=open" --jq '.[] | {number, title}'`.
3. 없으면 새로 연다. 제목은 커밋 가운데 가장 큰 자리의 커밋과 같은 모양으로 쓴다 (`fix(install): …`). squash로 합치면
   이 제목이 `main`의 커밋 메시지가 된다. 본문은 `.github/pull_request_template.md`의 제목(`## 변경`, `## 확인`)을 따른다.
   변경에는 커밋별 요약, 예상 라벨과 합쳤을 때의 버전을 쓴다. 확인에는 돌린 검사와 결과를 쓴다. 쓰는 도구가 정한 꼬리말이 있으면 붙인다.

   ```sh
   gh api repos/kost0806/let-me-prompt/pulls -f base=main -f head=<브랜치> -f title='<제목>' -F body=@<본문 파일> --jq '{number, html_url}'
   ```

합쳤을 때의 버전은 마지막 릴리스 태그(`gh api repos/kost0806/let-me-prompt/releases/latest --jq .tag_name`)에서 라벨만큼 올린 값이다.
1.0 전에는 `major` 라벨도 minor만큼 올린다 (0.3.2 → 0.4.0).

## 3. CI 기다리기

통과해야 하는 체크는 PR 머리 커밋의 다음 체크들이다. push와 pull_request가 각각 돌리므로 같은 이름이 두 번 나올 수 있다.

| 체크 | 워크플로 |
| --- | --- |
| `fmt · clippy · test` | CI (`ci.yml`) |
| `설치·통합 테스트 (Xvfb)` | CI (`ci.yml`) |
| `커밋 메시지로 릴리스 라벨` | 릴리스 라벨 (`labeler.yml`) |

- 기다리는 법: PR 활동을 구독하는 도구(`subscribe_pr_activity`)가 있으면 구독하고 턴을 끝낸다. CI 결과는 이벤트로 온다.
  그 도구가 없으면 몇 분 간격으로 확인한다. `sleep`을 짧게 되풀이하며 기다리지 않는다.

  ```sh
  SHA=$(gh api repos/kost0806/let-me-prompt/pulls/<번호> --jq .head.sha)
  gh api "repos/kost0806/let-me-prompt/commits/$SHA/check-runs?per_page=100" --jq '.check_runs[] | [.name, .status, .conclusion] | @tsv'
  gh api repos/kost0806/let-me-prompt/issues/<번호>/labels --jq '.[].name'
  ```

- 실패하면 로그를 읽고 원인을 고친다:
  `gh api repos/kost0806/let-me-prompt/actions/jobs/<job_id>/logs`. 고친 커밋도 성격에 맞는 type으로 쓰고, push한 뒤 다시 기다린다.
  - 시험을 건너뛰거나 끄지 않는다. 빈 커밋을 올리지 않는다. 라벨을 손으로 붙이거나 바꾸지 않는다 (라벨러가 되돌린다).
  - 이번 변경과 상관없이 가끔 실패하는 시험으로 보이면 실패한 잡만 한 번 다시 돌린다:
    `gh api -X POST repos/kost0806/let-me-prompt/actions/runs/<run_id>/rerun-failed-jobs`. 그래도 실패하면 고치거나 멈춘다.
  - 고칠 수 없으면 합치지 않고, 무엇이 왜 실패했는지 사용자에게 알린다.
- "릴리스 라벨" 체크가 실패하면 커밋 메시지가 규칙에 맞지 않는 것이다. 1-3처럼 메시지를 고쳐 다시 push한다.

## 4. 합치기

모든 체크가 성공(`success`, 건너뛴 것은 `skipped`)하고, `release:*` 라벨이 하나 붙어 있을 때만 합친다.
PR이 합칠 수 있는 상태(`mergeable`)인지와, 체크를 본 커밋이 지금 머리 커밋과 같은지도 확인한다.

```sh
gh api repos/kost0806/let-me-prompt/pulls/<번호> --jq '{mergeable, mergeable_state, head: .head.sha}'
gh api -X PUT repos/kost0806/let-me-prompt/pulls/<번호>/merge -f merge_method=squash -f sha=<머리 커밋> -f commit_title='<PR 제목> (#<번호>)'
```

`main`과 충돌하면 브랜치에 `origin/main`을 합쳐 충돌을 풀고 push한 뒤 3으로 돌아간다.

## 5. 합친 뒤

1. `main`의 CI가 성공하면 "릴리스 만들기"가 돈다. 릴리스 커밋 `chore(release): vX.Y.Z`와 태그는 워크플로가 만든다.
   손으로 만들지 않는다. 진행은 다음으로 본다.

   ```sh
   gh api "repos/kost0806/let-me-prompt/actions/workflows/bump.yml/runs?per_page=1" --jq '.workflow_runs[0] | {status, conclusion, html_url}'
   gh api repos/kost0806/let-me-prompt/releases/latest --jq '{tag_name, html_url, published_at}'
   ```

2. 사용자에게 알린다: PR 주소, 붙은 라벨, 공개된 버전과 릴리스 주소(아직이면 진행 중이라고). `release:none`이면 릴리스하지 않았다고 알린다.
   마지막 릴리스 뒤 `site/`가 바뀌었으면 홍보 페이지는 바로 배포된다.
3. "릴리스 만들기"나 `release.yml`이 실패하면 `docs/DEV.md` "릴리스"의 다시 하는 법을 따른다. 무엇이 실패했는지 알리고,
   다시 돌리기 전에 사용자에게 묻는다.
