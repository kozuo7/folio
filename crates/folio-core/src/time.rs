use chrono::{DateTime, Datelike, Duration, LocalResult, NaiveDate, NaiveDateTime, NaiveTime, SecondsFormat, TimeZone, Utc};
use chrono_tz::Tz;

use crate::error::{FolioError, Result};

/// The planner's home time zone. All-day dates are calendar days in this zone and timed
/// deadlines are displayed in it.
pub const DEFAULT_TZ: &str = "America/Chicago";

pub fn planner_tz() -> Tz {
    DEFAULT_TZ.parse().expect("valid tz")
}

/// Current time. `FOLIO_NOW` (RFC 3339) overrides it so tests and screenshots are deterministic.
pub fn now() -> DateTime<Utc> {
    if let Ok(s) = std::env::var("FOLIO_NOW") {
        if let Ok(t) = DateTime::parse_from_rfc3339(&s) {
            return t.with_timezone(&Utc);
        }
    }
    Utc::now()
}

pub fn fmt_ts(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn parse_ts(s: &str) -> Result<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .map(|t| t.with_timezone(&Utc))
        .map_err(|_| FolioError::Validation(format!("invalid timestamp: {s}")))
}

/// Accepts RFC 3339 (`2027-01-20T09:00:00Z`) or a plain date (`2027-01-20`, local midnight).
pub fn parse_since(s: &str, tz: Tz) -> Result<DateTime<Utc>> {
    if let Ok(t) = DateTime::parse_from_rfc3339(s) {
        return Ok(t.with_timezone(&Utc));
    }
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Ok(local_to_utc(tz, d.and_time(NaiveTime::MIN)).0);
    }
    Err(FolioError::Validation(format!(
        "invalid --since value {s:?}: use RFC 3339 like 2027-01-20T09:00:00Z or a date like 2027-01-20"
    )))
}

pub fn parse_date(s: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d")
        .map_err(|_| FolioError::Validation(format!("invalid date {s:?}: use YYYY-MM-DD")))
}

pub fn parse_time(s: &str) -> Result<NaiveTime> {
    let s = s.trim();
    NaiveTime::parse_from_str(s, "%H:%M")
        .or_else(|_| NaiveTime::parse_from_str(s, "%H:%M:%S"))
        .map_err(|_| FolioError::Validation(format!("invalid time {s:?}: use 24-hour HH:MM")))
}

/// Resolve a local wall-clock time to UTC. Returns `(instant, note)` where note explains a DST
/// adjustment (ambiguous → earlier instant; nonexistent → shifted forward one hour).
pub fn local_to_utc(tz: Tz, local: NaiveDateTime) -> (DateTime<Utc>, Option<&'static str>) {
    match tz.from_local_datetime(&local) {
        LocalResult::Single(t) => (t.with_timezone(&Utc), None),
        LocalResult::Ambiguous(a, _) => (a.with_timezone(&Utc), Some("ambiguous local time (DST fall-back); used the earlier instant")),
        LocalResult::None => {
            let shifted = local + Duration::hours(1);
            let t = tz
                .from_local_datetime(&shifted)
                .earliest()
                .map(|t| t.with_timezone(&Utc))
                .unwrap_or_else(|| Utc.from_utc_datetime(&local));
            (t, Some("nonexistent local time (DST spring-forward); shifted one hour later"))
        }
    }
}

/// The instant an all-day item stops being "due today": the last second of that local day.
pub fn end_of_local_day(tz: Tz, d: NaiveDate) -> DateTime<Utc> {
    local_to_utc(tz, d.and_hms_opt(23, 59, 59).unwrap()).0
}

pub fn local_date(tz: Tz, t: DateTime<Utc>) -> NaiveDate {
    t.with_timezone(&tz).date_naive()
}

pub fn local_hm(tz: Tz, t: DateTime<Utc>) -> String {
    t.with_timezone(&tz).format("%H:%M").to_string()
}

/// Monday of the ISO week containing `d`.
pub fn week_start(d: NaiveDate) -> NaiveDate {
    d - Duration::days(d.weekday().num_days_from_monday() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn utc_to_chicago_crosses_midnight() {
        let tz = planner_tz();
        let t = Utc.with_ymd_and_hms(2026, 10, 16, 4, 59, 0).unwrap();
        assert_eq!(local_date(tz, t).to_string(), "2026-10-15");
        assert_eq!(local_hm(tz, t), "23:59");
        // Winter: CST is UTC-6
        let w = Utc.with_ymd_and_hms(2027, 1, 23, 5, 59, 0).unwrap();
        assert_eq!(local_date(tz, w).to_string(), "2027-01-22");
        assert_eq!(local_hm(tz, w), "23:59");
    }
    #[test]
    fn dst_gap() {
        let tz = planner_tz();
        let gap = NaiveDate::from_ymd_opt(2027, 3, 14).unwrap().and_hms_opt(2, 30, 0).unwrap();
        let (_, note) = local_to_utc(tz, gap);
        assert!(note.is_some());
    }
}
