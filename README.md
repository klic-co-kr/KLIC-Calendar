# Calendar

로컬 우선 캘린더 · 노트 · 생활 기록 앱. 일정과 메모, 그리고 매달 반복되는 돈·사람·저축 기록을 하나의 오프라인 앱에서 관리합니다.

<p align="center">
  <img src="docs/asset/Calendar.png" alt="월간 캘린더 화면" width="960" />
</p>

<p align="center">
  <img src="docs/asset/Life.png" alt="생활 대시보드" width="49%" />
&nbsp;
  <img src="docs/asset/Note.png" alt="노트 워크스페이스" width="49%" />
</p>

## 특징

**캘린더** — 월·주·일·예정(아젠다) 뷰. 시간 일정은 점+제목, 종일·다일 일정은 단색 바로 구분해 한눈에 읽힙니다. 겹치는 일정은 lane 병렬 배치, 넘치는 날은 「+N개 더」로 묶입니다. 반복 일정, 키보드 단축키, 드래그 이동, 위젯·트레이를 지원합니다.

**노트** — 마크다운 에디터(CodeMirror) 기반 워크스페이스. 자유 메모와 업무일지·주간보고·회의록 슬롯, 폴더(아이콘 커스텀)·태그·할 일·노트 간 연결, 첨부 이미지(로컬 캐시)를 갖춥니다. 휴지통·버전 복구 경로가 있습니다.

**생활** — 구독·생활납기·인물(안부)·경조사·저축 다섯 카드. 결제 D-day, 체험 종료 임박, 미납 경과, 연락 주기 임박을 배지로 알려주고, 월간 달력 셀 아래에는 납기·구독 회차 칩이 붙습니다. 6개월 지출 추이·연간 전망·카테고리 합계를 함께 보여줍니다.

**동기화** — SQLite 로컬 저장소가 정본이고, Google Calendar·CalDAV·ICS 가져오기를 provider로 붙일 수 있습니다. 계정 없이 로컬 단독으로도 완전히 동작합니다.

## 기술 스택

Rust 워크스페이스 + [Dioxus 0.7](https://dioxuslabs.com) 데스크톱(shell). 도메인(`crates/domain`) — 저장소(`crates/storage`, SQLite) — 유스케이스(`crates/application`) — UI(`app/`)로 계층이 나뉘고, 외부 연동은 provider 크레이트(`provider-google`·`provider-caldav`·`provider-ics`·`provider-microsoft`)로 격리합니다. 노트 에디터는 CodeMirror 6(`app/editor`).

## 빌드·실행

```bash
# 실행 (release)
cargo run -p calendar --release

# 테스트
cargo test --workspace

# UI 테스트 브리지 포함 빌드 (127.0.0.1 전용, 로컬 검증용)
cargo run -p calendar --features uitest -- --ui-test --port 8765
```

macOS 기준이며, 데이터는 기본으로 실행 위치의 `calendar-rs-data/`에 저장됩니다(`APPDATA` 환경 변수로 루트 변경 가능).

## 저장소 구조

```
app/                     Dioxus UI 셸 — 뷰·컴포넌트·상태·에디터 브리지
crates/domain            이벤트·노트·생활 정본 모델과 규칙
crates/storage           SQLite 저장소(마이그레이션 포함)
crates/application       유스케이스·AppCommand 경계(도구 정책 포함)
crates/provider-*        Google / CalDAV / ICS / Microsoft 연동
crates/ai                AI 패널 백엔드
docs/                    설계 문서·계획·스크린샷 에셋
tools/                   ui-verify 드라이버, mock 계정 서버 등 보조 도구
```

## 라이선스

**Modified MIT + Commons Clause + Media Restrictions** (전문: [`LICENSE`](./LICENSE)). MIT 권한 부여 + 다음 제약:

1. **Commons Clause** — Software를 유료/consideration으로 제3자에게 제공(SaaS·호스팅·white-label·rebrand 포함)하는 **판매 금지**. 즉 OSI 정의의 "오픈소스"가 아니라 **source-available**.
2. **Media Restriction** — 저작권자 사전 서면 동의 없이 Software 소스코드·UI·파생물로 **공개 미디어 콘텐츠**(YouTube·Twitch·블로그 등에서의 방송·데모·리뷰·분석, 특히 타인 소유를 암시하는 상업/자기홍보 목적) 생성 금지.
3. 위반 시 권리 즉시 종료 · DMCA Takedown / YouTube Copyright Strike 등 집행.

Copyright © 2026 KLIC Co., Ltd.
