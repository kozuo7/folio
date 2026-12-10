use std::path::{Path, PathBuf};

use rusqlite::{params, Connection};

use crate::error::Result;
use crate::time;

pub const SCHEMA_VERSION: i64 = 2;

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
    configure(&conn)?;
    migrate(&conn)?;
    Ok(conn)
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

fn migrate(conn: &Connection) -> Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version >= SCHEMA_VERSION {
        return Ok(());
    }
    // Migrations run in one IMMEDIATE transaction so two processes starting at once can't both
    // seed the database.
    conn.execute_batch("BEGIN IMMEDIATE")?;
    let res = (|| -> Result<()> {
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version >= SCHEMA_VERSION {
            return Ok(());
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
        conn.execute_batch("ALTER TABLE semesters ADD COLUMN archived INTEGER NOT NULL DEFAULT 0; CREATE TABLE shopping (id TEXT PRIMARY KEY, data TEXT NOT NULL);")?;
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
