//! `folio` — command-line access to the local Folio planner.
//!
//! Same Rust core and same database as the desktop app. Designed to be driven by Rook (an
//! assistant with shell access): every command has `--json`, IDs are stable, writes validate and
//! are logged, and `--dry-run` shows exactly what a write would do without saving it.

mod projects;
use std::process::ExitCode;

use chrono::Duration;
use clap::{Args, Parser, Subcommand};
use folio_core::error::ErrorBody;
use folio_core::model::{Item, ItemFilter, ItemPatch, NewAppointment, NewTask};
use folio_core::{db, time, Actor, FolioError, Result, Store};
use serde_json::{json, Value};

const COMPLETION_NOTE: &str = "Completion is a local Folio status. It does not submit anything to Canvas.";

#[derive(Parser)]
#[command(name = "folio", version, about = "Local-first academic planner (CLI)", long_about = None)]
struct Cli {
    /// Machine-readable JSON output (errors go to stderr as JSON too).
    #[arg(long, global = true)]
    json: bool,
    /// Use a different data directory (default: ~/.local/share/folio, or $FOLIO_DATA_DIR).
    #[arg(long, global = true, value_name = "DIR")]
    data_dir: Option<String>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Show where the planner database lives.
    Where,
    #[command(subcommand)]
    Shopping(ShoppingCmd),
    #[command(subcommand, alias="projects")]
    Project(projects::Project),
    #[command(subcommand)]
    Note(projects::Note),
    /// List terms (semesters).
    Semesters,
    /// Add, rename or switch terms.
    #[command(subcommand)]
    Semester(SemesterCmd),
    /// List work items (imported assignments and personal tasks).
    #[command(alias = "list")]
    Assignments(ListArgs),
    /// Overdue work, the next 7 days, and the next deadline.
    Overview {
        #[arg(long)]
        semester: Option<String>,
    },
    /// One Mon–Sun week including calendar events.
    Week {
        #[arg(long)]
        semester: Option<String>,
        /// Any date inside the week (YYYY-MM-DD); default today.
        #[arg(long)]
        date: Option<String>,
    },
    /// Show one item by id.
    Show { id: String },
    /// Mark an item done (local status only; not a Canvas submission).
    Complete {
        id: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Mark an item open again.
    Reopen {
        id: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Undo a logged change by its change id (completion, reopen, task create/edit/delete).
    Undo {
        change_id: i64,
        #[arg(long)]
        dry_run: bool,
    },
    /// Personal tasks.
    #[command(subcommand)]
    Task(TaskCmd),
    /// Timed personal appointments, visible in every term.
    #[command(subcommand)]
    Appointment(AppointmentCmd),
    /// Local change log since a timestamp.
    Changes {
        /// RFC 3339 timestamp (2027-01-20T09:00:00Z) or date (2027-01-20, local midnight).
        #[arg(long)]
        since: String,
        #[arg(long, default_value_t = 500)]
        limit: i64,
    },
    /// Courses in a term and their labels.
    Courses {
        #[arg(long)]
        semester: Option<String>,
    },
    /// Preview (default) or apply (--yes) an .ics import.
    Import {
        file: String,
        #[arg(long)]
        semester: String,
        /// Apply the import. Without it, only the preview is shown.
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum SemesterCmd {
    /// Add a term, e.g. `folio semester add "Summer 2027"`.
    Add {
        name: String,
        #[arg(long)]
        starts: Option<String>,
        #[arg(long)]
        ends: Option<String>,
    },
    /// Rename a term. Its id (slug) stays the same.
    Rename { id: String, name: String },
    /// Make a term the active one (what the app shows and the CLI defaults to).
    Use { id: String },
}

#[derive(Args)]
struct ListArgs {
    /// Term slug (fall-2026), name, or `all`. Default: the active term.
    #[arg(long)]
    semester: Option<String>,
    /// Due Monday–Sunday of the current week (America/Chicago).
    #[arg(long)]
    due_this_week: bool,
    /// Due within the next N days, starting today.
    #[arg(long, value_name = "N")]
    next: Option<i64>,
    /// Open items whose deadline has passed.
    #[arg(long)]
    overdue: bool,
    /// open | done | all (default all; --overdue implies open).
    #[arg(long)]
    status: Option<String>,
    /// Course id, code ("CS 220"), name, or `none`.
    #[arg(long)]
    course: Option<String>,
    /// assignment | task | event | all (default: assignment + task).
    #[arg(long)]
    kind: Option<String>,
    /// Text search in title and course.
    #[arg(long)]
    search: Option<String>,
    #[arg(long, value_name = "YYYY-MM-DD")]
    from: Option<String>,
    #[arg(long, value_name = "YYYY-MM-DD")]
    to: Option<String>,
    /// Only items whose type is unclear.
    #[arg(long)]
    unclear: bool,
    #[arg(long)]
    limit: Option<i64>,
}

#[derive(Subcommand)]
enum AppointmentCmd {
    CheckIn { id: String, #[arg(long)] dry_run: bool },
    Complete { id: String, #[arg(long)] dry_run: bool },
    Reopen { id: String, #[arg(long)] dry_run: bool },
    Create {
        #[arg(long)] title: String,
        #[arg(long)] date: String,
        #[arg(long)] time: String,
        #[arg(long)] location: Option<String>,
        #[arg(long)] notes: Option<String>,
        #[arg(long)] dry_run: bool,
    },
    Edit {
        id: String,
        #[arg(long)] title: Option<String>,
        #[arg(long)] date: Option<String>,
        #[arg(long)] time: Option<String>,
        #[arg(long)] location: Option<String>,
        #[arg(long)] notes: Option<String>,
        #[arg(long)] dry_run: bool,
    },
    /// Convert exactly one verified timed, open, course-free task.
    Convert { id: String, #[arg(long)] dry_run: bool },
}

#[derive(Subcommand)]
enum TaskCmd {
    /// Create a personal task, e.g. `folio task create --title "Study for A+" --due 2027-01-22`.
    Create {
        #[arg(long)]
        title: String,
        #[arg(long, value_name = "YYYY-MM-DD")]
        due: String,
        /// 24-hour local time (HH:MM). Omit for an all-day task.
        #[arg(long, value_name = "HH:MM")]
        time: Option<String>,
        /// Course id, code or name.
        #[arg(long)]
        course: Option<String>,
        #[arg(long)]
        notes: Option<String>,
        /// Default: inferred from --due if it falls in a dated term, else the active term.
        #[arg(long)]
        semester: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Edit a personal task.
    Edit {
        id: String,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        due: Option<String>,
        #[arg(long, conflicts_with = "all_day")]
        time: Option<String>,
        #[arg(long)]
        all_day: bool,
        #[arg(long, conflicts_with = "no_course")]
        course: Option<String>,
        #[arg(long)]
        no_course: bool,
        #[arg(long)]
        notes: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Delete a personal task (undoable with `folio undo`).
    Delete {
        id: String,
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Subcommand)]
enum ShoppingCmd {
    /// List items. Every item carries its `category_id` (null = Uncategorized).
    List {
        /// to-buy | bought. `waiting` still works and means to-buy.
        #[arg(long)] status: Option<String>,
        /// Category id or name, or `uncategorized`.
        #[arg(long)] category: Option<String>,
    },
    Get { id: String },
    Totals,
    Add {
        title: String,
        /// Category id or name.
        #[arg(long)] category: Option<String>,
        #[arg(long)] dry_run: bool,
    },
    Update { id: String, patch: String, #[arg(long)] dry_run: bool },
    /// Set to-buy or bought. `waiting` still works and means to-buy.
    Status { id: String, status: String, #[arg(long)] dry_run: bool },
    /// List, create, rename, recolor and assign categories.
    #[command(subcommand)]
    Category(CategoryCmd),
}

#[derive(Subcommand)]
enum CategoryCmd {
    /// Categories with their permanent ids and open item counts.
    List,
    /// Add a category. Without --color it takes the next unused accent.
    Create { name: String, #[arg(long)] color: Option<String>, #[arg(long)] dry_run: bool },
    /// Rename a category (id or current name). Its id stays the same.
    Rename { category: String, name: String, #[arg(long)] dry_run: bool },
    /// amber | teal | periwinkle | rose | moss | copper | plum | sky
    Recolor { category: String, color: String, #[arg(long)] dry_run: bool },
    /// Put an item in a category (id or name), or `uncategorized`.
    Assign { item: String, category: String, #[arg(long)] dry_run: bool },
}

const WAITING_NOTE: &str = "Waiting is now part of To Buy; treated as to-buy.";

/// Category id for a name or id; `None` means Uncategorized.
fn shopping_category(store: &Store, s: &str) -> Result<Option<String>> {
    match s.trim().to_lowercase().as_str() {
        "uncategorized" | "none" => Ok(None),
        _ => store.resolve_shopping_category(s).map(Some),
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Some(d) = &cli.data_dir {
        std::env::set_var("FOLIO_DATA_DIR", d);
    }
    let json = cli.json;
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if json {
                eprintln!("{}", json!({ "ok": false, "error": ErrorBody::from(&e) }));
            } else {
                eprintln!("folio: {e}");
            }
            ExitCode::from(e.exit_code() as u8)
        }
    }
}

fn print_json(v: &Value) {
    println!("{}", serde_json::to_string_pretty(v).unwrap());
}

fn fmt_due(i: &Item) -> String {
    let d = chrono::NaiveDate::parse_from_str(&i.due_date, "%Y-%m-%d").map(|d| d.format("%a %d %b").to_string()).unwrap_or_else(|_| i.due_date.clone());
    match &i.due_time {
        Some(t) => format!("{d} {t}"),
        None => format!("{d} all-day"),
    }
}

fn human_line(i: &Item) -> String {
    let course = i.course.as_ref().map(|c| c.code.clone().unwrap_or(c.name.clone())).unwrap_or_else(|| "—".into());
    let mut flags = Vec::new();
    if i.overdue {
        flags.push("overdue");
    }
    if i.not_in_latest_import {
        flags.push("not in latest import");
    }
    if i.type_unclear {
        flags.push("type unclear");
    }
    let mut attendance = String::new();
    let mark = if let Some(a) = &i.appointment {
        if let (Some(at), Some(delta)) = (&a.arrived_at, a.offset_seconds) {
            let timing = match delta {
                0 => "on time".to_owned(),
                n => format!("{}m {}s {}", n.abs()/60, n.abs()%60, if n < 0 { "early" } else { "late" }),
            };
            attendance = format!(" · arrived {at} ({timing})");
        }
        if let Some(at) = &i.completed_at { attendance.push_str(&format!(" · finished {at}")); }
        match a.state { "attending" => "[Currently attending]", "done" => "[x Appointment]", _ => "[Appointment]" }
    } else if i.kind == "event" { "[Event]" } else if i.status == "done" { "[x]" } else { "[ ]" };
    let flags = if flags.is_empty() { String::new() } else { format!("  ({})", flags.join(", ")) };
    format!("{mark} {:<9} {:<20} {:<10} {}{}", i.id, fmt_due(i), course, i.title, flags + &attendance)
}

fn write_out(json: bool, dry_run: bool, result: Value, human: String, note: Option<&str>) {
    if json {
        let mut v = json!({ "ok": true, "dry_run": dry_run });
        if let (Value::Object(m), Value::Object(r)) = (&mut v, result) {
            m.extend(r);
            if let Some(n) = note {
                m.insert("note".into(), json!(n));
            }
        }
        print_json(&v);
    } else {
        let prefix = if dry_run { "dry run (nothing saved): " } else { "" };
        println!("{prefix}{human}");
        if let Some(n) = note {
            println!("note: {n}");
        }
    }
}

/// Pick the store a write runs against: the real one, or an in-memory copy for --dry-run.
fn target(store: &Store, dry_run: bool) -> Result<Option<Store>> {
    if dry_run { Ok(Some(store.dry_run_copy()?)) } else { Ok(None) }
}

fn run(cli: Cli) -> Result<()> {
    let json = cli.json;
    if let Cmd::Where = cli.cmd {
        let v = json!({ "schema_version": db::SCHEMA_VERSION, "data_dir": db::data_dir(), "db_path": db::db_path(), "exists": db::db_path().exists() });
        if json { print_json(&v) } else { println!("{}", db::db_path().display()) }
        return Ok(());
    }
    let mut store = if projects::read_only(&cli.cmd) {
        Store::read_default(Actor::Cli)?
    } else {
        Store::open_default(Actor::Cli)?
    };
    let tz = store.tz();

    match cli.cmd {
        cmd @ (Cmd::Project(_) | Cmd::Note(_)) => projects::run(&mut store,json,cmd)?,
        Cmd::Shopping(cmd) => {
            let mut note = None;
            let mut result = match cmd {
                ShoppingCmd::List { status, category } => {
                    let status = status.map(|s| if s == "waiting" { note = Some(WAITING_NOTE); "to-buy".to_string() } else { s });
                    let category = category.map(|c| shopping_category(&store, &c)).transpose()?;
                    json!(store
                        .shopping()?
                        .into_iter()
                        .filter(|i| status.as_ref().map_or(true, |s| i["status"] == *s))
                        .filter(|i| category.as_ref().map_or(true, |c| i["category_id"].as_str() == c.as_deref()))
                        .collect::<Vec<_>>())
                }
                ShoppingCmd::Get{id} => store.shopping()?.into_iter().find(|i|i["id"]==id).ok_or_else(||FolioError::NotFound(id))?,
                ShoppingCmd::Totals => store.shopping_totals()?,
                ShoppingCmd::Category(CategoryCmd::List) => {
                    let items = store.shopping()?;
                    let open = |id: Option<&str>| items.iter().filter(|i| i["status"] != "bought" && i["category_id"].as_str() == id).count();
                    let mut all = store.shopping_categories()?;
                    for c in &mut all {
                        c["open_count"] = json!(open(c["id"].as_str()));
                    }
                    json!({ "categories": all, "uncategorized_open_count": open(None) })
                }
                write => {
                    // Every write below: resolve names, then run against the planner or a dry-run copy.
                    let dry_run = match &write {
                        ShoppingCmd::Add { dry_run, .. } | ShoppingCmd::Update { dry_run, .. } | ShoppingCmd::Status { dry_run, .. } => *dry_run,
                        ShoppingCmd::Category(CategoryCmd::Create { dry_run, .. } | CategoryCmd::Rename { dry_run, .. } | CategoryCmd::Recolor { dry_run, .. } | CategoryCmd::Assign { dry_run, .. }) => *dry_run,
                        _ => unreachable!(),
                    };
                    let mut copy = target(&store, dry_run)?;
                    let s = copy.as_mut().unwrap_or(&mut store);
                    let r = match write {
                        ShoppingCmd::Add { title, category, .. } => {
                            let category = category.map(|c| shopping_category(s, &c)).transpose()?.flatten();
                            s.save_shopping(None, json!({ "title": title, "category_id": category }))?
                        }
                        ShoppingCmd::Update { id, patch, .. } => {
                            let p: Value = serde_json::from_str(&patch).map_err(|e| FolioError::Validation(e.to_string()))?;
                            if p["status"] == "waiting" { note = Some(WAITING_NOTE); }
                            s.save_shopping(Some(&id), p)?
                        }
                        ShoppingCmd::Status { id, status, .. } => {
                            if status == "waiting" { note = Some(WAITING_NOTE); }
                            s.save_shopping(Some(&id), json!({ "status": status }))?
                        }
                        ShoppingCmd::Category(CategoryCmd::Create { name, color, .. }) => s.save_shopping_category(None, Some(&name), color.as_deref())?,
                        ShoppingCmd::Category(CategoryCmd::Rename { category, name, .. }) => {
                            let id = s.resolve_shopping_category(&category)?;
                            s.save_shopping_category(Some(&id), Some(&name), None)?
                        }
                        ShoppingCmd::Category(CategoryCmd::Recolor { category, color, .. }) => {
                            let id = s.resolve_shopping_category(&category)?;
                            s.save_shopping_category(Some(&id), None, Some(&color))?
                        }
                        ShoppingCmd::Category(CategoryCmd::Assign { item, category, .. }) => {
                            let id = shopping_category(s, &category)?;
                            s.save_shopping(Some(&item), json!({ "category_id": id }))?
                        }
                        _ => unreachable!(),
                    };
                    json!({ "dry_run": dry_run, "result": r })
                }
            };
            if let Some(n) = note {
                // A list stays a bare array, so its note goes to stderr.
                match &mut result {
                    Value::Object(m) => { m.insert("note".into(), json!(n)); }
                    _ => eprintln!("note: {n}"),
                }
            }
            println!("{}",serde_json::to_string_pretty(&result).unwrap());
        }

        Cmd::Where => unreachable!(),
        Cmd::Semesters => {
            let s = store.semesters()?;
            if json {
                print_json(&json!({ "semesters": s }));
            } else {
                for x in s {
                    println!("{} {:<14} {:<20} {} items", if x.active { "*" } else { " " }, x.id, x.name, x.item_count);
                }
            }
        }
        Cmd::Semester(c) => {
            let s = match c {
                SemesterCmd::Add { name, starts, ends } => store.create_semester(&name, starts.as_deref(), ends.as_deref())?,
                SemesterCmd::Rename { id, name } => {
                    let id = store.resolve_semester(Some(&id))?;
                    store.update_semester(&id, Some(&name), None, None)?
                }
                SemesterCmd::Use { id } => {
                    let id = store.resolve_semester(Some(&id))?;
                    store.set_setting("active_semester", &id)?;
                    store.semester(&id)?
                }
            };
            if json { print_json(&json!({ "ok": true, "semester": s })) } else { println!("{}  {}", s.id, s.name) }
        }
        Cmd::Assignments(a) => {
            let today = time::local_date(tz, time::now());
            let (mut from, mut to) = (a.from.clone(), a.to.clone());
            if a.due_this_week {
                let start = time::week_start(today);
                from = Some(start.to_string());
                to = Some((start + Duration::days(6)).to_string());
            }
            if let Some(n) = a.next {
                if !(1..=366).contains(&n) {
                    return Err(FolioError::Validation("--next must be between 1 and 366".into()));
                }
                from = Some(today.to_string());
                to = Some((today + Duration::days(n - 1)).to_string());
            }
            let semester = match a.semester.as_deref() {
                Some("all") => Some("all".to_string()),
                other => Some(store.resolve_semester(other)?),
            };
            let course_id = match (&a.course, semester.as_deref()) {
                (Some(c), _) if c == "none" => Some("none".to_string()),
                (Some(c), Some(sem)) if sem != "all" => Some(store.resolve_course(sem, c)?),
                (Some(_), _) => return Err(FolioError::Validation("--course needs a specific --semester".into())),
                (None, _) => None,
            };
            let kinds = match a.kind.as_deref() {
                None => vec![],
                Some("all") => vec!["assignment".into(), "task".into(), "event".into()],
                Some(k) => vec![k.to_string()],
            };
            let filter = ItemFilter {
                semester: semester.clone(),
                kinds,
                status: a.status.clone(),
                course_id,
                search: a.search.clone(),
                due_from: from.clone(),
                due_to: to.clone(),
                overdue: a.overdue,
                unclear_only: a.unclear,
                limit: a.limit,
            };
            let items = store.items(&filter)?;
            if json {
                print_json(&json!({
                    "semester": semester,
                    "timezone": time::DEFAULT_TZ,
                    "generated_at": time::fmt_ts(time::now()),
                    "range": { "from": from, "to": to },
                    "count": items.len(),
                    "items": items,
                }));
            } else if items.is_empty() {
                println!("No matching items.");
            } else {
                for i in &items {
                    println!("{}", human_line(i));
                }
            }
        }
        Cmd::Overview { semester } => {
            let o = store.overview(semester.as_deref())?;
            if json {
                print_json(&serde_json::to_value(&o).unwrap());
            } else {
                println!("{} · today {}", o.semester.name, o.today);
                println!("{} overdue, {} open due in the next 7 days", o.overdue.len(), o.due_next_7_open);
                for i in &o.overdue {
                    println!("{}", human_line(i));
                }
                for g in &o.next_days {
                    for i in &g.items {
                        println!("{}", human_line(i));
                    }
                }
            }
        }
        Cmd::Week { semester, date } => {
            let w = store.week(semester.as_deref(), date.as_deref())?;
            if json {
                print_json(&serde_json::to_value(&w).unwrap());
            } else {
                for d in &w.days {
                    println!("{}", d.date);
                    for i in &d.items {
                        println!("  {}", human_line(i));
                    }
                }
            }
        }
        Cmd::Show { id } => {
            let i = store.item(&id)?;
            if json { print_json(&json!({ "item": i })) } else {
                println!("{}", human_line(&i));
                if let Some(n) = &i.notes {
                    println!("\n{n}");
                }
            }
        }
        Cmd::Complete { id, dry_run } => {
            let mut copy = target(&store, dry_run)?;
            let s = copy.as_mut().unwrap_or(&mut store);
            let r = s.complete(&id)?;
            let human = if r.changed { format!("done: {}  (change #{}; undo with `folio undo {}`)", human_line(&r.item), r.change_id.unwrap_or(0), r.change_id.unwrap_or(0)) } else { format!("already done: {}", human_line(&r.item)) };
            write_out(json, dry_run, serde_json::to_value(&r).unwrap(), human, Some(COMPLETION_NOTE));
        }
        Cmd::Reopen { id, dry_run } => {
            let mut copy = target(&store, dry_run)?;
            let s = copy.as_mut().unwrap_or(&mut store);
            let r = s.reopen(&id)?;
            let human = if r.changed { format!("reopened: {}", human_line(&r.item)) } else { format!("already open: {}", human_line(&r.item)) };
            write_out(json, dry_run, serde_json::to_value(&r).unwrap(), human, None);
        }
        Cmd::Undo { change_id, dry_run } => {
            let mut copy = target(&store, dry_run)?;
            let s = copy.as_mut().unwrap_or(&mut store);
            let r = s.undo(change_id)?;
            write_out(json, dry_run, serde_json::to_value(&r).unwrap(), format!("undid change #{change_id} (logged as #{})", r.change_id.unwrap_or(0)), None);
        }
        Cmd::Appointment(cmd) => {
            let (r, dry_run) = match cmd {
                AppointmentCmd::Create { title, date, time, location, notes, dry_run } => {
                    let mut copy = target(&store, dry_run)?;
                    (copy.as_mut().unwrap_or(&mut store).create_appointment(NewAppointment { title, due_date: date, due_time: time, location, notes })?, dry_run)
                }
                AppointmentCmd::Edit { id, title, date, time, location, notes, dry_run } => {
                    let item = store.item(&id)?;
                    if item.kind != "event" || item.source != "local" {
                        return Err(FolioError::Validation("not a personal appointment".into()));
                    }
                    let mut copy = target(&store, dry_run)?;
                    (copy.as_mut().unwrap_or(&mut store).update_item(&id, ItemPatch { title, due_date: date, due_time: time, location, notes, ..Default::default() })?, dry_run)
                }
                AppointmentCmd::CheckIn { id, dry_run } => {
                    let mut copy = target(&store, dry_run)?;
                    (copy.as_mut().unwrap_or(&mut store).check_in(&id)?, dry_run)
                }
                AppointmentCmd::Complete { id, dry_run } => {
                    let mut copy = target(&store, dry_run)?;
                    (copy.as_mut().unwrap_or(&mut store).appointment_status(&id, true)?, dry_run)
                }
                AppointmentCmd::Reopen { id, dry_run } => {
                    let mut copy = target(&store, dry_run)?;
                    (copy.as_mut().unwrap_or(&mut store).appointment_status(&id, false)?, dry_run)
                }
                AppointmentCmd::Convert { id, dry_run } => {
                    let mut copy = target(&store, dry_run)?;
                    (copy.as_mut().unwrap_or(&mut store).convert_appointment(&id)?, dry_run)
                }
            };
            write_out(json, dry_run, serde_json::to_value(&r).unwrap(), human_line(&r.item), None);
        }
        Cmd::Task(t) => match t {
            TaskCmd::Create { title, due, time: t, course, notes, semester, dry_run } => {
                let sem = match semester {
                    Some(s) => store.resolve_semester(Some(&s))?,
                    None => infer_semester(&store, &due)?,
                };
                let course_id = course.map(|c| store.resolve_course(&sem, &c)).transpose()?;
                let mut copy = target(&store, dry_run)?;
                let s = copy.as_mut().unwrap_or(&mut store);
                let r = s.create_task(NewTask { semester: Some(sem), title, due_date: due, due_time: t, course_id, notes })?;
                write_out(json, dry_run, serde_json::to_value(&r).unwrap(), format!("created: {}  (change #{})", human_line(&r.item), r.change_id.unwrap_or(0)), None);
            }
            TaskCmd::Edit { id, title, due, time: t, all_day, course, no_course, notes, dry_run } => {
                let item = store.item(&id)?;
                if item.kind != "task" { return Err(FolioError::Validation("not a personal task".into())); }
                let course_id = if no_course { Some(String::new()) } else { course.map(|c| store.resolve_course(&item.semester_id, &c)).transpose()? };
                let patch = ItemPatch { title, due_date: due, due_time: if all_day { Some(String::new()) } else { t }, course_id, notes, ..Default::default() };
                let mut copy = target(&store, dry_run)?;
                let s = copy.as_mut().unwrap_or(&mut store);
                let r = s.update_item(&id, patch)?;
                write_out(json, dry_run, serde_json::to_value(&r).unwrap(), format!("{}: {}", if r.changed { "updated" } else { "unchanged" }, human_line(&r.item)), None);
            }
            TaskCmd::Delete { id, dry_run } => {
                let mut copy = target(&store, dry_run)?;
                let s = copy.as_mut().unwrap_or(&mut store);
                let r = s.delete_task(&id)?;
                write_out(json, dry_run, serde_json::to_value(&r).unwrap(), format!("deleted {id} (change #{}; undo with `folio undo {}`)", r.change_id.unwrap_or(0), r.change_id.unwrap_or(0)), None);
            }
        },
        Cmd::Changes { since, limit } => {
            let changes = store.changes_since(&since, limit)?;
            let since_norm = time::fmt_ts(time::parse_since(&since, tz)?);
            let cursor = changes.last().map(|c| c.at.clone()).unwrap_or(since_norm.clone());
            if json {
                print_json(&json!({ "since": since_norm, "cursor": cursor, "count": changes.len(), "changes": changes }));
            } else if changes.is_empty() {
                println!("No changes since {since_norm}.");
            } else {
                for c in &changes {
                    println!("#{:<5} {}  {:<6} {:<16} {}{}", c.id, c.at, c.actor, c.action, c.summary, if c.undone_by.is_some() { "  (undone)" } else { "" });
                }
            }
        }
        Cmd::Courses { semester } => {
            let c = store.courses(semester.as_deref())?;
            if json { print_json(&json!({ "courses": c })) } else {
                for x in c {
                    println!("{:<9} {:<10} {:<36} {} open · {} done", x.id, x.code.clone().unwrap_or_default(), x.name, x.open_count, x.done_count);
                }
            }
        }
        Cmd::Import { file, semester, yes } => {
            let meta = std::fs::metadata(&file)?;
            if meta.len() as usize > folio_core::ics::MAX_BYTES {
                return Err(FolioError::InvalidCalendar("file is larger than 10 MB".into()));
            }
            let bytes = std::fs::read(&file)?;
            let text = String::from_utf8(bytes).map_err(|_| FolioError::InvalidCalendar("file is not UTF-8 text".into()))?;
            let name = std::path::Path::new(&file).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let plan = store.import_preview(Some(&semester), &name, &text)?;
            if !yes {
                if json {
                    print_json(&json!({ "ok": true, "applied": false, "plan": plan }));
                } else {
                    print_plan(&plan);
                    println!("\nPreview only. Re-run with --yes to import.");
                }
                return Ok(());
            }
            let out = store.import_commit(Some(&semester), &name, &text, Some(&plan.fingerprint))?;
            if json {
                print_json(&json!({ "ok": true, "applied": true, "plan": plan, "result": out }));
            } else {
                print_plan(&plan);
                println!("\nImported (change #{}).", out.change_id);
            }
        }
    }
    Ok(())
}

/// For `task create` without --semester: a term whose dates contain the due date, else active.
fn infer_semester(store: &Store, due: &str) -> Result<String> {
    let d = time::parse_date(due)?.to_string();
    for s in store.semesters()? {
        if let (Some(a), Some(b)) = (&s.starts_on, &s.ends_on) {
            if a.as_str() <= d.as_str() && d.as_str() <= b.as_str() {
                return Ok(s.id);
            }
        }
    }
    store.active_semester()
}

fn print_plan(p: &folio_core::import::ImportPlan) {
    let c = &p.counts;
    println!("{} → {}", p.filename, p.semester_name);
    println!(
        "{} new ({} assignments, {} events) · {} updated ({} moved) · {} unchanged · {} not in this export · {} skipped · {} warnings",
        c.add, c.add_assignments, c.add_events, c.update, c.moved, c.unchanged, c.missing, c.skipped, c.warnings
    );
    for u in &p.updates {
        let fields: Vec<String> = u.changes.iter().map(|f| format!("{}: {} → {}", f.field, f.before.clone().unwrap_or("—".into()), f.after.clone().unwrap_or("—".into()))).collect();
        println!("  update {} {} [{}]  ({})", u.item_id, u.title, u.status, fields.join("; "));
    }
    for m in p.missing.iter().filter(|m| !m.already_flagged) {
        println!("  not in export (kept, flagged) {} {}", m.item_id, m.title);
    }
    for s in &p.skipped {
        println!("  skipped line {}: {}", s.line.unwrap_or(0), s.message);
    }
    for w in &p.warnings {
        println!("  {} line {}: {}{}", match w.severity { folio_core::ics::Severity::Warning => "warning", _ => "note" }, w.line.unwrap_or(0), w.title.as_ref().map(|t| format!("“{t}” ")).unwrap_or_default(), w.message);
    }
    for o in &p.in_other_semesters {
        println!("  heads-up: {} of these entries already exist in {}", o.count, o.name);
    }
}
