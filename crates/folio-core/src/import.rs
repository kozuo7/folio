//! Turning a parsed calendar into a reviewable plan, and applying that plan atomically.
//!
//! Identity: an imported item is identified by `(semester_id, 'ics', UID)`. Reimporting the same
//! export is a no-op; a changed DTSTART updates the existing row (a "moved deadline") and keeps
//! its local status. Rows absent from a later export are *flagged* (`missing_since`), never
//! deleted. Local fields — completion, a user-chosen course, a user-chosen type, personal tasks —
//! are never touched by an import.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Datelike, Utc};
use chrono_tz::Tz;
use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::error::{FolioError, Result};
use crate::ics::{self, Component, Issue, Severity, When};
use crate::ids;
use crate::model::COURSE_COLORS;
use crate::time;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Candidate {
    pub uid: String,
    pub kind: String,
    pub item_type: Option<String>,
    pub type_unclear: bool,
    pub title: String,
    pub course_label: Option<String>,
    pub all_day: bool,
    pub due_date: String,
    pub due_time: Option<String>,
    pub due_at: String,
    pub ends_at: Option<String>,
    pub location: Option<String>,
    pub notes: Option<String>,
    pub line: usize,
}

#[derive(Debug, Default)]
pub struct Interpreted {
    pub candidates: Vec<Candidate>,
    pub skipped: Vec<Issue>,
    pub warnings: Vec<Issue>,
    pub total_entries: usize,
    pub calendar_name: Option<String>,
}

fn issue(code: &'static str, sev: Severity, line: usize, uid: Option<&str>, title: Option<&str>, message: String) -> Issue {
    Issue { code, severity: sev, line: Some(line), uid: uid.map(String::from), title: title.map(String::from), message }
}

struct TypeRules {
    rules: Vec<(&'static str, Regex)>,
    course_code: Regex,
}

impl TypeRules {
    fn new() -> Self {
        let r = |s: &str| Regex::new(s).unwrap();
        TypeRules {
            rules: vec![
                ("quiz", r(r"(?i)\bquiz(zes)?\b")),
                ("exam", r(r"(?i)\b(exam|midterm|final exam|test)\b")),
                ("discussion", r(r"(?i)\b(discussion|forum)\b")),
                ("lab", r(r"(?i)\blab(oratory)?\b")),
                ("project", r(r"(?i)\bproject\b")),
                ("reading", r(r"(?i)\breadings?\b")),
                ("paper", r(r"(?i)\b(essay|paper|draft)\b")),
                ("homework", r(r"(?i)\b(homework|hw|problem set|pset)\b")),
            ],
            course_code: r(r"\b([A-Z]{2,5})[ \-]?(\d{2,4}[A-Z]?)\b"),
        }
    }

    fn matches(&self, title: &str) -> Vec<&'static str> {
        self.rules.iter().filter(|(_, re)| re.is_match(title)).map(|(t, _)| *t).collect()
    }
}

/// Guess a short course code ("BIO 210") from a raw label, if one is clearly present.
pub fn course_code_from_label(label: &str) -> Option<String> {
    let re = Regex::new(r"\b([A-Z]{2,5})[ \-]?(\d{2,4}[A-Z]?)\b").unwrap();
    re.captures(label).map(|c| format!("{} {}", &c[1], &c[2]))
}

/// "BIO 210 Cell Biology" → "Cell Biology"; a label that is only a code stays as is.
pub fn default_course_name(label: &str) -> String {
    let re = Regex::new(r"^\s*[A-Z]{2,5}[ \-]?\d{2,4}[A-Z]?\s*[-:–—]?\s*").unwrap();
    let rest = re.replace(label, "").trim().to_string();
    if rest.is_empty() { label.to_string() } else { rest }
}

/// Split Canvas's trailing course label: `"Lab 4 [BIO 210 Cell Biology]"` → ("Lab 4", Some(label)).
pub fn split_course_label(summary: &str) -> (String, Option<String>) {
    let s = summary.trim();
    if s.ends_with(']') {
        if let Some(open) = s.rfind('[') {
            let label = s[open + 1..s.len() - 1].trim().to_string();
            let title = s[..open].trim().to_string();
            if !title.is_empty() {
                return (title, if label.is_empty() { None } else { Some(label) });
            }
        }
    }
    (s.to_string(), None)
}

/// Classify parsed VEVENTs into candidates. Pure: no database access.
pub fn interpret(cal: &ics::Calendar, home: Tz) -> Interpreted {
    let rules = TypeRules::new();
    let mut out = Interpreted { calendar_name: cal.calendar_name.clone(), ..Default::default() };
    out.warnings.extend(cal.issues.iter().cloned());
    out.total_entries = cal.events.len() + cal.unsupported.len();

    for c in &cal.unsupported {
        let title = ics::title_of(c);
        out.skipped.push(issue(
            "unsupported_component",
            Severity::Warning,
            c.line,
            c.get("UID").map(|p| p.value.trim()),
            title.as_deref(),
            format!("{} entries aren't supported; skipped", c.name),
        ));
    }

    let mut seen: HashSet<String> = HashSet::new();
    for ev in &cal.events {
        match interpret_event(ev, home, &rules, &mut out.warnings) {
            Ok(cand) => {
                if !seen.insert(cand.uid.clone()) {
                    out.skipped.push(issue(
                        "duplicate_uid",
                        Severity::Warning,
                        ev.line,
                        Some(&cand.uid),
                        Some(&cand.title),
                        "the same UID appears more than once in this file; kept the first occurrence".into(),
                    ));
                    continue;
                }
                out.candidates.push(cand);
            }
            Err(skip) => out.skipped.push(skip),
        }
    }
    out
}

fn interpret_event(ev: &Component, home: Tz, rules: &TypeRules, warnings: &mut Vec<Issue>) -> std::result::Result<Candidate, Issue> {
    let summary = ics::title_of(ev);
    let uid = ev.get("UID").map(|p| ics::clean_line(&ics::unescape_text(&p.value), 300)).filter(|u| !u.is_empty());
    let skip = |code: &'static str, msg: String| issue(code, Severity::Warning, ev.line, uid.as_deref(), summary.as_deref(), msg);

    let Some(uid) = uid.clone() else {
        return Err(skip("missing_uid", "entry has no UID, so it couldn't be matched on reimport; skipped".into()));
    };
    if ev.get("RRULE").is_some() || ev.get("RDATE").is_some() {
        return Err(skip("recurring", "recurring entries (RRULE) aren't expanded in v0.1; skipped".into()));
    }
    if ev.get("RECURRENCE-ID").is_some() {
        return Err(skip("recurrence_override", "override of a recurring entry; skipped".into()));
    }
    if ev.get("STATUS").map(|p| p.value.trim().eq_ignore_ascii_case("CANCELLED")).unwrap_or(false) {
        return Err(skip("cancelled", "entry is marked CANCELLED; skipped".into()));
    }
    let Some(dtstart) = ev.get("DTSTART") else {
        return Err(skip("missing_date", "entry has no DTSTART; skipped".into()));
    };
    let start = ics::parse_when(dtstart, home).map_err(|m| skip("bad_date", format!("{m}; skipped")))?;

    let (raw_title, course_label) = split_course_label(summary.as_deref().unwrap_or(""));
    let mut title = ics::clean_line(&raw_title, ics::TITLE_MAX);
    if title.is_empty() {
        title = "Untitled".into();
        warnings.push(skip("missing_title", "entry has no title; shown as “Untitled”".into()));
    }

    let kind = if uid.starts_with("event-assignment-") || uid.starts_with("event-sub-assignment-") {
        "assignment"
    } else if uid.starts_with("event-calendar-event-") {
        "event"
    } else {
        warnings.push(issue(
            "unrecognized_source",
            Severity::Info,
            ev.line,
            Some(&uid),
            Some(&title),
            "not a Canvas assignment UID; imported as a calendar event, not an assignment".into(),
        ));
        "event"
    };

    let matched = rules.matches(&title);
    let (item_type, type_unclear) = if kind == "event" {
        if matched.iter().any(|t| *t == "exam" || *t == "quiz") {
            warnings.push(issue(
                "event_looks_like_assessment",
                Severity::Info,
                ev.line,
                Some(&uid),
                Some(&title),
                "looks like a quiz or exam but is a calendar event in Canvas; kept as an event, not an assignment".into(),
            ));
        }
        (Some("event".to_string()), false)
    } else {
        match matched.len() {
            0 => (Some("assignment".to_string()), false),
            1 => (Some(matched[0].to_string()), false),
            _ => {
                warnings.push(issue(
                    "ambiguous_type",
                    Severity::Warning,
                    ev.line,
                    Some(&uid),
                    Some(&title),
                    format!("type is unclear (title mentions {}); left unset for you to choose in Courses", matched.join(" and ")),
                ));
                (None, true)
            }
        }
    };

    match &course_label {
        None => warnings.push(issue(
            if kind == "assignment" { "no_course_label" } else { "event_no_course_label" },
            if kind == "assignment" { Severity::Warning } else { Severity::Info },
            ev.line,
            Some(&uid),
            Some(&title),
            "no [course] label in the title; left without a course (assign one in Courses)".into(),
        )),
        Some(label) => {
            let codes: HashSet<String> = rules.course_code.captures_iter(label).map(|c| format!("{} {}", &c[1], &c[2])).collect();
            if codes.len() > 1 {
                let mut list: Vec<_> = codes.into_iter().collect();
                list.sort();
                warnings.push(issue(
                    "ambiguous_course_label",
                    Severity::Warning,
                    ev.line,
                    Some(&uid),
                    Some(&title),
                    format!("course label [{label}] names several courses ({}); kept as one label — check it in Courses", list.join(", ")),
                ));
            }
        }
    }

    let (all_day, due_date, due_time, due_at, note) = match start {
        When::AllDay(d) => (true, d, None, time::end_of_local_day(home, d), None),
        When::Instant(t, note) => (false, time::local_date(home, t), Some(time::local_hm(home, t)), t, note),
    };
    if !(2000..=2100).contains(&due_date.year()) {
        return Err(skip("implausible_date", format!("date {due_date} is outside 2000–2100; skipped")));
    }
    if let Some(n) = note {
        warnings.push(issue("time_adjusted", Severity::Info, dtstart.line, Some(&uid), Some(&title), n));
    }

    let ends_at = match ev.get("DTEND").map(|p| ics::parse_when(p, home)) {
        Some(Ok(When::Instant(t, _))) if kind == "event" && !all_day => {
            if t < due_at {
                warnings.push(issue("end_before_start", Severity::Warning, ev.line, Some(&uid), Some(&title), "ends before it starts; end time ignored".into()));
                None
            } else {
                Some(time::fmt_ts(t))
            }
        }
        Some(Err(m)) => {
            warnings.push(issue("bad_end", Severity::Warning, ev.line, Some(&uid), Some(&title), format!("{m}; end time ignored")));
            None
        }
        _ => None,
    };

    Ok(Candidate {
        uid,
        kind: kind.into(),
        item_type,
        type_unclear,
        title,
        course_label,
        all_day,
        due_date: due_date.format("%Y-%m-%d").to_string(),
        due_time,
        due_at: time::fmt_ts(due_at),
        ends_at,
        location: ics::location_of(ev),
        notes: ics::notes_prop(ev),
        line: ev.line,
    })
}

// ───────────────────────────── plan ─────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct FieldChange {
    pub field: &'static str,
    pub before: Option<String>,
    pub after: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlanUpdate {
    pub item_id: String,
    pub uid: String,
    pub kind: String,
    pub title: String,
    pub status: String,
    pub moved_deadline: bool,
    pub reappeared: bool,
    pub changes: Vec<FieldChange>,
    #[serde(skip)]
    pub cand: Candidate,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlanMissing {
    pub item_id: String,
    pub kind: String,
    pub title: String,
    pub due_date: String,
    pub status: String,
    /// Already flagged by an earlier import (not newly missing).
    pub already_flagged: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct OtherSemester {
    pub semester_id: String,
    pub name: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct PlanCounts {
    pub add: usize,
    pub add_assignments: usize,
    pub add_events: usize,
    pub update: usize,
    pub moved: usize,
    pub unchanged: usize,
    pub missing: usize,
    pub skipped: usize,
    pub warnings: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportPlan {
    pub semester_id: String,
    pub semester_name: String,
    pub filename: String,
    pub file_sha256: String,
    /// Hash of exactly what will be written. Commit refuses if the plan changed since preview.
    pub fingerprint: String,
    pub calendar_name: Option<String>,
    pub total_entries: usize,
    pub counts: PlanCounts,
    pub adds: Vec<Candidate>,
    pub updates: Vec<PlanUpdate>,
    pub missing: Vec<PlanMissing>,
    pub skipped: Vec<Issue>,
    pub warnings: Vec<Issue>,
    pub new_course_labels: Vec<String>,
    pub in_other_semesters: Vec<OtherSemester>,
    pub outside_semester_dates: usize,
    #[serde(skip)]
    pub unchanged_uids: Vec<String>,
}

struct Existing {
    id: String,
    kind: String,
    title: String,
    item_type: Option<String>,
    type_override: bool,
    course_label: Option<String>,
    all_day: bool,
    due_date: String,
    due_time: Option<String>,
    due_at: String,
    ends_at: Option<String>,
    location: Option<String>,
    notes: Option<String>,
    status: String,
    missing_since: Option<String>,
}

fn load_existing(conn: &Connection, semester_id: &str) -> Result<HashMap<String, Existing>> {
    let mut stmt = conn.prepare(
        "SELECT source_uid, id, kind, title, item_type, type_override, course_label, all_day, due_date, due_time,
                due_at, ends_at, location, notes, status, missing_since
           FROM items WHERE semester_id = ?1 AND source = 'ics' AND deleted_at IS NULL",
    )?;
    let rows = stmt.query_map([semester_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            Existing {
                id: r.get(1)?,
                kind: r.get(2)?,
                title: r.get(3)?,
                item_type: r.get(4)?,
                type_override: r.get::<_, i64>(5)? != 0,
                course_label: r.get(6)?,
                all_day: r.get::<_, i64>(7)? != 0,
                due_date: r.get(8)?,
                due_time: r.get(9)?,
                due_at: r.get(10)?,
                ends_at: r.get(11)?,
                location: r.get(12)?,
                notes: r.get(13)?,
                status: r.get(14)?,
                missing_since: r.get(15)?,
            },
        ))
    })?;
    let mut map = HashMap::new();
    for row in rows {
        let (uid, e) = row?;
        map.insert(uid, e);
    }
    Ok(map)
}

fn diff(e: &Existing, c: &Candidate) -> Vec<FieldChange> {
    let mut out = Vec::new();
    let mut cmp = |field: &'static str, a: Option<String>, b: Option<String>| {
        if a != b {
            out.push(FieldChange { field, before: a, after: b });
        }
    };
    cmp("title", Some(e.title.clone()), Some(c.title.clone()));
    cmp("kind", Some(e.kind.clone()), Some(c.kind.clone()));
    cmp("due_date", Some(e.due_date.clone()), Some(c.due_date.clone()));
    cmp("due_time", e.due_time.clone(), c.due_time.clone());
    cmp("all_day", Some(e.all_day.to_string()), Some(c.all_day.to_string()));
    cmp("ends_at", e.ends_at.clone(), c.ends_at.clone());
    cmp("course_label", e.course_label.clone(), c.course_label.clone());
    cmp("location", e.location.clone(), c.location.clone());
    cmp("notes", e.notes.clone(), c.notes.clone());
    if !e.type_override {
        cmp("type", e.item_type.clone(), c.item_type.clone());
    }
    // due_at is derived from due_date/time; compare too in case of a time zone change.
    if out.iter().all(|f| f.field != "due_date" && f.field != "due_time") && e.due_at != c.due_at {
        out.push(FieldChange { field: "due_at", before: Some(e.due_at.clone()), after: Some(c.due_at.clone()) });
    }
    out
}

fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Build a plan against the current database state. Read-only.
pub fn plan(conn: &Connection, semester_id: &str, filename: &str, text: &str) -> Result<ImportPlan> {
    let (semester_name, starts_on, ends_on): (String, Option<String>, Option<String>) = conn
        .query_row("SELECT name, starts_on, ends_on FROM semesters WHERE id = ?1", [semester_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?
        .ok_or_else(|| FolioError::NotFound(format!("no semester with id {semester_id:?}")))?;
    let home = time::planner_tz();
    let cal = ics::parse(text)?;
    let interp = interpret(&cal, home);

    let existing = load_existing(conn, semester_id)?;
    let mut adds = Vec::new();
    let mut updates = Vec::new();
    let mut unchanged = 0usize;
    let mut unchanged_uids = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for c in &interp.candidates {
        seen.insert(c.uid.as_str());
        match existing.get(&c.uid) {
            None => adds.push(c.clone()),
            Some(e) => {
                let changes = diff(e, c);
                let reappeared = e.missing_since.is_some();
                if changes.is_empty() && !reappeared {
                    unchanged += 1;
                    unchanged_uids.push(c.uid.clone());
                } else {
                    let moved = changes.iter().any(|f| matches!(f.field, "due_date" | "due_time" | "all_day" | "due_at"));
                    updates.push(PlanUpdate {
                        item_id: e.id.clone(),
                        uid: c.uid.clone(),
                        kind: c.kind.clone(),
                        title: c.title.clone(),
                        status: e.status.clone(),
                        moved_deadline: moved,
                        reappeared,
                        changes,
                        cand: c.clone(),
                    });
                }
            }
        }
    }
    let mut missing: Vec<PlanMissing> = existing
        .iter()
        .filter(|(uid, _)| !seen.contains(uid.as_str()))
        .map(|(_, e)| PlanMissing {
            item_id: e.id.clone(),
            kind: e.kind.clone(),
            title: e.title.clone(),
            due_date: e.due_date.clone(),
            status: e.status.clone(),
            already_flagged: e.missing_since.is_some(),
        })
        .collect();
    missing.sort_by(|a, b| a.due_date.cmp(&b.due_date).then(a.title.cmp(&b.title)));
    adds.sort_by(|a, b| a.due_at.cmp(&b.due_at).then(a.title.cmp(&b.title)));
    updates.sort_by(|a, b| a.cand.due_at.cmp(&b.cand.due_at));

    // Course labels that don't exist yet in this semester.
    let mut known: HashSet<String> = HashSet::new();
    {
        let mut stmt = conn.prepare("SELECT label FROM course_labels WHERE semester_id = ?1")?;
        for l in stmt.query_map([semester_id], |r| r.get::<_, String>(0))? {
            known.insert(l?);
        }
    }
    let mut new_labels: Vec<String> = adds
        .iter()
        .chain(updates.iter().map(|u| &u.cand))
        .filter_map(|c| c.course_label.clone())
        .filter(|l| !known.contains(l))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    new_labels.sort();

    // Same UIDs already living in other semesters: a strong hint the wrong term is selected.
    let mut other: BTreeMap<String, i64> = BTreeMap::new();
    {
        let mut stmt = conn.prepare("SELECT semester_id FROM items WHERE source = 'ics' AND source_uid = ?1 AND semester_id != ?2")?;
        for c in &interp.candidates {
            for s in stmt.query_map(params![c.uid, semester_id], |r| r.get::<_, String>(0))? {
                *other.entry(s?).or_default() += 1;
            }
        }
    }
    let mut in_other = Vec::new();
    for (sid, count) in other {
        let name: String = conn.query_row("SELECT name FROM semesters WHERE id = ?1", [&sid], |r| r.get(0))?;
        in_other.push(OtherSemester { semester_id: sid, name, count });
    }

    let outside = interp
        .candidates
        .iter()
        .filter(|c| {
            starts_on.as_deref().map(|s| c.due_date.as_str() < s).unwrap_or(false)
                || ends_on.as_deref().map(|e| c.due_date.as_str() > e).unwrap_or(false)
        })
        .count();

    let fingerprint = {
        #[derive(Serialize)]
        struct Fp<'a> {
            semester: &'a str,
            adds: &'a [Candidate],
            updates: Vec<(&'a str, &'a [FieldChange], bool)>,
            missing: Vec<&'a str>,
        }
        let fp = Fp {
            semester: semester_id,
            adds: &adds,
            updates: updates.iter().map(|u| (u.item_id.as_str(), u.changes.as_slice(), u.reappeared)).collect(),
            missing: missing.iter().filter(|m| !m.already_flagged).map(|m| m.item_id.as_str()).collect(),
        };
        sha256_hex(serde_json::to_string(&fp).unwrap().as_bytes())
    };

    let counts = PlanCounts {
        add: adds.len(),
        add_assignments: adds.iter().filter(|a| a.kind == "assignment").count(),
        add_events: adds.iter().filter(|a| a.kind == "event").count(),
        update: updates.len(),
        moved: updates.iter().filter(|u| u.moved_deadline).count(),
        unchanged,
        missing: missing.iter().filter(|m| !m.already_flagged).count(),
        skipped: interp.skipped.len(),
        warnings: interp.warnings.iter().filter(|w| w.severity == Severity::Warning).count(),
    };

    Ok(ImportPlan {
        semester_id: semester_id.to_string(),
        semester_name,
        filename: sanitize_filename(filename),
        file_sha256: sha256_hex(text.as_bytes()),
        fingerprint,
        calendar_name: interp.calendar_name,
        total_entries: interp.total_entries,
        counts,
        adds,
        updates,
        missing,
        skipped: interp.skipped,
        warnings: interp.warnings,
        new_course_labels: new_labels,
        in_other_semesters: in_other,
        outside_semester_dates: outside,
        unchanged_uids,
    })
}

/// Keep only the base name, and hide Canvas feed tokens (`user_<token>.ics`) so the token is
/// never stored in the database or the change log.
pub fn sanitize_filename(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let base = ics::clean_line(base, 120);
    let re = Regex::new(r"(?i)^user_[A-Za-z0-9]{16,}(\.ics)?$").unwrap();
    if re.is_match(&base) {
        return "canvas-export.ics".into();
    }
    if base.is_empty() { "calendar.ics".into() } else { base }
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportOutcome {
    pub import_id: i64,
    pub change_id: i64,
    pub semester_id: String,
    pub counts: PlanCounts,
    pub added_ids: Vec<String>,
    pub updated_ids: Vec<String>,
    pub flagged_missing_ids: Vec<String>,
}

fn next_color(conn: &Connection, semester_id: &str) -> Result<String> {
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM courses WHERE semester_id = ?1", [semester_id], |r| r.get(0))?;
    Ok(COURSE_COLORS[(n as usize) % COURSE_COLORS.len()].to_string())
}

/// Resolve a raw course label to a course id, creating the course on first sight.
pub(crate) fn course_for_label(conn: &Connection, semester_id: &str, label: &str, now: &str) -> Result<String> {
    if let Some(id) = conn
        .query_row("SELECT course_id FROM course_labels WHERE semester_id = ?1 AND label = ?2", params![semester_id, label], |r| r.get::<_, String>(0))
        .optional()?
    {
        return Ok(id);
    }
    let id = unique_id(conn, 'c', "courses")?;
    let color = next_color(conn, semester_id)?;
    let code = course_code_from_label(label);
    conn.execute(
        "INSERT INTO courses (id, semester_id, name, code, color, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, semester_id, default_course_name(label), code, color, now],
    )?;
    conn.execute("INSERT INTO course_labels (semester_id, label, course_id) VALUES (?1, ?2, ?3)", params![semester_id, label, id])?;
    Ok(id)
}

pub(crate) fn unique_id(conn: &Connection, prefix: char, table: &str) -> Result<String> {
    for _ in 0..20 {
        let id = ids::new_id(prefix);
        let exists: bool = conn.query_row(&format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE id = ?1)"), [&id], |r| r.get(0))?;
        if !exists {
            return Ok(id);
        }
    }
    Err(FolioError::Other("could not allocate a unique id".into()))
}

/// Re-plan inside an IMMEDIATE transaction, verify the fingerprint the user reviewed, then write
/// everything — items, courses, the import record and the change-log entry — or nothing.
pub fn commit(conn: &mut Connection, semester_id: &str, filename: &str, text: &str, expected_fingerprint: Option<&str>, actor: &str) -> Result<ImportOutcome> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let plan = plan(&tx, semester_id, filename, text)?;
    if let Some(fp) = expected_fingerprint {
        if fp != plan.fingerprint {
            return Err(FolioError::Conflict("the planner changed since this preview; preview the file again before importing".into()));
        }
    }
    let now_dt: DateTime<Utc> = time::now();
    let now = time::fmt_ts(now_dt);

    tx.execute(
        "INSERT INTO imports (semester_id, filename, file_sha256, at, added, updated, unchanged, missing, skipped, warnings)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            semester_id,
            plan.filename,
            plan.file_sha256,
            now,
            plan.counts.add as i64,
            plan.counts.update as i64,
            plan.counts.unchanged as i64,
            plan.counts.missing as i64,
            plan.counts.skipped as i64,
            plan.counts.warnings as i64
        ],
    )?;
    let import_id = tx.last_insert_rowid();

    let mut added_ids = Vec::new();
    for c in &plan.adds {
        let course_id = match &c.course_label {
            Some(l) => Some(course_for_label(&tx, semester_id, l, &now)?),
            None => None,
        };
        let prefix = if c.kind == "assignment" { 'a' } else { 'e' };
        let id = unique_id(&tx, prefix, "items")?;
        tx.execute(
            "INSERT INTO items (id, semester_id, kind, source, source_uid, title, course_id, course_label, item_type, all_day,
                                due_date, due_time, due_at, ends_at, location, notes, status, last_import_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'ics', ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, 'open', ?16, ?17, ?17)",
            params![
                id, semester_id, c.kind, c.uid, c.title, course_id, c.course_label, c.item_type, c.all_day as i64,
                c.due_date, c.due_time, c.due_at, c.ends_at, c.location, c.notes, import_id, now
            ],
        )?;
        added_ids.push(id);
    }

    let mut updated_ids = Vec::new();
    for u in &plan.updates {
        let c = &u.cand;
        let course_id = match &c.course_label {
            Some(l) => Some(course_for_label(&tx, semester_id, l, &now)?),
            None => None,
        };
        // Local fields (status, completed_at, overrides) are intentionally absent from this UPDATE.
        tx.execute(
            "UPDATE items SET kind = ?2, title = ?3, course_label = ?4,
                    course_id = CASE WHEN course_override = 1 THEN course_id ELSE ?5 END,
                    item_type = CASE WHEN type_override = 1 THEN item_type ELSE ?6 END,
                    all_day = ?7, due_date = ?8, due_time = ?9, due_at = ?10, ends_at = ?11, location = ?12, notes = ?13,
                    missing_since = NULL, last_import_id = ?14, updated_at = ?15
              WHERE id = ?1",
            params![
                u.item_id, c.kind, c.title, c.course_label, course_id, c.item_type, c.all_day as i64, c.due_date,
                c.due_time, c.due_at, c.ends_at, c.location, c.notes, import_id, now
            ],
        )?;
        updated_ids.push(u.item_id.clone());
    }
    // Unchanged rows: record that they were seen in this import.
    {
        let mut stmt = tx.prepare("UPDATE items SET last_import_id = ?3 WHERE semester_id = ?1 AND source = 'ics' AND source_uid = ?2")?;
        for uid in &plan.unchanged_uids {
            stmt.execute(params![semester_id, uid, import_id])?;
        }
    }

    let mut flagged = Vec::new();
    for m in plan.missing.iter().filter(|m| !m.already_flagged) {
        tx.execute("UPDATE items SET missing_since = ?2, updated_at = ?2 WHERE id = ?1", params![m.item_id, now])?;
        flagged.push(m.item_id.clone());
    }

    let summary = format!(
        "Imported {} into {}: {} added, {} updated ({} moved), {} unchanged, {} not in this export, {} skipped",
        plan.filename, plan.semester_name, plan.counts.add, plan.counts.update, plan.counts.moved, plan.counts.unchanged, plan.counts.missing, plan.counts.skipped
    );
    let after = serde_json::json!({
        "import_id": import_id,
        "counts": plan.counts,
        "added_ids": added_ids,
        "updated_ids": updated_ids,
        "flagged_missing_ids": flagged,
    });
    tx.execute(
        "INSERT INTO changes (at, actor, action, item_id, semester_id, summary, before_json, after_json)
         VALUES (?1, ?2, 'import', NULL, ?3, ?4, NULL, ?5)",
        params![now, actor, semester_id, summary, after.to_string()],
    )?;
    let change_id = tx.last_insert_rowid();
    tx.commit()?;

    Ok(ImportOutcome {
        import_id,
        change_id,
        semester_id: semester_id.to_string(),
        counts: plan.counts,
        added_ids,
        updated_ids,
        flagged_missing_ids: flagged,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_label() {
        assert_eq!(split_course_label("Lab 4 [BIO 210]"), ("Lab 4".into(), Some("BIO 210".into())));
        assert_eq!(split_course_label("Arrays [and] lists"), ("Arrays [and] lists".into(), None));
        assert_eq!(split_course_label("[BIO 210]"), ("[BIO 210]".into(), None));
    }

    #[test]
    fn hides_feed_tokens() {
        assert_eq!(sanitize_filename("/home/x/Downloads/user_AbCdEf0123456789XyZ.ics"), "canvas-export.ics");
        assert_eq!(sanitize_filename("spring.ics"), "spring.ics");
    }

    #[test]
    fn code_from_label() {
        assert_eq!(course_code_from_label("BIO 210 Cell Biology"), Some("BIO 210".into()));
        assert_eq!(course_code_from_label("Writing Seminar"), None);
        assert_eq!(default_course_name("BIO 210 Cell Biology"), "Cell Biology");
        assert_eq!(default_course_name("CS 220"), "CS 220");
        assert_eq!(default_course_name("Writing Seminar"), "Writing Seminar");
    }
}
