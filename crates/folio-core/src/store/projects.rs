//! Projects are global. Status and classification are descriptive only.
use super::*;

fn decode(raw: String) -> Result<Value> {
    serde_json::from_str(&raw).map_err(|_| FolioError::Other("Unreadable project record".into()))
}
fn record(conn: &Connection, table: &str, id: &str) -> Result<Value> {
    let raw = conn
        .query_row(&format!("SELECT data FROM {table} WHERE id=?"), [id], |r| {
            r.get(0)
        })
        .optional()?
        .ok_or_else(|| FolioError::NotFound(format!("No {table} record {id}")))?;
    decode(raw)
}
fn write(conn: &Connection, table: &str, v: &Value) -> Result<()> {
    conn.execute(&format!("INSERT INTO {table}(id,data) VALUES (?,?) ON CONFLICT(id) DO UPDATE SET data=excluded.data"),
        params![v["id"].as_str(),v.to_string()])?;
    Ok(())
}
fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .ok_or_else(|| FolioError::Validation(format!("Expected text for {k}")))
}
fn choice(v: &Value, k: &str, allowed: &[&str]) -> Result<()> {
    if !allowed.contains(&field(v, k)?) {
        return validation(format!("{k} must be one of {}", allowed.join(", ")));
    }
    Ok(())
}
fn validate(conn: &Connection, v: &mut Value, project: bool) -> Result<()> {
    v["title"] = json!(clean_title(field(v, "title")?)?);
    if project {
        choice(v, "color", SHOPPING_COLORS)?;
        if !v["archived"].is_boolean() {
            return validation("archived must be true or false");
        }
        v["description"] = json!(clean_text(field(v, "description")?, 500, "description")?);
        if !v["repo"].is_null() {
            let path = field(v, "repo")?;
            if path.len() > 1024
                || !path.starts_with('/')
                || path.starts_with("//")
                || path.chars().any(char::is_control)
                || path.split('/').any(|s| s == "..")
            {
                return validation("Use an absolute local path without .. (reference only)");
            }
        }
    } else {
        let parent = record(conn, "projects", field(v, "project_id")?)?;
        if parent["archived"] == true {
            return validation("Restore the destination project first");
        }
        choice(
            v,
            "kind",
            &["general", "idea", "fix", "next-step", "research"],
        )?;
        choice(v, "status", &["open", "in-progress", "done", "archived"])?;
        choice(
            v,
            "classification",
            &[
                "note-only",
                "research",
                "implementation",
                "maintenance",
                "sensitive",
            ],
        )?;
        if !v["priority"].is_null() {
            choice(v, "priority", &["high", "medium", "low"])?;
        }
        if !v["due"].is_null() {
            let date = time::parse_date(field(v, "due")?)?;
            if !(2000..=2100).contains(&chrono::Datelike::year(&date)) {
                return validation("due date must be between 2000 and 2100");
            }
            v["due"] = json!(date.to_string());
        }
        if !matches!(v["position"].as_u64(), Some(0..=2147483647)) {
            return validation("position must be an integer from 0 to 2147483647");
        }
        let body = field(v, "body")?.replace("\r\n", "\n");
        if body.chars().count() > 4000
            || body
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
        {
            return validation("Use up to 4000 characters of plain text in the note");
        }
        v["body"] = json!(body);
        let tags = v["tags"]
            .as_array()
            .ok_or_else(|| FolioError::Validation("Expected a list of tags".into()))?;
        if tags.len() > 16 {
            return validation("Use at most 16 tags");
        }
        let mut clean = vec![];
        for tag in tags {
            let t = clean_text(tag.as_str().unwrap_or(""), 40, "tag")?;
            if t.is_empty() || t.contains([',', '\n']) {
                return validation("Use nonempty tags without commas or line breaks");
            }
            if !clean.contains(&t) {
                clean.push(t)
            }
        }
        v["tags"] = json!(clean);
    }
    Ok(())
}
impl Store {
    pub fn project_state(&self) -> Result<Value> {
        let tx = self.conn.unchecked_transaction()?;
        let all = |table: &str| -> Result<Vec<Value>> {
            let mut stmt = tx.prepare(&format!("SELECT data FROM {table} ORDER BY rowid"))?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            rows.map(|s| decode(s?)).collect()
        };
        let state = json!({"projects":all("projects")?,"notes":all("project_notes")?});
        tx.commit()?;
        Ok(state)
    }

    pub fn save_project_record(
        &mut self,
        project: bool,
        id: Option<&str>,
        patch: Value,
        expected: Option<String>,
    ) -> Result<WriteResult<Value>> {
        let actor = self.actor;
        let now = self.now_s();
        let tx = self.begin()?;
        let (table, prefix, action, defaults) = if project {
            (
                "projects",
                'p',
                "project.save",
                json!({"title":"","description":"","color":"teal","repo":null,"archived":false}),
            )
        } else {
            (
                "project_notes",
                'n',
                "note.save",
                json!({"title":"","project_id":"","body":"","tags":[],"position":0,"kind":"general","status":"open","priority":null,"due":null,"classification":"note-only"}),
            )
        };
        let before = id.map(|i| record(&tx, table, i)).transpose()?;
        let mut v = before.clone().unwrap_or_else(|| defaults.clone());
        if expected.is_some() && v["revision"].as_str() != expected.as_deref() {
            return Err(FolioError::Conflict(
                "Changed elsewhere. Copy your edits and reopen.".into(),
            ));
        }
        let fields = patch
            .as_object()
            .ok_or_else(|| FolioError::Validation("Expected a JSON object".into()))?;
        if fields.is_empty() {
            return validation("Supply fields to save");
        }
        for (k, x) in fields {
            if defaults.get(k).is_none() {
                return validation(format!("Unknown or read-only field {k}"));
            }
            v[k] = x.clone();
        }
        validate(&tx, &mut v, project)?;
        if before.as_ref() == Some(&v) {
            return Ok(WriteResult {
                changed: false,
                change_id: None,
                item: v,
            });
        }
        if id.is_none() {
            v["id"] = json!(import::unique_id(&tx, prefix, table)?);
            v["created_at"] = json!(now);
            if !project {
                v["task_id"] = Value::Null;
            }
        }
        v["updated_at"] = json!(now);
        v["revision"] = json!(crate::ids::new_id('r'));
        write(&tx, table, &v)?;
        let cid = Self::log(
            &tx,
            actor,
            action,
            v["id"].as_str(),
            None,
            &format!("Saved {}", field(&v, "title")?),
            before.as_ref(),
            Some(&v),
        )?;
        tx.commit()?;
        Ok(WriteResult {
            changed: true,
            change_id: Some(cid),
            item: v,
        })
    }

    pub fn promote_note(
        &mut self,
        id: &str,
        due: &str,
        expected: Option<String>,
    ) -> Result<WriteResult<Value>> {
        let actor = self.actor;
        let now = self.now_s();
        let (date, _, _, at) = self.due_fields(due, None)?;
        let tx = self.begin()?;
        let sem: String = tx.query_row(
            "SELECT value FROM settings WHERE key='active_semester'",
            [],
            |r| r.get(0),
        )?;
        let before = record(&tx, "project_notes", id)?;
        if expected.is_some() && before["revision"].as_str() != expected.as_deref() {
            return Err(FolioError::Conflict(
                "Note changed. Reopen it first.".into(),
            ));
        }
        if !before["task_id"].is_null() {
            return Err(FolioError::Conflict("Already promoted".into()));
        }
        if before["status"] == "archived"
            || record(&tx, "projects", field(&before, "project_id")?)?["archived"] == true
        {
            return validation("Restore before promoting");
        }
        let task = import::unique_id(&tx, 't', "items")?;
        let title = field(&before, "title")?;
        tx.execute("INSERT INTO items(id,semester_id,kind,source,title,course_override,item_type,type_override,all_day,due_date,due_at,notes,status,created_at,updated_at)
            VALUES (?1,?2,'task','local',?3,1,'task',1,1,?4,?5,?6,'open',?7,?7)",
            params![task,sem,title,date,at,before["body"].as_str().filter(|s|!s.is_empty()),now])?;
        let mut v = before.clone();
        v["task_id"] = json!(task);
        v["updated_at"] = json!(now);
        v["revision"] = json!(crate::ids::new_id('r'));
        write(&tx, "project_notes", &v)?;
        let after = json!({"note":v,"task":snapshot(&tx,&task)?});
        let cid = Self::log(
            &tx,
            actor,
            "note.promote",
            Some(id),
            Some(&sem),
            &format!("Created {task} from {id}"),
            Some(&before),
            Some(&after),
        )?;
        tx.commit()?;
        Ok(WriteResult {
            changed: true,
            change_id: Some(cid),
            item: v,
        })
    }

    pub(super) fn undo_project_change(
        tx: &Connection,
        actor: Actor,
        change: i64,
        action: &str,
        before: Option<Value>,
        after: Option<Value>,
    ) -> Result<WriteResult<Value>> {
        let table = if action == "project.save" {
            "projects"
        } else {
            "project_notes"
        };
        let after = after.ok_or_else(|| FolioError::Other("Missing history".into()))?;
        let promotion = action == "note.promote";
        let v = if promotion { &after["note"] } else { &after };
        let id = field(v, "id")?;
        if record(tx, table, id)? != *v {
            return Err(FolioError::Conflict("Changed since this edit".into()));
        }
        if promotion {
            let task = field(v, "task_id")?;
            if snapshot(tx, task)? != after["task"] {
                return Err(FolioError::Conflict("Linked task changed".into()));
            }
            tx.execute(
                "UPDATE items SET deleted_at=?1,updated_at=?1 WHERE id=?2",
                params![time::fmt_ts(time::now()), task],
            )?;
        }
        if let Some(previous) = &before {
            write(tx, table, previous)?;
        } else {
            if table == "projects"
                && tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM project_notes WHERE project_id=?)",
                    [id],
                    |r| r.get::<_, bool>(0),
                )?
            {
                return Err(FolioError::Conflict("Project contains notes".into()));
            }
            tx.execute(&format!("DELETE FROM {table} WHERE id=?"), [id])?;
        }
        let cid = Self::log(
            tx,
            actor,
            "undo",
            Some(id),
            None,
            &format!("Undid {action}"),
            Some(&after),
            before.as_ref(),
        )?;
        tx.execute(
            "UPDATE changes SET undone_by=?2 WHERE id=?1",
            params![change, cid],
        )?;
        Ok(WriteResult {
            changed: true,
            change_id: Some(cid),
            item: before.unwrap_or(json!({"deleted":true,"id":id})),
        })
    }
}
