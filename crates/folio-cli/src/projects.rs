use super::*;

#[derive(Subcommand)]
pub enum Project {
    List {
        #[arg(long)]
        all: bool,
    },
    Get {
        id: String,
    },
    Create {
        title: String,
        #[arg(long)]
        description: Option<String>,
        #[arg(long)]
        color: Option<String>,
        #[arg(long)]
        repo: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Patch title, description, color, repo or archived with a JSON object.
    Update {
        id: String,
        patch: String,
        #[arg(long)]
        dry_run: bool,
    },
    Archive {
        id: String,
        #[arg(long)]
        dry_run: bool,
    },
    Restore {
        id: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Open and in-progress notes by priority, then position. No execution authority.
    Next {
        project: String,
        #[command(flatten)]
        filter: Filter,
    },
}
#[derive(Args, Default)]
pub struct Filter {
    #[arg(long)]
    search: Option<String>,
    #[arg(long)]
    kind: Option<String>,
    #[arg(long)]
    priority: Option<String>,
    #[arg(long)]
    classification: Option<String>,
    #[arg(long,value_parser=["priority","status","updated","created","position"],default_value="priority")]
    sort: String,
    #[arg(long)]
    limit: Option<usize>,
}
#[derive(Subcommand)]
pub enum Note {
    List {
        project: String,
        #[arg(long,value_parser=["all","open","in-progress","done","archived"])]
        status: Option<String>,
        #[command(flatten)]
        filter: Filter,
    },
    Get {
        id: String,
    },
    Create {
        project: String,
        title: String,
        #[arg(long)]
        body: Option<String>,
        #[arg(long)]
        kind: Option<String>,
        #[arg(long)]
        priority: Option<String>,
        #[arg(long)]
        classification: Option<String>,
        #[arg(long)]
        due: Option<String>,
        #[arg(long, value_delimiter = ',')]
        tags: Vec<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// JSON patch. Move with project_id, clear optional fields with null.
    Update {
        id: String,
        patch: String,
        #[arg(long)]
        dry_run: bool,
    },
    Status {
        id: String,
        status: String,
        #[arg(long)]
        dry_run: bool,
    },
    Archive {
        id: String,
        #[arg(long)]
        dry_run: bool,
    },
    Reopen {
        id: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Create one all-day task in the active semester, keeping the note.
    Promote {
        id: String,
        #[arg(long)]
        due: String,
        #[arg(long)]
        dry_run: bool,
    },
}
fn parse(s: String) -> Result<Value> {
    serde_json::from_str(&s)
        .map_err(|e| FolioError::Validation(format!("Expected JSON patch: {e}")))
}
fn summary(v: &Value) -> String {
    let mut line = format!(
        "{}  {}",
        v["id"].as_str().unwrap(),
        v["title"].as_str().unwrap()
    );
    if v["archived"] == true {
        line.push_str("  [archived]")
    }
    for key in [
        "status",
        "priority",
        "kind",
        "classification",
        "due",
        "task_id",
    ] {
        if let Some(s) = v[key].as_str() {
            line.push_str(&format!("  · {s}"))
        }
    }
    line
}
fn read(
    store: &Store,
    json: bool,
    project: bool,
    get: Option<String>,
    parent: Option<String>,
    status: &str,
    f: Filter,
) -> Result<()> {
    let data = store.project_state()?;
    let projects = data["projects"].as_array().unwrap();
    let notes = data["notes"].as_array().unwrap();
    if let Some(id) = get {
        let item = (if project { projects } else { notes })
            .iter()
            .find(|v| v["id"] == id)
            .ok_or_else(|| FolioError::NotFound(id))?;
        if json {
            print_json(&json!({"item":item}))
        } else {
            println!("{}", summary(item));
            for key in [
                "description",
                "repo",
                "body",
                "project_id",
                "created_at",
                "updated_at",
            ] {
                if let Some(s) = item[key].as_str().filter(|s| !s.is_empty()) {
                    println!("{key}  {s}")
                }
            }
            if let Some(tags) = item["tags"].as_array() {
                println!("tags  {}", json!(tags))
            }
        }
        return Ok(());
    }
    let mut rows = vec![];
    if let Some(id) = parent {
        let parent = projects
            .iter()
            .find(|v| v["id"] == id)
            .ok_or_else(|| FolioError::NotFound(id.clone()))?;
        for v in notes {
            if v["project_id"] != id
                || !match status {
                    "all" => true,
                    "active" => v["status"] != "archived",
                    "next" => {
                        parent["archived"] == false
                            && (v["status"] == "open" || v["status"] == "in-progress")
                    }
                    s => v["status"] == s,
                }
            {
                continue;
            }
            if [
                ("kind", &f.kind),
                ("priority", &f.priority),
                ("classification", &f.classification),
            ]
            .iter()
            .any(|(k, x)| x.as_ref().is_some_and(|s| v[*k] != s.as_str()))
            {
                continue;
            }
            if let Some(q) = &f.search {
                let q = q.to_lowercase();
                if !["title", "body", "id"]
                    .iter()
                    .any(|k| v[*k].as_str().unwrap().to_lowercase().contains(&q))
                    && !v["tags"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|t| t.as_str().unwrap().to_lowercase().contains(&q))
                {
                    continue;
                }
            }
            rows.push(v)
        }
        rows.sort_by_key(|v| v["position"].as_u64());
        match f.sort.as_str() {
            "updated" | "created" => rows.sort_by_key(|v| {
                std::cmp::Reverse(v[format!("{}_at", f.sort)].as_str().unwrap().to_owned())
            }),
            "status" => rows.sort_by_key(|v| {
                ["in-progress", "open", "done", "archived"]
                    .iter()
                    .position(|s| v["status"] == *s)
            }),
            "priority" => rows.sort_by_key(|v| {
                ["high", "medium", "low"]
                    .iter()
                    .position(|s| v["priority"] == *s)
                    .unwrap_or(3)
            }),
            _ => {}
        }
    } else {
        rows.extend(
            projects
                .iter()
                .filter(|v| status == "all" || v["archived"] == false),
        )
    }
    if let Some(n) = f.limit {
        rows.truncate(n)
    }
    if json {
        print_json(&json!({"count":rows.len(),"items":rows}))
    } else if rows.is_empty() {
        println!("No matches")
    } else {
        for v in rows {
            println!("{}", summary(v))
        }
    }
    Ok(())
}
pub fn run(store: &mut Store, json: bool, cmd: Cmd) -> Result<()> {
    use Cmd::{Note as N, Project as P};
    let (project, id, mut patch, due, dry) = match cmd {
        P(Project::List { all }) => {
            return read(
                store,
                json,
                true,
                None,
                None,
                if all { "all" } else { "active" },
                Filter::default(),
            )
        }
        P(Project::Get { id }) => {
            return read(store, json, true, Some(id), None, "", Filter::default())
        }
        N(Note::Get { id }) => {
            return read(store, json, false, Some(id), None, "", Filter::default())
        }
        P(Project::Next { project, filter }) => {
            return read(store, json, false, None, Some(project), "next", filter)
        }
        N(Note::List {
            project,
            status,
            filter,
        }) => {
            return read(
                store,
                json,
                false,
                None,
                Some(project),
                status.as_deref().unwrap_or("active"),
                filter,
            )
        }
        P(Project::Create {
            title,
            color,
            description,
            repo,
            dry_run,
        }) => (
            true,
            None,
            json!({ "title":title,"description":description,"color":color,"repo":repo }),
            None,
            dry_run,
        ),
        P(Project::Archive { id, dry_run }) => {
            (true, Some(id), json!({"archived":true}), None, dry_run)
        }
        P(Project::Restore { id, dry_run }) => {
            (true, Some(id), json!({"archived":false}), None, dry_run)
        }
        P(Project::Update { id, patch, dry_run }) => (true, Some(id), parse(patch)?, None, dry_run),
        N(Note::Create {
            project,
            title,
            body,
            kind,
            priority,
            classification,
            due,
            tags,
            dry_run,
        }) => (
            false,
            None,
            json!({"project_id":project,"title":title,"body":body,"kind":kind,"priority":priority,"classification":classification,"due":due,"tags":tags}),
            None,
            dry_run,
        ),
        N(Note::Update { id, patch, dry_run }) => (false, Some(id), parse(patch)?, None, dry_run),
        N(Note::Status {
            id,
            status,
            dry_run,
        }) => (false, Some(id), json!({"status":status}), None, dry_run),
        N(Note::Archive { id, dry_run }) => {
            (false, Some(id), json!({"status":"archived"}), None, dry_run)
        }
        N(Note::Reopen { id, dry_run }) => {
            (false, Some(id), json!({"status":"open"}), None, dry_run)
        }
        N(Note::Promote { id, due, dry_run }) => (false, Some(id), Value::Null, Some(due), dry_run),
        _ => unreachable!(),
    };
    if id.is_none() {
        patch.as_object_mut().unwrap().retain(|_, v| !v.is_null())
    }
    let mut copy = target(store, dry)?;
    let s = copy.as_mut().unwrap_or(store);
    let result = if let Some(d) = due {
        s.promote_note(id.as_deref().unwrap(), &d, None)?
    } else {
        s.save_project_record(project, id.as_deref(), patch, None)?
    };
    let human = format!(
        "{}  {}",
        summary(&result.item),
        result
            .change_id
            .map(|id| format!("(change #{id})"))
            .unwrap_or("unchanged".into())
    );
    write_out(json, dry, json!(result), human, None);
    Ok(())
}

pub fn read_only(cmd: &Cmd) -> bool {
    match cmd {
        Cmd::Project(p) => match p {
            Project::Create { dry_run, .. }
            | Project::Update { dry_run, .. }
            | Project::Archive { dry_run, .. }
            | Project::Restore { dry_run, .. } => *dry_run,
            _ => true,
        },
        Cmd::Note(n) => match n {
            Note::Create { dry_run, .. }
            | Note::Update { dry_run, .. }
            | Note::Archive { dry_run, .. }
            | Note::Status { dry_run, .. }
            | Note::Reopen { dry_run, .. }
            | Note::Promote { dry_run, .. } => *dry_run,
            _ => true,
        },
        Cmd::Undo { dry_run, .. } => *dry_run,
        _ => false,
    }
}
