"""Synthetic isolated profile, V1 migration and shopping CLI integration."""
import json, os, sqlite3, subprocess, sys, tempfile
old,new=sys.argv[1:3]
with tempfile.TemporaryDirectory(prefix="folio-settings-shopping-") as d:
    env=dict(os.environ,FOLIO_DATA_DIR=d,XDG_DATA_HOME=d+"/xdg",XDG_CONFIG_HOME=d+"/config",XDG_CACHE_HOME=d+"/cache",FOLIO_NOW="2026-12-08T15:30:00Z")
    def run(binary,*args):
        return json.loads(subprocess.check_output([binary,*args,"--json"],env=env))
    run(old,"import","fixtures/canvas-fall-2026.ics","--semester","fall-2026","--yes")
    with sqlite3.connect(d+"/folio.db") as c:
        assert c.execute("pragma user_version").fetchone()[0]==1
        before=c.execute("select id,source_uid,last_import_id from items order by id").fetchall()
    assert run(new,"shopping","list")==[]
    with sqlite3.connect(d+"/folio.db") as c:
        assert c.execute("pragma user_version").fetchone()[0]==5
        assert c.execute("select id,source_uid,last_import_id from items order by id").fetchall()==before
        assert not c.execute("pragma foreign_key_check").fetchall()
    with sqlite3.connect(d+"/folio.before-v3.db") as original:
        assert original.execute("pragma user_version").fetchone()==(1,)
        assert original.execute("select id,source_uid,last_import_id from items order by id").fetchall()==before
    run(new,"shopping","add","Synthetic dry run","--dry-run")
    assert run(new,"shopping","list")==[]
    a=run(new,"shopping","add","Synthetic notebook")["result"]["item"]["id"]
    b=run(new,"shopping","add","Synthetic pencil")["result"]["item"]["id"]
    run(new,"shopping","update",a,'{"date":"2026-12-08","estimate_cents":1299}')
    for sem in ("fall-2026","spring-2027"):
        o=run(new,"overview","--semester",sem)
        ids=[i["id"] for g in o["next_days"] for i in g["items"]]
        assert a in ids and b not in ids
    assert run(new,"shopping","totals")["remaining_cents"]==1299
    r=run(new,"shopping","status",a,"bought")["result"]
    assert run(new,"shopping","totals")["spent_unpriced"]==1
    run(new,"undo",str(r["change_id"]))
    assert run(new,"shopping","get",a)["status"]=="to-buy"
    print("PASS V1 migration, UID preservation, dry-run, cross-term dated shopping, totals and undo")
