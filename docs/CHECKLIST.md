# 실기기 확인 목록 (GNOME Wayland + ibus-hangul, 다음 X11, macOS, Windows)

자동 시험은 모두 Xvfb(X11, 창 관리자 없음, GPU 없음, GTK 기본 입력기)에서 돌았다. 아래는 그 환경으로는 볼 수 없어서
진짜 GNOME 기계에서 직접 봐야 하는 것들이다. 근거는 [`REQUIREMENTS.md`](REQUIREMENTS.md) §6.2·§10과
[`DEV.md`](DEV.md)의 "실기기에서 볼 것" 메모다.

- **필수**: 통과해야 공개 릴리스를 낸다. "릴리스 공개 뒤" 절의 필수는 공지·다음 릴리스 전에 통과해야 한다.
- **권장**: 결과를 알아 두면 좋지만 공개를 막지는 않는다.
- **(확인 필요)**: 코드와 문서로도 기대 결과를 정하지 못한 것. 무엇이 일어나는지 적어 보내면 된다.

## 0. 준비

**빌드**: 시험하는 빌드의 커밋을 적어 둔다 (`git rev-parse --short HEAD`, `lmp --version`).
4절(조합 중 넣기)은 D43 ③·⑪ 구현이 들어간 빌드여야 한다. 이 목록을 쓴 시점(9b8dfb7)의 코드는 기록 패널 열기만
조합을 먼저 확정하고, 파일·이미지 삽입은 아직 확정하지 않는다.

**로그**: 환경 변수 `LMP_LOG=<파일>`을 주면 그 파일에 이어 쓴다 (줄마다 시각과 pid). 없으면 아무 데도 쓰지 않는다.
GTK 경고, 첫 프레임 시간(`첫 프레임: main 이후 …ms, exec 이후 …ms`), 키 입력 지연(`키→프레임: …ms`),
다시 칠하기(`프리뷰: …ms`), 붙여넣기 형식, 조합 확정 경로, 렌더러 이름도 여기에 남는다.

```sh
mkdir -p ~/lmp-check && cd ~/lmp-check
export LMP_LOG=/tmp/lmp.log      # 이 터미널에서 띄우는 lmp(와 그 자식 CLI가 띄우는 lmp)가 로그를 남김
: > /tmp/lmp.log                 # 항목마다 비우고 시작하면 보내기 쉽다
```

**종료 코드**: 직접 띄울 때는 `lmp 파일.md; echo "exit=$?"`.

| 코드 | 뜻 (편집 모드) |
|---|---|
| 0 | 저장하고 닫기, 버리고 닫기, 신호 받고 저장 성공 |
| 1 | 시작 때 파일을 읽지 못한 채 닫음, 또는 디스플레이 연결이 끊김 (GTK가 끝냄) |
| 2 | 신호·패닉 종료인데 저장 실패, 또는 원본이 손상된 뒤 버리고 닫음 (내용은 기록에) |

`lmp update`는 0 = 바꿈·이미 최신·확인 성공, 1 = 실패(그대로 둠), 2 = 잘못된 옵션.

**CLI가 받는 종료 코드 보기**: Claude Code·Codex에서 띄울 때는 감싸는 스크립트를 `VISUAL`로 쓴다.

```sh
cat > ~/lmp-check/wrap.sh <<'EOF'
#!/bin/sh
LMP_LOG=/tmp/lmp.log "$HOME/.local/bin/lmp" "$@"
code=$?
echo "$(date +%T) exit=$code args=$*" >> /tmp/lmp-exit.log
exit $code
EOF
chmod +x ~/lmp-check/wrap.sh
```

**시험 파일**:

````sh
cat > ~/lmp-check/sample.md <<'EOF'
# 제목 하나

이건 **굵게**, *기울임*, `코드`가 섞인 문장입니다. [링크](https://example.com)

- [ ] 할 일
- [x] 끝난 일

| 이름 | 값 |
|---|:---:|
| 가 | 1 |

```rust
// 주석
fn main() { let s = "문자열"; println!("{}", 42); }
```

```py
def f(x: int) -> str:  # 주석
    return "값" if x > 0 else None
```

```sh
for f in *.md; do echo "$f"; done
```

```json
{"키": "값", "n": 1.5, "ok": true}
```

```diff
-옛 줄
+새 줄
@@ -1 +1 @@
```
EOF
printf '첫 줄\n둘째 줄\n' > ~/lmp-check/note.txt
printf 'hello\n' > "$HOME/lmp-check/공백 있는 이름.txt"
printf '한글 이름\n' > ~/lmp-check/메모
````

**환경 정보** (결과와 함께 한 번 보낸다):

```sh
lmp --version; gnome-shell --version; echo "$XDG_SESSION_TYPE $XDG_CURRENT_DESKTOP"
ibus version; dpkg -l libgtk-4-1 2>/dev/null | tail -1 || rpm -q gtk4
lspci | grep -iE 'vga|3d'; gsettings get org.gnome.mutter center-new-windows
gsettings get org.gnome.mutter experimental-features
claude --version; codex --version
```

모니터 수·해상도·배율, 터미널 프로그램 이름과 버전도 적는다.

## 1. 설치 (깨끗한 사용자 계정)

- [ ] **A1 `lmp --install`** (필수, INS-1~3)
  - 하기: `sudo useradd -m -s /bin/bash lmptest && sudo passwd lmptest` → 로그아웃 → lmptest로 GNOME(Wayland) 로그인.
    실행 파일(릴리스 파일 또는 소스 빌드 `target/release/lmp`)을 `/tmp`에 복사해 두고 `/tmp/lmp --install`.
    center-new-windows와 셸 설정 질문에 `y`.
  - 기대: `~/.local/bin/lmp`, `~/.local/bin/lmp-notepad`(`ls -l`로 `-> lmp`), `~/.local/share/applications/lmp.desktop`,
    `~/.local/share/icons/hicolor/scalable/apps/lmp.svg`, `~/.local/share/lmp/install.toml`이 생긴다. `~/.bashrc` 끝에 `# >>> lmp (Let Me Prompt) >>>` 블록.
    새 터미널에서 `echo $VISUAL`이 `/home/lmptest/.local/bin/lmp-notepad` (D50, 그래픽 세션이라서). `gsettings get org.gnome.mutter center-new-windows`가 `true`.
    GTK가 4.14보다 낮다는 경고는 나오지 않는다. (`~/.local/bin`이 PATH에 없으면 `lmp` 명령은 다시 로그인한 뒤에 찾을 수 있다.
    `VISUAL`은 절대 경로라 상관없다.)
  - 실패하면: 설치 출력 전체, `cat ~/.local/share/lmp/install.toml`, `tail -5 ~/.bashrc`.
- [ ] **A2 앱 목록 아이콘** (필수, WIN-8, SET-1)
  - 하기: 개요(Super)에서 "Let Me Prompt" 검색 → 누르기.
  - 기대: lmp 아이콘(일반 톱니바퀴가 아님)과 이름 "Let Me Prompt"가 보이고, 누르면 설정 창이 뜬다.
  - 실패하면: 개요 스크린샷, `cat ~/.local/share/applications/lmp.desktop`.
- [ ] **A3 `lmp --uninstall`, `--purge`** (권장, INS-4)
  - 하기: `lmp --uninstall` → 확인 → `lmp --install -y` → 편집 창을 한 번 쓰고 닫기 → `lmp --uninstall --purge`.
  - 기대: 첫 번째는 실행 파일·`lmp-notepad` 링크·.desktop·아이콘·`.bashrc` 블록·설치 기록만 지우고 기록·설정은 남긴다. `--purge`는 지울 폴더 목록을 보여 주고
    묻는다. `.bashrc`는 설치 전 바이트로 돌아간다. center-new-windows는 그대로 두고 되돌리는 명령만 알려 준다.
  - 실패하면: 출력 전체, `diff`로 본 `.bashrc` 차이. 끝나면 `sudo userdel -r lmptest`.

## 2. 창 (GNOME Wayland)

- [ ] **B1 app_id와 아이콘** (필수, WIN-8)
  - 하기: `WAYLAND_DEBUG=1 LMP_LOG=/tmp/lmp-wl.log lmp ~/lmp-check/sample.md` → 개요에서 대시(독)를 본다 → 닫은 뒤
    `grep -m3 'set_app_id\|set_title' /tmp/lmp-wl.log`.
  - 기대: `set_app_id("lmp")`. 대시·독의 실행 중 아이콘이 Let Me Prompt 아이콘이고 마우스를 올리면 이름이 "Let Me Prompt".
  - 실패하면: grep 결과, 대시 스크린샷.
- [ ] **B2 뜨자마자 포커스** (필수, WIN-4, §10 V1)
  - 하기: GNOME 터미널(가능하면 Ptyxis·Console도)에서 `lmp ~/lmp-check/sample.md`를 실행하고 아무 데도 누르지 않은 채 바로 타이핑.
  - 기대: 친 글자가 lmp에 들어간다. "준비됨" 알림만 뜨거나 창이 뒤에 깔리지 않는다.
  - 실패하면: 터미널 이름·버전, `echo $XDG_ACTIVATION_TOKEN`, 화면 스크린샷, 로그.
- [ ] **B3 포인터가 있는 모니터 가운데** (필수, WIN-1, §10 V2)
  - 하기: center-new-windows가 `true`인 상태. `sleep 3; lmp ~/lmp-check/sample.md` 실행 뒤 3초 안에 마우스를 다른 모니터로 옮긴다.
    모니터마다 한 번씩, 배율이 다른 모니터가 있으면 거기서도. 창 두 개를 잇따라 띄워도 본다.
  - 기대: 그때 포인터가 있는 모니터의 작업 영역(상단 바·독 제외) 한가운데. 같은 자리에 창이 있으면 비켜서 놓인다.
  - 실패하면: 모니터 배치(설정 › 디스플레이 스크린샷), 창이 뜬 화면 스크린샷.
- [ ] **B4 center-new-windows가 꺼져 있을 때** (필수, WIN-11, §6.2)
  - 하기: `gsettings set org.gnome.mutter center-new-windows false` → `lmp ~/lmp-check/sample.md` → 상태 표시줄의 [명령 복사] → 터미널에 붙여 넣어 본다.
    끝나면 `... true`로 되돌린다.
  - 기대: 창이 가운데가 아니라 작업 영역 왼쪽 위 근처에 뜬다 (Mutter 기본 규칙). 상태 표시줄이 파란 정보 상태로
    "창을 모니터 가운데 띄우려면 아래 설정을 한 번 켜 주세요." + `gsettings set org.gnome.mutter center-new-windows true`.
    복사한 글이 그 명령과 똑같다. 로그에 `center-new-windows: Off`.
  - 실패하면: 스크린샷, 로그.
- [ ] **B5 드래그·크기 조절·크기 기억** (필수, WIN-6, WIN-9, §10 V5)
  - 하기: 상단 바를 끌어 옮기기, 상단 바 두 번 누르기(최대화·되돌리기), 네 변과 네 모서리로 크기 바꾸기 → 닫기 → 다시 열기.
  - 기대: 모두 된다. 다시 열면 바꾼 크기이고 위치는 다시 가운데. 최대화한 채 닫으면 크기를 기억하지 않는다.
  - 실패하면: 안 되는 동작, 화면 녹화(Ctrl+Shift+Alt+R) 또는 스크린샷.
- [ ] **B6 Esc, 포커스 잃기, Alt+F4, 닫은 뒤 포커스** (필수, EXIT-1·3·5, WIN-10)
  - 하기: 글을 조금 고치고 `Esc` → 다른 창을 눌러 포커스 옮기기 → lmp로 돌아와 `Alt+F4` → 바로 터미널에 타이핑. `echo "exit=$?"`.
  - 기대: `Esc`와 포커스 잃기에는 아무 일도 없다. `Alt+F4`는 저장하고 닫고 exit=0. 닫은 뒤 포커스가 원래 터미널로 돌아온다.
  - 실패하면: 종료 코드, 로그, `cat` 한 파일 내용.

## 3. 한글 입력 (ibus-hangul, §6.2 시나리오 1~8)

입력기는 ibus-hangul, 두벌식 기준. 각 항목 끝에 `Ctrl+Enter`로 저장하고 `cat -A 파일`로 바이트를 본다.
실패하면 공통으로 로그(`조합` 들어간 줄), `cat -A` 결과, 가능하면 화면 녹화를 보낸다.

- [ ] **C1 기본 조합** (필수, EDIT-1, MD-R5, 시나리오 1)
  - 하기: 빈 줄에 `ㅎ→하→한→한ㄱ→한글` 순서로 천천히 친다.
  - 기대: 조합 중인 글자가 커서 자리에 바로 보이고 밑줄 + 옅은 파란 배경. 줄이 흔들리지 않는다. 결과 `한글`.
- [ ] **C2 조합 중 백스페이스** (필수, 시나리오 2)
  - 하기: `한`을 조합 중인 채 백스페이스 세 번.
  - 기대: ibus-hangul 기본대로 자모 단위로 `하` → `ㅎ` → 없음. 앞 글자는 지워지지 않는다.
- [ ] **C3 조합 중 Enter·Space·방향키·클릭** (필수, 시나리오 3, EDIT-7)
  - 하기: `가나`(나 조합 중)에서 각각 `Enter`, `Space`, `←`, `→`, 다른 줄 마우스 클릭. `- 항목`(목 조합 중)에서 `Enter`도.
  - 기대: 조합 글자가 한 번만 확정되고 그다음 동작이 된다. 글자가 사라지거나 두 번 들어가지 않는다.
    목록 줄은 `- 항목` 다음 줄에 `- `가 생긴다.
- [ ] **C4 조합 중 저장하고 닫기** (필수, EXIT-9, 시나리오 4)
  - 하기: `안녕`(녕 조합 중)에서 `Ctrl+Enter`. 같은 것을 ✕ 버튼, `Alt+F4`, 다른 터미널의 `kill -TERM <pid>`로도.
  - 기대: 파일 끝이 `안녕`. `안녕녕`도 `안`도 아니다. 로그에 `조합 중 닫기: "녕" 확정 시도`. 그 뒤에
    `입력기가 확정하지 않아 조합 문자열을 직접 넣음`이 있는지 없는지 적어 보낸다 (ibus가 reset 때 확정하는지 버리는지 알 수 있다).
- [ ] **C5 조합 중 Esc·Shift+Esc** (필수, EXIT-3·4, 시나리오 5)
  - 하기: 조합 중 `Esc`. 다시 조합 중 `Shift+Esc`. 앞뒤로 `sha256sum 파일`.
  - 기대: `Esc`는 입력기가 하는 일(설정에 따라 확정 등) 말고는 아무 일도 없고 창이 그대로. `Shift+Esc`는 조합 중에도 바로 닫히고
    파일은 그대로(해시 같음), exit=0.
- [ ] **C6 한/영 전환, 한자 후보창** (필수, EDIT-1, 시나리오 6)
  - 하기: 한/영 키(또는 설정한 전환 키)로 바꿔 가며 치기. `한` 조합 중 한자 키(또는 ibus-hangul 한자 키 설정)로 후보창 → 고르기.
    창을 다른 모니터·화면 가장자리에 두고도 한 번.
  - 기대: 전환이 바로 된다. 후보창이 커서 바로 옆에 뜨고(화면 구석이 아님) 고른 한자가 한 번 들어간다.
- [ ] **C7 라이브 프리뷰 줄 전환과 조합** (필수, MD-R5, 시나리오 7)
  - 하기: `sample.md`에서 렌더링된 `**굵게**` 줄, `# 제목` 줄, 표 칸, rust 코드 블록 안을 각각 누르고 곧바로 한글을 친다.
    조합 중에 `↓`로 다른 줄로 간다.
  - 기대: 누른 줄이 원문이 된 뒤 조합하는 동안 레이아웃이 흔들리지 않는다. 표는 격자 그대로 누른 칸만 원문 글자로 보이고, 조합 중 글자가
    그 칸 안에 밑줄과 옅은 배경으로 보이며 확정하면 그 칸에 들어간다 (TBL-5).
    줄을 옮기면 조합이 한 번 확정되고 앞 줄이 다시 렌더링된다. 코드 블록 색은 그대로.
- [ ] **C8 기록 검색 창 조합** (필수, HIST-3·5, 시나리오 8)
  - 하기: "로그인"이 든 프롬프트를 몇 번 저장해 둔다. `Ctrl+R` → 검색 창에 `로그인`(인 조합 중) → `↑`/`↓` → `Enter` → `Enter`.
  - 기대: 조합 중인 글자까지 넣어 걸러진다. `↑`/`↓`가 목록을 움직인다. 조합 중 첫 `Enter`는 확정만 하고, 다음 `Enter`가 커서 자리에 넣는다.
    검색어에 글자가 두 번 들어가지 않는다. 로그에 `기록 검색: 조합 중 Enter → 입력기`.
- [ ] **C9 찾기·바꾸기 칸 조합** (필수, EDIT-9)
  - 하기: "세션"이 세 번 든 문서에서 `Ctrl+F` → `세션`(션 조합 중) → `Enter` → `Enter`. 이어서 `Ctrl+H` → `Tab` → 바꿀 내용 `만료`(료 조합 중) → `Enter` → `Enter`.
  - 기대: 조합 중인 글자까지 넣어 개수가 바뀐다 (조합 중에는 "결과 없음"이 빨갛게 되지 않는다). 찾을 내용 칸의 조합 중 첫 `Enter`는 확정만 하고
    다음 `Enter`가 다음 결과로 간다. 바꿀 내용 칸도 첫 `Enter`는 확정만, 다음 `Enter`가 바꾼다. 칸에 글자가 두 번 들어가지 않는다.
    로그에 `찾기: 조합 중 Enter → 입력기`.
- [ ] **C10 표 넣기 격자와 표 안 키** (필수, TBL-6·7)
  - 하기: 한글 입력기를 켠 채 빈 줄에서 상단 바 표 버튼 → 곧바로 `→` `→` `↓` → `Enter`(또는 마우스로 4열 × 머리글 + 2행 칸을 누름). 첫 머리글 칸에
    `이름`(름 조합 중) → `Tab` → `나이` → `Tab` … 마지막 칸까지 채우고 `Tab`, 새 행에서 `Enter`, 빈 마지막 행에서 `Enter`, 이어서 `끝`을 친다. 저장 뒤 `cat -A`.
  - 기대: 창이 표 버튼 아래에 뜨고 화살표가 격자의 고른 칸을 바꾼다(편집 영역으로 새지 않음, 위 크기 글이 "4열 × 머리글 + 2행").
    `Enter`로 4열·2행 표가 들어가고 표는 격자 그대로, 커서가 첫 머리글 칸에 있다.
    조합 중 `Tab`은 `이름`을 확정한 뒤 다음 칸으로 간다 (글자가 두 번 들어가거나 다음 칸에 새지 않는다). 마지막 칸 `Tab`은 새 행,
    빈 마지막 행 `Enter`는 그 행을 지워 표를 끝내고 `끝`은 표 아래 빈 줄 다음 줄에 들어간다. 창을 닫으면 편집 영역에 포커스가 돌아온다.
    로그에 `표 넣기: 열 4 행 2`, `표: 마지막 칸에서 Tab → 새 행`, `표: 마지막 빈 행에서 Enter → 표 끝`.
- [ ] **C11 격자 칸 편집과 한글** (필수, TBL-5, D66)
  - 하기: `sample.md` 표의 칸을 누르고 `서울 시청`(공백 포함, 청 조합 중) → `→`(조합 확정 뒤 옆 칸) → `↑`·`↓`로 행을 오가며 몇 글자씩 친다.
    칸 처음에서 `Backspace`, 칸 끝에서 `Delete`, `|`를 친다. 칸을 두 번·세 번 누르고 한글을 친다. 다른 앱에서 두 줄을 복사해 칸에 붙여넣는다.
    `Ctrl+Z`를 여러 번 누른다. 밝은·어두운 테마, 배율 100%·200%에서 캐럿과 선택 색을 본다.
  - 기대: 표가 원문으로 바뀌지 않고, 고치는 칸만 기호까지 원문 글자로 보인다. 캐럿이 칸 안 글자 자리에 깜빡이지 않는 1px 막대로 보이고(숨은 줄의
    GTK 캐럿이 표 왼쪽 끝에 보이지 않음), 조합 중 글자는 칸 안에 밑줄과 옅은 배경. `서울 시청`이 공백까지 그대로 들어간다. 칸 경계의
    `Backspace`·`Delete`는 아무것도 지우지 않고, `|`는 `\|`로 저장된다. 두 번 누르기는 낱말, 세 번은 칸 전체를 고르고 친 한글이 그것을 바꾼다.
    붙여넣은 두 줄은 한 칸에 공백으로 이어진다. 실행 취소는 칸 글자만 되돌리고 저장한 파일의 다른 칸 바이트는 그대로다.
- [ ] **C12 격자 칸에서 낱말 조합** (필수, D67)
  - 하기: 표 머리글 칸에 `한글입력기`처럼 여러 음절 낱말을 쉬지 않고 친다. 본문 칸에서 칸 너비를 꽉 채운 글(`안녕`) 뒤에 ` 세계!`를 친다.
  - 기대: 음절이 확정되며 다음 음절을 조합하는 동안에도 표가 사라지지 않고 표 도구 막대가 표 오른쪽에 남는다. 칸은 조합 중인 글자까지
    한 줄로 늘어난다(`!`를 치기 전에도 `세계`가 칸 안 다음 줄로 내려가지 않음). 조합하는 동안 표 아래 글이 내려가지 않고 표 위에 검은
    글자 상자가 보이지 않는다. 로그에 `격자 편집: … 조합 "…"` 줄.

## 4. 조합 중 넣기·기록 열기 (D43 ③·⑪)

GNOME Wayland text-input에서는 reset 뒤 확정이 늦게(비동기로) 올 수 있다. 그래서 타이밍에 따라 결과가 달라질 수 있다.
**각 항목을 5번씩** 되풀이한다. 매번 `가나`를 치고 `나`를 조합 중인 채 동작한다. 저장 뒤 `cat -A`로 본다.
실패하면 몇 번째에 어떻게 틀렸는지, 그 회차의 로그(`조합`, `넣기 결과`, `파일 넣음`, `이미지 링크 넣음`), `cat -A` 결과.

- [ ] **D1 조합 중 `Ctrl+O`** (필수)
  - 기대: `가나`가 한 번만 있고, 넣은 경로 줄 + 코드 블록은 `가나` 다음 새 줄에서 시작한다. `가`만 남거나 `가나나`가 되지 않는다.
- [ ] **D2 조합 중 [파일 삽입] 버튼 클릭** (필수): D1과 같다.
- [ ] **D3 조합 중 이미지 버튼 클릭** (필수): `가나` 한 번, 이미지 링크는 그 뒤.
- [ ] **D4 조합 중 `Ctrl+V` (클립보드에 그림)** (필수): D3과 같다. 그림은 스크린샷(6절 F2)으로 클립보드에 올린다.
- [ ] **D5 조합 중 `Ctrl+R`** (필수): 패널을 열었다가 `Ctrl+R`로 닫고 저장. `가나` 한 번. 패널 검색 창에 `나`가 새어 들어가지 않는다.
- [ ] **D6 조합 중 `Ctrl+Shift+O` (경로만 넣기)** (권장, D43 ⑤·⑩): `가나 @/…/note.txt `처럼 같은 줄에 공백 하나를 두고 들어간다. `가나`는 한 번.
- [ ] **D7 조합 중 상단 바 기록 버튼 클릭** (필수, D45 ③): D5와 같되 `Ctrl+R` 대신 마우스로 기록 버튼을 누른다(버튼은 포커스를 가져가지 않아 확정이 늦게 오는 주 경로). `가나` 한 번, 검색 창은 비어 있다.
- [ ] **D8 조합 확정 경로 로그** (필수, D45 ⑧): D1~D7을 하는 동안 로그에서 `조합 확정:`으로 시작하는 줄을 모은다(`grep -a '조합 확정' /tmp/lmp.log`). "늦게 들어옴"인지, "입력기가 확정하지 않아…"(150ms를 다 기다림)인지가 이후 수정 방향을 정한다. 결과와 상관없이 보내 준다.
- [ ] **D9 조합 중 끌어다 놓기·[경로만 넣기]** (권장, D45 ⑧): `가나`를 조합 중인 채 Nautilus에서 파일을 끌어다 놓는다. 또 크기 초과 안내의 [경로만 넣기]를 조합 중에 누른다. 그 뒤 바로 `다`를 쳤을 때 `가나다`가 되어야 한다(`가낟`처럼 이어 붙거나 `나`가 두 번이면 실패).
- [ ] **D10 조합 중 `Ctrl+F`·`Ctrl+H`·상단 바 찾기 버튼** (필수, EDIT-9): 찾기 상자가 열리고 `가나`가 문서에 한 번. 찾을 내용 칸에 `나`가 새어 들어가지 않는다.
  로그에 `조합 중 찾기 열기: "나" 먼저 확정`.
- [ ] **D11 조합 중 표 안 `Tab`·`Enter`·표 도구 막대 버튼** (필수, TBL-7·8): 표 칸에서 `가나`를 조합 중인 채 `Tab`, `Enter`, 막대의 [오른쪽에 열 넣기]·
  [아래에 행 넣기]를 각각 누른다. `가나`가 그 칸에 한 번 있고 동작(다음 칸·새 행·새 열)은 그 뒤에 일어난다. 막대 버튼을 누른 뒤 바로 `다`를 치면
  새 칸에 들어간다(편집 영역에 포커스가 남음). 로그에 `표 키`·`표 도구` 요청과 `조합 확정` 줄.
- [ ] **D12 조합 중 상단 바 표 버튼** (필수, TBL-6): 넣기 격자 창이 열리고 `가나`가 문서에 한 번. 창이 열린 뒤 친 글자가 문서에 새어 들어가지 않는다.

## 5. 에이전트 연동 (Claude Code, Codex CLI)

공통 준비: `: > /tmp/lmp-exit.log; cd ~/lmp-check; ln -sf wrap.sh ~/lmp-check/wrap-notepad.sh`.
Claude Code는 `VISUAL=~/lmp-check/wrap-notepad.sh claude`, Codex는 `VISUAL=~/lmp-check/wrap.sh codex`.
(Claude Code는 에디터 파일 이름에 `notepad` 등이 있어야 GUI 에디터로 본다, D50. `wrap.sh` 이름이면 편집하는 동안 화면이 빈다.)
보낼 것(공통): `/tmp/lmp-exit.log`, `/tmp/lmp.log`, CLI 화면 스크린샷.

- [ ] **E1 Claude Code 왕복** (필수, INT-1~8, EXIT-2·4)
  - 하기: 입력창에 `테스트 한 줄` → `Ctrl+G` → 한글 여러 줄과 표를 더하고 `Ctrl+Enter`. 다시 `Ctrl+G` → 고치고 `Shift+Esc`.
    다시 `Ctrl+G` → 고치고 ✕.
  - 기대: 창이 가운데에 포커스를 갖고 뜨고, 처음 글이 열려 있고 커서는 끝. `Ctrl+Enter`·✕ 뒤 입력창에 고친 글 전체(줄바꿈 그대로).
    `Shift+Esc` 뒤 입력창은 고치기 전 글. 편집하는 동안과 뒤에 터미널 화면이 깨지지 않는다. `lmp-exit.log`가 모두 `exit=0`,
    인자는 `claude-prompt-*.md` 같은 임시 파일 하나. 다음 `Ctrl+R`에 버린 글도 기록에 있다.
    **편집하는 동안 Claude Code 대화가 그대로 보이고 입력창 자리에 `Save and close the editor to continue…`** (D50).
    설치한 `VISUAL`(`~/.local/bin/lmp-notepad`)로 `claude`를 띄워도 같다. 비교: `VISUAL=~/lmp-check/wrap.sh claude`는 편집하는 동안 빈 화면.
  - 실패하면(대화가 사라짐): `claude --version`, `echo $VISUAL`, CLI 화면 스크린샷 (Claude Code가 판별을 바꿨을 수 있다).
- [ ] **E2 Codex 왕복** (필수): E1과 같은 절차와 기대 (임시 파일 이름은 다를 수 있다).
- [ ] **E3 0이 아닌 종료 코드를 CLI가 어떻게 받는지** (권장, INT-3) (확인 필요)
  - 하기: `wrap.sh`의 마지막 줄을 `exit 1`로 바꾼 사본(`wrap1.sh`)과 `exit 2` 사본을 만들어 `VISUAL`로 쓴다. `Ctrl+G` → 고치고 `Ctrl+Enter`.
  - 기대: 정해 둔 것이 없다. 도구마다 고친 글을 받는지, 버리는지, 오류를 보이는지 적는다 (lmp가 1·2로 끝나는 드문 경우에 사용자가 보게 될 일).
- [ ] **E4 `@/경로` 참조** (권장, FILE-3, D41)
  - 하기: lmp에서 `Ctrl+Shift+O`로 `note.txt`, `공백 있는 이름.txt`, `메모`를 차례로 넣는다. 들어간 모양을 확인하고 저장 →
    "이 파일들의 첫 줄을 알려 줘"를 붙여 보낸다. Claude Code와 Codex에서 한 번씩.
  - 기대: `note.txt`는 `@/home/…/note.txt`, 나머지 둘은 `@"…"`로 감싸 들어간다. Claude Code는 세 파일을 모두 파일 참조로 알아보고 읽는다
    (화면에 어떻게 보이는지는 확인 필요). Codex는 `@`를 따로 풀지 않으므로 모델이 경로를 그대로 읽고 셸로 여는지 본다 (확인 필요).
  - 실패하면: 보낸 글, CLI 화면 스크린샷.
- [ ] **E5 이미지 경로를 에이전트가 여는지** (권장, §10 V6, IMG-9)
  - 하기: 스크린샷을 `Ctrl+V`로 붙여 저장 → "이 이미지에 무엇이 보여?"를 보낸다.
  - 기대: Claude Code는 Read 도구로, Codex는 이미지 보기 도구로 `~/.cache/lmp/images/…png`를 연다.
    작업 폴더 밖이라 권한을 묻거나 샌드박스에 막히면 그대로 적는다.
  - 이어서 (IMG-9): 설정 창 보관 › 이미지 › 저장 위치를 "프로젝트 폴더"로 바꾸고(`[images] location = "project"`), 프로젝트 폴더에서
    CLI를 띄워 같은 일을 한다. 기대: 이미지가 `<프로젝트>/.lmp/images/…png`에 생기고 `.lmp/.gitignore`(`*`) 덕분에 `git status`에
    보이지 않는다. 캐시에서 막히던 설정(샌드박스·읽기 거부 규칙)에서도 에이전트가 이미지를 연다. 막히면 경로와 막힌 모양을 적는다.
- [ ] **E6 lmp가 떠 있는 채 터미널 창 닫기** (권장, EXIT-6)
  - 하기: `Ctrl+G`로 띄우고 글을 고친 뒤 터미널 창을 닫는다. 다른 터미널에서 `lmp`를 띄워 `Ctrl+R`.
  - 기대: lmp가 신호를 받아 저장하고 닫히며 고친 글이 기록에 있다. (확인 필요: CLI가 lmp를 다른 프로세스 그룹으로 띄우면
    신호가 오지 않아 창이 남을 수 있다. 남으면 그대로 적는다.)

## 6. 클립보드·끌어다 놓기·파일 선택 (§10 V7)

각 항목 전에 `: > /tmp/lmp.log`. 보낼 것(공통): `grep '붙여넣기 형식\|넣기 결과\|파일 넣음\|이미지 링크' /tmp/lmp.log`, 결과 화면 스크린샷.

- [ ] **F1 브라우저 "이미지 복사"** (필수, IMG-1)
  - 하기: Firefox와 Chrome(또는 Chromium)에서 그림을 오른쪽 클릭 → 이미지 복사 → lmp에서 `Ctrl+V`.
  - 기대: `~/.cache/lmp/images/YYYYMMDD-HHMMSS-xxxx.png`로 저장되고 `![이미지 N](/절대/경로.png)` + 썸네일 + 파란 알림.
    (확인 필요: 브라우저가 `text/plain`도 같이 넣으면 IMG-1 규칙대로 글자가 들어간다. 그 경우 로그 줄을 보낸다.)
- [ ] **F2 GNOME 스크린샷** (필수, IMG-1)
  - 하기: `PrtSc` → 영역 고르기 → 찍기(클립보드에 복사됨) → `Ctrl+V`.
  - 기대: F1과 같이 PNG 링크와 썸네일. 썸네일이 흐리지 않다.
- [ ] **F3 오피스 표 복사** (필수, IMG-1 글자 우선)
  - 하기: LibreOffice Calc에서 3×3 칸 복사 → `Ctrl+V`. Writer 표도 한 번.
  - 기대: 그림이 아니라 서식 없는 글자(칸 사이 탭)가 들어간다.
- [ ] **F4 Nautilus 복사 → 붙여넣기** (필수, IMG-3, FILE-1)
  - 하기: Nautilus에서 그림 파일 하나와 `note.txt`를 함께 골라 `Ctrl+C` → lmp `Ctrl+V`. 다시 `Ctrl+Shift+V`.
  - 기대: `Ctrl+V`는 고른 차례대로 이미지 링크(이미지 폴더로 복사)와 `` `/…/note.txt` `` 줄 + 코드 블록. `Ctrl+Shift+V`는 이미지 링크 + `@/…/note.txt`.
    원본 파일은 그대로.
- [ ] **F5 Nautilus에서 끌어다 놓기** (필수, IMG-3, FILE-1)
  - 하기: 텍스트 파일, 그림 파일, 둘을 함께 각각 글 가운데로 끌어다 놓는다.
  - 기대: 놓은 자리(줄)에 F4와 같은 모양으로 들어간다. 원본 파일은 그대로 남는다.
- [ ] **F6 Shift를 누른 채 놓기 (MOVE)** (필수, FILE-3)
  - 하기: Shift를 누른 채 `note.txt`를 Nautilus에서 lmp로 놓는다. 놓은 뒤 Nautilus 폴더를 본다.
  - 기대: 내용 대신 `@/…/note.txt`가 들어가고, **원본 파일이 원래 폴더에 그대로 있다**. (확인 필요: GNOME에서는 Shift가 이동을 골라
    놓기 자체가 거절될 수 있다. 아무 일도 없으면 그렇게 적는다. 파일이 사라지면 가장 심각한 실패다.)
- [ ] **F7 파일 선택 창에서 여러 개 고르기** (필수, IMG-4, FILE-1)
  - 하기: [파일 삽입] → `Ctrl`을 누른 채 파일 세 개 → 삽입. [이미지] 버튼으로도 그림 두 개.
  - 기대: 모두 고른 차례대로 들어간다. 이미지 버튼 창은 PNG·JPEG·GIF·WebP만 보인다. 어떤 창이 떴는지(GTK 자체 창인지 포털 창인지) 스크린샷.
- [ ] **F8 포털 파일 선택 창 강제** (권장)
  - 하기: `GDK_DEBUG=portals lmp ~/lmp-check/sample.md` → F7 반복.
  - 기대: GNOME 포털 창이 뜨고 여러 개 고르기가 된다.
- [ ] **F9 WebP와 큰 그림** (권장, IMG-5)
  - 하기: `.webp` 파일 하나와 4K 스크린샷을 놓는다. `ls /usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders/ | grep -i webp`.
  - 기대: 둘 다 썸네일이 보이고 그동안 입력이 막히지 않는다 (WebP 로더가 없어도 libwebp로 읽음, 움직이는 WebP는 "이미지를 찾을 수 없음").

## 7. 모양: 테마·문법 강조·HiDPI·커밋 메시지

보낼 것(공통): 스크린샷(`PrtSc` → 창), 배율, 렌더러(`grep 렌더러 /tmp/lmp.log`).

- [ ] **G1 밝은·어두운 테마, 시스템 따라가기** (필수, CFG-3)
  - 하기: `lmp ~/lmp-check/sample.md`를 띄운 채 설정 › 모양에서 기본 ↔ 어둡게, 본문·고정폭 글꼴과 글자 크기도 바꿔 본다.
    `lmp --theme light …`, `--theme dark …`도 (명령줄 테마가 있으면 설정 창의 테마를 바꿔도 그 창은 그대로).
  - 기대: 다시 띄우지 않아도 편집 창이 바로 바뀐다 (설정 창이 떠 있는 동안에도, SET-7). 어두운 시스템에서 띄울 때 흰 창이 번쩍이지 않는다.
    모든 글자가 읽힌다. 설정 창 오른쪽 위 ✕ 버튼도 고른 테마를 따른다 (시스템이 다크여도 라이트에서는 밝게).
- [ ] **G2 코드 블록 문법 강조** (필수, SYN-1~3, MD-11)
  - 하기: `sample.md`를 밝은·어두운 테마에서 본다. 코드 블록 안을 누르고 고친다. 펜스 언어를 ` ```nope `으로 바꿔 본다.
  - 기대: 키워드·문자열·주석·숫자·타입·함수가 채도 낮은 색으로 구분되고 두 테마 모두 읽기 쉽다. 블록 안에 커서가 있어도 색이 그대로.
    모르는 언어는 색이 없다. 설정 창에서 문법 강조를 끄면 열린 창에서도 바로 색이 없어진다.
- [ ] **G3 배율 200%** (필수, WIN-3)
  - 하기: 설정 › 디스플레이 › 배율 200% → `sample.md`, 그림 링크가 있는 문서, 기록 패널, 설정 창을 본다. 한자 후보창도.
  - 기대: 글자·아이콘·상단 바·단축키 칩·표 선이 또렷하다. 썸네일이 흐리지 않다. 창은 논리 600×320(화면에서 보통 배율일 때와 같은 비율).
    커서·클릭 위치가 글자와 맞는다.
- [ ] **G4 분수 배율 125%·150%** (필수, WIN-3, D24)
  - 하기: 배율 125%와 150%(목록에 없으면 `gsettings set org.gnome.mutter experimental-features "['scale-monitor-framebuffer']"` 뒤 다시 로그인)에서
    기본(cairo)과 `GSK_RENDERER=ngl lmp …`를 나란히 띄워 비교한다.
  - 기대: 글자가 또렷하고 클릭 위치가 맞는다. (확인 필요: cairo가 분수 배율에서 흐리면 D24의 기본 렌더러를 다시 본다. 두 렌더러 스크린샷을 보낸다.)
- [ ] **G5 배율이 다른 두 모니터** (권장): 창을 다른 배율 모니터로 끌어 옮긴다. 옮긴 뒤 또렷하게 다시 그려진다.
- [ ] **G7 찾기·바꾸기 상자** (필수, EDIT-9, D55)
  - 하기: `sample.md`를 밝은·어두운 테마, 배율 100%·200%에서 `Ctrl+F`로 표 칸·굵은 글·코드 블록에 든 낱말을 찾는다. `Enter`로 돌아 보고,
    첫 줄 오른쪽 끝의 낱말도 찾는다. `Ctrl+H`로 [모두 바꾸기] 뒤 `Ctrl+Z`.
  - 기대: 상자는 편집 영역 오른쪽 위에 붙어 뜨고 스크롤 막대를 가리지 않는다. 다른 결과는 노란 배경(표 격자 칸 안에서도), 현재 결과는 선택 색이고
    그 줄이 원문이 된다 (표는 격자 그대로 그 칸에 선택 색). 상자에 가린 현재 결과는 상자 아래로 내려온다. 모두 바꾸기 뒤 상태 표시줄에 "N곳을 바꿨어요", `Ctrl+Z` 한 번에 되돌아간다.
    노란 배경 위 글자(코드 색 포함)가 두 테마 모두 읽힌다.
- [ ] **G8 `@` 경로 자동 완성** (필수, EDIT-10, D57)
  - 하기: 프로젝트 폴더에서 Claude Code를 띄우고 `Ctrl+G`로 lmp를 연다. `@ma`(또는 그 저장소의 파일 이름 앞 글자)를 치고 `↑↓`, `Enter`.
    `@`를 친 뒤 한글 이름 파일을 ibus-hangul로 조합해 치고, 조합 중에 `Enter`를 누른다. 밝은·어두운 테마, 창 아래쪽 줄에서도 연다.
  - 기대: 목록이 커서 아래(아래가 모자라면 위)에 뜨고 조합이 끊기지 않는다(목록이 포커스를 가져가지 않음). 조합 중 `Enter`는 조합 확정만 하고 넣지 않는다.
    넣으면 `@src/main.rs `처럼 들어가고 `Ctrl+Z` 한 번에 되돌아간다. 저장 뒤 Claude Code가 그 `@` 경로를 파일로 읽는다. `Esc`는 목록만 닫는다.
  - 하기: `@ma`를 복사해 둔 뒤 `Ctrl+V`, `Shift+Insert`, 마우스 가운데 단추(PRIMARY 선택)로 각각 붙여넣는다. 기대: 목록이 뜨지 않는다.
  - 알려진 한계: 키도 조합도 없이 확정 글자만 보내는 입력기(일부 ibus-table·m17n, 화면 키보드)와 키를 누른 뒤 500ms보다 늦게 오는 확정은 목록을 열지 않는다.
- [ ] **G9 표 넣기 격자와 표 도구 막대** (필수, TBL-6·8, D65·D66)
  - 하기: 밝은·어두운 테마, 배율 100%·200%에서 상단 바 표 버튼으로 표 넣기 창을 연다. 표 안에 커서를 두고 막대 버튼 여섯에 마우스를 올려 보고
    각각 누른 뒤 `Ctrl+Z`. 창을 좁게 줄이거나 열이 많은 표, 화면보다 긴 표에서 스크롤하며 막대 자리를 본다. 막대가 뜬 채 `Ctrl+F`.
  - 기대: 넣기 창은 표 버튼 아래에 뜨고(오른쪽으로 자람), 마우스를 올린 칸까지 강조색(머리글 줄은 진하게)이며 끝 칸에 가면 격자가 한 칸씩 늘어난다.
    제목·크기 글·칸 테두리가 두 테마 모두 읽히고 창 모서리가 검지 않다. 막대는 격자 오른쪽에 머리글 행 높이로 붙어 뜨고 글을 가리지 않는다.
    자리가 없으면 표 위(또는 아래)의 오른쪽 끝, 머리글이 화면 위로 지나가면 화면 맨 위에 붙어 따라온다. 버튼 툴팁이 보이고, 머리글 줄에서는
    [위에 행 넣기]·[행 지우기]가, 열이 하나면 [열 지우기]가 흐리다. 동작마다 `Ctrl+Z` 한 번에 되돌아간다. 찾기 상자가 열린 동안 막대는 숨는다.
- [ ] **G6 git 커밋 메시지 (한국어 템플릿)** (권장, INT-11, D43 ①)
  - 하기:

    ```sh
    cd ~/lmp-check && git init -q gitcheck && cd gitcheck
    printf '# 제목: 무엇을 왜 (50자 안)\n#\n# 본문: 자세한 설명\n' > ../gitmessage.txt
    git config commit.template ../gitmessage.txt
    echo a > a.txt && git add a.txt
    GIT_EDITOR="$HOME/.local/bin/lmp" git commit; echo "exit=$?"
    ```

    한글 제목을 치고 `Ctrl+Enter` → `git log -1`. 한 번 더 커밋하며 이번엔 `Shift+Esc`. `git commit -v`로도 한 번 연다.
  - 기대: `#` 줄(템플릿과 git 안내 모두)은 제목 크기가 아니라 흐린 주석 모양. 저장하면 커밋되고 `git log`의 제목이 친 한글 그대로.
    `Shift+Esc`면 git이 빈 메시지라며 커밋을 그만두고 0이 아닌 코드. `-v`의 diff 부분이 어떻게 보이는지는 스크린샷으로 (확인 필요).
  - 실패하면: 스크린샷, `cat .git/COMMIT_EDITMSG`, git 출력.

## 8. 성능 (실제 GPU, 기준 장비)

- [ ] **H1 시작 시간, 렌더러별** (필수, NFR-2, D24)
  - 하기:

    ```sh
    printf '# 시작 시간\n짧은 글\n' > /tmp/lmp-start.md
    for r in cairo ngl gl vulkan; do for i in $(seq 10); do
      : > /tmp/lmp-start.log
      GSK_RENDERER=$r LMP_UPDATE_CHECK=0 LMP_LOG=/tmp/lmp-start.log lmp /tmp/lmp-start.md & p=$!
      sleep 1.5; kill -TERM $p; wait $p
      grep -o '첫 프레임: .*' /tmp/lmp-start.log | sed "s/^/$r /"
    done; done | tee ~/lmp-check/startup.txt
    ```

  - 기대: 기본(cairo)의 `exec 이후` 값이 목표 100ms, 상한 200ms 안 (Xvfb 참고치 120~150ms). 렌더러마다 첫 회는 따로 본다(셰이더 준비).
    GL·Vulkan이 cairo보다 빠르면 D24(기본 cairo)를 다시 정한다.
  - 실패하면: `startup.txt`, GPU 정보.
- [ ] **H2 입력 지연** (필수, NFR-3, D25)
  - 하기: 저장소에서 `cargo run --release --example bench_doc -- 2000 > /tmp/lmp-2000.md` →
    `: > /tmp/lmp-perf.log; LMP_UPDATE_CHECK=0 LMP_LOG=/tmp/lmp-perf.log lmp /tmp/lmp-2000.md` → 문서 가운데를 눌러 한글·영어 50자, 백스페이스 30번,
    Enter 10번, 줄 앞에 ```` ``` ```` 쳤다 지우기 → `Shift+Esc`. 그다음:

    ```sh
    p() { grep -o "$1 [0-9.]*" /tmp/lmp-perf.log | awk '{print $NF}' | sort -n |
          awk -v k="$1" '{a[NR]=$1} END{print k, "n="NR, "중앙="a[int((NR+1)/2)], "p95="a[int((NR-1)*0.95)+1], "최대="a[NR]}'; }
    p '키→프레임:'; p '프리뷰:'
    ```

    `GSK_RENDERER=ngl`로도 한 번.
  - 기대: `프리뷰`(다시 칠하기) p95가 16ms보다 충분히 작다. `키→프레임`은 다음 프레임 대기가 들어 있어 60Hz에서 p95 17~19ms가 Xvfb 참고치다.
    이보다 크게 나쁘거나 손으로 쳐서 밀리는 느낌이 있으면 실패. 문법 강조 블록: `bench_doc -- 2000 0 0 /tmp 1`로 같은 측정 (SYN-4).
  - 실패하면: 두 줄 요약, `/tmp/lmp-perf.log`, 모니터 주사율.
- [ ] **H3 HiDPI에서 H1·H2** (권장): 배율 200%에서 H1(cairo·ngl)과 H2를 한 번씩.

## 9. 설정 창 (`lmp --settings`)

- [ ] **I1 편집 창의 설정 버튼** (필수, SET-2, WIN-4)
  - 하기: 편집 창 상단 바 설정 버튼 → 바로 타이핑(글꼴 이름 칸 등) → 편집 창 닫기.
  - 기대: 설정 창이 앞에 뜨고 포커스를 받는다 ("준비됨" 알림만 뜨지 않음). 편집 창은 그대로고, 편집 창을 닫아도 설정 창은 남는다.
- [ ] **I2 이미 떠 있는 설정 창 올리기** (필수, D18)
  - 하기: 설정 창을 다른 창 뒤로 보낸 뒤 터미널에서 `lmp --settings`, 개요의 앱 아이콘으로도 한 번.
  - 기대: 새 창이 생기지 않고 떠 있던 창이 앞으로 오며 포커스를 받는다. 명령은 바로 0으로 끝난다.
  - 실패하면: `LMP_LOG`를 준 두 프로세스의 로그, 화면 스크린샷(알림 포함).
- [ ] **I3 center-new-windows 표시** (권장, SET-4): 일반 탭의 켜짐/꺼짐이 `gsettings get` 값과 같고, 꺼짐이면 [명령 복사]가 된다.

## 10. 화면이 없을 때 (SSH)

- [ ] **J1 대체 에디터** (필수, INS-6)
  - 하기: `env -u WAYLAND_DISPLAY -u DISPLAY lmp /tmp/x.md; echo "exit=$?"` → vi에서 `:q`.
    `env -u WAYLAND_DISPLAY -u DISPLAY LMP_FALLBACK_EDITOR="nano -w" lmp /tmp/x.md`. `env -u WAYLAND_DISPLAY -u DISPLAY lmp --settings; echo $?`.
  - 기대: 창 대신 이 터미널에서 vi(두 번째는 nano)가 열리고, 종료 코드는 그 에디터의 것. `--settings`는 오류 한 줄과 1.
- [ ] **J2 실제 SSH** (권장, INS-6, D29)
  - 하기: `ssh localhost`(openssh-server 필요, `VISUAL`이 셸 설정에 있는 계정) → `cd ~/lmp-check/gitcheck && git commit --allow-empty`.
    같은 SSH에서 `lmp --install --no-shell`, `echo hi | lmp; echo $?`.
  - 기대: git이 vi(또는 `LMP_FALLBACK_EDITOR`)로 열린다. 설치는 되고 center-new-windows 확인은 건너뛰었다고 한 줄 알린다.
    파일 없는 `lmp`는 오류로 1. `echo $VISUAL`은 `…/.local/bin/lmp` (D50: 화면이 없으면 링크 이름을 쓰지 않음).
    Claude Code가 있으면 같은 SSH에서 `claude` → `Ctrl+G`: vi가 화면을 차지하고 키·마우스가 정상, `:wq` 뒤 입력창에 글이 들어온다.

## 11. X11 (2순위)

- [ ] **K1 X11 세션 기본 동작** (필수, §6.3)
  - 하기: 로그인 화면에서 Xorg 세션(있으면) 선택 → `lmp ~/lmp-check/sample.md`. `xprop WM_CLASS` 뒤 창 누르기. C1·C4를 한 번씩.
  - 기대: center-new-windows와 상관없이 포인터가 있는 모니터 작업 영역 가운데에 뜨고 포커스를 받는다. `WM_CLASS = "lmp", "lmp"`.
    한글 조합·조합 중 저장이 Wayland와 같다.
  - 실패하면: 스크린샷, 로그, `xrandr --listmonitors`.
- [ ] **K2 X11 다중 모니터** (권장, WIN-1·2): 모니터마다 B3처럼. 주 모니터가 아닌 곳에서도 상단 바를 피해 가운데인지 본다
  (창 관리자가 `_GTK_WORKAREAS`를 주지 않으면 그 모니터 전체 가운데가 될 수 있다는 한계가 알려져 있다).

## 12. 릴리스·업데이트 (릴리스 공개 뒤)

GitHub Release가 공개돼 있어야 할 수 있다. 릴리스 라벨을 붙인 PR을 사람이 합치는 것이 공개 확인이다 (D27·D51).
PR을 합치면 Actions의 "릴리스 만들기" 워크플로가 그 라벨대로 릴리스한다 (D48·D51). 첫 릴리스 v0.1.0부터 `lmp update`가 들어 있다.
L1~L3은 릴리스마다 하고, L4~L8은 첫 릴리스가 공개된 뒤에 한다 (L5는 그 상태에서 0.0.9로 빌드해 확인).

- [ ] **L1 PR을 합치면 자동 릴리스** (필수, D29·D35·D48·D51·D53·D54) — 라벨 방식의 첫 릴리스 때
  - 하기: 기본 브랜치로 가는 PR 하나를 `fix: …` 커밋으로 연다 → `feat: …` 커밋을 더해 push → 손으로 `release:major`를 붙인다 →
    형식이 틀린 커밋(`wip`)을 더해 push → 그 커밋을 `git commit --amend -m "docs: …"`로 고쳐 다시 push.
    사용자에게 보일 변경이면 `docs/releases/next.md`가 PR에 있는지 본다. PR을 합친 뒤 Actions에서 그 커밋의 **CI** → **릴리스 만들기**
    (plan·release 잡) → **Release**(ref가 새 태그) → **Pages**가 차례로 도는지 보고, Releases 페이지와 홍보 페이지를 본다.
  - 기대: "릴리스 라벨" 체크가 차례로 `release:patch` → `release:minor`(patch는 뗌) → 손으로 단 `release:major`를 떼고 `release:minor` →
    실패하며 릴리스 라벨을 모두 뗌(잡 요약에 그 커밋이 "제목이 … 모양이 아님") → 다시 `release:minor`. 릴리스 만들기 plan 잡 요약에
    마지막 릴리스 뒤 합쳐진 PR과 자리가 있고,
    release 잡이 "chore(release): vX.Y.Z" 커밋(Cargo.toml·Cargo.lock 버전 줄, `site/index.html`·`docs/REQUIREMENTS.md`의 최신 릴리스 표시,
    `docs/releases/next.md` → `vX.Y.Z.md`)과 주석 태그를 만든다. Release의 빌드·시험·publish 잡이 모두 성공하고, 릴리스가 공개(Latest)돼 있으며
    본문이 `docs/releases/<태그>.md`, `lmp-x86_64-linux`와 `lmp-x86_64-linux.sha256`, 출처 증명이 붙어 있다.
    `gh attestation verify lmp-x86_64-linux --repo kost0806/let-me-prompt --cert-identity https://github.com/kost0806/let-me-prompt/.github/workflows/release.yml@refs/tags/<태그>`가 통과한다.
    Pages 실행이 그 태그의 `site/`를 올려 홍보 페이지의 배지·바닥글·소스 설치 명령이 새 버전이다.
    릴리스 커밋에는 CI가 돌지 않고, 릴리스 만들기를 수동(bump `auto`)으로 곧바로 한 번 더 돌리면 "릴리스할 것이 없습니다"로 멈춘다.
  - 하기 (릴리스 없는 PR, D53): 위 릴리스 뒤 홍보 페이지 문구 한 줄만 고친 PR을 `docs(site): …` 커밋으로 열어 합친다.
  - 기대: "릴리스 라벨" 체크가 `release:none`을 붙이고 요약에 "합쳐도 릴리스하지 않습니다". 합친 뒤 릴리스 만들기 plan 잡이
    "모두 release:none … 릴리스하지 않습니다"로 끝나고(새 태그·Release 실행 없음) site 잡이 **Pages**를 tag 없이 돌려,
    고친 문구가 홍보 페이지에 보이고 배지·바닥글은 그대로 직전 릴리스 번호다.
  - 하기 (라벨 없는 PR, D54): 포크에서 온 PR이 처음 오면 연 뒤와 합친 뒤에 본다 (손으로 라벨을 떼면 라벨러가 곧 다시 붙이므로
    같은 저장소의 PR로는 만들기 어렵다).
  - 기대: "릴리스 라벨" 체크 요약이 "커밋 판정: `release:<자리>` (포크 PR이라 라벨은 바꾸지 않음)"이고 라벨은 붙지 않는다.
    합친 뒤 릴리스 만들기 plan 잡에 "PR #N 에 릴리스 라벨이 없어 커밋 메시지로 자리를 정합니다" 알림, 요약에
    "→ <자리> (라벨 없음: 커밋 메시지로 정함)", 그 자리만큼 릴리스 (none이면 릴리스 없음).
  - 실패하면: 실패한 잡 로그 링크와 잡 요약. 자리를 정하지 못한 PR 때문에 멈췄으면 그 PR에 라벨을 고친 뒤 Actions → 릴리스 만들기 → Run workflow
    (기본 브랜치, bump `auto`). Release만 실패했거나 "태그는 push됐지만 release.yml을 실행하지 못했습니다"로 끝났으면 릴리스 만들기는 다시 돌리지 말고
    Actions → Release → Run workflow → Use workflow from: 그 태그, draft 끔 (DEV.md "릴리스"). Pages가 실패했으면(github-pages 환경의 배포 규칙이
    기본 브랜치를 막는 등) 그 로그를 보내고, Settings → Environments → github-pages에서 기본 브랜치를 허용한 뒤 Actions → Pages → Run workflow
    (기본 브랜치, tag 그 태그). Release의 "출처 증명을 lmp update와 똑같이 확인" 단계가 실패하면 그 로그(인증서 신원)를 보낸다.
- [ ] **L2 받은 파일 확인과 설치** (필수)
  - 하기: 빈 폴더에서 두 파일을 받아 README "미리 빌드한 실행 파일" 절차대로:
    `gh attestation verify lmp-x86_64-linux --repo kost0806/let-me-prompt`, `sha256sum -c lmp-x86_64-linux.sha256`,
    `./lmp-x86_64-linux --version`, `./lmp-x86_64-linux --install` → `cat ~/.local/share/lmp/install.toml`.
  - 기대: 증명 확인 통과, sha256 OK, `lmp <그 버전>`, 설치 기록에 `method = "release"`. Ubuntu 24.04에서 그대로 실행된다(glibc 2.34 이상).
  - 실패하면: 명령 출력 전체.
- [ ] **L3 받는 주소의 리다이렉트 호스트** (필수, UPD-3)
  - 하기: `curl -sI https://github.com/kost0806/let-me-prompt/releases/download/v0.1.0/lmp-x86_64-linux | grep -i '^location'`.
  - 기대: `release-assets.githubusercontent.com` 또는 `objects.githubusercontent.com`. 다른 호스트면 `update::ALLOWED_HOSTS`에 더해야 한다.
- [ ] **L4 `lmp update --check`** (필수, UPD-1·3)
  - 하기: 최신 버전을 설치한 채 `lmp update --check; echo $?`.
  - 기대: `최신 버전 확인 중… x.y.z` 다음 `이미 최신 버전입니다.`, 0.
- [ ] **L5 실제 교체 `lmp update`** (필수, UPD-2~4)
  - 하기: 릴리스로 설치한 상태(설치 기록 `release`)에서, 저장소 사본의 `Cargo.toml` 버전만 `0.0.9`로 바꿔 빌드한 실행 파일을
    lmp 창이 하나도 없을 때 `cp target/release/lmp ~/.local/bin/lmp` (설치 기록은 그대로 둔다). 그 뒤 편집 창 하나를 띄워 둔 채 `lmp update; echo $?` → `y`.
    `gh auth status`가 성공하는 상태에서.
  - 기대: 출력은 `Let Me Prompt 업데이트 (지금 0.0.9)`, `최신 버전 확인 중… x.y.z`, `업데이트할까요? (0.0.9 → x.y.z)`, `받는 중…`,
    `설치 중…`, `업데이트 성공: 0.0.9 → x.y.z`, `되돌리려면: lmp update --rollback`뿐이다 (D62: 받은 주소·sha256·경로·출처 증명 결과를
    쓰지 않음. 증명 확인이 실패하면 `업데이트 실패: 빌드 출처 증명을 확인하지 못했습니다: …`로 멈춘다). `lmp --version`이 최신,
    `~/.local/share/lmp/lmp.prev`가 0.0.9, 0.
    떠 있던 창은 닫을 때까지 정상. 셸 설정·gsettings는 그대로. (이 방법은 코드로 본 절차다. 다음 정식 릴리스가 나오면 그것으로 한 번 더 한다.)
    v0.1.1 이하에서 설치한 계정이면 `~/.local/bin/lmp-notepad` 링크가 생기고, `.bashrc`의 예전 VISUAL 줄은 그대로 둔 채
    `lmp --install`을 다시 실행하라는 안내가 한 줄 나온다 (D50). 그 뒤 `lmp --install`에서 `y`하면 블록이 그 자리에서 바뀐다.
  - 실패하면: 출력 전체, `ls -l ~/.local/bin/lmp ~/.local/share/lmp/`.
- [ ] **L6 `lmp update --rollback`** (필수, UPD-4)
  - 하기: L5 뒤 `lmp update --rollback` → `y` → `lmp --version` → 한 번 더 `--rollback`.
  - 기대: `되돌리기 성공: x.y.z → 0.0.9`로 돌아가고, 한 번 더 하면 다시 최신 (서로 맞바꿈). 앱 목록 아이콘이 그대로 된다.
- [ ] **L7 빌드 출처 증명을 건너뛰는 경로** (권장, D42 ⑤)
  - 하기: L5 상태를 다시 만들고 `gh auth logout` 뒤 `lmp update`. 다시 만들고 `lmp update --skip-attestation`.
  - 기대: 앞의 것은 출처 증명에 대해 아무 말 없이 sha256을 확인한 뒤 바꾼다 (D62). 뒤의 것은 gh를 부르지 않고 sha256만 확인하고 바꾼다.
    둘 다 출력은 L5와 같다.
- [ ] **L8 편집 창의 새 버전 알림** (권장, UPD-5)
  - 하기: L5의 0.0.9 상태에서 `rm -f ~/.local/state/lmp/update-check.toml` → `lmp ~/lmp-check/sample.md` → 몇 초 기다림 → [명령 복사].
    닫았다가 다시 띄운다. 그다음 네트워크를 끄고 상태 파일을 지운 뒤 한 번 더.
  - 기대: 첫 화면이 뜬 뒤 상태 표시줄이 파랗게 "새 버전 x.y.z가 있어요" + `lmp update`, 복사하면 `lmp update`. 같은 날 다시 띄우면 묻지 않는다.
    오프라인이면 화면에 아무것도 없고 로그에 `업데이트 확인 실패`. 최신 버전에서는 알림이 없는 것이 정상이다.
- [ ] **L9 소스 설치에서 `lmp update`** (권장, UPD-2): `cargo install --git … --tag <옛 태그> --locked` + `lmp --install`로 설치한 계정에서 `lmp update`.
  `cargo install … --tag <최신 태그> --locked --force --quiet --root …`를 실행하고 `lmp.prev`를 남긴다. cargo의 `Compiling …` 줄은
  나오지 않고 `소스로 빌드 중 (cargo install, 몇 분 걸릴 수 있습니다)…` 한 줄 뒤 몇 분 걸린 다음 `업데이트 성공`이 나온다 (D62).
- [ ] **L10 curl 없는 기계** (권장, D40): curl이 없는 Ubuntu에서 `lmp update --check`. wget으로 같은 결과.

## 13. macOS (D69)

자동 시험(CI의 "macOS" 잡, `tests/native.py`)이 저장·버리기·되돌리기·찾기·글과 그림 붙여넣기·표준 출력·설정 창·설치를 본다. 사람이 볼 것:

- [ ] **필수** M1. README "macOS"대로 설치. 새 터미널에서 `echo $VISUAL`이 `…/lmp-notepad`. `lmp --uninstall` 뒤 셸 설정이 원래대로.
- [ ] **필수** M2. Claude Code에서 `Ctrl+G` → 창이 앞에 뜨고 바로 칠 수 있음. `⌘+Enter`로 저장하면 글이 입력창에 들어오고 터미널이 다시 앞으로 옴.
- [ ] **필수** M3. macOS 기본 한글 입력기(두벌식)로 `한글 입력`을 이어 치기, 조합 중 `⌘+Enter`, 표 칸에서 치기: 글자가 빠지거나 두 번 들어가지 않음.
  일본어·중국어 병음 입력기도 변환·확정·후보 창 위치.
- [ ] **권장** M4. Finder에서 파일을 끌어다 놓기, 화면 캡처(`⌘+⇧+Ctrl+4`)를 붙여넣기.
- [ ] **권장** M5. Retina와 일반 모니터 사이에서 글자·아이콘이 또렷함. 어두운 모드 전환이 열린 창에 반영됨.
- [ ] **권장** M6. 창이 뜨는 자리 (어느 모니터, 화면 어디쯤). 적어 보내면 된다.

## 14. Windows (D69)

자동 시험(CI의 "Windows" 잡)이 M1~M2와 같은 범위에 더해 창이 떠 있는 채로 다시 설치하기를 본다. 사람이 볼 것:

- [ ] **필수** W1. 받은 zip을 풀어 `bin\lmp.exe --install`. 새 터미널에서 `$env:VISUAL`, `lmp --version`. 시작 메뉴의 Let Me Prompt가 설정 창을 열고 빈 콘솔 창이 남지 않음.
- [ ] **필수** W2. Claude Code(Windows Terminal, PowerShell·Git Bash)에서 `Ctrl+G` → 마우스가 있는 모니터 가운데에 창. `Ctrl+Enter`로 저장하면 글이 입력창에 들어옴.
- [ ] **필수** W3. 사용자 폴더 이름에 빈칸이나 한글이 있을 때 W2.
- [ ] **필수** W4. 한글 입력기로 M3과 같은 것. 한자 키의 후보 창 위치.
- [ ] **권장** W5. `git commit`에서 뜨고, 저장하면 커밋됨 (`VISUAL`을 `sh`가 읽는 길).
- [ ] **권장** W6. 배율 125·150·200% 모니터에서 창 크기와 글자. 모니터마다 배율이 다를 때 가운데에 놓이는지.
- [ ] **권장** W7. 탐색기에서 파일을 끌어다 놓기, `Win+Shift+S`로 캡처한 그림 붙여넣기.
- [ ] **권장** W8. `lmp --uninstall` 뒤 `%LOCALAPPDATA%\Programs\lmp`와 환경 변수가 없어짐.

## 결과 보내는 법

한 번에 하나의 글로 보낸다.

1. 맨 위에 0절의 환경 정보와 시험한 빌드(커밋, `lmp --version`).
2. 항목마다 한 줄: `B3 통과`, `F6 실패: Shift 놓기 거절됨, 원본은 남음`, `E4 (확인 필요) 결과: …`처럼 ID + 통과/실패/못 함 + 짧은 설명.
   못 한 항목은 이유(장비 없음 등)를 적는다.
3. 실패와 (확인 필요) 항목만 첨부를 붙인다: 해당 로그 부분, `cat -A` 결과, 스크린샷·화면 녹화(`~/Pictures/Screenshots`,
   `~/Videos/Screencasts`), 종료 코드, `startup.txt`·H2 요약.
4. lmp가 갑자기 죽었으면 `coredumpctl list lmp`와 `coredumpctl info <pid> | head -60`도.

로그에는 파일 경로와 인자가 들어 있다. 보내기 전에 한 번 훑어본다.
