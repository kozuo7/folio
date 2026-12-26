"""Use the existing date on chosen Bought items as their purchase date.

    python3 scripts/shopping-purchase-dates.py --data-dir DIR --title TEXT --expect N [--apply]

Picks Bought items whose title contains TEXT. Only previews unless --apply is given. Refuses unless
it finds exactly N, every one has a date, and none already has a different purchase date. Only
`purchase_date` is written. It never upgrades a planner: the planner must already match the CLI schema.
"""
import argparse, json, os, pathlib, sqlite3, subprocess, sys

ap = argparse.ArgumentParser()
ap.add_argument("--data-dir", required=True)
ap.add_argument("--title", required=True)
ap.add_argument("--expect", required=True, type=int)
ap.add_argument("--apply", action="store_true")
ap.add_argument("--folio", default=str(pathlib.Path(__file__).resolve().parent.parent / "target/release/folio"))
a = ap.parse_args()

db = (pathlib.Path(a.data_dir) / "folio.db").resolve()
if not db.is_file():
    sys.exit(f"No planner at {db}.")
# Checked read-only before the CLI runs, because the CLI itself upgrades on open.
with sqlite3.connect(f"{db.as_uri()}?mode=ro", uri=True) as c:
    version = c.execute("PRAGMA user_version").fetchone()[0]
    # 'where' never opens SQLite. The original v3 CLI omitted schema_version.
    info = json.loads(subprocess.check_output([a.folio, "where", "--json"], env=dict(os.environ, FOLIO_DATA_DIR=str(db.parent))))
    if version < 3 or version != info.get("schema_version", 3):
        sys.exit("Planner and CLI schemas must already match. Nothing was changed.")


def cli(*args):
    r = subprocess.run([a.folio, *args, "--json"], env=dict(os.environ, FOLIO_DATA_DIR=str(db.parent)), capture_output=True, text=True)
    if r.returncode:
        sys.exit(f"folio {' '.join(args)} failed: {r.stderr.strip()}")
    return json.loads(r.stdout)


def items():
    return {i["id"]: i for i in cli("shopping", "list")}


before = items()
named = [i for i in before.values() if a.title.lower() in i["title"].lower()]
chosen = [i for i in named if i["status"] == "bought"]
for i in named:
    print(f"{'  ' if i in chosen else '  (skipped) '}{i['title']}  [{i['status']}]  date: {i['date'] or 'none'}  purchase date: {i['purchase_date'] or 'none'}  note: {'yes' if i['note'] else 'no'}")
problems = []
if len(chosen) != a.expect:
    problems.append(f"expected {a.expect} Bought items matching {a.title!r}, found {len(chosen)}")
problems += [f"{i['title']} has no date" for i in chosen if not i["date"]]
problems += [f"{i['title']} already has a different purchase date" for i in chosen if i["purchase_date"] and i["purchase_date"] != i["date"]]
if problems:
    sys.exit("Nothing was changed: " + "; ".join(problems) + ".")
if not a.apply:
    print("Preview only. Nothing was changed; add --apply to save.")
    sys.exit()

changes = []
for i in chosen:
    changes.append(cli("shopping", "update", i["id"], json.dumps({"purchase_date": i["date"]}))["result"]["change_id"])
wanted = {k: dict(v, purchase_date=v["date"]) if any(k == i["id"] for i in chosen) else v for k, v in before.items()}
if items() != wanted:
    sys.exit(f"Saved, but the planner doesn't look as expected. Undo with: folio undo <change>, changes {changes}.")
print(f"Done. Nothing else changed. To reverse: {'; '.join(f'folio undo {c}' for c in changes if c) or 'nothing was needed'}")
