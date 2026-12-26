//! The one API over the planner database. Every write validates its input, runs in a single
//! IMMEDIATE transaction, and appends a row to the `changes` log in that same transaction.

mod projects;
use std::path::Path;

use chrono::{Duration, NaiveDate};
use chrono_tz::Tz;
use rusqlite::types::ToSql;
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction, TransactionBehavior};
use serde_json::{json, Value};

use crate::db;
use crate::error::{validation, FolioError, Result};
use crate::import::{self, ImportOutcome, ImportPlan};
use crate::model::*;
use crate::time;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Actor {
    Gui,
    Cli,
}

impl Actor {
    pub fn as_str(&self) -> &'static str {
        match self {
            Actor::Gui => "gui",
            Actor::Cli => "cli",
        }
    }
}

pub struct Store {
    pub conn: Connection,
    actor: Actor,
}

const ITEM_COLS: &str = "i.id, i.semester_id, i.kind, i.source, i.item_type, i.title, i.course_id, c.name, c.code, c.color,
    i.course_label, i.course_override, i.all_day, i.due_date, i.due_time, i.due_at, i.ends_at, i.location, i.notes,
    i.status, i.completed_at, i.missing_since, i.created_at, i.updated_at, i.arrived_at";

const WORK_KINDS: &[&str] = &["assignment", "task"];

fn row_to_item(r: &Row, now: &str) -> rusqlite::Result<Item> {
    let course_id: Option<String> = r.get(6)?;
    let course = match course_id {
        Some(id) => Some(CourseRef { id, name: r.get(7)?, code: r.get(8)?, color: r.get(9)? }),
        None => None,
    };
    let kind: String = r.get(2)?;
    let status: String = r.get(19)?;
    let due_at: String = r.get(15)?;
    let item_type: Option<String> = r.get(4)?;
    let missing: Option<String> = r.get(21)?;
    let source: String = r.get(3)?;
    let arrived_at: Option<String> = r.get(24)?;
    let appointment = (kind == "event" && source == "local").then(|| {
        let offset_seconds = arrived_at.as_deref().and_then(|at| {
            Some((time::parse_ts(at).ok()? - time::parse_ts(&due_at).ok()?).num_seconds())
        });
        Attendance {
            state: if status == "done" { "done" } else if arrived_at.is_some() { "attending" } else { "scheduled" },
            arrived_at,
            offset_seconds,
        }
    });
    Ok(Item {
        id: r.get(0)?,
        semester_id: r.get(1)?,
        overdue: kind != "event" && status == "open" && due_at.as_str() < now,
        type_unclear: item_type.is_none() && kind != "event",
        kind,
        source,
        appointment,
        item_type,
        title: r.get(5)?,
        course,
        course_label: r.get(10)?,
        course_override: r.get::<_, i64>(11)? != 0,
        all_day: r.get::<_, i64>(12)? != 0,
        due_date: r.get(13)?,
        due_time: r.get(14)?,
        due_at,
        ends_at: r.get(16)?,
        location: r.get(17)?,
        notes: r.get(18)?,
        status,
        completed_at: r.get(20)?,
        not_in_latest_import: missing.is_some(),
        created_at: r.get(22)?,
        updated_at: r.get(23)?,
    })
}

/// Columns a change-log snapshot captures and an undo restores.
const SNAP_COLS: &[&str] = &[
    "status", "completed_at", "title", "due_date", "due_time", "all_day", "due_at", "course_id", "course_override",
    "notes", "item_type", "type_override", "deleted_at", "kind", "location", "arrived_at",
];

fn snapshot(tx: &Connection, id: &str) -> Result<Value> {
    let sql = format!("SELECT {} FROM items WHERE id = ?1", SNAP_COLS.join(", "));
    let v = tx.query_row(&sql, [id], |r| {
        let mut m = serde_json::Map::new();
        for (i, col) in SNAP_COLS.iter().enumerate() {
            let val: rusqlite::types::Value = r.get(i)?;
            let j = match val {
                rusqlite::types::Value::Null => Value::Null,
                rusqlite::types::Value::Integer(n) => json!(n),
                rusqlite::types::Value::Real(f) => json!(f),
                rusqlite::types::Value::Text(s) => json!(s),
                rusqlite::types::Value::Blob(_) => Value::Null,
            };
            m.insert(col.to_string(), j);
        }
        Ok(Value::Object(m))
    });
    match v {
        Ok(v) => Ok(v),
        Err(rusqlite::Error::QueryReturnedNoRows) => Err(FolioError::NotFound(format!("no item with id {id:?}"))),
        Err(e) => Err(e.into()),
    }
}

fn restore(tx: &Connection, id: &str, snap: &Value, now: &str) -> Result<()> {
    let cols: Vec<_> = SNAP_COLS.iter().copied().filter(|c| snap.get(*c).is_some()).collect();
    let sets: Vec<String> = cols.iter().enumerate().map(|(i, c)| format!("{c} = ?{}", i + 2)).collect();
    let sql = format!("UPDATE items SET {}, updated_at = ?{} WHERE id = ?1", sets.join(", "), cols.len() + 2);
    let mut vals: Vec<Box<dyn ToSql>> = vec![Box::new(id.to_string())];
    for c in cols {
        let v = snap.get(c).cloned().unwrap_or(Value::Null);
        let b: Box<dyn ToSql> = match v {
            Value::Null => Box::new(Option::<String>::None),
            Value::Number(n) => Box::new(n.as_i64().unwrap_or(0)),
            Value::String(s) => Box::new(s),
            other => Box::new(other.to_string()),
        };
        vals.push(b);
    }
    vals.push(Box::new(now.to_string()));
    let refs: Vec<&dyn ToSql> = vals.iter().map(|b| b.as_ref()).collect();
    tx.execute(&sql, refs.as_slice())?;
    Ok(())
}

fn clean_text(s: &str, max: usize, what: &str) -> Result<String> {
    let t: String = s.chars().filter(|c| !c.is_control() || *c == '\n').collect();
    let t = t.trim().to_string();
    if t.chars().count() > max {
        return validation(format!("{what} is too long (max {max} characters)"));
    }
    Ok(t)
}

fn clean_title(s: &str) -> Result<String> {
    let t = clean_text(&s.replace('\n', " "), 200, "title")?;
    if t.is_empty() {
        return validation("title can't be empty");
    }
    Ok(t)
}

fn clean_notes(s: &str) -> Result<Option<String>> {
    let t = clean_text(s, 4000, "notes")?;
    Ok(if t.is_empty() { None } else { Some(t) })
}

/// Accent names the app has colors for, in the order new categories pick them up.
pub const SHOPPING_COLORS: &[&str] = &["amber", "teal", "periwinkle", "rose", "moss", "copper", "plum", "sky"];

/// A shopping item as logged before v3, read with today's statuses.
fn upgraded_shopping(mut item: Value) -> Value {
    if item["status"] == "waiting" {
        item["status"] = json!("to-buy");
    }
    item
}

/// A stored shopping item with every current field. A pre-v3 `folio` sharing this planner can
/// still write Waiting, or items without a category; neither may drop out of view.
fn current_shopping(item: Value) -> Value {
    let mut item = upgraded_shopping(item);
    for field in ["category_id", "purchase_date", "section", "alternative"] {
        if item.get(field).is_none() {
            item[field] = Value::Null;
        }
    }
    if item.get("upgraded").is_none() {
        item["upgraded"] = json!(false);
    }
    item
}

impl Store {
    /// Query an existing current planner without creating or migrating it.
    pub fn read_default(actor: Actor) -> Result<Store> {
        let path = db::db_path();
        if !path.try_exists()? { return Self::in_memory(actor); }
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version != db::SCHEMA_VERSION {
            return Err(FolioError::Conflict(format!("Expected schema {}, found {version}. Review migration first.", db::SCHEMA_VERSION)));
        }
        Ok(Store { conn, actor })
    }

    pub fn open_default(actor: Actor) -> Result<Store> {
        Ok(Store { conn: db::open_default()?, actor })
    }

    pub fn open(path: &Path, actor: Actor) -> Result<Store> {
        Ok(Store { conn: db::open(path)?, actor })
    }

    pub fn in_memory(actor: Actor) -> Result<Store> {
        Ok(Store { conn: db::open_in_memory()?, actor })
    }

    pub fn actor(&self) -> Actor {
        self.actor
    }

    /// An in-memory copy of the current database. Writes against it run the exact same
    /// validation and logic but never touch disk — used for `--dry-run`.
    pub fn dry_run_copy(&self) -> Result<Store> {
        let mut mem = Connection::open_in_memory()?;
        {
            let backup = rusqlite::backup::Backup::new(&self.conn, &mut mem)?;
            backup.run_to_completion(256, std::time::Duration::from_millis(0), None)?;
        }
        mem.execute_batch("PRAGMA foreign_keys = ON;")?;
        Ok(Store { conn: mem, actor: self.actor })
    }

    pub fn tz(&self) -> Tz {
        time::planner_tz()
    }

    fn now_s(&self) -> String {
        time::fmt_ts(time::now())
    }

    fn today(&self) -> NaiveDate {
        time::local_date(self.tz(), time::now())
    }

    /// Increments whenever another connection commits. The GUI polls this to pick up CLI writes.
    pub fn data_version(&self) -> Result<i64> {
        Ok(self.conn.query_row("PRAGMA data_version", [], |r| r.get(0))?)
    }

    fn begin(&mut self) -> Result<Transaction<'_>> {
        Ok(self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?)
    }

    fn log(tx: &Connection, actor: Actor, action: &str, item_id: Option<&str>, semester_id: Option<&str>, summary: &str, before: Option<&Value>, after: Option<&Value>) -> Result<i64> {
        tx.execute(
            "INSERT INTO changes (at, actor, action, item_id, semester_id, summary, before_json, after_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                time::fmt_ts(time::now()),
                actor.as_str(),
                action,
                item_id,
                semester_id,
                summary,
                before.map(|v| v.to_string()),
                after.map(|v| v.to_string())
            ],
        )?;
        Ok(tx.last_insert_rowid())
    }

    // ───────────────────────── settings ─────────────────────────

    fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?)
    }

    pub fn settings(&self) -> Result<Settings> {
        Ok(Settings {
            theme: self.setting("theme")?.unwrap_or_else(|| "system".into()),
            display_name: self.setting("display_name")?.unwrap_or_default(),
            timezone: self.setting("timezone")?.unwrap_or_else(|| time::DEFAULT_TZ.into()),
            active_semester: self.active_semester()?,
            data_dir: db::data_dir().display().to_string(),
            db_path: db::db_path().display().to_string(),
        })
    }

    pub fn set_setting(&mut self, key: &str, value: &str) -> Result<Settings> {
        let value = value.trim().to_string();
        match key {
            "theme" if ["system", "dark", "light"].contains(&value.as_str()) => {}
            "theme" => return validation("theme must be system, dark or light"),
            "display_name" => {
                if value.chars().count() > 40 || value.chars().any(|c| c.is_control()) {
                    return validation("display name must be at most 40 characters");
                }
            }
            "active_semester" => {
                if self.semester(&value)?.archived { return validation("Archived term"); }
            }
            _ => return validation(format!("unknown setting {key:?}")),
        }
        let actor = self.actor;
        let tx = self.begin()?;
        if key == "active_semester" && !tx.query_row("SELECT EXISTS(SELECT 1 FROM semesters WHERE id=?1 AND archived=0)",[&value],|r|r.get::<_,bool>(0))? {return validation("Term unavailable");}
        let before: Option<String> = tx.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?;
        if before.as_deref() != Some(value.as_str()) {
            tx.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", params![key, value])?;
            // Switching the viewed semester is navigation, not planner data; don't log it.
            if key != "active_semester" {
                Self::log(&tx, actor, "setting.update", None, None, &format!("Set {key} to {value}"), Some(&json!({ key: before })), Some(&json!({ key: value })))?;
            }
        }
        tx.commit()?;
        self.settings()
    }

    // ───────────────────────── semesters ─────────────────────────

    pub fn active_semester(&self) -> Result<String> {
        let active = self.setting("active_semester")?;
        if let Some(a) = active {
            let exists: bool = self.conn.query_row("SELECT EXISTS(SELECT 1 FROM semesters WHERE id = ?1 AND archived = 0)", [&a], |r| r.get(0))?;
            if exists {
                return Ok(a);
            }
        }
        Ok(self.conn.query_row("SELECT id FROM semesters WHERE archived = 0 ORDER BY position, id LIMIT 1", [], |r| r.get(0))?)
    }

    pub fn semesters(&self) -> Result<Vec<Semester>> {
        let active = self.active_semester()?;
        let mut stmt = self.conn.prepare(
            "SELECT s.id, s.name, s.starts_on, s.ends_on, s.position,
                    (SELECT COUNT(*) FROM items i WHERE i.semester_id = s.id AND i.deleted_at IS NULL AND NOT (i.kind = 'event' AND i.source = 'local')), s.archived
               FROM semesters s ORDER BY s.position, s.id",
        )?;
        let rows = stmt.query_map([], |r| {
            let id: String = r.get(0)?;
            Ok(Semester { active: id == active, id, name: r.get(1)?, starts_on: r.get(2)?, ends_on: r.get(3)?, position: r.get(4)?, item_count: r.get(5)?, archived: r.get(6)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn semester(&self, id: &str) -> Result<Semester> {
        self.semesters()?
            .into_iter()
            .find(|s| s.id == id)
            .ok_or_else(|| FolioError::NotFound(format!("no semester {id:?} (see `folio semesters`)")))
    }

    /// `None` → the active semester. Accepts a slug (`spring-2027`) or a name (`Spring 2027`).
    pub fn resolve_semester(&self, s: Option<&str>) -> Result<String> {
        let Some(s) = s.map(str::trim).filter(|s| !s.is_empty()) else {
            return self.active_semester();
        };
        let all = self.semesters()?;
        if let Some(m) = all.iter().find(|x| x.id == s || x.name.eq_ignore_ascii_case(s) || x.id == crate::ids::slugify(s)) {
            return Ok(m.id.clone());
        }
        Err(FolioError::NotFound(format!(
            "no semester {s:?}; known: {}",
            all.iter().map(|x| x.id.as_str()).collect::<Vec<_>>().join(", ")
        )))
    }

    fn validate_term_dates(starts: Option<&str>, ends: Option<&str>) -> Result<(Option<String>, Option<String>)> {
        let s = starts.filter(|x| !x.trim().is_empty()).map(time::parse_date).transpose()?;
        let e = ends.filter(|x| !x.trim().is_empty()).map(time::parse_date).transpose()?;
        if let (Some(a), Some(b)) = (s, e) {
            if b < a {
                return validation("term end date is before its start date");
            }
        }
        Ok((s.map(|d| d.to_string()), e.map(|d| d.to_string())))
    }

    pub fn create_semester(&mut self, name: &str, starts: Option<&str>, ends: Option<&str>) -> Result<Semester> {
        let name = clean_title(name).map_err(|_| FolioError::Validation("term name can't be empty or longer than 200 characters".into()))?;
        let id = crate::ids::slugify(&name);
        if id.is_empty() {
            return validation("term name needs at least one letter or digit");
        }
        let (s, e) = Self::validate_term_dates(starts, ends)?;
        let actor = self.actor;
        let now = self.now_s();
        let tx = self.begin()?;
        let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM semesters WHERE id = ?1)", [&id], |r| r.get(0))?;
        if exists {
            return Err(FolioError::Conflict(format!("a term with id {id:?} already exists")));
        }
        let pos: i64 = tx.query_row("SELECT COALESCE(MAX(position), -1) + 1 FROM semesters", [], |r| r.get(0))?;
        tx.execute(
            "INSERT INTO semesters (id, name, starts_on, ends_on, position, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, name, s, e, pos, now],
        )?;
        Self::log(&tx, actor, "semester.create", None, Some(&id), &format!("Added term {name}"), None, Some(&json!({"id": id, "name": name})))?;
        tx.commit()?;
        self.semester(&id)
    }

    /// Rename or re-date a term. The slug id never changes, so CLI scripts keep working.
    pub fn update_semester(&mut self, id: &str, name: Option<&str>, starts: Option<&str>, ends: Option<&str>) -> Result<Semester> {
        let cur = self.semester(id)?;
        let new_name = match name {
            Some(n) => clean_title(n).map_err(|_| FolioError::Validation("term name can't be empty".into()))?,
            None => cur.name.clone(),
        };
        let (s, e) = Self::validate_term_dates(
            starts.or(cur.starts_on.as_deref()),
            ends.or(cur.ends_on.as_deref()),
        )?;
        let actor = self.actor;
        let tx = self.begin()?;
        tx.execute("UPDATE semesters SET name = ?2, starts_on = ?3, ends_on = ?4 WHERE id = ?1", params![id, new_name, s, e])?;
        Self::log(
            &tx,
            actor,
            "semester.update",
            None,
            Some(id),
            &if new_name != cur.name { format!("Renamed term {} to {}", cur.name, new_name) } else { format!("Updated term {}", cur.name) },
            Some(&json!({"name": cur.name, "starts_on": cur.starts_on, "ends_on": cur.ends_on})),
            Some(&json!({"name": new_name, "starts_on": s, "ends_on": e})),
        )?;
        tx.commit()?;
        self.semester(id)
    }

    pub fn shopping(&self) -> Result<Vec<Value>> {
        let mut stmt = self.conn.prepare("SELECT data FROM shopping ORDER BY id")?;
        let rows = stmt.query_map([], |r| r.get::<_,String>(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?.into_iter().map(|s| current_shopping(serde_json::from_str(&s).unwrap())).collect())
    }
    pub fn save_shopping(&mut self, id: Option<&str>, patch: Value) -> Result<WriteResult<Value>> {
        let actor = self.actor;
        let tx = self.begin()?;
        let updating=id.is_some();
        let id = id.map(str::to_owned).unwrap_or_else(|| crate::ids::new_id('s'));
        let before = Self::shopping_snapshot(&tx,&id)?;
        if updating && before.is_none() {return Err(FolioError::NotFound(id));}
        let mut item = before.clone().unwrap_or_else(|| current_shopping(json!({"id":id,"title":"","status":"to-buy","category_id":null,"estimate_cents":null,"actual_cents":null,"link":null,"note":null,"date":null,"purchase_date":null})));
        if !updating && before.is_some() {return Err(FolioError::Conflict("Shopping ID collision; retry".into()));}
        if before.is_none() && patch.get("title").is_none() { return validation("Title required"); }
        for (k,v) in patch.as_object().ok_or_else(|| FolioError::Validation("Expected object".into()))? {
            match k.as_str() {
                "title" => { clean_title(v.as_str().unwrap_or(""))?; }
                "section" => {
                    if !v.is_null() {
                        let name = v.as_str().unwrap_or("");
                        if name.trim().is_empty() || name.chars().any(char::is_control) || name.trim().chars().count() > 60 {
                            return validation("Use a section name of 1–60 printable characters");
                        }
                    }
                }
                "alternative" => {
                    if !v.is_null() {
                        if !v["estimate_cents"].as_i64().is_some_and(|n| (0..=100000000000).contains(&n)) {
                            return validation("An alternative needs an estimate in integer cents");
                        }
                    }
                }
                "upgraded" => {
                    if !v.is_boolean() || patch.as_object().unwrap().len() != 1 {
                        return validation("Choose a version separately from edits");
                    }
                    if item["upgraded"] != *v {
                        if item["alternative"].is_null() || item["status"] != "to-buy" {
                            return validation("Choose a version of an open item with an alternative");
                        }
                        // One stable shopping row owns both choices. All readers see only the
                        // selected title and price, and a retry always chooses the same version.
                        for key in ["title", "estimate_cents", "link"] {
                            let selected = item[key].take();
                            item[key] = item["alternative"][key].take();
                            item["alternative"][key] = selected;
                        }
                    }
                }
                // Waiting is now part of To Buy; older scripts may still send it.
                "status" => if !matches!(v.as_str(),Some("to-buy"|"waiting"|"bought")) {return validation("Invalid status");},
                "category_id" => if !v.is_null() && Self::category_row(&tx,v.as_str().unwrap_or(""))?.is_none() {return Err(FolioError::NotFound(format!("no shopping category {v}")));},
                "estimate_cents"|"actual_cents" => if !v.is_null() && !v.as_i64().is_some_and(|n| (0..=100000000000).contains(&n)) {return validation("Price must be nonnegative integer cents");},
                "date"|"purchase_date" => if !v.is_null() {let date=time::parse_date(v.as_str().unwrap_or(""))?; if !(2000..=2100).contains(&chrono::Datelike::year(&date)){return validation("Date must be between 2000 and 2100");}},
                "note" => if !v.is_null() && v.as_str().is_none() {return validation("Invalid note");},
                "link" => if !v.is_null() && !v.as_str().is_some_and(|s| (s.starts_with("https://") || s.starts_with("http://")) && !s.chars().any(|c| c.is_whitespace() || c.is_control())) {return validation("Use an HTTP or HTTPS link");},
                _ => return validation("Unknown shopping field"),
            }
            item[k] = match k.as_str() {
                "section" if !v.is_null() => json!(v.as_str().unwrap().trim()),
                "alternative" if !v.is_null() => json!({
                    "title": clean_title(v["title"].as_str().unwrap_or(""))?,
                    "estimate_cents": v["estimate_cents"],
                    "link": item["alternative"]["link"],
                }),
                "title" => json!(clean_title(v.as_str().unwrap_or(""))?),
                "status" if v=="waiting" => json!("to-buy"),
                "date"|"purchase_date" if !v.is_null() => json!(time::parse_date(v.as_str().unwrap_or(""))?.to_string()),
                _ => v.clone(),
            };
        }
        if item["alternative"].is_null() { item["upgraded"] = json!(false); }
        if before.as_ref()==Some(&item) {return Ok(WriteResult{changed:false,change_id:None,item});}
        tx.execute("INSERT INTO shopping(id,data) VALUES (?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data",params![id,item.to_string()])?;
        let cid=Self::log(&tx,actor,"shopping.save",Some(&id),None,&format!("{} shopping: {}", if updating {"Updated"} else {"Added"},item["title"].as_str().unwrap_or("")),before.as_ref(),Some(&item))?;
        tx.commit()?;
        Ok(WriteResult{changed:true,change_id:Some(cid),item})
    }
    fn shopping_snapshot(conn:&Connection,id:&str)->Result<Option<Value>> {
        let s: Option<String> = conn.query_row("SELECT data FROM shopping WHERE id=?1",[id],|r|r.get(0)).optional()?;
        Ok(s.map(|s|current_shopping(serde_json::from_str(&s).unwrap())))
    }
    /// Everything the Shopping view shows, read from one snapshot so a block never disagrees with its button.
    pub fn shopping_state(&self) -> Result<Value> {
        let tx = self.conn.unchecked_transaction()?;
        let state = json!({"items": self.shopping()?, "categories": self.shopping_categories()?, "totals": self.shopping_totals()?});
        drop(tx);
        Ok(state)
    }

    // Categories. `id` is permanent; name and color are free to change. Uncategorized isn't a
    // row: it's simply a null `category_id`.

    fn category_row(conn: &Connection, id: &str) -> Result<Option<Value>> {
        Ok(conn
            .query_row("SELECT id, name, color, position FROM shopping_categories WHERE id = ?1", [id], |r| {
                Ok(json!({"id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "color": r.get::<_, String>(2)?, "position": r.get::<_, i64>(3)?}))
            })
            .optional()?)
    }

    pub fn shopping_categories(&self) -> Result<Vec<Value>> {
        let ids: Vec<String> = self.conn.prepare("SELECT id FROM shopping_categories ORDER BY position, id")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(ids.iter().map(|id| Self::category_row(&self.conn, id)).collect::<Result<Vec<_>>>()?.into_iter().flatten().collect())
    }

    /// Find a category by id, or by name in any letter case.
    pub fn resolve_shopping_category(&self, s: &str) -> Result<String> {
        let all = self.shopping_categories()?;
        let want = s.trim().to_lowercase();
        all.iter()
            .find(|c| c["id"] == s.trim())
            .or_else(|| all.iter().find(|c| c["name"].as_str().unwrap_or("").to_lowercase() == want))
            .map(|c| c["id"].as_str().unwrap().to_string())
            .ok_or_else(|| FolioError::NotFound(format!("no shopping category {s:?} (see `folio shopping category list`)")))
    }

    /// Create (`id` None) or edit a category. `None` leaves that part alone.
    pub fn save_shopping_category(&mut self, id: Option<&str>, name: Option<&str>, color: Option<&str>) -> Result<WriteResult<Value>> {
        let actor = self.actor;
        let now = self.now_s();
        let tx = self.begin()?;
        let before = match id {
            Some(id) => Some(Self::category_row(&tx, id)?.ok_or_else(|| FolioError::NotFound(format!("no shopping category {id:?}")))?),
            None => None,
        };
        let name = match (name, &before) {
            (Some(n), _) => clean_text(&n.replace('\n', " "), 40, "category name")?,
            (None, Some(b)) => b["name"].as_str().unwrap_or("").to_string(),
            (None, None) => String::new(),
        };
        if name.is_empty() {
            return validation("category name can't be empty");
        }
        if ["uncategorized", "none"].contains(&name.to_lowercase().as_str()) {
            return validation(format!("{name:?} is reserved for items without a category"));
        }
        let id = before.as_ref().map_or_else(|| crate::ids::new_id('k'), |b| b["id"].as_str().unwrap().to_string());
        let (mut used, mut position) = (Vec::new(), 0);
        {
            let mut stmt = tx.prepare("SELECT id, name, color, position FROM shopping_categories")?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                let (other, other_name): (String, String) = (r.get(0)?, r.get(1)?);
                if other != id && other_name.to_lowercase() == name.to_lowercase() {
                    return Err(FolioError::Conflict(format!("there is already a category called {other_name:?}")));
                }
                used.push(r.get::<_, String>(2)?);
                position = position.max(r.get::<_, i64>(3)? + 1);
            }
        }
        let color = match (color, &before) {
            (Some(c), _) if SHOPPING_COLORS.contains(&c) => c.to_string(),
            (Some(_), _) => return validation(format!("color must be one of: {}", SHOPPING_COLORS.join(", "))),
            (None, Some(b)) => b["color"].as_str().unwrap_or("").to_string(),
            (None, None) => SHOPPING_COLORS.iter().find(|c| !used.iter().any(|u| u == *c)).unwrap_or(&SHOPPING_COLORS[0]).to_string(),
        };
        tx.execute(
            "INSERT INTO shopping_categories (id, name, color, position, created_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, color = excluded.color",
            params![id, name, color, position, now],
        )?;
        let after = Self::category_row(&tx, &id)?.unwrap();
        if before.as_ref() == Some(&after) {
            return Ok(WriteResult { changed: false, change_id: None, item: after });
        }
        let verb = if before.is_some() { "Edited" } else { "Added" };
        let cid = Self::log(&tx, actor, "shopping.category", Some(&id), None, &format!("{verb} shopping category: {name}"), before.as_ref(), Some(&after))?;
        tx.commit()?;
        Ok(WriteResult { changed: true, change_id: Some(cid), item: after })
    }

    fn undo_shopping_category(tx: &Connection, id: &str, before: Option<Value>, after: Option<Value>) -> Result<(Option<Value>, Option<Value>)> {
        let current = Self::category_row(tx, id)?;
        if current != after {
            return Err(FolioError::Conflict("Shopping category changed; undo refused".into()));
        }
        match &before {
            Some(b) => {
                let name = b["name"].as_str().unwrap_or("");
                let taken: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM shopping_categories WHERE id <> ?1 AND name = ?2)", [id, name], |r| r.get(0))?;
                if taken {
                    return Err(FolioError::Conflict(format!("another category is now called {name:?}; undo refused")));
                }
                tx.execute("UPDATE shopping_categories SET name = ?2, color = ?3 WHERE id = ?1", params![id, name, b["color"].as_str()])?;
            }
            None => {
                let used: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM shopping WHERE json_extract(data, '$.category_id') = ?1)", [id], |r| r.get(0))?;
                if used {
                    return Err(FolioError::Conflict("Shopping category has items; move them first".into()));
                }
                tx.execute("DELETE FROM shopping_categories WHERE id = ?1", [id])?;
            }
        }
        Ok((current, before))
    }

    pub fn shopping_totals(&self)->Result<Value>{
        let(mut remaining,mut spent,mut remaining_unpriced,mut spent_unpriced)=(0i64,0i64,0,0);
        for i in self.shopping()? {
            if i["status"]=="bought" {if let Some(n)=i["actual_cents"].as_i64(){spent+=n;}else{spent_unpriced+=1;}}
            else {if let Some(n)=i["estimate_cents"].as_i64(){remaining+=n;}else{remaining_unpriced+=1;}}
        }
        Ok(json!({"remaining_cents":remaining,"spent_cents":spent,"remaining_unpriced":remaining_unpriced,"spent_unpriced":spent_unpriced}))
    }
    pub fn archive_semester(&mut self, id: &str, archived: bool) -> Result<()> {
        let actor = self.actor;
        let tx = self.begin()?;
        if tx.execute("UPDATE semesters SET archived=?2 WHERE id=?1", params![id, archived])? == 0 {
            return validation("Unknown term");
        }
        Self::ensure_active(&tx)?;
        Self::log(&tx, actor, "semester.archive", None, Some(id), if archived {"Archived term"} else {"Restored term"}, None, None)?;
        tx.commit()?;
        Ok(())
    }
    fn ensure_active(tx: &Connection) -> Result<()> {
        let fallback: Option<String> = tx.query_row("SELECT id FROM semesters WHERE archived=0 ORDER BY position,id LIMIT 1", [], |r| r.get(0)).optional()?;
        let fallback = fallback.ok_or_else(|| FolioError::Validation("Keep at least one usable term".into()))?;
        tx.execute("UPDATE settings SET value=?1 WHERE key='active_semester' AND value NOT IN (SELECT id FROM semesters WHERE archived=0)", [fallback])?;
        Ok(())
    }
    fn deletion_preview(conn: &Connection, id: &str) -> Result<Value> {
        let term: String = conn.query_row("SELECT name FROM semesters WHERE id=?1", [id], |r| r.get(0))?;
        let mut counts = serde_json::Map::new();
        for table in ["items","courses","course_labels","imports"] {
            let n: i64 = conn.query_row(&format!("SELECT count(*) FROM {table} WHERE semester_id=?1"), [id], |r| r.get(0))?;
            counts.insert(table.into(), json!(n));
        }
        let revision: i64 = conn.query_row("SELECT coalesce(max(id),0) FROM changes", [], |r| r.get(0))?;
        let other_active: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM semesters WHERE id<>?1 AND archived=0)",[id],|r|r.get(0))?;
        let safe = other_active && counts.values().all(|v| v.as_i64()==Some(0));
        Ok(json!({"id":id,"name":term,"records":counts,"revision":revision,"safe":safe,"other_active":other_active}))
    }
    pub fn preview_delete_semester(&self, id: &str) -> Result<Value> {
        Self::deletion_preview(&self.conn,id)
    }
    pub fn delete_semester(&mut self, id: &str, preview: Value) -> Result<()> {
        let actor = self.actor;
        let tx = self.begin()?;
        let current = Self::deletion_preview(&tx,id)?;
        if current != preview { return validation("Preview expired; review again"); }
        if current["safe"] != true { return validation("Term contains records or is the last usable term; archive only when safe"); }
        tx.execute("DELETE FROM semesters WHERE id=?1",[id])?;
        Self::ensure_active(&tx)?;
        Self::log(&tx,actor,"semester.delete",None,Some(id),"Deleted empty term",Some(&current),None)?;
        tx.commit()?;
        Ok(())
    }

    // ───────────────────────── courses ─────────────────────────

    pub fn courses(&self, semester: Option<&str>) -> Result<Vec<Course>> {
        let sem = self.resolve_semester(semester)?;
        let mut stmt = self.conn.prepare(
            "SELECT c.id, c.semester_id, c.name, c.code, c.color,
                    (SELECT COUNT(*) FROM items i WHERE i.course_id = c.id AND i.deleted_at IS NULL AND i.kind != 'event' AND i.status = 'open'),
                    (SELECT COUNT(*) FROM items i WHERE i.course_id = c.id AND i.deleted_at IS NULL AND i.kind != 'event' AND i.status = 'done'),
                    (SELECT COUNT(*) FROM items i WHERE i.course_id = c.id AND i.deleted_at IS NULL AND i.kind = 'event')
               FROM courses c WHERE c.semester_id = ?1 ORDER BY COALESCE(c.code, c.name)",
        )?;
        let mut out: Vec<Course> = stmt
            .query_map([&sem], |r| {
                Ok(Course {
                    id: r.get(0)?,
                    semester_id: r.get(1)?,
                    name: r.get(2)?,
                    code: r.get(3)?,
                    color: r.get(4)?,
                    labels: Vec::new(),
                    open_count: r.get(5)?,
                    done_count: r.get(6)?,
                    event_count: r.get(7)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut lstmt = self.conn.prepare("SELECT label FROM course_labels WHERE course_id = ?1 ORDER BY label")?;
        for c in &mut out {
            c.labels = lstmt.query_map([&c.id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        }
        Ok(out)
    }

    fn course_semester(conn: &Connection, id: &str) -> Result<String> {
        conn.query_row("SELECT semester_id FROM courses WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .ok_or_else(|| FolioError::NotFound(format!("no course with id {id:?}")))
    }

    /// Create a course by hand (e.g. for personal tasks in a course with no Canvas items yet).
    pub fn create_course(&mut self, semester: Option<&str>, name: &str, code: Option<&str>) -> Result<Course> {
        let sem = self.resolve_semester(semester)?;
        let name = clean_title(name)?;
        let code = code.map(|c| clean_text(c, 24, "code")).transpose()?.filter(|c| !c.is_empty());
        let actor = self.actor;
        let now = self.now_s();
        let tx = self.begin()?;
        let id = import::unique_id(&tx, 'c', "courses")?;
        let n: i64 = tx.query_row("SELECT COUNT(*) FROM courses WHERE semester_id = ?1", [&sem], |r| r.get(0))?;
        let color = COURSE_COLORS[(n as usize) % COURSE_COLORS.len()];
        tx.execute(
            "INSERT INTO courses (id, semester_id, name, code, color, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, sem, name, code, color, now],
        )?;
        Self::log(&tx, actor, "course.create", None, Some(&sem), &format!("Added course {name}"), None, Some(&json!({"id": id, "name": name, "code": code})))?;
        tx.commit()?;
        self.courses(Some(&sem))?.into_iter().find(|c| c.id == id).ok_or_else(|| FolioError::Other("course vanished".into()))
    }

    pub fn update_course(&mut self, id: &str, patch: CoursePatch) -> Result<Course> {
        let sem = Self::course_semester(&self.conn, id)?;
        let name = patch.name.as_deref().map(clean_title).transpose()?;
        let code = patch.code.as_deref().map(|c| clean_text(c, 24, "code")).transpose()?;
        if let Some(col) = &patch.color {
            if !COURSE_COLORS.contains(&col.as_str()) {
                return validation(format!("color must be one of {}", COURSE_COLORS.join(", ")));
            }
        }
        let actor = self.actor;
        let tx = self.begin()?;
        let before: (String, Option<String>, String) = tx.query_row("SELECT name, code, color FROM courses WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        let after = (
            name.unwrap_or(before.0.clone()),
            match code {
                Some(c) if c.is_empty() => None,
                Some(c) => Some(c),
                None => before.1.clone(),
            },
            patch.color.unwrap_or(before.2.clone()),
        );
        tx.execute("UPDATE courses SET name = ?2, code = ?3, color = ?4 WHERE id = ?1", params![id, after.0, after.1, after.2])?;
        Self::log(
            &tx,
            actor,
            "course.update",
            None,
            Some(&sem),
            &format!("Updated course {}", after.0),
            Some(&json!({"id": id, "name": before.0, "code": before.1, "color": before.2})),
            Some(&json!({"id": id, "name": after.0, "code": after.1, "color": after.2})),
        )?;
        tx.commit()?;
        self.courses(Some(&sem))?.into_iter().find(|c| c.id == id).ok_or_else(|| FolioError::NotFound(id.into()))
    }

    /// Fold one course into another: its labels and items move, then it is removed.
    pub fn merge_course(&mut self, from: &str, into: &str) -> Result<Course> {
        if from == into {
            return validation("can't merge a course into itself");
        }
        let s1 = Self::course_semester(&self.conn, from)?;
        let s2 = Self::course_semester(&self.conn, into)?;
        if s1 != s2 {
            return validation("courses belong to different terms");
        }
        let actor = self.actor;
        let tx = self.begin()?;
        let names: (String, String) = (
            tx.query_row("SELECT name FROM courses WHERE id = ?1", [from], |r| r.get(0))?,
            tx.query_row("SELECT name FROM courses WHERE id = ?1", [into], |r| r.get(0))?,
        );
        let moved = tx.execute("UPDATE items SET course_id = ?2 WHERE course_id = ?1", params![from, into])?;
        tx.execute("UPDATE course_labels SET course_id = ?2 WHERE course_id = ?1", params![from, into])?;
        tx.execute("DELETE FROM courses WHERE id = ?1", [from])?;
        Self::log(&tx, actor, "course.merge", None, Some(&s1), &format!("Merged course {} into {} ({moved} items)", names.0, names.1), Some(&json!({"from": from})), Some(&json!({"into": into})))?;
        tx.commit()?;
        self.courses(Some(&s1))?.into_iter().find(|c| c.id == into).ok_or_else(|| FolioError::NotFound(into.into()))
    }

    // ───────────────────────── items ─────────────────────────

    pub fn item(&self, id: &str) -> Result<Item> {
        let now = self.now_s();
        let sql = format!("SELECT {ITEM_COLS} FROM items i LEFT JOIN courses c ON c.id = i.course_id WHERE i.id = ?1 AND i.deleted_at IS NULL");
        self.conn
            .query_row(&sql, [id.trim()], |r| row_to_item(r, &now))
            .optional()?
            .ok_or_else(|| FolioError::NotFound(format!("no item with id {:?}", id.trim())))
    }

    pub fn items(&self, f: &ItemFilter) -> Result<Vec<Item>> {
        let now = self.now_s();
        let mut sql = format!("SELECT {ITEM_COLS} FROM items i LEFT JOIN courses c ON c.id = i.course_id WHERE i.deleted_at IS NULL");
        let mut vals: Vec<Box<dyn ToSql>> = Vec::new();
        let mut push = |sql: &mut String, clause: &str, v: Box<dyn ToSql>| {
            vals.push(v);
            sql.push_str(&clause.replace("?", &format!("?{}", vals.len())));
        };
        if f.semester.as_deref() != Some("all") {
            let sem = self.resolve_semester(f.semester.as_deref())?;
            push(&mut sql, " AND (i.semester_id = ? OR (i.kind = 'event' AND i.source = 'local'))", Box::new(sem));
        }
        let kinds: Vec<String> = if f.kinds.is_empty() { WORK_KINDS.iter().map(|s| s.to_string()).collect() } else { f.kinds.clone() };
        for k in &kinds {
            if !["assignment", "task", "event"].contains(&k.as_str()) {
                return validation(format!("unknown kind {k:?} (use assignment, task or event)"));
            }
        }
        sql.push_str(&format!(" AND i.kind IN ({})", kinds.iter().map(|k| format!("'{k}'")).collect::<Vec<_>>().join(",")));
        match f.status.as_deref() {
            None | Some("") | Some("all") => {}
            Some(s @ ("open" | "done")) => push(&mut sql, " AND i.status = ?", Box::new(s.to_string())),
            Some(s) => return validation(format!("unknown status {s:?} (use open, done or all)")),
        }
        match f.course_id.as_deref() {
            None | Some("") => {}
            Some("none") => sql.push_str(" AND i.course_id IS NULL"),
            Some(c) => push(&mut sql, " AND i.course_id = ?", Box::new(c.to_string())),
        }
        if let Some(q) = f.search.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
            let pat = format!("%{}%", q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
            vals.push(Box::new(pat));
            let n = vals.len();
            vals.push(Box::new(q.to_string()));
            let m = vals.len();
            sql.push_str(&format!(
                " AND (i.title LIKE ?{n} ESCAPE '\\' OR c.name LIKE ?{n} ESCAPE '\\' OR c.code LIKE ?{n} ESCAPE '\\' OR i.course_label LIKE ?{n} ESCAPE '\\' OR i.id = ?{m})"
            ));
        }
        if let Some(d) = f.due_from.as_deref() {
            let d = time::parse_date(d)?.to_string();
            vals.push(Box::new(d));
            sql.push_str(&format!(" AND i.due_date >= ?{}", vals.len()));
        }
        if let Some(d) = f.due_to.as_deref() {
            let d = time::parse_date(d)?.to_string();
            vals.push(Box::new(d));
            sql.push_str(&format!(" AND i.due_date <= ?{}", vals.len()));
        }
        if f.overdue {
            vals.push(Box::new(now.clone()));
            sql.push_str(&format!(" AND i.status = 'open' AND i.kind != 'event' AND i.due_at < ?{}", vals.len()));
        }
        if f.unclear_only {
            sql.push_str(" AND i.item_type IS NULL AND i.kind != 'event'");
        }
        sql.push_str(" ORDER BY i.due_at, i.title, i.id");
        if let Some(l) = f.limit {
            sql.push_str(&format!(" LIMIT {}", l.clamp(1, 10_000)));
        }
        let refs: Vec<&dyn ToSql> = vals.iter().map(|b| b.as_ref()).collect();
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(refs.as_slice(), |r| row_to_item(r, &now))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // Read and decide under the same write lock, including for two simultaneous check-ins.
    fn transition(&mut self, id: &str, done: Option<bool>, appointment_only: bool) -> Result<WriteResult<Item>> {
        let id = id.trim();
        let actor = self.actor;
        let now = self.now_s();
        let tx = self.begin()?;
        let item = tx.query_row(&format!("SELECT {ITEM_COLS} FROM items i LEFT JOIN courses c ON c.id = i.course_id WHERE i.id = ?1 AND i.deleted_at IS NULL"), [id], |r| row_to_item(r, &now)).optional()?
            .ok_or_else(|| FolioError::NotFound(id.into()))?;
        if (appointment_only || item.kind == "event") && item.appointment.is_none() {
            return validation("not a personal appointment");
        }
        let before = snapshot(&tx, id)?;
        let (action, verb) = if let Some(done) = done {
            let target = if done { "done" } else { "open" };
            if item.status == target {
                return Ok(WriteResult { changed: false, change_id: None, item });
            }
            tx.execute("UPDATE items SET status = ?2, completed_at = ?3, updated_at = ?4 WHERE id = ?1",
                params![id, target, done.then_some(&now), now])?;
            if done { ("complete", "Marked done") } else { ("reopen", "Reopened") }
        } else {
            if item.status == "done" { return validation("reopen this appointment before checking in"); }
            if before["arrived_at"].is_string() {
                return Ok(WriteResult { changed: false, change_id: None, item });
            }
            tx.execute("UPDATE items SET arrived_at = ?2, updated_at = ?2 WHERE id = ?1", params![id, now])?;
            ("appointment.check-in", "Checked in")
        };
        let after = snapshot(&tx, id)?;
        let cid = Self::log(&tx, actor, action, Some(id), Some(&item.semester_id), &format!("{verb}: {}", item.title), Some(&before), Some(&after))?;
        tx.commit()?;
        Ok(WriteResult { changed: true, change_id: Some(cid), item: self.item(id)? })
    }

    pub fn check_in(&mut self, id: &str) -> Result<WriteResult<Item>> {
        self.transition(id, None, true)
    }

    pub fn appointment_status(&mut self, id: &str, done: bool) -> Result<WriteResult<Item>> {
        self.transition(id, Some(done), true)
    }

    pub fn complete(&mut self, id: &str) -> Result<WriteResult<Item>> {
        self.transition(id, Some(true), false)
    }

    pub fn reopen(&mut self, id: &str) -> Result<WriteResult<Item>> {
        self.transition(id, Some(false), false)
    }

    fn due_fields(&self, date: &str, time_s: Option<&str>) -> Result<(String, Option<String>, bool, String)> {
        let d = time::parse_date(date)?;
        if !(2000..=2100).contains(&chrono::Datelike::year(&d)) {
            return validation("due date must be between 2000 and 2100");
        }
        match time_s.map(str::trim).filter(|t| !t.is_empty()) {
            Some(t) => {
                let t = time::parse_time(t)?;
                let (at, _) = time::local_to_utc(self.tz(), d.and_time(t));
                Ok((d.to_string(), Some(t.format("%H:%M").to_string()), false, time::fmt_ts(at)))
            }
            None => Ok((d.to_string(), None, true, time::fmt_ts(time::end_of_local_day(self.tz(), d)))),
        }
    }

    fn check_course(conn: &Connection, course_id: &str, semester: &str) -> Result<()> {
        let s = Self::course_semester(conn, course_id)?;
        if s != semester {
            return validation(format!("course {course_id} belongs to a different term"));
        }
        Ok(())
    }

    /// Resolve a course reference given by a person: id, code ("BIO 210") or exact name.
    pub fn resolve_course(&self, semester: &str, r: &str) -> Result<String> {
        let r = r.trim();
        let found: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM courses WHERE semester_id = ?1 AND (id = ?2 OR lower(code) = lower(?2) OR lower(name) = lower(?2)
                    OR id IN (SELECT course_id FROM course_labels WHERE semester_id = ?1 AND lower(label) = lower(?2))) LIMIT 1",
                params![semester, r],
                |row| row.get(0),
            )
            .optional()?;
        found.ok_or_else(|| FolioError::NotFound(format!("no course {r:?} in {semester} (see `folio courses --semester {semester}`)")))
    }

    pub fn create_task(&mut self, t: NewTask) -> Result<WriteResult<Item>> {
        let sem = self.resolve_semester(t.semester.as_deref())?;
        let title = clean_title(&t.title)?;
        let (due_date, due_time, all_day, due_at) = self.due_fields(&t.due_date, t.due_time.as_deref())?;
        let notes = t.notes.as_deref().map(clean_notes).transpose()?.flatten();
        let course_id = t.course_id.filter(|c| !c.trim().is_empty());
        if let Some(c) = &course_id {
            Self::check_course(&self.conn, c, &sem)?;
        }
        let actor = self.actor;
        let now = self.now_s();
        let tx = self.begin()?;
        let id = import::unique_id(&tx, 't', "items")?;
        tx.execute(
            "INSERT INTO items (id, semester_id, kind, source, title, course_id, course_override, item_type, type_override, all_day,
                                due_date, due_time, due_at, notes, status, created_at, updated_at)
             VALUES (?1, ?2, 'task', 'local', ?3, ?4, 1, 'task', 1, ?5, ?6, ?7, ?8, ?9, 'open', ?10, ?10)",
            params![id, sem, title, course_id, all_day as i64, due_date, due_time, due_at, notes, now],
        )?;
        let after = snapshot(&tx, &id)?;
        let cid = Self::log(&tx, actor, "task.create", Some(&id), Some(&sem), &format!("Added task: {title}"), None, Some(&after))?;
        tx.commit()?;
        Ok(WriteResult { changed: true, change_id: Some(cid), item: self.item(&id)? })
    }

    /// Local events are global in agenda queries; the semester FK records their origin only.
    pub fn create_appointment(&mut self, a: NewAppointment) -> Result<WriteResult<Item>> {
        let sem = self.resolve_semester(None)?;
        let title = clean_title(&a.title)?;
        let (date, t, all_day, at) = self.due_fields(&a.due_date, Some(&a.due_time))?;
        if all_day { return validation("appointments require a time"); }
        let notes = a.notes.as_deref().map(clean_notes).transpose()?.flatten();
        let location = a.location.as_deref().map(clean_notes).transpose()?.flatten();
        let actor = self.actor;
        let now = self.now_s();
        let tx = self.begin()?;
        let id = import::unique_id(&tx, 'e', "items")?;
        tx.execute("INSERT INTO items (id, semester_id, kind, source, title, item_type, all_day, due_date, due_time, due_at, notes, location, created_at, updated_at)
            VALUES (?1, ?2, 'event', 'local', ?3, 'event', 0, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            params![id, sem, title, date, t, at, notes, location, now])?;
        let after = snapshot(&tx, &id)?;
        let cid = Self::log(&tx, actor, "appointment.create", Some(&id), Some(&sem), &format!("Added appointment: {title}"), None, Some(&after))?;
        tx.commit()?;
        Ok(WriteResult { changed: true, change_id: Some(cid), item: self.item(&id)? })
    }

    /// Explicitly convert one verified, open, timed, course-free local task, preserving its ID and data.
    pub fn convert_appointment(&mut self, id: &str) -> Result<WriteResult<Item>> {
        let id = id.trim();
        let actor = self.actor;
        let now = self.now_s();
        let tx = self.begin()?;
        let item = tx.query_row(&format!("SELECT {ITEM_COLS} FROM items i LEFT JOIN courses c ON c.id = i.course_id WHERE i.id = ?1 AND i.deleted_at IS NULL"), [id], |r| row_to_item(r, &now)).optional()?
            .ok_or_else(|| FolioError::NotFound(id.into()))?;
        if item.kind != "task" || item.source != "local" || item.all_day || item.course.is_some() || item.status != "open" {
            return validation("conversion requires an open, timed, course-free local task");
        }
        let before = snapshot(&tx, id)?;
        tx.execute("UPDATE items SET kind = 'event', item_type = 'event', updated_at = ?2 WHERE id = ?1", params![id, now])?;
        let after = snapshot(&tx, id)?;
        let cid = Self::log(&tx, actor, "appointment.convert", Some(id), Some(&item.semester_id), &format!("Converted appointment: {}", item.title), Some(&before), Some(&after))?;
        tx.commit()?;
        Ok(WriteResult { changed: true, change_id: Some(cid), item: self.item(id)? })
    }

    pub fn update_item(&mut self, id: &str, p: ItemPatch) -> Result<WriteResult<Item>> {
        let item = self.item(id)?;
        let is_task = item.kind == "task";
        let appointment = item.kind == "event" && item.source == "local";
        if appointment && (p.course_id.is_some() || p.item_type.is_some()) { return validation("appointments have no course or assignment type"); }
        if !appointment && p.location.is_some() { return validation("only personal appointments have an editable location"); }
        if !is_task && !appointment && (p.title.is_some() || p.due_date.is_some() || p.due_time.is_some() || p.notes.is_some()) {
            return validation("imported items keep the title, date and notes from Canvas; you can change their course or type");
        }
        let mut sets: Vec<(&str, Box<dyn ToSql>)> = Vec::new();
        if let Some(t) = &p.title {
            sets.push(("title", Box::new(clean_title(t)?)));
        }
        if p.due_date.is_some() || p.due_time.is_some() {
            let date = p.due_date.clone().unwrap_or(item.due_date.clone());
            let time_s = match &p.due_time {
                Some(t) => Some(t.clone()),
                None => item.due_time.clone(),
            };
            let (d, t, all_day, at) = self.due_fields(&date, time_s.as_deref())?;
            if appointment && all_day { return validation("appointments require a time"); }
            sets.push(("due_date", Box::new(d)));
            sets.push(("due_time", Box::new(t)));
            sets.push(("all_day", Box::new(all_day as i64)));
            sets.push(("due_at", Box::new(at)));
        }
        if let Some(l) = &p.location { sets.push(("location", Box::new(clean_notes(l)?))); }
        if let Some(n) = &p.notes {
            sets.push(("notes", Box::new(clean_notes(n)?)));
        }
        if let Some(c) = &p.course_id {
            let c = c.trim();
            if c.is_empty() {
                sets.push(("course_id", Box::new(Option::<String>::None)));
            } else {
                Self::check_course(&self.conn, c, &item.semester_id)?;
                sets.push(("course_id", Box::new(c.to_string())));
            }
            sets.push(("course_override", Box::new(1i64)));
        }
        if let Some(t) = &p.item_type {
            let t = t.trim();
            if t.is_empty() {
                sets.push(("item_type", Box::new(Option::<String>::None)));
                sets.push(("type_override", Box::new(0i64)));
            } else if ITEM_TYPES.contains(&t) && t != "event" && t != "task" || (is_task && t == "task") {
                sets.push(("item_type", Box::new(t.to_string())));
                sets.push(("type_override", Box::new(1i64)));
            } else {
                return validation(format!("unknown type {t:?}"));
            }
        }
        if sets.is_empty() {
            return Ok(WriteResult { changed: false, change_id: None, item });
        }
        let actor = self.actor;
        let now = self.now_s();
        let tx = self.begin()?;
        let before = snapshot(&tx, &item.id)?;
        let assigns: Vec<String> = sets.iter().enumerate().map(|(i, (c, _))| format!("{c} = ?{}", i + 2)).collect();
        let sql = format!("UPDATE items SET {}, updated_at = ?{} WHERE id = ?1", assigns.join(", "), sets.len() + 2);
        let mut vals: Vec<&dyn ToSql> = vec![&item.id];
        for (_, v) in &sets {
            vals.push(v.as_ref());
        }
        vals.push(&now);
        tx.execute(&sql, vals.as_slice())?;
        let after = snapshot(&tx, &item.id)?;
        if after == before {
            drop(tx);
            return Ok(WriteResult { changed: false, change_id: None, item });
        }
        let action = if appointment { "appointment.update" } else if is_task { "task.update" } else { "item.update" };
        let cid = Self::log(&tx, actor, action, Some(&item.id), Some(&item.semester_id), &format!("Edited: {}", item.title), Some(&before), Some(&after))?;
        tx.commit()?;
        Ok(WriteResult { changed: true, change_id: Some(cid), item: self.item(&item.id)? })
    }

    /// Delete a personal task (soft delete; undoable). Imported items can't be deleted.
    pub fn delete_task(&mut self, id: &str) -> Result<WriteResult<Value>> {
        let item = self.item(id)?;
        if item.kind != "task" {
            return validation("only personal tasks can be deleted; imported items stay in sync with Canvas");
        }
        let actor = self.actor;
        let now = self.now_s();
        let tx = self.begin()?;
        let before = snapshot(&tx, &item.id)?;
        tx.execute("UPDATE items SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1", params![item.id, now])?;
        let after = snapshot(&tx, &item.id)?;
        let cid = Self::log(&tx, actor, "task.delete", Some(&item.id), Some(&item.semester_id), &format!("Deleted task: {}", item.title), Some(&before), Some(&after))?;
        tx.commit()?;
        Ok(WriteResult { changed: true, change_id: Some(cid), item: json!({"id": item.id, "deleted": true}) })
    }

    /// Revert one logged change. Supported: complete, reopen, task.create/update/delete,
    /// item.update. Refuses if the item changed again since (no silent overwrites).
    pub fn undo(&mut self, change_id: i64) -> Result<WriteResult<Value>> {
        let actor = self.actor;
        let now = self.now_s();
        let tx = self.begin()?;
        let row: Option<(String, Option<String>, Option<String>, Option<String>, Option<String>, Option<i64>, String)> = tx
            .query_row(
                "SELECT action, item_id, semester_id, before_json, after_json, undone_by, summary FROM changes WHERE id = ?1",
                [change_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
            )
            .optional()?;
        let Some((action, item_id, sem, before, after, undone_by, summary)) = row else {
            return Err(FolioError::NotFound(format!("no change #{change_id}")));
        };
        if let Some(u) = undone_by {
            return Err(FolioError::Conflict(format!("change #{change_id} was already undone by #{u}")));
        }
        if matches!(action.as_str(), "project.save" | "note.save" | "note.promote") {
            let parse = |s: Option<String>| s.map(|v| serde_json::from_str(&v)).transpose().map_err(|_|FolioError::Other("Invalid history".into()));
            let result = Self::undo_project_change(&tx, actor, change_id, &action, parse(before)?, parse(after)?)?;
            tx.commit()?;
            return Ok(result);
        }
        if action == "shopping.save" {
            let id=item_id.ok_or_else(|| FolioError::Validation("Missing ID".into()))?;
            let current=Self::shopping_snapshot(&tx,&id)?;
            let expected=after.and_then(|s|serde_json::from_str::<Value>(&s).ok()).map(upgraded_shopping);
            // Entries logged before v3 lack the newer fields, so compare what the entry recorded.
            let same = match (&current,&expected) {
                (Some(c),Some(Value::Object(e))) => e.iter().all(|(k,v)|c.get(k)==Some(v)),
                (c,e) => c.is_none() && e.is_none(),
            };
            if !same {return validation("Shopping item changed; undo refused");}
            let previous=before.and_then(|s|serde_json::from_str::<Value>(&s).ok()).map(|b| {
                let mut v=current.clone().unwrap_or(json!({}));
                if let Value::Object(fields)=upgraded_shopping(b) {for (k,x) in fields {v[k]=x;}}
                v
            });
            if let Some(cat)=previous.as_ref().and_then(|p|p["category_id"].as_str()) {
                if Self::category_row(&tx,cat)?.is_none() {return Err(FolioError::Conflict("that item's category no longer exists; undo refused".into()));}
            }
            if let Some(v)=&previous {tx.execute("UPDATE shopping SET data=?2 WHERE id=?1",params![id,v.to_string()])?;}else{tx.execute("DELETE FROM shopping WHERE id=?1",[&id])?;}
            let cid=Self::log(&tx,actor,"undo",Some(&id),None,"Undid shopping change",current.as_ref(),previous.as_ref())?;
            tx.execute("UPDATE changes SET undone_by=?2 WHERE id=?1",params![change_id,cid])?;
            tx.commit()?;
            return Ok(WriteResult{changed:true,change_id:Some(cid),item:previous.unwrap_or(json!({"id":id,"deleted":true}))});
        }
        if action == "shopping.category" {
            let id = item_id.ok_or_else(|| FolioError::Validation("Missing ID".into()))?;
            let parse = |s: Option<String>| s.and_then(|s| serde_json::from_str::<Value>(&s).ok());
            let (current, previous) = Self::undo_shopping_category(&tx, &id, parse(before), parse(after))?;
            let cid = Self::log(&tx, actor, "undo", Some(&id), None, "Undid shopping category change", current.as_ref(), previous.as_ref())?;
            tx.execute("UPDATE changes SET undone_by=?2 WHERE id=?1", params![change_id, cid])?;
            tx.commit()?;
            return Ok(WriteResult { changed: true, change_id: Some(cid), item: previous.unwrap_or(json!({"id": id, "deleted": true})) });
        }
        if !matches!(action.as_str(), "complete" | "reopen" | "task.create" | "task.update" | "task.delete" | "item.update" | "appointment.create" | "appointment.update" | "appointment.convert" | "appointment.check-in") {
            return validation(format!("{action} changes can't be undone"));
        }
        let item_id = item_id.ok_or_else(|| FolioError::Other("change has no item".into()))?;
        let current = snapshot(&tx, &item_id)?;
        let after_v: Value = serde_json::from_str(after.as_deref().unwrap_or("null")).unwrap_or(Value::Null);
        if after_v.as_object().map_or(true, |m| m.iter().any(|(k, v)| current.get(k) != Some(v)))
            || (after_v.get("arrived_at").is_none() && current["arrived_at"].is_string())
            || (after_v.get("kind").is_none() && current.get("kind") == Some(&json!("event")) && action.starts_with("task.")) {
            return Err(FolioError::Conflict(format!("item {item_id} changed after #{change_id}; undo would overwrite newer edits")));
        }
        match action.as_str() {
            "task.create" | "appointment.create" => {
                tx.execute("UPDATE items SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1", params![item_id, now])?;
            }
            _ => {
                let before_v: Value = serde_json::from_str(before.as_deref().unwrap_or("null")).unwrap_or(Value::Null);
                restore(&tx, &item_id, &before_v, &now)?;
            }
        }
        let new_after = snapshot(&tx, &item_id)?;
        let cid = Self::log(&tx, actor, "undo", Some(&item_id), sem.as_deref(), &format!("Undid #{change_id} ({summary})"), Some(&current), Some(&new_after))?;
        tx.execute("UPDATE changes SET undone_by = ?2 WHERE id = ?1", params![change_id, cid])?;
        tx.commit()?;
        let item = self.item(&item_id).map(|i| serde_json::to_value(i).unwrap()).unwrap_or(json!({"id": item_id, "deleted": true}));
        Ok(WriteResult { changed: true, change_id: Some(cid), item })
    }

    fn map_change(r: &Row) -> rusqlite::Result<Change> {
        let parse = |s: Option<String>| s.and_then(|s| serde_json::from_str::<Value>(&s).ok());
        let action: String = r.get(3)?;
        let undone_by: Option<i64> = r.get(9)?;
        Ok(Change {
            id: r.get(0)?,
            at: r.get(1)?,
            actor: r.get(2)?,
            undoable: undone_by.is_none() && matches!(action.as_str(), "project.save" | "note.save" | "note.promote" | "shopping.save" | "shopping.category" | "complete" | "reopen" | "task.create" | "task.update" | "task.delete" | "item.update" | "appointment.create" | "appointment.update" | "appointment.convert" | "appointment.check-in"),
            action,
            item_id: r.get(4)?,
            semester_id: r.get(5)?,
            summary: r.get(6)?,
            before: parse(r.get(7)?),
            after: parse(r.get(8)?),
            undone_by,
        })
    }

    /// Changes strictly after `since` (oldest first).
    pub fn changes_since(&self, since: &str, limit: i64) -> Result<Vec<Change>> {
        let since = time::fmt_ts(time::parse_since(since, self.tz())?);
        let mut stmt = self.conn.prepare(
            "SELECT id, at, actor, action, item_id, semester_id, summary, before_json, after_json, undone_by
               FROM changes WHERE at > ?1 ORDER BY id LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![since, limit.clamp(1, 10_000)], Self::map_change)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn recent_changes(&self, limit: i64) -> Result<Vec<Change>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, at, actor, action, item_id, semester_id, summary, before_json, after_json, undone_by
               FROM changes ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit.clamp(1, 1000)], Self::map_change)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ───────────────────────── views ─────────────────────────

    pub fn last_import(&self, semester: &str) -> Result<Option<ImportRecord>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, semester_id, filename, at, added, updated, unchanged, missing, skipped, warnings
                   FROM imports WHERE semester_id = ?1 ORDER BY id DESC LIMIT 1",
                [semester],
                |r| {
                    Ok(ImportRecord {
                        id: r.get(0)?,
                        semester_id: r.get(1)?,
                        filename: r.get(2)?,
                        at: r.get(3)?,
                        added: r.get(4)?,
                        updated: r.get(5)?,
                        unchanged: r.get(6)?,
                        missing: r.get(7)?,
                        skipped: r.get(8)?,
                        warnings: r.get(9)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn overview(&self, semester: Option<&str>) -> Result<Overview> {
        let sem = self.resolve_semester(semester)?;
        let now_dt = time::now();
        let now = time::fmt_ts(now_dt);
        let today = self.today();
        let horizon = today + Duration::days(6);
        let base = ItemFilter { semester: Some(sem.clone()), ..Default::default() };

        let overdue = self.items(&ItemFilter { overdue: true, ..base.clone() })?;
        let mut window = self.items(&ItemFilter { kinds: vec!["assignment".into(), "task".into(), "event".into()], due_from: Some(today.to_string()), due_to: Some(horizon.to_string()), ..base.clone() })?;
        for shop in self.shopping()? {
            if let Some(date) = shop["date"].as_str() {
                if date >= today.to_string().as_str() && date <= horizon.to_string().as_str() {
                    let (_,_,_,due_at)=self.due_fields(date,None)?;
                    window.push(Item {id:shop["id"].as_str().unwrap().into(),semester_id:String::new(),kind:"shopping".into(),source:"local".into(),item_type:None,type_unclear:false,title:shop["title"].as_str().unwrap().into(),course:None,course_label:None,course_override:false,all_day:true,due_date:date.into(),due_time:None,due_at,ends_at:None,location:None,notes:None,status:if shop["status"]=="bought" {"done"}else{"open"}.into(),completed_at:None,appointment:None,overdue:false,not_in_latest_import:false,created_at:String::new(),updated_at:String::new()});
                }
            }
        }
        window.sort_by(|a,b| a.due_date.cmp(&b.due_date).then(a.due_at.cmp(&b.due_at)).then(a.title.cmp(&b.title)));
        let has_shopping = window.iter().any(|i|i.kind=="shopping");
        let mut next_days: Vec<DayGroup> = Vec::new();
        for it in window.into_iter().filter(|i| !i.overdue) {
            match next_days.last_mut() {
                Some(g) if g.date == it.due_date => g.items.push(it),
                _ => next_days.push(DayGroup { date: it.due_date.clone(), items: vec![it] }),
            }
        }
        let due_next_7_open = next_days.iter().flat_map(|g| &g.items).filter(|i| WORK_KINDS.contains(&i.kind.as_str()) && i.status == "open").count() as i64;
        let done_next_7 = next_days.iter().flat_map(|g| &g.items).filter(|i| WORK_KINDS.contains(&i.kind.as_str()) && i.status == "done").count() as i64;

        // Personal events follow the user across terms. Today's stay in the agenda.
        let upcoming_appointments = {
            let sql = format!(
                "SELECT {ITEM_COLS} FROM items i LEFT JOIN courses c ON c.id = i.course_id
                 WHERE i.kind = 'event' AND i.source = 'local' AND i.deleted_at IS NULL
                   AND i.status = 'open' AND i.due_date > ?1
                 ORDER BY i.due_at, i.title, i.id LIMIT 4"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map([today.to_string()], |r| row_to_item(r, &now))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };

        let next_deadline = {
            let sql = format!(
                "SELECT {ITEM_COLS} FROM items i LEFT JOIN courses c ON c.id = i.course_id
                  WHERE i.semester_id = ?1 AND i.deleted_at IS NULL AND i.kind IN ('assignment','task') AND i.status = 'open' AND i.due_at >= ?2
                  ORDER BY i.due_at, i.title LIMIT 1"
            );
            self.conn.query_row(&sql, params![sem, now], |r| row_to_item(r, &now)).optional()?
        };
        let count = |sql: &str| -> Result<i64> { Ok(self.conn.query_row(sql, [&sem], |r| r.get(0))?) };
        Ok(Overview {
            now: now.clone(),
            today: today.to_string(),
            timezone: time::DEFAULT_TZ.into(),
            semester: self.semester(&sem)?,
            overdue,
            next_days,
            upcoming_appointments,
            next_deadline,
            open_count: count("SELECT COUNT(*) FROM items WHERE semester_id = ?1 AND deleted_at IS NULL AND kind IN ('assignment','task') AND status = 'open'")?,
            due_next_7_open,
            done_next_7,
            not_in_latest_import: count("SELECT COUNT(*) FROM items WHERE semester_id = ?1 AND deleted_at IS NULL AND missing_since IS NOT NULL")?,
            unclear_count: count("SELECT COUNT(*) FROM items WHERE semester_id = ?1 AND deleted_at IS NULL AND kind = 'assignment' AND (item_type IS NULL OR course_id IS NULL)")?,
            has_imports: count("SELECT COUNT(*) FROM imports WHERE semester_id = ?1")? > 0,
            has_items: has_shopping || count("SELECT COUNT(*) FROM items WHERE (semester_id = ?1 OR (kind = 'event' AND source = 'local')) AND deleted_at IS NULL")? > 0,
            last_import: self.last_import(&sem)?,
        })
    }

    /// Mon–Sun week containing `anchor` (default today), including calendar events.
    pub fn week(&self, semester: Option<&str>, anchor: Option<&str>) -> Result<Week> {
        let sem = self.resolve_semester(semester)?;
        let today = self.today();
        let anchor = match anchor {
            Some(a) => time::parse_date(a)?,
            None => today,
        };
        let start = time::week_start(anchor);
        let end = start + Duration::days(6);
        let items = self.items(&ItemFilter {
            semester: Some(sem),
            kinds: vec!["assignment".into(), "task".into(), "event".into()],
            due_from: Some(start.to_string()),
            due_to: Some(end.to_string()),
            ..Default::default()
        })?;
        let days = (0..7)
            .map(|i| {
                let d = (start + Duration::days(i)).to_string();
                DayGroup { items: items.iter().filter(|it| it.due_date == d).cloned().collect(), date: d }
            })
            .collect();
        Ok(Week { start: start.to_string(), end: end.to_string(), today: today.to_string(), days })
    }

    // ───────────────────────── import ─────────────────────────

    pub fn import_preview(&self, semester: Option<&str>, filename: &str, text: &str) -> Result<ImportPlan> {
        let sem = self.resolve_semester(semester)?;
        import::plan(&self.conn, &sem, filename, text)
    }

    pub fn import_commit(&mut self, semester: Option<&str>, filename: &str, text: &str, fingerprint: Option<&str>) -> Result<ImportOutcome> {
        let sem = self.resolve_semester(semester)?;
        let actor = self.actor.as_str();
        import::commit(&mut self.conn, &sem, filename, text, fingerprint, actor)
    }
}
