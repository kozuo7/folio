use folio_core::{Actor, FolioError, Store};
use serde_json::json;

#[test]
fn stale_editor_cannot_replace_cli_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("folio.db");
    let mut gui = Store::open(&path, Actor::Gui).unwrap();
    let mut cli = Store::open(&path, Actor::Cli).unwrap();
    let p = gui
        .save_project_record(true, None, json!({"title":"Studio"}), None)
        .unwrap();
    let n = gui
        .save_project_record(
            false,
            None,
            json!({"title":"Print","project_id":p.item["id"],"body":"  indented\n\tsecond"}),
            None,
        )
        .unwrap();
    let id = n.item["id"].as_str();
    let rev = n.item["revision"].as_str().map(String::from);
    let saved = cli
        .save_project_record(false, id, json!({"status":"done"}), None)
        .unwrap();
    assert_eq!(saved.item["classification"], "note-only");
    assert_eq!(saved.item["body"], "  indented\n\tsecond");
    assert!(matches!(
        gui.save_project_record(false, id, json!({"title":"Old"}), rev.clone()),
        Err(FolioError::Conflict(_))
    ));
    assert!(matches!(
        gui.promote_note(id.unwrap(), "2027-01-01", rev),
        Err(FolioError::Conflict(_))
    ));
    assert!(gui.undo(p.change_id.unwrap()).is_err());
    assert_eq!(gui.project_state().unwrap()["notes"][0], saved.item);
    assert!(gui.recent_changes(1).unwrap()[0].undoable);
    gui.undo(saved.change_id.unwrap()).unwrap();
    gui.undo(n.change_id.unwrap()).unwrap();
    gui.undo(p.change_id.unwrap()).unwrap();
    assert_eq!(
        gui.project_state().unwrap(),
        json!({"projects":[],"notes":[]})
    );
}

#[test]
fn future_schema_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("folio.db");
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("PRAGMA user_version=99")
        .unwrap();
    assert!(matches!(
        Store::open(&path, Actor::Gui),
        Err(FolioError::Conflict(_))
    ));
}

#[test]
fn failed_promotion_rolls_back_task_and_log() {
    let mut s = Store::in_memory(Actor::Cli).unwrap();
    let p = s
        .save_project_record(true, None, json!({"title":"Garden"}), None)
        .unwrap();
    let n = s
        .save_project_record(
            false,
            None,
            json!({"title":"Seeds","project_id":p.item["id"]}),
            None,
        )
        .unwrap();
    s.conn.execute_batch("CREATE TRIGGER fail_link BEFORE UPDATE ON project_notes BEGIN SELECT RAISE(ABORT,'failed'); END;").unwrap();
    assert!(s
        .promote_note(n.item["id"].as_str().unwrap(), "2027-02-22", None)
        .is_err());
    assert_eq!(
        s.conn
            .query_row("SELECT COUNT(*) FROM items", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(s.recent_changes(10).unwrap().len(), 2);
    assert_eq!(s.project_state().unwrap()["notes"][0], n.item);
}
