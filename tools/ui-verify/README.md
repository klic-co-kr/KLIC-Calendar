# ui-verify — 실물 앱 UI 기계 검증

계획: `docs/plans/2026-09-14-ui-verify-ego-browser.md` · 브리지 계약: `app/src/ui_test/api.md`

```bash
cargo build -p calendar --features uitest
node tools/ui-verify/driver.mjs                 # 전 시나리오
node tools/ui-verify/driver.mjs --only s4,s5    # 일부
node tools/ui-verify/driver.mjs --update-baseline
node tools/ui-verify/driver.mjs --strict-baseline   # 베이스라인 이탈을 실패로
UI_VERIFY_ARGS="--only s1" ego-browser nodejs tools/ui-verify/driver.mjs
```

- 시나리오마다 앱을 새로 띄운다(임시 데이터 루트 — 멱등). 종료 코드: 0 통과 · 1 실패 · 2 드라이버 오류.
- 결과: `report/results.json`, `report/index.html`(불변식 표 + 스크린샷). `report/`는 커밋하지 않는다.
- 베이스라인: `baseline/<이름>.png`. 첫 실행에 등록, 이후 채널 오차 24·변경 픽셀 1% 초과 시 이탈로 표시(기본 WARN). 해상도·폰트·오늘 날짜에 따라 달라지는 기기별 산출물이라 커밋하지 않는다.
- S7은 창 수를 System Events로 세므로 터미널에 보조 기능 권한이 필요하다.
- 환경변수: `UI_VERIFY_BIN`(바이너리, 기본 `~/.cargo-target/debug/calendar`), `UI_VERIFY_OUT`(리포트 경로).

| ID | 시나리오 | 핵심 불변식 |
|---|---|---|
| s1 | 부팅 무결성 | 재기동 하이드레이트 = DB 원본 · CSS 룰 > 200 · 6행×7셀·주번호 트랙 |
| s2 | 월 그리드 배치 | 칩 → 제 날짜 셀 · 다일/자정/반복 범위 · 스트레스에서 행·열 균일 |
| s3 | 설정 토글 E2E | UI → signal → DB → 렌더(weekMon·주번호·주말·다크 토큰) |
| s4 | 일정 등록 E2E | 빈 셀 → 에디터 → 저장 → DB +1 → 셀 칩 → 재기동 잔존 |
| s5 | 주·일·아젠다 | 키 전환 · 헤더/열 정렬 · 24×42px · 블록 top%·열 · Esc 체인 |
| s6 | 레거시 이관 | weekMon·주번호 적용 · 선주입 키 보존 · todos 3(미러 제외) · 멱등 |
| s7 | 위젯·오버레이 | Widget → 창 +1 · Disabled → 소멸 |
| s8 | 크래시 방어 | 에디터·설정 20회 개폐 · reload 키 이벤트 무해 |
| s9 | 캘린더 관리 | 추가(이름·색) · 색 변경 → 일정색 반영 · 색상 필터(캘린더명) · 표시 토글 · 에디터 선택지 |
| s10 | 리사이즈 적응 | 크기별 배율 · 좁은 창 서랍(☰) · 월 그리드 창 안 · 툴바 무줄바꿈 · lane 수 변화 · 최소 창 |
| s11 | 상태바·도움말·시각선 | 22px · 예정/진행 중 카운트다운 · 클릭 상세 · ? 도움말 · 시각선 오늘 열 |
| s12 | 수동 배율 | Ctrl+=/−/0 · 상태바 −/%/+ · uiZoom 영속·재기동 복원 · 80~150% |
| s13 | 일 뷰 시간 그리드 | 24h 거터 · 블록 top% · 겹침 나란히 · 시각선 · 빈 시간 클릭 → 에디터 |
| s14 | 호버 상세·클릭 편집 | 월 칩·다일 바·주 블록·아젠다 호버 카드(포인터 옆·화면 안·클릭 통과) · 클릭 → 편집기 |
| s43 | 테마 탭 | 일반 탭에서 분리 · 모드 3종·디자인 테마 4종·강조색·컬러 테마·글꼴 → :root 토큰·DB·번들 글꼴 로드 · 라이트/다크 흰 면·대비 회귀 |
