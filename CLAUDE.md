# computer-use

브라우저와 PC 앱을 한 엔진으로 조작하는 프로그램. 무엇을 왜 만드는지는 `PLAN.md`, 설치와 사용법은 `README.md`. 이 PC만의 사정은 `CLAUDE.local.md`(저장소에 없음).

## 일하는 방식
- 일의 단위마다 시험하고 커밋해서 `main`에 푸시한다. 따로 묻지 않는다 (사용자 지시 2026-12-23).
- 기획이 바뀌면 `PLAN.md`도 같은 커밋에서 고친다.
- 결제 · 송금 · 매매 버튼, 비밀번호 칸에 걸린 엔진의 제한을 느슨하게 하는 것은 먼저 묻는다.

## 공개 저장소
- 적지 않는 것: tailnet 주소 · 개인 메일 · 계좌와 거래 내용 · 쓰는 은행 · 이 PC의 다른 프로젝트 · 로그인한 화면에서 읽은 글. 시험 자료는 지어낸 값만 쓴다.
- 작성자는 GitHub noreply 주소 (이 저장소의 `git config user.email`).

## 만들기 · 시험
- `cd engine && cargo build --release`, 이어서 `node tools/test.mjs`. clippy와 모든 시험을 돌리고 실패한 줄만 보인다. 이름을 주면 그것만: `node tools/test.mjs cargo droid`.
- 창을 띄우거나 진짜 마우스를 쓰는 시험은 만들지 않는다 (사용자 결정 2026-12-31). 그런 고장은 쓰면서 찾는다.
- 앱 창의 결제 단추 앞에서 멈추는 부분(`consent.rs`, `uia.rs`의 `told`, `notice.rs`)을 고쳤으면 단위 시험만으로 끝내지 말고, 사용자에게 묻고 창을 띄워 한 번 확인한다.
- 설치: `engine\target\release\pc-engine.exe --install` (관리자). 시험이 도는 중에는 하지 않는다. 확장을 고쳤으면 `pc reload`.
- 폰 앱: `node tools/apk.mjs`(승인), `node tools/apk.mjs ctl`(폰 조작). Gradle 데몬을 남기지 않고 SDK에 새로 설치하지 않는다.
