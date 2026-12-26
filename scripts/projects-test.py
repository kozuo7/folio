"""Synthetic project lifecycle and v4 migration against actual CLI binaries."""
import json, os, shutil, sqlite3, subprocess, sys, tempfile
from pathlib import Path

old, new = sys.argv[1:]
with tempfile.TemporaryDirectory(prefix="folio-project-test-") as folder:
    base = Path(folder)
    current = base / "current"
    def run(*args, binary=new, profile=current, code=0, human=False):
        p = subprocess.run([binary,*args,*([] if human else ["--json"])],text=True,capture_output=True,
                           env=dict(os.environ,FOLIO_DATA_DIR=str(profile)))
        assert p.returncode == code, (args,p.returncode,p.stdout,p.stderr)
        return p.stdout if human else json.loads(p.stderr if code else p.stdout)
    def verify(folder,version):
        with sqlite3.connect(folder/"folio.db") as db:
            assert db.execute("pragma user_version").fetchone()==(version,)
            assert db.execute("pragma integrity_check").fetchall()==[("ok",)]
            assert not db.execute("pragma foreign_key_check").fetchall()
    assert run("project","list")["items"]==[]
    assert run("project","create","Dry","--dry-run")["dry_run"]
    assert not current.exists()
    a=run("appointment","create","--title","Visit","--date","2027-01-21","--time","08:30",binary=old)["item"]
    run("shopping","add","Paper",binary=old)
    shopping=run("shopping","list",binary=old)
    verify(current,4)
    run("project","list",code=4)
    run("project","create","Dry","--dry-run",code=4)
    verify(current,4)
    assert not list(current.glob("*before*"))
    assert run("where")["schema_version"]==5
    p=run("project","create","Atlas","--color","sky","--repo","/tmp/atlas")["item"]["id"]
    verify(current,5)
    backup=current/"folio.before-v5.db"
    assert backup.stat().st_mode & 0o777 == 0o600
    restored=base/"restored"
    restored.mkdir()
    shutil.copyfile(backup,restored/"folio.db")
    verify(restored,4)
    for binary,folder in [(old,restored),(new,current)]:
        assert run("show",a["id"],binary=binary,profile=folder)["item"]==a
        assert run("shopping","list",binary=binary,profile=folder)==shopping
    print("PASS v4 upgrade, dry/read guard, original backup, restore, appointment and shopping retention")
    run("project","update",p,'{"repo":"https://example.invalid"}',code=2)
    run("project","update",p,'{"title":"Atlas II","description":"Maps"}')
    assert "Atlas II" in run("project","list",human=True)
    assert run("project","get",p)["item"]["description"]=="Maps"
    q=run("project","create","Press")["item"]["id"]
    body="Line one\nLine two"
    n=run("note","create",p,"Review","--body",body,"--tags","fieldwork,print","--kind","next-step")["item"]
    i=n["id"]
    assert n["body"]==body and n["classification"]=="note-only" and n["status"]=="open"
    assert n["due"] is n["priority"] is n["task_id"] is None
    assert run("note","list",p,"--search","FIELD","--kind","next-step")["items"]==[n]
    assert run("note","update",i,'{"priority":"high"}',"--dry-run")["item"]["priority"]=="high"
    assert run("note","get",i)["item"]==n
    for patch in [{"task_id":"x"},{"classification":"run"},{"due":"bad"},{"priority":"urgent"},{"position":-1},{"approved":True}]:
        run("note","update",i,json.dumps(patch),code=2)
    run("note","update",i,'{"project_id":"missing"}',code=3)
    run("note","update",i,'{"priority":"high","classification":"research","position":2}')
    run("note","status",i,"in-progress")
    assert run("project","next",p,"--classification","research","--priority","high","--limit","1")["items"][0]["id"]==i
    move=run("note","update",i,json.dumps({"project_id":q}))
    assert not run("project","next",p)["items"]
    run("undo",str(move["change_id"]))
    run("note","status",i,"done")
    assert not run("project","next",p)["items"]
    run("note","archive",i)
    assert run("note","list",p,"--status","archived")["count"]==1
    run("note","reopen",i)
    run("project","archive",p)
    assert not run("project","next",p)["items"]
    assert run("project","list","--all")["count"]==2
    run("project","restore",p)
    assert run("project","next",p)["items"][0]["status"]=="open"
    promote=("note","promote",i,"--due","2027-01-24")
    assert run(*promote,"--dry-run")["item"]["task_id"]
    assert run("note","get",i)["item"]["task_id"] is None
    result=run(*promote)
    task=result["item"]["task_id"]
    run(*promote,code=4)
    assert run("show",task)["item"]["kind"]=="task"
    run("undo",str(result["change_id"]))
    run("show",task,code=3)
    assert run("note","get",i)["item"]["task_id"] is None
    result=run(*promote)
    run("complete",result["item"]["task_id"])
    run("undo",str(result["change_id"]),code=4)
    verify(current,5)
    print("PASS projects, notes, safe defaults, queries, dry runs, moves, archive, reopen, promotion and undo conflicts")
