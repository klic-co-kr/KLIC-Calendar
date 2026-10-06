# Purpose: Describe the helper-module area for the main PlanB Calendar renderer.

# renderer/app guide

## What belongs here
- Small renderer helper files used by `renderer/app.dc.html`
- Behavior-preserving extractions that reduce the size of the single-file DC renderer

## Current files
- `planb-core.js` — base constants and foundational pure helpers used by `app.dc.html`; now keeps the shared date/time, color, event, and small view helper set
- `planb-core-create.js` — split-out create modal helper extension layer for attendee summaries, create date/time/color seeds, and reminder/create modal summaries
- `planb-core-settings.js` — split-out settings/account/widget helper extension layer for settings tabs, account customization, alert controls, and widget panel summaries
- `planb-core-panels.js` — split-out panel/helper extension layer for notifications, toast menus, search results, peek/tour positioning, session badge helpers, and ICS panel helpers
- `planb-render-helpers.js` — Component prototype registration bundle for extracted render calculation/view-model helper methods used by `app.dc.html`
- `planb-render-view-helpers.js` — Component prototype registration bundle for extracted render view helper methods used by `app.dc.html`
- `planb-render-layout-helpers.js` — Component prototype registration bundle for extracted calendar layout / month-week / time-grid helper methods used by `app.dc.html`
- `planb-event-detail-helpers.js` — Component prototype registration bundle for the event-detail sidebar (top-tile mode, web-meeting brand, overlay style, and same-day vertical paging) used by `app.dc.html`
- `planb-recents-helpers.js` — Component prototype registration bundle that records/queries the user's frequent+recent title/location/email values in localStorage for form autocomplete
- `planb-color-filter-helpers.js` — Component prototype registration bundle for the sidebar "by event color" filter (usage counts, rows, toggles; persisted in plan_color_filter)
- `planb-dragmove-helpers.js` — Component prototype registration bundle for drag-and-drop event moving (month=date, week/day=date+time with 15-min snap, all-day↔timed conversion) with a before→after confirm dialog; reuses the existing Google/MS updateEvent path
- `planb-departure-helpers.js` — Component prototype registration bundle for the departure alert ("time to leave"): candidate selection, destination geocoding, route(traffic) cache, departure-time/state (pre-warning/leave-now/late) computation, firing, and suppression of the normal reminder for located events
- `planb-caldav-helpers.js` — Component prototype registration bundle for the CalDAV(Apple iCloud) provider: connect/disconnect, event load + `mapCalDavEvent` normalizer, per-calendar color, and write-spec
- `planb-notion-helpers.js` — Component prototype registration bundle for the Notion(database) provider: OAuth connect/disconnect, data source discovery, date-property mapping (`setNotionMapping`/auto-map single candidate), event load + `mapNotionEvent` normalizer. Backend: `src/notion.js`. Design: `desktop-app/NOTION_INTEGRATION_DESIGN.md`
- `planb-daycols-helpers.js` — Component prototype registration bundle for "캘린더별 나란히 보기"(side-by-side, `view:'sbs'`): per-calendar column enumeration (`_sbsCalendars`), provider marks (`_sbsMark`), per-column build (`_sbsBuildCol`: outline chips + 계단식 겹침 + per-column all-day stack + 읽기전용/생성 게이트), and frame data (`_buildSbsData`). Design: `desktop-app/SIDEBYSIDE_DAYVIEW_DESIGN.md`. Phase 1 (컬럼 선택 피커·드래그 재정렬 = Phase 2)

## Rules
- **ABSOLUTE:** New-feature logic must NOT be added inline to `app.dc.html`. Put it in a dedicated `planb-<feature>-helpers.js` here (register-on-prototype pattern). See [`../APP_DC_RULES.md`](../APP_DC_RULES.md). Bug fixes to existing inline code are the only exception.
- Keep files under 500 lines.
- Preserve runtime behavior and public binding contracts.
- Re-read `../DC_RUNTIME_RULES.md` before changing browser load order, helper registration hooks, `support.js`, or DC template/runtime semantics.
- If a helper split changes browser script order or registration contracts, update `app.dc.html`, `tests/load-planb-core.js`, `tests/planb-core-smoke.js`, and the relevant README entries in the same pass.
- Do not move template markup here until `x-import`/`dc-import` loading has been explicitly verified in both dev and packaged builds.
