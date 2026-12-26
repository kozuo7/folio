use std::path::{Path, PathBuf};

use rusqlite::{params, Connection};
use serde_json::{json, Value};

use crate::error::{FolioError, Result};
use crate::time;

pub const SCHEMA_VERSION: i64 = 5;

/// Directory holding `folio.db`. `FOLIO_DATA_DIR` overrides it (tests, alternate profiles);
/// otherwise `$XDG_DATA_HOME/folio`, i.e. `~/.local/share/folio` on Fedora. The desktop app and
/// CLI both call this, so they always open the same database.
pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("FOLIO_DATA_DIR") {
        if !d.is_empty() {
            return PathBuf::from(d);
        }
    }
    dirs::data_dir()
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".local/share"))
        .join("folio")
}

pub fn db_path() -> PathBuf {
    data_dir().join("folio.db")
}

pub fn open_default() -> Result<Connection> {
    open(&db_path())
}

pub fn open(path: &Path) -> Result<Connection> {
    if let Some(dir) = path.parent() {
        if !dir.exists() {
            std::fs::create_dir_all(dir)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
            }
        }
    }
    let conn = Connection::open(path)?;
    checked_version(&conn)?;
    configure(&conn)?;
    migrate(&conn)?;
    Ok(conn)
}

/// Preserve the original schema, including planners that skip v3.
fn back_up_before_upgrade(conn: &Connection, path: &Path) -> Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let next = (version + 1).max(3);
    let backup = path.with_file_name(format!("folio.before-v{next}.db"));
    if !(1..SCHEMA_VERSION).contains(&version) {
        return Ok(());
    }
    // The caller holds BEGIN IMMEDIATE. Read through a second connection so the
    // backup includes committed WAL frames, with no write gap before migration.
    let reader = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut dest = backup;
    while dest.try_exists()? {
        dest = path.with_file_name(format!("folio.before-v{next}.{}.db", crate::ids::new_id('b')));
    }
    let partial = dest.with_extension(format!("{}.tmp", crate::ids::new_id('b')));
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)] {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(&partial)?;
    let result = (|| -> Result<()> {
        reader.execute("VACUUM INTO ?1", [partial.to_string_lossy()])?;
        let check = Connection::open_with_flags(&partial, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        if check.query_row("PRAGMA integrity_check", [], |r| r.get::<_,String>(0))? != "ok"
            || check.query_row("PRAGMA user_version", [], |r| r.get::<_,i64>(0))? != version {
            return Err(FolioError::Other("Backup verification failed".into()));
        }
        std::fs::File::open(&partial)?.sync_all()?;
        std::fs::hard_link(&partial, &dest)?;
        Ok(())
    })();
    std::fs::remove_file(&partial)?;
    result
}

pub fn open_in_memory() -> Result<Connection> {
    let conn = Connection::open_in_memory()?;
    configure(&conn)?;
    migrate(&conn)?;
    Ok(conn)
}

fn configure(conn: &Connection) -> Result<()> {
    conn.busy_timeout(std::time::Duration::from_millis(5000))?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;",
    )?;
    Ok(())
}

const SCHEMA_V1: &str = r#"
CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE semesters (
    id         TEXT PRIMARY KEY,              -- stable slug, e.g. 'spring-2027' (never changes on rename)
    name       TEXT NOT NULL,
    starts_on  TEXT,                          -- optional YYYY-MM-DD, only used for import warnings
    ends_on    TEXT,
    position   INTEGER NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE courses (
    id          TEXT PRIMARY KEY,
    semester_id TEXT NOT NULL REFERENCES semesters(id),
    name        TEXT NOT NULL,
    code        TEXT,
    color       TEXT NOT NULL,
    created_at  TEXT NOT NULL
);

-- Raw course labels seen in imports (the "[...]" suffix Canvas adds) and the course they map to.
CREATE TABLE course_labels (
    semester_id TEXT NOT NULL REFERENCES semesters(id),
    label       TEXT NOT NULL,
    course_id   TEXT NOT NULL REFERENCES courses(id),
    PRIMARY KEY (semester_id, label)
);

CREATE TABLE items (
    id              TEXT PRIMARY KEY,
    semester_id     TEXT NOT NULL REFERENCES semesters(id),
    kind            TEXT NOT NULL CHECK (kind IN ('assignment', 'event', 'task')),
    source          TEXT NOT NULL CHECK (source IN ('ics', 'local')),
    source_uid      TEXT,
    title           TEXT NOT NULL,
    course_id       TEXT REFERENCES courses(id),
    course_label    TEXT,
    course_override INTEGER NOT NULL DEFAULT 0,  -- user picked the course; imports leave it alone
    item_type       TEXT,                        -- NULL = unclear (surfaced in Courses)
    type_override   INTEGER NOT NULL DEFAULT 0,
    all_day         INTEGER NOT NULL,
    due_date        TEXT NOT NULL,               -- local calendar date (America/Chicago)
    due_time        TEXT,                        -- local HH:MM, NULL when all-day
    due_at          TEXT NOT NULL,               -- UTC instant; all-day = end of local day
    ends_at         TEXT,
    location        TEXT,
    notes           TEXT,
    status          TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'done')),
    completed_at    TEXT,
    missing_since   TEXT,                        -- set when absent from the latest import
    deleted_at      TEXT,
    last_import_id  INTEGER,
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL
);
-- Stable source identity is per semester: the same export imported into two terms stays separate.
CREATE UNIQUE INDEX items_source_identity ON items (semester_id, source, source_uid) WHERE source_uid IS NOT NULL;
CREATE INDEX items_semester_due ON items (semester_id, due_at);

CREATE TABLE imports (
    id          INTEGER PRIMARY KEY,
    semester_id TEXT NOT NULL REFERENCES semesters(id),
    filename    TEXT NOT NULL,
    file_sha256 TEXT NOT NULL,
    at          TEXT NOT NULL,
    added       INTEGER NOT NULL,
    updated     INTEGER NOT NULL,
    unchanged   INTEGER NOT NULL,
    missing     INTEGER NOT NULL,
    skipped     INTEGER NOT NULL,
    warnings    INTEGER NOT NULL
);

-- Append-only local change log. Rook polls it with `folio changes --since`.
CREATE TABLE changes (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    at          TEXT NOT NULL,
    actor       TEXT NOT NULL,           -- 'gui' | 'cli' | 'import'
    action      TEXT NOT NULL,
    item_id     TEXT,
    semester_id TEXT,
    summary     TEXT NOT NULL,
    before_json TEXT,
    after_json  TEXT,
    undone_by   INTEGER REFERENCES changes(id)
);
CREATE INDEX changes_at ON changes (at);
"#;

fn checked_version(conn: &Connection) -> Result<i64> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if !(0..=SCHEMA_VERSION).contains(&version) {
        return Err(FolioError::Conflict(format!("Unsupported planner schema {version}")));
    }
    Ok(version)
}

fn migrate(conn: &Connection) -> Result<()> {
    let version = checked_version(conn)?;
    if version >= SCHEMA_VERSION {
        return Ok(());
    }
    // Migrations run in one IMMEDIATE transaction so two processes starting at once can't both
    // seed the database.
    conn.execute_batch("BEGIN IMMEDIATE")?;
    let res = (|| -> Result<()> {
        let version = checked_version(conn)?;
        if version >= SCHEMA_VERSION {
            return Ok(());
        }
        if version > 0 {
            if let Some(path) = conn.path().filter(|p| !p.is_empty()) {
                back_up_before_upgrade(conn, Path::new(path))?;
            }
        }
        if version == 0 {
        conn.execute_batch(SCHEMA_V1)?;
        let now = time::fmt_ts(chrono::Utc::now());
        for (pos, (id, name)) in [("fall-2026", "Fall 2026"), ("spring-2027", "Spring 2027")].iter().enumerate() {
            conn.execute(
                "INSERT INTO semesters (id, name, position, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![id, name, pos as i64, now],
            )?;
        }
        for (k, v) in [
            ("active_semester", "fall-2026"),
            ("theme", "system"),
            ("display_name", ""),
            ("timezone", time::DEFAULT_TZ),
        ] {
            conn.execute("INSERT INTO settings (key, value) VALUES (?1, ?2)", params![k, v])?;
        }
        }
        if version < 2 {
            conn.execute_batch("ALTER TABLE semesters ADD COLUMN archived INTEGER NOT NULL DEFAULT 0; CREATE TABLE shopping (id TEXT PRIMARY KEY, data TEXT NOT NULL);")?;
        }
        if version < 3 {
            shopping_v3(conn)?;
        }
        if version < 4 {
            conn.execute_batch("ALTER TABLE items ADD COLUMN arrived_at TEXT")?;
        }
        if version < 5 {
            conn.execute_batch("
                CREATE TABLE projects (
                    id TEXT PRIMARY KEY, data TEXT NOT NULL CHECK(json_valid(data) AND data ->> 'id' = id)
                );
                CREATE TABLE project_notes (
                    id TEXT PRIMARY KEY, data TEXT NOT NULL CHECK(json_valid(data) AND data ->> 'id' = id),
                    project_id TEXT GENERATED ALWAYS AS (data ->> 'project_id') NOT NULL REFERENCES projects(id),
                    task_id TEXT GENERATED ALWAYS AS (data ->> 'task_id') UNIQUE REFERENCES items(id)
                );
                CREATE INDEX notes_by_project ON project_notes(project_id);
            ")?;
        }
        conn.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION}"))?;
        Ok(())
    })();
    match res {
        Ok(()) => {
            conn.execute_batch("COMMIT")?;
            Ok(())
        }
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(e)
        }
    }
}

/// v3: shopping categories, a purchase date of its own, and no more Waiting.
///
/// Items keep their id and every field. Waiting items become To Buy and are logged, so the change
/// history still says which ones they were. `purchase_date` starts empty even when an item has a
/// date: v2 never recorded whether that date was planned or bought.
fn shopping_v3(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE shopping_categories (
             id         TEXT PRIMARY KEY,               -- never changes, whatever the name becomes
             name       TEXT NOT NULL UNIQUE COLLATE NOCASE,
             color      TEXT NOT NULL,
             position   INTEGER NOT NULL,
             created_at TEXT NOT NULL
         );",
    )?;
    let now = time::fmt_ts(chrono::Utc::now());
    for (pos, (id, name, color)) in [("k-car", "Car", "amber"), ("k-training", "Training", "teal"), ("k-tech", "Tech", "periwinkle")].iter().enumerate() {
        conn.execute(
            "INSERT INTO shopping_categories (id, name, color, position, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, name, color, pos as i64, now],
        )?;
    }
    let rows: Vec<(String, String)> = {
        let mut stmt = conn.prepare("SELECT id, data FROM shopping")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        rows
    };
    for (id, text) in rows {
        let before: Value = serde_json::from_str(&text).map_err(|e| FolioError::Other(format!("shopping item {id} is unreadable: {e}")))?;
        let mut item = before.clone();
        for field in ["category_id", "purchase_date"] {
            if item.get(field).is_none() {
                item[field] = Value::Null;
            }
        }
        let waiting = item["status"] == "waiting";
        if waiting {
            item["status"] = json!("to-buy");
        }
        conn.execute("UPDATE shopping SET data = ?2 WHERE id = ?1", params![id, item.to_string()])?;
        if waiting {
            conn.execute(
                "INSERT INTO changes (at, actor, action, item_id, summary, before_json, after_json) VALUES (?1, 'upgrade', 'shopping.migrate', ?2, ?3, ?4, ?5)",
                params![now, id, format!("Moved from Waiting to To Buy: {}", item["title"].as_str().unwrap_or("")), before.to_string(), item.to_string()],
            )?;
        }
    }
    Ok(())
}
