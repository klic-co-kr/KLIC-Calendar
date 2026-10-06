# ui-test 브리지 API 계약

`cargo run -p calendar --features uitest -- --ui-test [옵션]` 에서만 열린다(`uitest` feature 게이트 — release·일반 실행 미포함). 127.0.0.1 전용, 인증 없음(로컬 검증 전용 — 외부 인터페이스 미개방).

## 부팅 인자

| 인자 | 기본 | 설명 |
|---|---|---|
| `--port N` | 8765 | 브리지 포트 |
| `--data-dir PATH` | 프로세스 수명 tempdir | 재기동 영속성 검증용. 수명은 호출자가 소유 |
| `--fixture LIST` | 없음 | 쉼표 구분. `seed` = 고정 시드 1회(마커 `uiTest.seeded`로 재기동 중복 방지) · `legacy` = 내장 레거시 Electron 루트를 이관 루트로 주입 · 그 외 = 레거시 루트 디렉터리 경로 |

ui-test 부팅은 fixture가 없으면 레거시 이관 루트를 비운다(실 사용자 `~/Library/Application Support/PlanB Calendar` 미접촉).

## 엔드포인트

| 경로 | 메서드 | 본문 | 응답/효과 |
|---|---|---|---|
| `/ping` | GET | — | `{ok:true}` |
| `/state` | GET | — | `{view, anchor, settings{...}, items[{title,date,all_day}], tasks[{title,done}], settings_open, editor_open, detail_open}` (UiState 스냅숏) |
| `/db/settings` | GET | — | `{settings:{키:값}}` — 하이드레이트 24키의 저장소 원본(저장된 키만) |
| `/db/events` | GET | — | `{count, titles}` — 전 기간 고유 이벤트(반복은 1건) |
| `/eval` | POST | `{js}` | `{result}` — WKWebView evaluate_script(예외는 500 `{error}`) |
| `/click` | POST | `{sel}` | `{clicked:{found}}` — `querySelector(sel).click()`(실물 dioxus 핸들러) |
| `/key` | POST | `{key, ctrl?}` | 단축키 주입. `key` = 단일 문자·`ArrowLeft`/`Left`·`ArrowRight`/`Right`·`Escape`/`Esc`. 네이티브 키 핸들러와 같은 `views::apply_shortcut` 경로(OS 디코딩만 생략) |
| `/dispatch` | POST | `{cmd, ...}` | `life_csv {text}`(생활 CSV 내보내기 형식 텍스트 → parse_life_csv 계획 발행 + 생활 스냅샷 재로딩, 응답 `{applied, failed, skipped}`) · `seed` · `seed_stress` · `update_setting {key,value}` · `set_overlay {mode: Widget\|Disabled\|DesktopLocked}` — service 경로. 시드 후 화면 자동 재로딩, overlay 효과는 위젯 버스로 발행 |
| `/reset` | POST | — | 전 이벤트·할 일 삭제 → `seed` 재적재 → UI 초기화(월·오늘·패널 닫힘). 설정은 삭제 command가 없어 유지 — 완전 격리는 재기동 |
| `/shot` | GET | — | 메인 창 PNG(`screencapture -l <windowNumber>` — 가려져도 창 내용만) |

## 고정 시드(`seed`)

로컬 기본 캘린더, 2026-09(KST): `시드 단일 타임드` 9/16 10:00–11:00 · `시드 겹침 타임드` 9/16 10:30–11:30 · `시드 다일 종일` 9/17–9/19 · `시드 자정 넘김` 9/18 23:30–9/19 00:30 · `시드 주간 반복` 9/14 10:00 주간 3회. 할 일: `시드 할 일 1`·`시드 할 일 2`·`시드 완료 할 일`(완료), 마감 9/18.

## 레거시 fixture(`legacy`)

`<data-dir>/legacy-fixture/PlanB Calendar/` 에 생성: todos 3(완료 1) + `gt:` 미러 1(이관 제외), `plan_settings` = `weekMon:false, t24:false, showWeekNum:true, overlapThreshold:42, defaultAlertMin:15`, 위젯 인스턴스 1(unlocked).
