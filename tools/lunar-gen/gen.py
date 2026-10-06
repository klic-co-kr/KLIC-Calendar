#!/usr/bin/env python3
"""한국 음력·24절기 표 생성기 (개발 시 1회 실행 → crates/domain/src/lunar_data.rs).

천문 계산은 PyEphem(VSOP87 전항 + ELP)으로 하고, 날짜는 한국 표준시(KASI 규칙:
1908-04-01~1911-12-31 UTC+8:30, 1912~1954-03-20 UTC+9, 1954-03-21~1961-08-09
UTC+8:30, 이후 UTC+9)로 자른다. 월 규칙은 동아시아 시헌력 규칙:
  * 삭(新月)이 든 날이 초하루.
  * 동지(황경 270°)가 든 달이 11월.
  * 두 11월 사이가 13개월이면 중기(황경 30° 배수)가 없는 첫 달이 윤달.

실행:
  uv venv && uv pip install ephem==4.2 korean-lunar-calendar==0.3.1
  .venv/bin/python tools/lunar-gen/gen.py > crates/domain/src/lunar_data.rs
검증(KASI 표 기반 korean-lunar-calendar 교차 검사): gen.py --verify
"""
import datetime as dt
import math
import sys

import ephem

FIRST_YEAR = 1912
LAST_YEAR = 2100


def kst_offset(d: dt.datetime) -> dt.timedelta:
    """UTC 순간 d에 적용되는 한국 표준시 오프셋(KASI 역서 기준, 서머타임 미적용)."""
    if dt.datetime(1908, 3, 31, 15, 0) <= d < dt.datetime(1911, 12, 31, 15, 30):
        return dt.timedelta(hours=8, minutes=30)
    if dt.datetime(1954, 3, 20, 15, 0) <= d < dt.datetime(1961, 8, 9, 15, 30):
        return dt.timedelta(hours=8, minutes=30)
    if d < dt.datetime(1908, 3, 31, 15, 0):
        return dt.timedelta(hours=8, minutes=27, seconds=52)  # 서울 지방평균시
    return dt.timedelta(hours=9)


def to_kst_date(e: ephem.Date) -> dt.date:
    u = e.datetime()
    return (u + kst_offset(u)).date()


def sun_lon(e: ephem.Date) -> float:
    """겉보기 태양 황경(도, 날짜의 분점 기준)."""
    s = ephem.Sun(e)
    return math.degrees(ephem.Ecliptic(s, epoch=e).lon) % 360.0


def term_time(start: ephem.Date, target: float) -> ephem.Date:
    """start 이후 태양 황경이 target에 처음 도달하는 순간(이분법)."""
    lo = ephem.Date(start)
    # 하루씩 전진해 구간 찾기
    def diff(t):
        return ((sun_lon(t) - target + 180.0) % 360.0) - 180.0

    while diff(lo + 1) < 0 or diff(lo) >= 0:
        if diff(lo) < 0 <= diff(lo + 1):
            break
        lo = ephem.Date(lo + 1)
    hi = ephem.Date(lo + 1)
    for _ in range(50):
        mid = ephem.Date((lo + hi) / 2)
        if diff(mid) < 0:
            lo = mid
        else:
            hi = mid
    return hi


def solar_terms(year: int):
    """year의 24절기(소한 285°부터, 1월→12월 순) KST 날짜."""
    out = []
    t = ephem.Date(dt.datetime(year - 1, 12, 25))
    for i in range(24):
        target = (285 + 15 * i) % 360
        t = term_time(t, target)
        out.append(to_kst_date(t))
        t = ephem.Date(t + 10)
    return out


def new_moons(start: dt.date, end: dt.date):
    out = []
    t = ephem.Date(dt.datetime(start.year, start.month, start.day) - dt.timedelta(days=2))
    while True:
        t = ephem.next_new_moon(t)
        d = to_kst_date(t)
        if d > end:
            break
        out.append(d)
        t = ephem.Date(t + 1)
    return out


def principal_terms(start: dt.date, end: dt.date):
    """중기(황경 30° 배수) 날짜 목록 (황경, 날짜)."""
    out = []
    t = ephem.Date(dt.datetime(start.year, start.month, start.day))
    # 시작점 이후 첫 30° 배수
    lon = sun_lon(t)
    target = (math.floor(lon / 30.0) + 1) * 30 % 360
    while True:
        t = term_time(t, target)
        d = to_kst_date(t)
        if d > end:
            break
        out.append((target, d))
        target = (target + 30) % 360
        t = ephem.Date(t + 20)
    return out


def build_months():
    """(시작일, 월번호, 윤달여부) 목록 — FIRST_YEAR-1 동지 ~ LAST_YEAR+1 동지."""
    start = dt.date(FIRST_YEAR - 2, 11, 1)
    end = dt.date(LAST_YEAR + 2, 2, 28)
    moons = new_moons(start, end)
    terms = principal_terms(start, end)
    solstices = [d for lon, d in terms if lon == 270]
    zhongqi_days = [d for _, d in terms]

    def month_index_containing(day):
        for i in range(len(moons) - 1):
            if moons[i] <= day < moons[i + 1]:
                return i
        raise ValueError(day)

    labels = {}
    for a, b in zip(solstices, solstices[1:]):
        ia = month_index_containing(a)
        ib = month_index_containing(b)
        n = ib - ia  # 11월(a) 부터 다음 11월(b) 직전까지 달 수
        leap_done = n == 12  # 12개월이면 윤달 없음
        num = 11
        for i in range(ia, ib):
            if i == ia:
                labels[i] = (11, False)
                continue
            has_zq = any(moons[i] <= z < moons[i + 1] for z in zhongqi_days)
            if not leap_done and not has_zq:
                labels[i] = (num, True)
                leap_done = True
                continue
            num = num % 12 + 1
            labels[i] = (num, False)
    months = []
    for i in sorted(labels):
        m, leap = labels[i]
        months.append((moons[i], (moons[i + 1] - moons[i]).days, m, leap))
    return months


def build_years(months):
    """음력 연도별 (정월 초하루, [월 길이...], 윤달 번호 or 0)."""
    years = {}
    cur = None
    for start, length, m, leap in months:
        if m == 1 and not leap:
            cur = start.year
            years[cur] = {"new_year": start, "lens": [], "leap": 0}
        if cur is None:
            continue
        years[cur]["lens"].append(length)
        if leap:
            years[cur]["leap"] = m
    return {y: v for y, v in years.items() if FIRST_YEAR <= y <= LAST_YEAR}


def emit(years, terms):
    print("//! 자동 생성 — tools/lunar-gen/gen.py (PyEphem 천문 계산, KST). 손으로 고치지 말 것.")
    print("//!")
    print("//! LUNAR_YEARS[i] = 음력 FIRST_YEAR+i 년: 비트 0..=12 = 월 길이(1=대월 30일,")
    print("//! 비트 k = k번째 달, 윤달 포함 순서), 비트 13..=16 = 윤달 번호(0=없음),")
    print("//! 비트 17..=23 = 정월 초하루의 양력 1월 1일 기준 일수 오프셋.")
    print("//! SOLAR_TERM_DAYS[i] = 양력 FIRST_YEAR+i 년 24절기(소한부터) 일(day-of-month).")
    print()
    print(f"pub(crate) const FIRST_YEAR: i32 = {FIRST_YEAR};")
    print(f"pub(crate) const LAST_YEAR: i32 = {LAST_YEAR};")
    print()
    print(f"pub(crate) const LUNAR_YEARS: [u32; {LAST_YEAR - FIRST_YEAR + 1}] = [")
    for y in range(FIRST_YEAR, LAST_YEAR + 1):
        v = years[y]
        bits = 0
        for k, ln in enumerate(v["lens"]):
            assert ln in (29, 30), (y, v)
            if ln == 30:
                bits |= 1 << k
        assert len(v["lens"]) == (13 if v["leap"] else 12), (y, v)
        off = (v["new_year"] - dt.date(y, 1, 1)).days
        assert 0 <= off < 128
        bits |= v["leap"] << 13
        bits |= off << 17
        print(f"    0x{bits:06x}, // {y} 설 {v['new_year']} 윤{v['leap']}")
    print("];")
    print()
    print(f"pub(crate) const SOLAR_TERM_DAYS: [[u8; 24]; {LAST_YEAR - FIRST_YEAR + 1}] = [")
    for y in range(FIRST_YEAR, LAST_YEAR + 1):
        ds = terms[y]
        for i, d in enumerate(ds):
            assert d.year == y and d.month == i // 2 + 1, (y, i, d)
        print("    [" + ", ".join(str(d.day) for d in ds) + f"], // {y}")
    print("];")


def verify(years):
    from korean_lunar_calendar import KoreanLunarCalendar

    cal = KoreanLunarCalendar()
    bad = 0
    checked = 0
    for y in range(max(FIRST_YEAR, 1900), min(LAST_YEAR, 2049) + 1):
        v = years[y]
        # 날짜 단위 교차 검사: 매 달 초하루
        cur = v["new_year"]
        m = 1
        for k, ln in enumerate(v["lens"]):
            is_leap = bool(v["leap"]) and k == v["leap"]
            mm = v["leap"] if is_leap else (m)
            cal.setSolarDate(cur.year, cur.month, cur.day)
            got = (cal.lunarYear, cal.lunarMonth, cal.lunarDay, bool(cal.isIntercalation))
            want = (y, mm, 1, is_leap)
            checked += 1
            if got != want:
                bad += 1
                print(f"MISMATCH {cur}: kasi={got} ours={want}", file=sys.stderr)
            if not is_leap:
                m += 1
            cur = cur + dt.timedelta(days=ln)
    print(f"verified month starts: {checked}, mismatches: {bad}", file=sys.stderr)
    return bad


def main():
    months = build_months()
    years = build_years(months)
    if "--verify" in sys.argv:
        sys.exit(1 if verify(years) else 0)
    terms = {y: solar_terms(y) for y in range(FIRST_YEAR, LAST_YEAR + 1)}
    emit(years, terms)


if __name__ == "__main__":
    main()
