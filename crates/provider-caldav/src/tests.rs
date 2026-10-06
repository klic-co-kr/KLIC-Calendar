use super::*;
use domain::chrono::{NaiveDate, TimeZone, Utc};
use provider_api::HttpResponse;

/// 요청 (메서드, URL, 본문 일부) 로 응답을 고르는 가짜 서버.
struct FakeDav {
    routes: Vec<(HttpMethod, &'static str, &'static str, u16, String)>,
    log: Mutex<Vec<(HttpMethod, String, String, String)>>,
}

impl HttpTransport for FakeDav {
    fn execute<'a, 'b>(&'a self, req: HttpRequest) -> Pin<Box<dyn Future<Output = ProviderResult<HttpResponse>> + Send + 'b>>
    where
        'a: 'b,
        Self: 'b,
    {
        Box::pin(async move {
            let body = String::from_utf8_lossy(req.body.as_deref().unwrap_or_default()).to_string();
            let auth = req.headers.iter().find(|(k, _)| k == "Authorization").map(|(_, v)| v.clone()).unwrap_or_default();
            self.log.lock().unwrap().push((req.method, req.url.clone(), body.clone(), auth));
            for (m, u, needle, st, resp) in &self.routes {
                if *m == req.method && req.url.ends_with(u) && body.contains(needle) {
                    return Ok(HttpResponse { status: *st, headers: vec![], body: resp.clone().into_bytes() });
                }
            }
            Ok(HttpResponse { status: 404, headers: vec![], body: vec![] })
        })
    }
}

fn block<F: Future>(f: F) -> F::Output {
    // 의존성 없는 단순 실행기 — 가짜 transport는 즉시 완료된다.
    use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
    fn noop(_: *const ()) {}
    fn clone(p: *const ()) -> RawWaker {
        RawWaker::new(p, &VT)
    }
    static VT: RawWakerVTable = RawWakerVTable::new(clone, noop, noop, noop);
    let waker = unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VT)) };
    let mut cx = Context::from_waker(&waker);
    let mut f = Box::pin(f);
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
    }
}

const ICS_A: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:naver-a\r\nDTSTART;TZID=Asia/Seoul:20260916T140000\r\nDTEND;TZID=Asia/Seoul:20260916T150000\r\nSUMMARY:네이버 회의\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
const ICS_B: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:naver-b\r\nDTSTART;VALUE=DATE:20260925\r\nDTEND;VALUE=DATE:20260926\r\nSUMMARY:추석 가족 모임\r\nRRULE:FREQ=YEARLY\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

fn naver_like() -> FakeDav {
    let principal = r#"<?xml version="1.0"?><D:multistatus xmlns:D="DAV:"><D:response><D:href>/</D:href><D:propstat><D:prop><D:current-user-principal><D:href>/principals/users/tester/</D:href></D:current-user-principal></D:prop></D:propstat></D:response></D:multistatus>"#;
    let home = r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:" xmlns:cal="urn:ietf:params:xml:ns:caldav"><d:response><d:href>/principals/users/tester/</d:href><d:propstat><d:prop><cal:calendar-home-set><d:href>/calendars/tester/</d:href></cal:calendar-home-set></d:prop></d:propstat></d:response></d:multistatus>"#;
    let list = r##"<?xml version="1.0"?><multistatus xmlns="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav" xmlns:I="http://apple.com/ns/ical/">
<response><href>/calendars/tester/</href><propstat><prop><resourcetype><collection/></resourcetype></prop></propstat></response>
<response><href>/calendars/tester/default/</href><propstat><prop><displayname>내 캘린더</displayname><resourcetype><collection/><C:calendar/></resourcetype><C:supported-calendar-component-set><C:comp name="VEVENT"/></C:supported-calendar-component-set><I:calendar-color>#5AB98BFF</I:calendar-color></prop></propstat></response>
<response><href>/calendars/tester/todo/</href><propstat><prop><displayname>할 일</displayname><resourcetype><collection/><C:calendar/></resourcetype><C:supported-calendar-component-set><C:comp name="VTODO"/></C:supported-calendar-component-set></prop></propstat></response>
</multistatus>"##;
    // 네이버 관측: calendar-query가 href+etag만.
    let query = r#"<?xml version="1.0"?><D:multistatus xmlns:D="DAV:"><D:response><D:href>/calendars/tester/default/</D:href><D:propstat><D:prop/></D:propstat></D:response><D:response><D:href>/calendars/tester/default/a.ics</D:href><D:propstat><D:prop><D:getetag>"e-a"</D:getetag></D:prop></D:propstat></D:response><D:response><D:href>/calendars/tester/default/b.ics</D:href><D:propstat><D:prop><D:getetag>"e-b"</D:getetag></D:prop></D:propstat></D:response></D:multistatus>"#;
    let multiget = format!(
        r#"<?xml version="1.0"?><D:multistatus xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><D:response><D:href>/calendars/tester/default/a.ics</D:href><D:propstat><D:prop><D:getetag>"e-a"</D:getetag><C:calendar-data>{ICS_A}</C:calendar-data></D:prop></D:propstat></D:response><D:response><D:href>/calendars/tester/default/b.ics</D:href><D:propstat><D:prop><D:getetag>"e-b"</D:getetag><C:calendar-data><![CDATA[{ICS_B}]]></C:calendar-data></D:prop></D:propstat></D:response></D:multistatus>"#
    );
    FakeDav {
        routes: vec![
            (HttpMethod::Propfind, "caldav.test/", "current-user-principal", 207, principal.into()),
            (HttpMethod::Propfind, "/principals/users/tester/", "calendar-home-set", 207, home.into()),
            (HttpMethod::Propfind, "/calendars/tester/", "displayname", 207, list.into()),
            (HttpMethod::Report, "/calendars/tester/default/", "calendar-query", 207, query.into()),
            (HttpMethod::Report, "/calendars/tester/default/", "calendar-multiget", 207, multiget),
        ],
        log: Mutex::new(vec![]),
    }
}

fn creds() -> CaldavCredentials {
    CaldavCredentials { username: "tester".into(), password: "abcd efgh".into() }
}

#[test]
fn discovery_follows_principal_home_and_filters_vevent() {
    let t = Arc::new(naver_like());
    let c = DavClient::new(t.clone(), creds());
    let cals = block(c.discover("https://caldav.test/")).unwrap();
    assert_eq!(cals, vec![RemoteCalendar {
        url: "https://caldav.test/calendars/tester/default/".into(),
        title: "내 캘린더".into(),
        color: Some("#5AB98B".into()),
    }]);
    let log = t.log.lock().unwrap();
    // Basic 인증 — 앱 비밀번호 공백 제거("abcd efgh" → "abcdefgh").
    let expect = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode("tester:abcdefgh"));
    assert!(log.iter().all(|(_, _, _, a)| *a == expect));
    assert_eq!(log[0].0, HttpMethod::Propfind);
}

#[test]
fn naver_style_query_then_multiget_and_normalizes() {
    let t = Arc::new(naver_like());
    let acct = AccountId::generate();
    let cal = CalendarId::generate();
    let p = CaldavProvider::new(
        acct,
        "tester",
        DavClient::new(t.clone(), creds()),
        vec![CaldavCalendarBinding { calendar_id: cal, url: "https://caldav.test/calendars/tester/default/".into(), title: "내 캘린더".into(), color: None }],
        TzName::new("Asia/Seoul").unwrap(),
    );
    let win_s = Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap().fixed_offset();
    let win_e = Utc.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap().fixed_offset();
    let page = block(p.sync(SyncRequest { account_id: acct, time_min: win_s, time_max: win_e, cursor: None, trim_window: false })).unwrap();
    let mut titles: Vec<_> = page.events.iter().map(|e| (e.title.clone(), e.source.remote_id.clone(), e.revision.clone())).collect();
    titles.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(titles, vec![
        ("네이버 회의".into(), Some("naver-a".into()), Revision::ETag("e-a".into())),
        ("추석 가족 모임".into(), Some("naver-b".into()), Revision::ETag("e-b".into())),
    ]);
    assert!(page.events.iter().all(|e| e.source.provider == ProviderKind::CalDav && e.calendar_id == cal));
    let yearly = page.events.iter().find(|e| e.title == "추석 가족 모임").unwrap();
    assert!(yearly.recurrence.is_some());
    assert_eq!(yearly.when.wall_start().date(), NaiveDate::from_ymd_opt(2026, 9, 25).unwrap());
    // multiget 요청이 두 href를 모두 담았다.
    let log = t.log.lock().unwrap();
    let mg = log.iter().find(|(_, _, b, _)| b.contains("calendar-multiget")).unwrap();
    assert!(mg.2.contains("/calendars/tester/default/a.ics") && mg.2.contains("b.ics"));
}

#[test]
fn empty_response_guard_and_auth_error() {
    let mut fake = naver_like();
    // 두 번째 조회부터 빈 결과.
    let acct = AccountId::generate();
    let binding = CaldavCalendarBinding { calendar_id: CalendarId::generate(), url: "https://caldav.test/calendars/tester/default/".into(), title: "x".into(), color: None };
    let p = CaldavProvider::new(acct, "t", DavClient::new(Arc::new(naver_like()), creds()), vec![binding.clone()], TzName::new("Asia/Seoul").unwrap());
    let req = SyncRequest {
        account_id: acct,
        time_min: Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap().fixed_offset(),
        time_max: Utc.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap().fixed_offset(),
        cursor: None,
        trim_window: false,
    };
    assert_eq!(block(p.sync(req.clone())).unwrap().events.len(), 2);
    fake.routes.retain(|r| r.1 != "/calendars/tester/default/");
    fake.routes.push((HttpMethod::Report, "/calendars/tester/default/", "calendar-query", 207,
        r#"<?xml version="1.0"?><D:multistatus xmlns:D="DAV:"></D:multistatus>"#.into()));
    let p2 = CaldavProvider::new(acct, "t", DavClient::new(Arc::new(fake), creds()), vec![binding], TzName::new("Asia/Seoul").unwrap());
    p2.seed_counts([("https://caldav.test/calendars/tester/default/".to_string(), 2)].into());
    assert_eq!(block(p2.sync(req.clone())).unwrap_err(), ProviderError::InvalidRemoteData, "빈 응답 가드");
    // 401 → AuthenticationRequired.
    let bad = FakeDav { routes: vec![(HttpMethod::Propfind, "caldav.test/", "", 401, String::new())], log: Mutex::new(vec![]) };
    assert_eq!(block(DavClient::new(Arc::new(bad), creds()).discover("https://caldav.test/")).unwrap_err(), ProviderError::AuthenticationRequired);
}

#[test]
fn icloud_style_inline_cdata_no_multiget() {
    let items = format!(
        r#"<?xml version="1.0"?><multistatus xmlns="DAV:"><response><href>/1/calendars/home/x.ics</href><propstat><prop><getetag>"9"</getetag><calendar-data xmlns="urn:ietf:params:xml:ns:caldav"><![CDATA[{ICS_A}]]></calendar-data></prop></propstat></response></multistatus>"#
    );
    let r = xml::parse_multistatus(&items).unwrap();
    assert_eq!(r.len(), 1);
    assert!(r[0].props["calendar-data"].contains("UID:naver-a"));
    assert_eq!(r[0].props["getetag"], "\"9\"");
    assert!(xml::parse_multistatus("<not-dav/>").is_none());
    assert!(format!("{:?}", creds()).contains("***") && !format!("{:?}", creds()).contains("abcd"));
}
