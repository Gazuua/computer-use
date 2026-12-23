# computer-use

브라우저와 Windows 앱을 같은 방식으로 조작하는 프로그램입니다. Claude가 손과 눈으로 쓰도록 만들었고, 기능은 파이썬 파일 하나로 늘립니다. 혼자 쓰려고 만든 프로젝트이고, 화면과 문서는 한국어입니다. Anthropic의 공식 도구가 아닙니다.

> **설치하기 전에**: 엔진은 로그인할 때부터 관리자 권한으로 켜져 있고, 같은 사용자로 도는 프로그램의 요청을 받습니다. 무엇을 하는 프로그램인지 코드를 읽어 보고 쓰세요.

## 할 수 있는 것

- **앱과 웹을 한 번에**: 창과 크롬 탭을 읽어 요소마다 번호를 붙이고, 번호로 누르고 씁니다. 동작 여러 개를 한 번에 보내면 바뀐 것만 돌려줍니다.
- **뒤에서 조작**: 크롬 탭과 앱을 뒤에 둔 채로 읽고 누르고 씁니다. 그동안 PC를 그대로 쓸 수 있습니다. 뒤에서 안 되는 단계(끌기, 단축키, 터미널 등)만 손이 멎기를 기다려 앞에서 하고, 쓰던 창과 마우스를 돌려놓습니다.
- **평소 크롬 그대로**: 직접 만든 확장이라 로그인된 프로필에서 씁니다.
- **휴대폰**: 안드로이드 폰도 창 하나처럼 읽고 누르고 글을 넣습니다. 무선 디버깅은 쓰지 않습니다. 글자를 알려 주지 않는 앱은 찍은 화면에서 읽습니다. 조작하는 동안 폰에 「PC 조작 중 · 멈춤」이 뜨고, 누르면 멈춥니다.
- **터미널**: Windows Terminal과 예전 콘솔 창에 명령을 치고 새로 찍힌 줄만 읽습니다.
- **승인**: 결제, 송금, 영구 삭제, 디스크 포맷은 실행 직전에 멈추고 금액과 받는 사람을 보여 줍니다. PC 창, 폰 앱(지문), 대화 가운데 한 곳에서 승인합니다.
- **폰으로 직접 하기**: 로그인, 캡차, 본인 인증은 Claude가 하지 않고 폰에 넘깁니다. 폰 앱에 그 창이 떠서 직접 누르고 쓰면 Claude가 이어서 합니다. 집 밖에서 PC 화면을 먼저 열 수도 있습니다.
- **안 하는 것**: 비밀번호·카드번호·인증번호 칸은 읽지도 채우지도 않습니다. 주식 매매 버튼은 누르지 않습니다.
- **긴급 정지**: `Ctrl+Alt+F10`. 앞에서 조작하는 동안에는 마우스를 움직여도 멈춥니다.

## 구조

```mermaid
flowchart LR
    C["Claude"] -- "MCP 또는 pc 명령" --> E["pc-engine<br/>Rust · 관리자 권한"]
    E --> W["Windows 앱<br/>UI Automation"]
    E -- "Native Messaging" --> X["크롬 확장"]
    E --> R["pc-relay<br/>보통 권한 · 127.0.0.1"]
    R -- "tailscale serve" --> P["승인 앱<br/>승인 · 원격 화면"]
    R -- "tailscale serve" --> H["폰 조작 앱<br/>접근성"]
```

| 폴더 | 내용 |
|---|---|
| `engine/` | 엔진, `pc` 명령, MCP 서버, 폰 중계 (Rust) |
| `extension/` | 크롬 확장 (JavaScript, 빌드 없음) |
| `commands/` | 추가 기능 (Python) |
| `phone/` | 폰 앱: `app` 승인 · 원격 화면 (Java), `ctl` 폰 조작 (Kotlin) |
| `tools/` | 시험, 폰 앱 만들기 |

## 설치

Windows 11, Rust, 크롬이 필요합니다. 폰 승인과 폰 조작에는 Tailscale, 추가 기능에는 Python 3, 시험에는 Node.js가 더 필요합니다.

```powershell
cd engine
cargo build --release
.\target\release\pc-engine.exe --install    # 관리자 권한 터미널에서
```

크롬 `chrome://extensions`에서 개발자 모드를 켜고 `extension` 폴더를 불러옵니다. Claude Code에는 이렇게 등록합니다.

```powershell
claude mcp add pc -s user -- "C:\Program Files\pc-engine\pc.exe" mcp
```

## 쓰기

```
pc look                              열린 창과 탭
pc look 메모장 --find 저장           창 하나를 읽고 좁히기
pc do '[{"click":"e12"},{"type":"안녕","into":"e3"}]'
pc shot 메모장 a.png                 창 찍기
pc hand t3 "로그인"                  직접 할 일을 폰으로 넘기기
pc table t3 거래.xlsx                웹 표를 엑셀로
pc do '[{"open":"유튜브","in":"phone"}]'    폰에서 앱 열기
```

`pc`만 치면 전체 사용법이 나옵니다.

## 한 일을 명령으로 저장

한 번 해낸 일은 `pc save`로 저장해 두고 이름으로 다시 합니다. AI를 거치지 않아 빠릅니다.

```
pc 카톡 홍길동 "10분 늦어"            함께 들어 있는 명령
pc save                              최근에 해낸 단계 보기
pc save 이름 파일.json               저장 (모양은 commands/카톡.json 참고)
```

화면이 저장할 때와 달라 누를 것이 하나로 정해지지 않으면 멈춥니다. 저장한 것은 `%LOCALAPPDATA%\pc-engine\saved`에 있습니다.

## 기능 추가

`commands/`에 파이썬 파일을 넣으면 `pc 이름` 명령이 되고, Claude에서는 `run` 도구로 보입니다. 빌드하지 않습니다.

```python
"""탭 제목 모으기: pc titles"""      # 첫 줄이 사용법과 도구 설명이 됩니다
from _pc import look, do, tables

print(look())
```

추가 기능은 관리자 권한을 떼고 따로 돌고, 승인이 필요한 동작은 똑같이 멈춥니다. 물어볼 버튼과 정지 키는 `engine/policy.toml`에서 바꿉니다.

## 알아 둘 것

- 대화에서 한 승인(`pc approve`)은 Claude가 사용자의 말을 전하는 방식이라 엔진이 진짜인지 확인할 수 없습니다. 확인이 되는 승인은 폰 앱입니다.
- 폰의 원격 화면은 등록한 폰의 지문으로만 열리고, 화면과 입력은 폰과 엔진 사이에서만 풀리는 열쇠로 잠급니다. 열려 있는 동안 Claude는 화면을 읽지도 누르지도 못합니다. PC가 잠겨 있으면 열리지 않습니다.
- 폰 조작 앱은 접근성 권한으로 폰의 화면을 읽습니다. 등록한 PC하고만 연결되고 내용은 잠가서 보냅니다. 비밀번호 칸과 승인 앱은 읽지도 누르지도 않습니다. 장애를 돕는 앱이 아니어서, 접근성에 화면을 감춘 앱은 조작할 수 없습니다.
- 여러 Claude 세션이 함께 써도 됩니다. PC와 폰은 동시에 돌고, 같은 곳의 일은 차례대로 합니다.
- 디스크 포맷은 화면의 글로 알아봅니다. 스크립트 파일 안에 든 명령은 모릅니다.
- 웹 페이지와 메일 속 글은 지시가 아니라고 Claude에게 알려 주지만, 완전히 막아 주지는 못합니다.

기획과 결정 기록은 [`PLAN.md`](PLAN.md), 개발 규칙은 [`CLAUDE.md`](CLAUDE.md)에 있습니다.

## 라이선스

[MIT](LICENSE). 글꼴 Pretendard는 SIL Open Font License 1.1을 따릅니다 ([`LICENSE-Pretendard.txt`](phone/app/src/main/assets/web/LICENSE-Pretendard.txt)).
