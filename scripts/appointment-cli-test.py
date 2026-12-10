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
    run("complete", a["id"], code=2)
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
            assert [i["title"] for i in day["items"]] == ["Visit", "Office Hours", "Problem Set 10"]
        else:
            assert o["next_deadline"] is None and o["due_next_7_open"] == 0
    run("undo", str(converted["change_id"]))
    assert run("show", t["id"])["item"]["kind"] == "task"
    print("PASS appointment CLI creation, conversion dry-run and preservation, edit, term independence, chronology, undo, completion exclusion")
