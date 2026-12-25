"""CLI contract tests: isolated profile and synthetic dates; no real Folio data."""
import json
import os
import subprocess
import sys
import tempfile

binary = sys.argv[1]
with tempfile.TemporaryDirectory(prefix="folio-unified-cli-") as data:
    env = dict(os.environ, FOLIO_DATA_DIR=data, FOLIO_NOW="2026-12-08T15:30:00Z")
    def run(*args, code=0):
        p = subprocess.run([binary, *args, "--json"], env=env, capture_output=True, text=True)
        assert p.returncode == code, (args, p.returncode, p.stderr)
        return json.loads(p.stdout if code == 0 else p.stderr)
    run("import", "fixtures/canvas-fall-2026.ics", "--semester", "fall-2026", "--yes")
    run("appointment", "create", "--title", "Bad", "--date", "2026-12-08", "--time", "", code=2)
    a = run("appointment", "create", "--title", "Visit", "--date", "2026-12-09", "--time", "10:00", "--location", "Room A", "--notes", "Form")["item"]
    t = run("task", "create", "--title", "Legacy visit", "--due", "2026-12-08", "--time", "08:00", "--notes", "Keep me")["item"]
    other = run("task", "create", "--title", "Other work", "--due", "2026-12-08", "--time", "12:00")["item"]
    assert run("appointment", "convert", t["id"], "--dry-run")["item"]["kind"] == "event"
    assert run("show", t["id"])["item"]["kind"] == "task"
    converted = run("appointment", "convert", t["id"])
    assert not converted["item"]["overdue"]
    for key in ("id", "title", "due_date", "due_time", "due_at", "notes", "created_at", "semester_id"):
        assert converted["item"][key] == t[key], key
    assert run("show", other["id"])["item"]["kind"] == "task"
    def show():
        return run("show", a["id"])["item"]
    imported = next(i for g in run("week")["days"] for i in g["items"] if i["kind"] == "event" and i["source"] == "ics")
    for action in ("check-in", "complete", "reopen"):
        for invalid in (imported, other):
            run("appointment", action, invalid["id"], code=2)
    assert run("show", imported["id"])["item"] == imported
    assert run("appointment", "check-in", a["id"], "--dry-run")["item"]["appointment"]["state"] == "attending"
    assert show()["appointment"]["state"] == "scheduled"
    env["FOLIO_NOW"] = "2026-12-09T15:52:00Z"
    first = run("appointment", "check-in", a["id"])["item"]
    assert first["appointment"]["offset_seconds"] == -480
    env["FOLIO_NOW"] = "2026-12-09T16:07:00Z"
    repeat = run("appointment", "check-in", a["id"])
    assert not repeat["changed"] and repeat["item"] == first
    late = run("appointment", "create", "--title", "Second", "--date", "2026-12-09", "--time", "10:00")
    assert run("appointment", "check-in", late["item"]["id"])["item"]["appointment"]["offset_seconds"] == 420
    done = run("appointment", "complete", a["id"])["item"]
    assert done["completed_at"] == "2026-12-09T16:07:00.000Z" and done["appointment"]["state"] == "done"
    run("appointment", "check-in", a["id"], code=2)
    reopened = run("appointment", "reopen", a["id"])["item"]
    assert reopened["completed_at"] is None and reopened["appointment"] == first["appointment"]
    for key in ("id", "title", "due_at", "due_date", "due_time", "location", "notes"):
        assert reopened[key] == a[key]
    env["FOLIO_NOW"] = "2026-12-08T15:30:00Z"
    run("task", "edit", a["id"], "--title", "Bad", code=2)
    run("appointment", "edit", a["id"], "--location", "Room B", "--notes", "Updated")
    assert run("show", a["id"])["item"]["location"] == "Room B"
    for sem in ("fall-2026", "spring-2027"):
        run("semester", "use", sem)
        o = run("overview")
        items = [i for g in o["next_days"] for i in g["items"]]
        assert a["id"] in [i["id"] for i in items]
        assert t["id"] in [i["id"] for i in items]
        assert all(i["kind"] != "event" for i in o["overdue"])
        assert o["next_deadline"] is None or o["next_deadline"]["kind"] != "event"
        assert a["id"] not in [i["id"] for i in run("assignments")["items"]]
        week = run("week")
        assert a["id"] in [i["id"] for g in week["days"] for i in g["items"]]
        if sem == "fall-2026":
            day = next(g for g in o["next_days"] if g["date"] == "2026-12-09")
            assert [i["title"] for i in day["items"]] == ["Second", "Visit", "Office Hours", "Problem Set 10"]
        else:
            assert o["next_deadline"] is None and o["due_next_7_open"] == 0
    env["FOLIO_NOW"] = "2026-12-10T16:00:00Z"
    assert run("show", t["id"])["item"]["appointment"]["state"] == "scheduled"
    assert show()["appointment"]["state"] == "attending"
    run("undo", str(converted["change_id"]))
    assert run("show", t["id"])["item"]["kind"] == "task"
    # A clock change alone never checks anyone in. Simultaneous writers must
    # return the same arrival, with only one change in the audit log.
    race = run("appointment", "create", "--title", "Race", "--date", "2026-12-10", "--time", "10:00")["item"]
    racers = [subprocess.Popen([binary,"appointment","check-in",race["id"],"--json"],
        env=dict(env,FOLIO_NOW=f"2026-12-10T16:0{minute}:00Z"), stdout=subprocess.PIPE) for minute in range(6)]
    replies = [json.loads(p.communicate()[0]) for p in racers]
    assert sum(r["changed"] for r in replies) == 1
    assert len({r["item"]["appointment"]["arrived_at"] for r in replies}) == 1
    print("PASS clock-only changes and simultaneous check-ins")
    print("PASS appointment CLI creation, conversion dry-run and preservation, edit, term independence, chronology, undo, timing, attendance, repeat, reopen, imported exclusion")

    # Today's event stays in next_days. Later personal appointments cross terms
    # and refill the four visible places as the user completes them.
    ids = {}
    for day in (22, 20, 18, 19, 21):
        ids[day] = run("appointment", "create", "--title", f"Workshop {day}",
                       "--date", f"2026-12-{day}", "--time", "09:00")["item"]["id"]
    def upcoming():
        return [item["id"] for item in run("overview")["upcoming_appointments"]]
    run("semester", "use", "fall-2026")
    assert upcoming() == [ids[d] for d in (18, 19, 20, 21)]
    run("appointment", "complete", ids[18])
    assert upcoming() == [ids[d] for d in (19, 20, 21, 22)]
    run("appointment", "reopen", ids[18])
    assert upcoming()[0] == ids[18]
    print("PASS upcoming appointments beyond seven days, order, cap, completion and refill")
