use folio_core::model::{ItemFilter, ItemPatch, NewAppointment, NewTask};
use folio_core::{Actor, Store};

fn fixture(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(name);
    std::fs::read_to_string(p).unwrap()
}

fn store() -> Store {
    // Fixed clock: Tue 8 Dec 2026, 09:30 Central.
    std::env::set_var("FOLIO_NOW", "2026-12-08T15:30:00Z");
    Store::in_memory(Actor::Cli).unwrap()
}

fn all(s: &Store, sem: &str) -> Vec<folio_core::model::Item> {
    s.items(&ItemFilter { semester: Some(sem.into()), kinds: vec!["assignment".into(), "task".into(), "event".into()], ..Default::default() }).unwrap()
}

fn by_uid_title<'a>(items: &'a [folio_core::model::Item], title_prefix: &str) -> &'a folio_core::model::Item {
    items.iter().find(|i| i.title.starts_with(title_prefix)).unwrap_or_else(|| panic!("no item {title_prefix}"))
}

#[test]
fn fresh_db_has_two_empty_terms() {
    let s = store();
    let sems = s.semesters().unwrap();
    assert_eq!(sems.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["fall-2026", "spring-2027"]);
    assert!(sems.iter().all(|x| x.item_count == 0));
    let o = s.overview(Some("fall-2026")).unwrap();
    assert!(!o.has_imports && !o.has_items);
}

#[test]
fn preview_writes_nothing_and_classifies() {
    let s = store();
    let plan = s.import_preview(Some("fall-2026"), "canvas-fall-2026.ics", &fixture("canvas-fall-2026.ics")).unwrap();
    assert_eq!(plan.counts.add, 17);
    assert_eq!(plan.counts.add_assignments, 14);
    assert_eq!(plan.counts.add_events, 3);
    assert_eq!(plan.counts.skipped, 1, "VTODO is surfaced as skipped");
    let codes: Vec<&str> = plan.warnings.iter().map(|w| w.code).collect();
    assert!(codes.contains(&"ambiguous_type"), "{codes:?}");
    assert!(codes.contains(&"no_course_label"), "{codes:?}");
    assert!(codes.contains(&"event_looks_like_assessment"), "{codes:?}");
    assert_eq!(all(&s, "fall-2026").len(), 0, "preview must not write");
    // Escaped text decoded, folded line joined.
    let draft = plan.adds.iter().find(|a| a.uid == "event-assignment-9100005").unwrap();
    assert_eq!(draft.title, "Final Paper Draft, Section 2");
    assert_eq!(draft.notes.as_deref(), Some("Section 2 only. Footnotes in Chicago style; 1,500 words max."));
    let rr = plan.adds.iter().find(|a| a.uid == "event-assignment-9100001").unwrap();
    assert!(rr.notes.as_deref().unwrap().contains("especially about"), "folded line rejoined");
    assert!(rr.notes.as_deref().unwrap().contains('\n'));
    // Calendar events are not assignments.
    let exam = plan.adds.iter().find(|a| a.uid == "event-calendar-event-77001").unwrap();
    assert_eq!(exam.kind, "event");
}

#[test]
fn all_day_and_utc_dates_land_on_the_right_central_day() {
    let mut s = store();
    s.import_commit(Some("spring-2027"), "edge.ics", &fixture("edge-times.ics"), None).unwrap();
    let items = all(&s, "spring-2027");
    let a = by_uid_title(&items, "All-day stays");
    assert_eq!((a.due_date.as_str(), a.all_day, a.due_time.as_deref()), ("2027-01-22", true, None));
    let w = by_uid_title(&items, "UTC 05:59");
    assert_eq!((w.due_date.as_str(), w.due_time.as_deref()), ("2027-01-22", Some("23:59")));
    let su = by_uid_title(&items, "UTC 04:59");
    assert_eq!((su.due_date.as_str(), su.due_time.as_deref()), ("2026-10-15", Some("23:59")));
    let ny = by_uid_title(&items, "9 AM Eastern");
    assert_eq!(ny.due_time.as_deref(), Some("08:00"));
    let fl = by_uid_title(&items, "Floating 5 PM");
    assert_eq!(fl.due_time.as_deref(), Some("17:00"));
    let dst = by_uid_title(&items, "Ambiguous 1:30");
    assert_eq!(dst.due_at, "2026-11-01T06:30:00.000Z", "earlier (CDT) instant chosen");
}

#[test]
fn floating_and_dst_are_surfaced() {
    let s = store();
    let plan = s.import_preview(Some("spring-2027"), "edge.ics", &fixture("edge-times.ics")).unwrap();
    let notes: Vec<&str> = plan.warnings.iter().filter(|w| w.code == "time_adjusted").map(|w| w.message.as_str()).collect();
    assert_eq!(notes.len(), 2, "{notes:?}");
}

#[test]
fn malformed_input_is_reported_not_guessed() {
    let mut s = store();
    let plan = s.import_preview(Some("spring-2027"), "malformed.ics", &fixture("malformed.ics")).unwrap();
    let skipped: Vec<&str> = plan.skipped.iter().map(|w| w.code).collect();
    for code in ["missing_uid", "bad_date", "missing_date", "recurring", "duplicate_uid"] {
        assert!(skipped.contains(&code), "missing {code} in {skipped:?}");
    }
    let warn: Vec<&str> = plan.warnings.iter().map(|w| w.code).collect();
    assert!(warn.contains(&"malformed_line"), "{warn:?}");
    assert!(warn.contains(&"unbalanced"), "truncated block surfaced: {warn:?}");
    assert!(skipped.contains(&"bad_date") && plan.skipped.iter().any(|w| w.message.contains("unknown time zone")));
    assert_eq!(plan.counts.add, 1);
    s.import_commit(Some("spring-2027"), "malformed.ics", &fixture("malformed.ics"), Some(&plan.fingerprint)).unwrap();
    let items = all(&s, "spring-2027");
    assert_eq!(items.len(), 1);
    assert!(items[0].title.contains("<script>"), "imported text is kept verbatim as data");

    assert!(s.import_preview(Some("spring-2027"), "x.ics", &fixture("not-a-calendar.ics")).is_err());
    assert!(s.import_preview(Some("spring-2027"), "x.ics", "").is_err());
}

#[test]
fn reimport_is_idempotent_and_moves_deadlines_without_losing_status() {
    let mut s = store();
    let text = fixture("canvas-fall-2026.ics");
    let out = s.import_commit(Some("fall-2026"), "fall.ics", &text, None).unwrap();
    assert_eq!(out.counts.add, 17);
    let before = all(&s, "fall-2026");

    // Same file again: zero adds, zero updates.
    let again = s.import_commit(Some("fall-2026"), "fall.ics", &text, None).unwrap();
    assert_eq!((again.counts.add, again.counts.update, again.counts.unchanged), (0, 0, 17));
    assert_eq!(all(&s, "fall-2026").len(), before.len());

    // Complete Lab 11, add a personal task, then reimport with Lab 11 moved and Final Paper gone.
    let lab = by_uid_title(&before, "Lab 11 Report").clone();
    s.complete(&lab.id).unwrap();
    let task = s.create_task(NewTask { semester: Some("fall-2026".into()), title: "Print lab figures".into(), due_date: "2026-12-10".into(), due_time: None, course_id: None, notes: None }).unwrap();

    let moved = fixture("canvas-fall-2026-moved.ics");
    let plan = s.import_preview(Some("fall-2026"), "fall.ics", &moved).unwrap();
    assert_eq!((plan.counts.add, plan.counts.update, plan.counts.moved, plan.counts.missing), (0, 1, 1, 1));
    assert_eq!(plan.updates[0].item_id, lab.id);
    assert_eq!(plan.updates[0].status, "done");
    s.import_commit(Some("fall-2026"), "fall.ics", &moved, Some(&plan.fingerprint)).unwrap();

    let after = all(&s, "fall-2026");
    let labs: Vec<_> = after.iter().filter(|i| i.title.starts_with("Lab 11 Report")).collect();
    assert_eq!(labs.len(), 1, "still exactly one item");
    assert_eq!(labs[0].id, lab.id, "stable id");
    assert_eq!(labs[0].due_date, "2026-12-11");
    assert_eq!(labs[0].status, "done", "local completion survived");
    let fp = after.iter().find(|i| i.title == "Final Paper").expect("missing item kept");
    assert!(fp.not_in_latest_import);
    assert!(after.iter().any(|i| i.id == task.item.id), "personal task survives reimport");
    assert_eq!(after.len(), before.len() + 1);

    // Flagged item reappears when it's back in a later export.
    let back = s.import_preview(Some("fall-2026"), "fall.ics", &text).unwrap();
    assert!(back.updates.iter().any(|u| u.reappeared));
}

#[test]
fn semesters_stay_separate() {
    let mut s = store();
    s.import_commit(Some("fall-2026"), "fall.ics", &fixture("canvas-fall-2026.ics"), None).unwrap();
    let plan = s.import_preview(Some("spring-2027"), "spring.ics", &fixture("canvas-spring-2027.ics")).unwrap();
    assert_eq!(plan.counts.add, 4);
    assert_eq!(plan.in_other_semesters.len(), 1, "warns that a UID already lives in Fall");
    s.import_commit(Some("spring-2027"), "spring.ics", &fixture("canvas-spring-2027.ics"), None).unwrap();
    let fall_ps = all(&s, "fall-2026").into_iter().find(|i| i.title == "Problem Set 10").unwrap();
    let spring_ps = all(&s, "spring-2027").into_iter().find(|i| i.title == "Problem Set 10").unwrap();
    assert_ne!(fall_ps.id, spring_ps.id);
    assert_eq!(fall_ps.due_date, "2026-12-09");
    assert_eq!(spring_ps.due_date, "2027-01-25");
    assert_eq!(s.courses(Some("spring-2027")).unwrap().len(), 3);
}

#[test]
fn stale_preview_is_refused_and_nothing_is_written() {
    let mut s = store();
    let text = fixture("canvas-fall-2026.ics");
    let plan = s.import_preview(Some("fall-2026"), "fall.ics", &text).unwrap();
    s.import_commit(Some("fall-2026"), "fall.ics", &text, None).unwrap();
    let n = all(&s, "fall-2026").len();
    let imports: i64 = s.conn.query_row("SELECT COUNT(*) FROM imports", [], |r| r.get(0)).unwrap();
    let err = s.import_commit(Some("fall-2026"), "fall.ics", &text, Some(&plan.fingerprint)).unwrap_err();
    assert_eq!(err.code(), "conflict");
    assert_eq!(all(&s, "fall-2026").len(), n);
    let imports2: i64 = s.conn.query_row("SELECT COUNT(*) FROM imports", [], |r| r.get(0)).unwrap();
    assert_eq!(imports, imports2, "rolled back: no import row");
}

#[test]
fn import_is_one_transaction() {
    // Force a failure mid-import with a trigger; nothing from that import may persist.
    let mut s = store();
    s.conn
        .execute_batch(
            "CREATE TRIGGER boom BEFORE INSERT ON items WHEN NEW.title = 'Final Paper' BEGIN SELECT RAISE(ABORT, 'boom'); END;",
        )
        .unwrap();
    assert!(s.import_commit(Some("fall-2026"), "fall.ics", &fixture("canvas-fall-2026.ics"), None).is_err());
    let n: i64 = s.conn.query_row("SELECT COUNT(*) FROM items", [], |r| r.get(0)).unwrap();
    let c: i64 = s.conn.query_row("SELECT COUNT(*) FROM courses", [], |r| r.get(0)).unwrap();
    let ch: i64 = s.conn.query_row("SELECT COUNT(*) FROM changes", [], |r| r.get(0)).unwrap();
    assert_eq!((n, c, ch), (0, 0, 0));
}

#[test]
fn tasks_validation_undo_and_change_log() {
    let mut s = store();
    assert!(s.create_task(NewTask { semester: None, title: "  ".into(), due_date: "2027-01-22".into(), due_time: None, course_id: None, notes: None }).is_err());
    assert!(s.create_task(NewTask { semester: None, title: "x".into(), due_date: "2027-02-30".into(), due_time: None, course_id: None, notes: None }).is_err());
    assert!(s.create_task(NewTask { semester: Some("winter-1999".into()), title: "x".into(), due_date: "2027-01-22".into(), due_time: None, course_id: None, notes: None }).is_err());

    let t = s.create_task(NewTask { semester: Some("spring-2027".into()), title: "Study for A+".into(), due_date: "2027-01-22".into(), due_time: None, course_id: None, notes: None }).unwrap();
    assert!(t.item.id.starts_with("t-"));
    assert!(t.item.all_day);

    let c = s.complete(&t.item.id).unwrap();
    assert!(c.changed);
    let again = s.complete(&t.item.id).unwrap();
    assert!(!again.changed, "idempotent");
    s.undo(c.change_id.unwrap()).unwrap();
    assert_eq!(s.item(&t.item.id).unwrap().status, "open");
    assert!(s.undo(c.change_id.unwrap()).is_err(), "can't undo twice");

    s.complete(&t.item.id).unwrap();
    s.reopen(&t.item.id).unwrap();
    assert_eq!(s.item(&t.item.id).unwrap().status, "open");

    let e = s.update_item(&t.item.id, ItemPatch { due_time: Some("14:30".into()), ..Default::default() }).unwrap();
    assert_eq!(e.item.due_time.as_deref(), Some("14:30"));
    assert_eq!(e.item.due_at, "2027-01-22T20:30:00.000Z");

    let changes = s.changes_since("2000-01-01", 100).unwrap();
    let actions: Vec<&str> = changes.iter().map(|c| c.action.as_str()).collect();
    assert_eq!(actions, ["task.create", "complete", "undo", "complete", "reopen", "task.update"]);
    assert!(changes.iter().all(|c| c.actor == "cli"));
}

#[test]
fn events_cannot_be_completed_and_imported_titles_are_protected() {
    let mut s = store();
    s.import_commit(Some("fall-2026"), "fall.ics", &fixture("canvas-fall-2026.ics"), None).unwrap();
    let items = all(&s, "fall-2026");
    let ev = items.iter().find(|i| i.kind == "event").unwrap();
    assert!(s.complete(&ev.id).is_err());
    let a = items.iter().find(|i| i.kind == "assignment").unwrap();
    assert!(s.update_item(&a.id, ItemPatch { title: Some("hacked".into()), ..Default::default() }).is_err());
}

#[test]
fn course_override_survives_reimport() {
    let mut s = store();
    let text = fixture("canvas-fall-2026.ics");
    s.import_commit(Some("fall-2026"), "fall.ics", &text, None).unwrap();
    let items = all(&s, "fall-2026");
    let oral = by_uid_title(&items, "Oral Exam Sign-up");
    assert!(oral.course.is_none());
    let jpn = s.courses(Some("fall-2026")).unwrap().into_iter().find(|c| c.code.as_deref() == Some("JPN 102")).unwrap();
    s.update_item(&oral.id, ItemPatch { course_id: Some(jpn.id.clone()), ..Default::default() }).unwrap();
    let quiz = by_uid_title(&items, "Quiz on Lab Safety");
    assert!(quiz.type_unclear);
    s.update_item(&quiz.id, ItemPatch { item_type: Some("quiz".into()), ..Default::default() }).unwrap();
    s.import_commit(Some("fall-2026"), "fall.ics", &text, None).unwrap();
    assert_eq!(s.item(&oral.id).unwrap().course.unwrap().id, jpn.id);
    assert_eq!(s.item(&quiz.id).unwrap().item_type.as_deref(), Some("quiz"));
}

#[test]
fn overview_groups_next_seven_days() {
    let mut s = store();
    s.import_commit(Some("fall-2026"), "fall.ics", &fixture("canvas-fall-2026.ics"), None).unwrap();
    let o = s.overview(Some("fall-2026")).unwrap();
    assert_eq!(o.today, "2026-12-08");
    let overdue: Vec<&str> = o.overdue.iter().map(|i| i.title.as_str()).collect();
    assert_eq!(overdue, ["Reading Response 8: Temple Registers", "Problem Set 9", "Vocabulary Journal, Week 13"]);
    assert_eq!(o.next_days.first().unwrap().date, "2026-12-08");
    assert_eq!(o.next_days.last().unwrap().date, "2026-12-14");
    assert!(o.next_days.iter().flat_map(|g| &g.items).any(|i| i.kind == "event"));
    assert_eq!(o.next_deadline.unwrap().title, "Reading Response 9: Kanbun Glosses");
}

#[test]
fn restart_persistence() {
    std::env::set_var("FOLIO_NOW", "2026-12-08T15:30:00Z");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("folio.db");
    let id = {
        let mut s = Store::open(&path, Actor::Gui).unwrap();
        s.import_commit(Some("fall-2026"), "fall.ics", &fixture("canvas-fall-2026.ics"), None).unwrap();
        let t = s.create_task(NewTask { semester: None, title: "Persist me".into(), due_date: "2026-12-12".into(), due_time: Some("10:00".into()), course_id: None, notes: Some("n".into()) }).unwrap();
        s.complete(&t.item.id).unwrap();
        s.create_semester("Summer 2027", None, None).unwrap();
        s.update_semester("summer-2027", Some("Summer Session 2027"), None, None).unwrap();
        t.item.id
    };
    let s = Store::open(&path, Actor::Cli).unwrap();
    let t = s.item(&id).unwrap();
    assert_eq!((t.title.as_str(), t.status.as_str()), ("Persist me", "done"));
    assert_eq!(all(&s, "fall-2026").len(), 18);
    let sem = s.semester("summer-2027").unwrap();
    assert_eq!(sem.name, "Summer Session 2027", "rename keeps the slug");
}

#[test]
fn search_is_parameterized_and_matches_ids() {
    let mut s = store();
    let t = s.create_task(NewTask { semester: Some("fall-2026".into()), title: "Read O'Brien ch. 3 (100% of it)".into(), due_date: "2026-12-10".into(), due_time: None, course_id: None, notes: None }).unwrap();
    let f = |q: &str| s.items(&ItemFilter { semester: Some("fall-2026".into()), search: Some(q.into()), ..Default::default() }).unwrap().len();
    assert_eq!(f("O'Brien"), 1);
    assert_eq!(f("100%"), 1);
    assert_eq!(f("' OR '1'='1"), 0);
    assert_eq!(f("_"), 0, "underscore is literal, not a wildcard");
    assert_eq!(f(&t.item.id), 1);
}

#[test]
fn unified_appointments() {
    let mut s = store();
    s.import_commit(Some("fall-2026"), "fall.ics", &fixture("canvas-fall-2026.ics"), None).unwrap();
    let baseline = s.overview(Some("fall-2026")).unwrap();
    let a = s.create_appointment(NewAppointment { title: "Synthetic visit".into(), due_date: "2026-12-09".into(), due_time: "10:00".into(), location: Some("Room A".into()), notes: Some("Bring form".into()) }).unwrap().item;
    let past = s.create_appointment(NewAppointment { title: "Past visit".into(), due_date: "2026-12-07".into(), due_time: "10:00".into(), location: None, notes: None }).unwrap().item;
    assert!(!past.overdue);
    for sem in ["fall-2026", "spring-2027"] {
        let o = s.overview(Some(sem)).unwrap();
        assert!(o.has_items);
        assert!(o.next_days.iter().flat_map(|g| &g.items).any(|i| i.id == a.id));
        assert!(o.overdue.iter().all(|i| i.kind != "event"));
        assert!(o.next_deadline.as_ref().map_or(true, |i| i.kind != "event"));
        assert!(s.week(Some(sem), Some("2026-12-09")).unwrap().days.iter().flat_map(|g| &g.items).any(|i| i.id == a.id));
        assert!(s.items(&ItemFilter { semester: Some(sem.into()), ..Default::default() }).unwrap().iter().all(|i| i.id != a.id));
    }
    let o = s.overview(Some("fall-2026")).unwrap();
    assert_eq!(o.due_next_7_open, baseline.due_next_7_open);
    let day = o.next_days.iter().find(|g| g.date == "2026-12-09").unwrap();
    assert_eq!(day.items.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Synthetic visit", "Office Hours", "Problem Set 10"]);
    let arrival = s.check_in(&a.id).unwrap();
    assert!(!s.check_in(&a.id).unwrap().changed);
    let done = s.complete(&a.id).unwrap();
    assert!(done.item.completed_at.is_some());
    s.undo(done.change_id.unwrap()).unwrap();
    assert_eq!(s.item(&a.id).unwrap().appointment.unwrap().state, "attending");
    s.undo(arrival.change_id.unwrap()).unwrap();
    assert_eq!(s.item(&a.id).unwrap().appointment.unwrap().state, "scheduled");
    assert!(s.update_item(&a.id, ItemPatch { due_time: Some("".into()), ..Default::default() }).is_err());
    let edit = s.update_item(&a.id, ItemPatch { due_time: Some("16:00".into()), location: Some("Room B".into()), ..Default::default() }).unwrap();
    assert_eq!(edit.item.location.as_deref(), Some("Room B"));
    s.undo(edit.change_id.unwrap()).unwrap();
    assert_eq!(s.item(&a.id).unwrap().location.as_deref(), Some("Room A"));
    let t = s.create_task(NewTask { semester: Some("fall-2026".into()), title: "Legacy visit".into(), due_date: "2026-12-08".into(), due_time: Some("08:00".into()), course_id: None, notes: Some("Preserve".into()) }).unwrap().item;
    assert!(t.overdue);
    let c = s.convert_appointment(&t.id).unwrap();
    assert_eq!(c.item.id, t.id);
    assert_eq!(c.item.due_at, t.due_at);
    assert_eq!(c.item.notes, t.notes);
    assert_eq!(c.item.created_at, t.created_at);
    assert!(!c.item.overdue);
    assert!(s.convert_appointment(&a.id).is_err());
    s.undo(c.change_id.unwrap()).unwrap();
    assert_eq!(s.item(&t.id).unwrap().kind, "task");
    assert!(s.item(&t.id).unwrap().overdue);
    let plan = s.import_preview(Some("fall-2026"), "fall.ics", &fixture("canvas-fall-2026.ics")).unwrap();
    assert_eq!(plan.counts.missing, 0);
}

#[test]
fn shopping_and_term_safety() {
    use serde_json::json;
    let mut s=Store::in_memory(Actor::Gui).unwrap();
    let r=s.save_shopping(None,json!({"title":"Synthetic pens","estimate_cents":123,"date":s.overview(None).unwrap().today})).unwrap();
    let id=r.item["id"].as_str().unwrap();
    assert_eq!(s.shopping_totals().unwrap()["remaining_cents"],123);
    let o=s.overview(None).unwrap();
    assert!(o.next_days.iter().flat_map(|d| &d.items).any(|i|i.kind=="shopping"));
    assert_eq!(o.due_next_7_open,0);
    assert!(o.next_deadline.is_none());
    let bought=s.save_shopping(Some(id),json!({"status":"bought"})).unwrap();
    assert_eq!(s.shopping_totals().unwrap()["spent_unpriced"],1);
    assert_eq!(s.shopping_totals().unwrap()["remaining_cents"],0);
    assert!(s.undo(r.change_id.unwrap()).is_err());
    let actual=s.save_shopping(Some(id),json!({"actual_cents":99})).unwrap();
    assert_eq!(s.shopping_totals().unwrap()["spent_cents"],99);
    assert_eq!(s.shopping_totals().unwrap()["spent_unpriced"],0);
    s.undo(actual.change_id.unwrap()).unwrap();
    s.undo(bought.change_id.unwrap()).unwrap();
    assert!(s.save_shopping(Some(id),json!({"estimate_cents":1.25})).is_err());
    assert!(s.save_shopping(Some(id),json!({"link":"file:///tmp/x"})).is_err());
    let preview=s.preview_delete_semester("fall-2026").unwrap();
    s.archive_semester("fall-2026",true).unwrap();
    assert_eq!(s.active_semester().unwrap(),"spring-2027");
    assert!(s.archive_semester("spring-2027",true).is_err());
    assert!(s.delete_semester("fall-2026",preview).is_err());
    let preview=s.preview_delete_semester("fall-2026").unwrap();
    s.delete_semester("fall-2026",preview).unwrap();
    assert_eq!(s.shopping().unwrap().len(),1);
    let preview=s.preview_delete_semester("spring-2027").unwrap();
    assert!(s.delete_semester("spring-2027",preview).is_err());
    assert_eq!(s.semesters().unwrap().len(),1);
}

#[test]
fn semester_delete_protects_global_appointments_and_other_records() {
    let mut s=store();
    let a=s.create_appointment(NewAppointment{title:"Synthetic appointment".into(),due_date:"2026-12-08".into(),due_time:"10:00".into(),location:None,notes:None}).unwrap();
    let t=s.create_task(NewTask{semester:Some("spring-2027".into()),title:"Synthetic unrelated task".into(),due_date:"2026-12-08".into(),due_time:None,course_id:None,notes:None}).unwrap();
    let preview=s.preview_delete_semester("fall-2026").unwrap();
    assert_eq!(preview["safe"],false);
    assert!(s.delete_semester("fall-2026",preview).is_err());
    s.archive_semester("fall-2026",true).unwrap();
    assert!(s.overview(None).unwrap().next_days.iter().flat_map(|d|&d.items).any(|i|i.id==a.item.id));
    assert_eq!(s.item(&t.item.id).unwrap().semester_id,"spring-2027");
    s.archive_semester("fall-2026",false).unwrap();
    assert!(s.conn.query_row("PRAGMA foreign_key_check",[],|r|r.get::<_,String>(0)).is_err());
}

#[test]
fn shopping_categories_are_shared_stable_and_undoable() {
    use serde_json::json;
    let mut s = Store::in_memory(Actor::Cli).unwrap();
    let names = |s: &Store| s.shopping_categories().unwrap().iter().map(|c| c["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(names(&s), ["Car", "Training", "Tech"]);

    let made = s.save_shopping_category(None, Some(" Garden "), None).unwrap();
    let id = made.item["id"].as_str().unwrap().to_string();
    assert_eq!((made.item["name"].as_str(), made.item["color"].as_str()), (Some("Garden"), Some("rose")), "next unused accent");
    assert_eq!(s.resolve_shopping_category("GARDEN").unwrap(), id);

    let item = s.save_shopping(None, json!({"title": "Synthetic trowel", "category_id": id})).unwrap().item;
    let item_id = item["id"].as_str().unwrap();
    let renamed = s.save_shopping_category(Some(&id), Some("Yard"), None).unwrap();
    s.save_shopping_category(Some(&id), None, Some("moss")).unwrap();
    assert_eq!(s.resolve_shopping_category("yard").unwrap(), id, "id survives rename and recolor");
    assert_eq!(s.shopping().unwrap()[0]["category_id"], json!(id));
    assert!(!s.save_shopping_category(Some(&id), Some("Yard"), Some("moss")).unwrap().changed);

    for bad in ["", "  ", "Uncategorized", "none", "car"] {
        assert!(s.save_shopping_category(None, Some(bad), None).is_err(), "{bad:?}");
    }
    assert!(s.save_shopping_category(Some(&id), Some("TECH"), None).is_err());
    assert!(s.save_shopping_category(Some(&id), Some("Yard"), Some("#ff0000")).is_err());
    assert!(s.save_shopping_category(Some("k-nope"), Some("X"), None).is_err());
    assert!(s.save_shopping(Some(item_id), json!({"category_id": "k-nope"})).is_err());

    assert!(s.undo(renamed.change_id.unwrap()).is_err(), "recolored since");
    assert!(s.undo(made.change_id.unwrap()).is_err(), "edited and in use");
    let moved = s.save_shopping(Some(item_id), json!({"category_id": null})).unwrap();
    s.undo(moved.change_id.unwrap()).unwrap();
    assert_eq!(s.shopping().unwrap()[0]["category_id"], json!(id));

    // An undo may not resurrect a category that is gone, or take a name someone else now has.
    let extra = s.save_shopping_category(None, Some("Extra"), None).unwrap();
    let extra_id = extra.item["id"].as_str().unwrap().to_string();
    s.save_shopping(Some(item_id), json!({"category_id": extra_id})).unwrap();
    assert!(s.undo(extra.change_id.unwrap()).is_err(), "in use");
    let away = s.save_shopping(Some(item_id), json!({"category_id": null})).unwrap();
    s.undo(extra.change_id.unwrap()).unwrap();
    assert!(s.undo(away.change_id.unwrap()).is_err());
    let car = s.save_shopping_category(Some("k-car"), Some("Auto"), None).unwrap();
    s.save_shopping_category(None, Some("Car"), None).unwrap();
    assert!(s.undo(car.change_id.unwrap()).is_err());
}

#[test]
fn shopping_waiting_folds_and_purchase_dates_are_never_invented() {
    use serde_json::json;
    let mut s = Store::in_memory(Actor::Gui).unwrap();
    let made = s.save_shopping(None, json!({"title": "Synthetic lamp", "status": "waiting", "date": "2026-12-24", "estimate_cents": 2000})).unwrap();
    let id = made.item["id"].as_str().unwrap();
    assert_eq!(made.item["status"], "to-buy");
    assert!(!s.save_shopping(Some(id), json!({"status": "waiting"})).unwrap().changed);
    let bought = s.save_shopping(Some(id), json!({"status": "bought", "actual_cents": 1850})).unwrap().item;
    assert_eq!((&bought["date"], &bought["purchase_date"]), (&json!("2026-12-24"), &json!(null)));
    let dated = s.save_shopping(Some(id), json!({"purchase_date": "2026-12-20"})).unwrap();
    assert_eq!(dated.item["date"], "2026-12-24");
    assert!(s.save_shopping(Some(id), json!({"purchase_date": "soon"})).is_err());

    // A pre-v3 `folio` sharing the planner can still write rows the old way.
    s.conn.execute("INSERT INTO shopping VALUES ('s-legacy', ?1)", [json!({"id":"s-legacy","title":"Old row","status":"waiting","estimate_cents":500,"actual_cents":null,"link":null,"note":null,"date":null}).to_string()]).unwrap();
    let state = s.shopping_state().unwrap();
    let old = state["items"].as_array().unwrap().iter().find(|i| i["id"] == "s-legacy").unwrap();
    assert_eq!((&old["status"], old.get("category_id")), (&json!("to-buy"), Some(&json!(null))));
    assert_eq!(state["totals"]["remaining_cents"], 500);
    assert_eq!(state["totals"]["spent_cents"], 1850);
}

#[test]
fn shopping_swap_has_one_price_and_one_identity() {
    use serde_json::json;
    let mut s = Store::in_memory(Actor::Gui).unwrap();
    let standard = s.save_shopping(None, json!({
        "title":"Kettle", "estimate_cents":3500, "link":"https://example.com/basic",
        "section":"Equipment", "note":"Keep this",
        "alternative":{"title":"Gooseneck", "estimate_cents":8500}
    })).unwrap().item;
    let id = standard["id"].as_str().unwrap();
    for bad in [json!({"alternative":{"title":"Invalid","estimate_cents":-1}}),
                json!({"alternative":{"estimate_cents":5}}), json!({"section":" "}),
                json!({"upgraded":true,"title":"Conflicting edit"})] {
        assert!(s.save_shopping(Some(id), bad).is_err());
    }
    let upgrade = s.save_shopping(Some(id), json!({"upgraded":true})).unwrap();
    assert_eq!(upgrade.item["title"], "Gooseneck");
    assert!(upgrade.item["link"].is_null());
    assert_eq!(upgrade.item["note"], "Keep this");
    assert!(!s.save_shopping(Some(id), json!({"upgraded":true})).unwrap().changed);
    assert_eq!(s.shopping_totals().unwrap()["remaining_cents"], 8500);
    s.undo(upgrade.change_id.unwrap()).unwrap();
    assert_eq!(s.shopping().unwrap(), vec![standard.clone()]);
    s.save_shopping(Some(id), json!({"upgraded":true})).unwrap();
    assert_eq!(s.save_shopping(Some(id), json!({"upgraded":false})).unwrap().item, standard);
    assert_eq!(s.shopping_totals().unwrap()["remaining_cents"], 3500);
}
