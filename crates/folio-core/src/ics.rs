//! A deliberately small, strict-but-forgiving iCalendar (RFC 5545) reader for Canvas exports.
//!
//! It is pure (no I/O, no database) and treats every value as untrusted data. It understands
//! line folding, text escaping, repeated/quoted parameters, `VALUE=DATE` all-day dates, UTC
//! times, `TZID` times and floating times. Anything it can't represent faithfully is reported
//! as a skipped entry or a warning instead of being guessed at.

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use chrono_tz::Tz;
use serde::Serialize;

use crate::error::{FolioError, Result};
use crate::time;

/// Hard cap on input size; a Canvas term export is typically a few hundred KB.
pub const MAX_BYTES: usize = 10 * 1024 * 1024;
const MAX_TITLE: usize = 300;
const MAX_NOTES: usize = 8_000;
const MAX_LOCATION: usize = 300;

#[derive(Debug, Clone)]
pub struct Prop {
    pub name: String,
    pub params: Vec<(String, String)>,
    pub value: String,
    pub line: usize,
}

impl Prop {
    pub fn param(&self, key: &str) -> Option<&str> {
        self.params.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, Clone)]
pub struct Component {
    pub name: String,
    pub line: usize,
    pub props: Vec<Prop>,
}

impl Component {
    pub fn get(&self, name: &str) -> Option<&Prop> {
        self.props.iter().find(|p| p.name == name)
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warning,
}

#[derive(Debug, Clone, Serialize)]
pub struct Issue {
    pub code: &'static str,
    pub severity: Severity,
    pub line: Option<usize>,
    pub uid: Option<String>,
    pub title: Option<String>,
    pub message: String,
}

#[derive(Debug, Default)]
pub struct Calendar {
    pub events: Vec<Component>,
    /// Components we read but do not import (VTODO, VJOURNAL, …), with their line numbers.
    pub unsupported: Vec<Component>,
    pub issues: Vec<Issue>,
    pub calendar_name: Option<String>,
}

/// Undo RFC 5545 line folding: CRLF (or LF) followed by a single space or tab continues the
/// previous line. Returns logical lines paired with the 1-based physical line they started on.
pub fn unfold(text: &str) -> Vec<(usize, String)> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut out: Vec<(usize, String)> = Vec::new();
    for (i, raw) in text.split('\n').enumerate() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if (line.starts_with(' ') || line.starts_with('\t')) && !out.is_empty() {
            out.last_mut().unwrap().1.push_str(&line[1..]);
        } else if !line.trim().is_empty() {
            out.push((i + 1, line.to_string()));
        }
    }
    out
}

/// Split `NAME;P1=a;P2="b:c":value` into a property. Colons inside quoted params are respected.
pub fn parse_prop(line_no: usize, line: &str) -> Option<Prop> {
    let mut in_quotes = false;
    let mut colon = None;
    for (i, ch) in line.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ':' if !in_quotes => {
                colon = Some(i);
                break;
            }
            _ => {}
        }
    }
    let colon = colon?;
    let (head, value) = (&line[..colon], &line[colon + 1..]);
    let mut parts = split_unquoted(head, ';').into_iter();
    let name = parts.next()?.trim().to_ascii_uppercase();
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return None;
    }
    let params = parts
        .filter_map(|p| {
            let (k, v) = p.split_once('=')?;
            Some((k.trim().to_ascii_uppercase(), v.trim().trim_matches('"').to_string()))
        })
        .collect();
    Some(Prop { name, params, value: value.to_string(), line: line_no })
}

fn split_unquoted(s: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut in_quotes = false;
    for (i, ch) in s.char_indices() {
        if ch == '"' {
            in_quotes = !in_quotes;
        } else if ch == sep && !in_quotes {
            out.push(&s[start..i]);
            start = i + ch.len_utf8();
        }
    }
    out.push(&s[start..]);
    out
}

/// Decode TEXT escapes (`\\`, `\;`, `\,`, `\n`/`\N`) and strip control characters.
pub fn unescape_text(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') | Some('N') => out.push('\n'),
                Some(',') => out.push(','),
                Some(';') => out.push(';'),
                Some('\\') => out.push('\\'),
                Some(other) => out.push(other),
                None => {}
            }
        } else if c.is_control() && c != '\t' {
            // drop stray CR and other control characters
        } else {
            out.push(c);
        }
    }
    out
}

fn clamp(s: String, max: usize) -> String {
    if s.chars().count() <= max {
        s
    } else {
        let mut t: String = s.chars().take(max).collect();
        t.push('…');
        t
    }
}

pub fn clean_line(s: &str, max: usize) -> String {
    let collapsed = s.split_whitespace().collect::<Vec<_>>().join(" ");
    clamp(collapsed, max)
}

pub fn clean_notes(s: &str) -> String {
    let lines: Vec<&str> = s.lines().map(|l| l.trim_end()).collect();
    let joined = lines.join("\n");
    clamp(joined.trim().to_string(), MAX_NOTES)
}

/// Parse an iCalendar document into components. Structural problems that make the whole file
/// untrustworthy (not iCalendar, binary data, too large) are errors; local problems are issues.
pub fn parse(text: &str) -> Result<Calendar> {
    if text.len() > MAX_BYTES {
        return Err(FolioError::InvalidCalendar(format!(
            "The file is {} MB; the limit is {} MB.",
            text.len() / (1024 * 1024),
            MAX_BYTES / (1024 * 1024)
        )));
    }
    if text.contains('\0') {
        return Err(FolioError::InvalidCalendar("The file contains binary data; expected a text .ics calendar.".into()));
    }
    let lines = unfold(text);
    let first = lines.first().map(|(_, l)| l.trim().to_ascii_uppercase());
    if first.as_deref() != Some("BEGIN:VCALENDAR") {
        return Err(FolioError::InvalidCalendar(
            "This doesn't look like an iCalendar file. It should start with BEGIN:VCALENDAR.".into(),
        ));
    }

    let mut cal = Calendar::default();
    // Stack of open components; index 0 is VCALENDAR.
    let mut stack: Vec<Component> = Vec::new();
    let mut ended = false;

    for (line_no, line) in &lines {
        let Some(prop) = parse_prop(*line_no, line) else {
            cal.issues.push(Issue {
                code: "malformed_line",
                severity: Severity::Warning,
                line: Some(*line_no),
                uid: None,
                title: None,
                message: format!("line {line_no} isn't a valid property and was ignored"),
            });
            continue;
        };
        match prop.name.as_str() {
            "BEGIN" => {
                let name = prop.value.trim().to_ascii_uppercase();
                stack.push(Component { name, line: *line_no, props: Vec::new() });
            }
            "END" => {
                let name = prop.value.trim().to_ascii_uppercase();
                let Some(top) = stack.pop() else {
                    cal.issues.push(Issue {
                        code: "unbalanced",
                        severity: Severity::Warning,
                        line: Some(*line_no),
                        uid: None,
                        title: None,
                        message: format!("END:{name} on line {line_no} has no matching BEGIN"),
                    });
                    continue;
                };
                if top.name != name {
                    cal.issues.push(Issue {
                        code: "unbalanced",
                        severity: Severity::Warning,
                        line: Some(*line_no),
                        uid: None,
                        title: None,
                        message: format!(
                            "END:{name} on line {line_no} closes BEGIN:{} from line {}; that block was discarded",
                            top.name, top.line
                        ),
                    });
                    // Keep the structure sane: if this END matches an outer block, unwind to it.
                    if let Some(pos) = stack.iter().rposition(|c| c.name == name) {
                        stack.truncate(pos + 1);
                        let outer = stack.pop().unwrap();
                        finish(&mut cal, outer, stack.len(), &mut ended);
                    }
                    continue;
                }
                finish(&mut cal, top, stack.len(), &mut ended);
            }
            _ => {
                if let Some(top) = stack.last_mut() {
                    if top.name == "VCALENDAR" && prop.name == "X-WR-CALNAME" {
                        cal.calendar_name = Some(clean_line(&unescape_text(&prop.value), 120));
                    }
                    top.props.push(prop);
                }
            }
        }
    }
    for open in stack.iter().rev() {
        cal.issues.push(Issue {
            code: "unterminated",
            severity: Severity::Warning,
            line: Some(open.line),
            uid: None,
            title: None,
            message: format!("BEGIN:{} on line {} is never closed (file may be truncated)", open.name, open.line),
        });
    }
    let _ = ended;
    Ok(cal)
}

fn finish(cal: &mut Calendar, comp: Component, depth: usize, ended: &mut bool) {
    match (comp.name.as_str(), depth) {
        ("VCALENDAR", 0) => *ended = true,
        ("VEVENT", 1) => cal.events.push(comp),
        // Alarms and time zone sub-blocks are part of their parent; nothing to import.
        ("VALARM", _) | ("VTIMEZONE", _) | ("STANDARD", _) | ("DAYLIGHT", _) => {}
        (_, 1) => cal.unsupported.push(comp),
        _ => {}
    }
}

/// A resolved DTSTART/DTEND.
#[derive(Debug, Clone, PartialEq)]
pub enum When {
    /// A calendar date with no time (`VALUE=DATE`); kept as the same day, never shifted.
    AllDay(NaiveDate),
    /// A concrete instant, plus an optional note (DST adjustment, floating time assumption).
    Instant(DateTime<Utc>, Option<String>),
}

/// Map a handful of Windows zone names (Outlook exports) to IANA; anything else must be IANA.
fn resolve_tzid(tzid: &str) -> Option<Tz> {
    let t = tzid.trim().trim_start_matches('/');
    if let Ok(tz) = t.parse::<Tz>() {
        return Some(tz);
    }
    let mapped = match t {
        "Central Standard Time" => "America/Chicago",
        "Eastern Standard Time" => "America/New_York",
        "Mountain Standard Time" => "America/Denver",
        "Pacific Standard Time" => "America/Los_Angeles",
        "UTC" | "GMT" | "Coordinated Universal Time" => "UTC",
        _ => return None,
    };
    mapped.parse().ok()
}

/// Interpret a date/date-time property. `home` is used for floating times.
pub fn parse_when(prop: &Prop, home: Tz) -> std::result::Result<When, String> {
    let v = prop.value.trim();
    let is_date_param = prop
        .params
        .iter()
        .any(|(k, val)| k == "VALUE" && val.eq_ignore_ascii_case("DATE"));
    if is_date_param || (v.len() == 8 && v.chars().all(|c| c.is_ascii_digit())) {
        let d = NaiveDate::parse_from_str(&v[..v.len().min(8)], "%Y%m%d")
            .map_err(|_| format!("{} has an invalid date {:?}", prop.name, v))?;
        return Ok(When::AllDay(d));
    }
    let (body, utc) = match v.strip_suffix('Z').or_else(|| v.strip_suffix('z')) {
        Some(b) => (b, true),
        None => (v, false),
    };
    let naive = NaiveDateTime::parse_from_str(body, "%Y%m%dT%H%M%S")
        .or_else(|_| NaiveDateTime::parse_from_str(body, "%Y%m%dT%H%M"))
        .map_err(|_| format!("{} has an invalid date-time {:?}", prop.name, v))?;
    if utc {
        return Ok(When::Instant(DateTime::from_naive_utc_and_offset(naive, Utc), None));
    }
    if let Some(tzid) = prop.param("TZID") {
        let tz = resolve_tzid(tzid).ok_or_else(|| format!("{} uses an unknown time zone {:?}", prop.name, tzid))?;
        let (t, note) = time::local_to_utc(tz, naive);
        return Ok(When::Instant(t, note.map(String::from)));
    }
    let (t, note) = time::local_to_utc(home, naive);
    let mut msg = format!("floating time (no time zone) interpreted as {}", home.name());
    if let Some(n) = note {
        msg.push_str("; ");
        msg.push_str(n);
    }
    Ok(When::Instant(t, Some(msg)))
}

pub fn text_prop(c: &Component, name: &str, max: usize) -> Option<String> {
    c.get(name).map(|p| clean_line(&unescape_text(&p.value), max)).filter(|s| !s.is_empty())
}

pub fn notes_prop(c: &Component) -> Option<String> {
    c.get("DESCRIPTION").map(|p| clean_notes(&unescape_text(&p.value))).filter(|s| !s.is_empty())
}

pub fn title_of(c: &Component) -> Option<String> {
    text_prop(c, "SUMMARY", MAX_TITLE + 120)
}

pub fn location_of(c: &Component) -> Option<String> {
    text_prop(c, "LOCATION", MAX_LOCATION)
}

pub const TITLE_MAX: usize = MAX_TITLE;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfolds_crlf_and_lf() {
        let t = "BEGIN:VCALENDAR\r\nSUMMARY:Hello \r\n world\r\n\tagain\nEND:VCALENDAR\n";
        let l = unfold(t);
        assert_eq!(l[1].1, "SUMMARY:Hello worldagain");
        assert_eq!(l[1].0, 2);
    }

    #[test]
    fn folded_multibyte_rejoins() {
        // "é" split across a fold boundary still decodes because we fold on whole lines of a str.
        let t = "BEGIN:VCALENDAR\nSUMMARY:Caf\n é\nEND:VCALENDAR";
        assert_eq!(unfold(t)[1].1, "SUMMARY:Café");
    }

    #[test]
    fn unescapes() {
        assert_eq!(unescape_text(r"a\, b\; c\\d\nnext\Nline"), "a, b; c\\d\nnext\nline");
    }

    #[test]
    fn params_repeated_and_quoted() {
        let p = parse_prop(1, "DTSTART;VALUE=DATE;VALUE=DATE:20261015").unwrap();
        assert_eq!(p.value, "20261015");
        assert_eq!(parse_when(&p, time::planner_tz()), Ok(When::AllDay(NaiveDate::from_ymd_opt(2026, 10, 15).unwrap())));
        let q = parse_prop(2, "DTSTART;TZID=\"America/New_York\":20270122T090000").unwrap();
        match parse_when(&q, time::planner_tz()).unwrap() {
            When::Instant(t, None) => assert_eq!(t.to_rfc3339(), "2027-01-22T14:00:00+00:00"),
            other => panic!("{other:?}"),
        }
        let x = parse_prop(3, "X-LINK;LABEL=\"a:b\":value:with:colons").unwrap();
        assert_eq!(x.value, "value:with:colons");
    }

    #[test]
    fn rejects_non_calendar() {
        assert!(parse("hello world").is_err());
        assert!(parse("BEGIN:VCALENDAR\n\0\0").is_err());
    }

    #[test]
    fn unknown_tz_is_error() {
        let p = parse_prop(1, "DTSTART;TZID=Mars/Olympus:20270122T090000").unwrap();
        assert!(parse_when(&p, time::planner_tz()).is_err());
    }
}
