#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Folio desktop shell. The webview gets a narrow, typed command surface over `folio-core` —
//! no shell, filesystem, dialog or network plugins. Imported files are read in the webview with
//! the standard file input / drag-and-drop and passed here as text.

use std::sync::Mutex;
use std::time::Duration;

use folio_core::import::{ImportOutcome, ImportPlan};
use folio_core::model::*;
use folio_core::{db, Actor, FolioError, Store};
use serde::Serialize;
use serde_json::Value;
use tauri::{Emitter, Manager, State};

struct AppState(Mutex<Store>);

#[derive(Debug, Serialize)]
struct CmdError {
    code: &'static str,
    message: String,
}

impl From<FolioError> for CmdError {
    fn from(e: FolioError) -> Self {
        CmdError { code: e.code(), message: e.to_string() }
    }
}

type R<T> = Result<T, CmdError>;

#[derive(serde::Deserialize)]
struct CategoryPatch {
    name: Option<String>,
    color: Option<String>,
}

fn with<T>(state: &State<AppState>, f: impl FnOnce(&mut Store) -> folio_core::Result<T>) -> R<T> {
    let mut s = state.0.lock().map_err(|_| CmdError { code: "error", message: "planner is busy".into() })?;
    f(&mut s).map_err(CmdError::from)
}

#[derive(Serialize)]
struct Boot {
    settings: Settings,
    semesters: Vec<Semester>,
    today: String,
    now: String,
}

#[tauri::command]
fn app_state(state: State<AppState>) -> R<Boot> {
    with(&state, |s| {
        let now = folio_core::time::now();
        Ok(Boot {
            settings: s.settings()?,
            semesters: s.semesters()?,
            today: folio_core::time::local_date(s.tz(), now).to_string(),
            now: folio_core::time::fmt_ts(now),
        })
    })
}

#[tauri::command]
fn set_setting(state: State<AppState>, key: String, value: String) -> R<Settings> {
    with(&state, |s| s.set_setting(&key, &value))
}

#[tauri::command]
fn create_semester(state: State<AppState>, name: String, starts_on: Option<String>, ends_on: Option<String>) -> R<Semester> {
    with(&state, |s| s.create_semester(&name, starts_on.as_deref(), ends_on.as_deref()))
}

#[tauri::command]
fn update_semester(state: State<AppState>, id: String, name: Option<String>, starts_on: Option<String>, ends_on: Option<String>) -> R<Semester> {
    with(&state, |s| s.update_semester(&id, name.as_deref(), starts_on.as_deref(), ends_on.as_deref()))
}

#[tauri::command]
fn overview(state: State<AppState>, semester: Option<String>) -> R<Overview> {
    with(&state, |s| s.overview(semester.as_deref()))
}

#[tauri::command]
fn list_items(state: State<AppState>, filter: ItemFilter) -> R<Vec<Item>> {
    with(&state, |s| s.items(&filter))
}

#[tauri::command]
fn week(state: State<AppState>, semester: Option<String>, anchor: Option<String>) -> R<Week> {
    with(&state, |s| s.week(semester.as_deref(), anchor.as_deref()))
}

#[tauri::command]
fn check_in(state: State<AppState>, id: String) -> R<WriteResult<Item>> {
    with(&state, |s| s.check_in(&id))
}

#[tauri::command]
fn complete_item(state: State<AppState>, id: String) -> R<WriteResult<Item>> {
    with(&state, |s| s.complete(&id))
}

#[tauri::command]
fn reopen_item(state: State<AppState>, id: String) -> R<WriteResult<Item>> {
    with(&state, |s| s.reopen(&id))
}

#[tauri::command]
fn undo_change(state: State<AppState>, change_id: i64) -> R<WriteResult<Value>> {
    with(&state, |s| s.undo(change_id))
}

#[tauri::command]
fn create_appointment(state: State<AppState>, appointment: NewAppointment) -> R<WriteResult<Item>> {
    with(&state, |s| s.create_appointment(appointment))
}

#[tauri::command]
fn create_task(state: State<AppState>, task: NewTask) -> R<WriteResult<Item>> {
    with(&state, |s| s.create_task(task))
}

#[tauri::command]
fn update_item(state: State<AppState>, id: String, patch: ItemPatch) -> R<WriteResult<Item>> {
    with(&state, |s| s.update_item(&id, patch))
}

#[tauri::command]
fn delete_task(state: State<AppState>, id: String) -> R<WriteResult<Value>> {
    with(&state, |s| s.delete_task(&id))
}

#[tauri::command]
fn courses(state: State<AppState>, semester: Option<String>) -> R<Vec<Course>> {
    with(&state, |s| s.courses(semester.as_deref()))
}

#[tauri::command]
fn create_course(state: State<AppState>, semester: Option<String>, name: String, code: Option<String>) -> R<Course> {
    with(&state, |s| s.create_course(semester.as_deref(), &name, code.as_deref()))
}

#[tauri::command]
fn update_course(state: State<AppState>, id: String, patch: CoursePatch) -> R<Course> {
    with(&state, |s| s.update_course(&id, patch))
}

#[tauri::command]
fn merge_course(state: State<AppState>, from: String, into: String) -> R<Course> {
    with(&state, |s| s.merge_course(&from, &into))
}

#[tauri::command]
fn preview_import(state: State<AppState>, semester: String, filename: String, content: String) -> R<ImportPlan> {
    with(&state, |s| s.import_preview(Some(&semester), &filename, &content))
}

#[tauri::command]
fn commit_import(state: State<AppState>, semester: String, filename: String, content: String, fingerprint: String) -> R<ImportOutcome> {
    with(&state, |s| s.import_commit(Some(&semester), &filename, &content, Some(&fingerprint)))
}

#[tauri::command]
fn recent_changes(state: State<AppState>, limit: Option<i64>) -> R<Vec<Change>> {
    with(&state, |s| s.recent_changes(limit.unwrap_or(30)))
}

#[tauri::command]
fn archive_semester(state: State<AppState>, id:String, archived:bool)->R<()> {with(&state,|s|s.archive_semester(&id,archived))}
#[tauri::command]
fn preview_delete_semester(state: State<AppState>,id:String)->R<Value>{with(&state,|s|s.preview_delete_semester(&id))}
#[tauri::command]
fn delete_semester(state: State<AppState>,id:String,preview:Value)->R<()>{with(&state,|s|s.delete_semester(&id,preview))}
#[tauri::command]
fn project_state(state: State<AppState>) -> R<Value> { with(&state, |s| s.project_state()) }
#[tauri::command]
fn save_project_record(state: State<AppState>, project:bool, id:Option<String>, patch:Value, expected:Option<String>) -> R<WriteResult<Value>> {
    with(&state, |s| s.save_project_record(project,id.as_deref(),patch,expected))
}
#[tauri::command]
fn promote_note(state: State<AppState>, id:String, due:String, expected:String) -> R<WriteResult<Value>> {
    with(&state, |s| s.promote_note(&id,&due,Some(expected)))
}
#[tauri::command]
fn shopping_state(state: State<AppState>) -> R<Value> { with(&state, |s| s.shopping_state()) }
#[tauri::command]
fn open_shopping_link(state:State<AppState>,id:String)->R<()> {
    let link=with(&state,|s| {
        let item=s.shopping()?.into_iter().find(|i|i["id"]==id).ok_or_else(||FolioError::NotFound(id))?;
        let url=tauri::Url::parse(item["link"].as_str().unwrap_or("")).map_err(|_|FolioError::Validation("Invalid link".into()))?;
        if !matches!(url.scheme(),"http"|"https") || url.host_str().is_none() {return Err(FolioError::Validation("Invalid web link".into()));}
        Ok(url.to_string())
    })?;
    std::process::Command::new("xdg-open").arg(link).spawn().map_err(|e|CmdError{code:"error",message:e.to_string()})?;
    Ok(())
}
#[tauri::command]
fn create_shopping_category(state: State<AppState>, name: String, color: Option<String>) -> R<WriteResult<Value>> {
    with(&state, |s| s.save_shopping_category(None, Some(&name), color.as_deref()))
}
#[tauri::command]
fn update_shopping_category(state: State<AppState>, id: String, patch: CategoryPatch) -> R<WriteResult<Value>> {
    with(&state, |s| s.save_shopping_category(Some(&id), patch.name.as_deref(), patch.color.as_deref()))
}
#[tauri::command]
fn save_shopping(state: State<AppState>,id:Option<String>,patch:Value)->R<WriteResult<Value>>{with(&state,|s|s.save_shopping(id.as_deref(),patch))}
/// Poll SQLite's data_version on a separate connection; it changes whenever another
/// connection (the CLI, or this app's own writes) commits. Emits `folio://changed`.
fn spawn_watcher(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let Ok(watch) = Store::open_default(Actor::Gui) else { return };
        let mut last = watch.data_version().unwrap_or(0);
        loop {
            std::thread::sleep(Duration::from_millis(600));
            if let Ok(v) = watch.data_version() {
                if v != last {
                    last = v;
                    let _ = app.emit("folio://changed", v);
                }
            }
        }
    });
}

fn main() {
    let store = match Store::open_default(Actor::Gui) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("folio: could not open {}: {e}", db::db_path().display());
            std::process::exit(1);
        }
    };
    tauri::Builder::default()
        .manage(AppState(Mutex::new(store)))
        .setup(|app| {
            if let Some(win) = app.get_webview_window("main") {
                // Test hook: FOLIO_WINDOW_SIZE=1024x700 for screenshot runs.
                if let Ok(sz) = std::env::var("FOLIO_WINDOW_SIZE") {
                    if sz == "fullscreen" {
                        let _ = win.set_fullscreen(true);
                    } else if let Some((w, h)) = sz.split_once('x') {
                        if let (Ok(w), Ok(h)) = (w.parse::<f64>(), h.parse::<f64>()) {
                            let _ = win.set_min_size(Some(tauri::LogicalSize::new(w.min(960.0), h.min(640.0))));
                            let _ = win.set_size(tauri::LogicalSize::new(w, h));
                        }
                    }
                }
            }
            spawn_watcher(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_state, project_state, save_project_record, promote_note, open_shopping_link, archive_semester, preview_delete_semester, delete_semester, shopping_state, create_shopping_category, update_shopping_category, save_shopping,
            set_setting,
            create_semester,
            update_semester,
            overview,
            list_items,
            week,
            check_in,
            complete_item,
            reopen_item,
            undo_change,
            create_task,
            create_appointment,
            update_item,
            delete_task,
            courses,
            create_course,
            update_course,
            merge_course,
            preview_import,
            commit_import,
            recent_changes,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Folio");
}
