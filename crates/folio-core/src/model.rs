use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct Semester {
    pub id: String,
    pub name: String,
    pub starts_on: Option<String>,
    pub ends_on: Option<String>,
    pub position: i64,
    pub active: bool,
    pub archived: bool,
    pub item_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Course {
    pub id: String,
    pub semester_id: String,
    pub name: String,
    pub code: Option<String>,
    pub color: String,
    pub labels: Vec<String>,
    pub open_count: i64,
    pub done_count: i64,
    pub event_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CourseRef {
    pub id: String,
    pub name: String,
    pub code: Option<String>,
    pub color: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub id: String,
    pub semester_id: String,
    pub kind: String,
    pub source: String,
    #[serde(rename = "type")]
    pub item_type: Option<String>,
    pub type_unclear: bool,
    pub title: String,
    pub course: Option<CourseRef>,
    pub course_label: Option<String>,
    pub course_override: bool,
    pub all_day: bool,
    pub due_date: String,
    pub due_time: Option<String>,
    pub due_at: String,
    pub ends_at: Option<String>,
    pub location: Option<String>,
    pub notes: Option<String>,
    /// Local tracking status only. "done" never means "submitted to Canvas".
    pub status: String,
    pub completed_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub appointment: Option<Attendance>,
    pub overdue: bool,
    /// True when the item was absent from the most recent import of its semester.
    pub not_in_latest_import: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Attendance {
    pub state: &'static str,
    pub arrived_at: Option<String>,
    pub offset_seconds: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Change {
    pub id: i64,
    pub at: String,
    pub actor: String,
    pub action: String,
    pub item_id: Option<String>,
    pub semester_id: Option<String>,
    pub summary: String,
    pub before: Option<serde_json::Value>,
    pub after: Option<serde_json::Value>,
    pub undone_by: Option<i64>,
    pub undoable: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportRecord {
    pub id: i64,
    pub semester_id: String,
    pub filename: String,
    pub at: String,
    pub added: i64,
    pub updated: i64,
    pub unchanged: i64,
    pub missing: i64,
    pub skipped: i64,
    pub warnings: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DayGroup {
    pub date: String,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Overview {
    pub now: String,
    pub today: String,
    pub timezone: String,
    pub semester: Semester,
    pub overdue: Vec<Item>,
    pub next_days: Vec<DayGroup>,
    pub upcoming_appointments: Vec<Item>,
    pub next_deadline: Option<Item>,
    pub open_count: i64,
    pub due_next_7_open: i64,
    pub done_next_7: i64,
    pub not_in_latest_import: i64,
    pub unclear_count: i64,
    pub has_imports: bool,
    pub has_items: bool,
    pub last_import: Option<ImportRecord>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Week {
    pub start: String,
    pub end: String,
    pub today: String,
    pub days: Vec<DayGroup>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ItemFilter {
    /// Semester slug; None = the active semester; Some("all") = every semester.
    pub semester: Option<String>,
    /// Kinds to include; empty = assignment + task.
    #[serde(default)]
    pub kinds: Vec<String>,
    /// "open" | "done" | None (any)
    pub status: Option<String>,
    pub course_id: Option<String>,
    /// Literal "none" selects items with no course.
    pub search: Option<String>,
    pub due_from: Option<String>,
    pub due_to: Option<String>,
    #[serde(default)]
    pub overdue: bool,
    #[serde(default)]
    pub unclear_only: bool,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewTask {
    pub semester: Option<String>,
    pub title: String,
    pub due_date: String,
    pub due_time: Option<String>,
    pub course_id: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewAppointment {
    pub title: String,
    pub due_date: String,
    pub due_time: String,
    pub location: Option<String>,
    pub notes: Option<String>,
}

/// Partial update. For imported items only `course_id` and `item_type` (and personal notes are
/// not allowed: imported notes belong to the source) may change; the importer owns the rest.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ItemPatch {
    pub location: Option<String>,
    pub title: Option<String>,
    pub due_date: Option<String>,
    /// Some("") clears the time (all-day).
    pub due_time: Option<String>,
    /// Some("") clears the course.
    pub course_id: Option<String>,
    pub notes: Option<String>,
    /// Some("") marks type unclear again.
    pub item_type: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct CoursePatch {
    pub name: Option<String>,
    pub code: Option<String>,
    pub color: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Settings {
    pub theme: String,
    pub display_name: String,
    pub timezone: String,
    pub active_semester: String,
    pub data_dir: String,
    pub db_path: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct WriteResult<T: Serialize> {
    pub changed: bool,
    pub change_id: Option<i64>,
    pub item: T,
}

pub const COURSE_COLORS: &[&str] = &["sage", "slate", "rust", "sand", "plum"];
pub const ITEM_TYPES: &[&str] = &[
    "assignment", "homework", "quiz", "exam", "discussion", "lab", "project", "reading", "paper", "event", "task",
];
