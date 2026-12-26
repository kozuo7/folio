"""Run with the v3 and current CLI paths. Every profile is synthetic."""
import json, os, shutil, sqlite3, subprocess, sys, tempfile
from pathlib import Path

old, new = sys.argv[1:]
with tempfile.TemporaryDirectory(prefix="folio-restore-") as root:
    base, copy, restored = (Path(root, name) for name in ("original", "copy", "restored"))
    def run(binary, folder, *args):
        return json.loads(subprocess.check_output([binary, *args, "--json"], env=dict(os.environ, FOLIO_DATA_DIR=str(folder))))
    def verify(folder, version):
        with sqlite3.connect(folder / "folio.db") as conn:
            assert conn.execute("pragma user_version").fetchone() == (version,)
            assert conn.execute("pragma integrity_check").fetchone() == ("ok",)
            assert not conn.execute("pragma foreign_key_check").fetchall()
    a = run(old, base, "appointment", "create", "--title", "Visit", "--date", "2026-12-09", "--time", "10:00", "--notes", "Form")["item"]
    run(old, base, "shopping", "add", "Tea", "--category", "Tech")
    shopping = run(old, base, "shopping", "list")
    verify(base, 3)
    shutil.copytree(base, copy)
    migrated = run(new, copy, "show", a["id"])["item"]
    assert migrated.pop("appointment") == {"state":"scheduled", "arrived_at":None, "offset_seconds":None}
    assert migrated == a
    run(new, copy, "appointment", "check-in", a["id"])
    verify(copy, 5)
    restored.mkdir()
    shutil.copyfile(copy / "folio.before-v4.db", restored / "folio.db")
    verify(restored, 3)
    assert run(old, restored, "show", a["id"])["item"] == a
    assert run(old, restored, "shopping", "list") == shopping
    print("PASS v3 copy → v5 → restored v3 with original appointment and Shopping")
