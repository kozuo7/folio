"""Shopping v2 -> v3 upgrade and category CLI, on synthetic data in a throwaway directory.

    python3 scripts/shopping-categories-test.py <current-build folio> <new folio>

The "before" planner is written by the real current-build binary, not imitated.
"""
import json, os, pathlib, sqlite3, subprocess, sys, tempfile

old, new = (str(pathlib.Path(p).resolve()) for p in sys.argv[1:3])
passed = 0


def check(name, ok, detail=""):
    global passed
    if not ok:
        sys.exit(f"FAIL  {name}  {detail}")
    passed += 1
    print(f"PASS  {name}")


class Planner:
    def __init__(self, d):
        self.dir = d
        self.env = dict(os.environ, FOLIO_DATA_DIR=d, XDG_DATA_HOME=d + "/xdg", FOLIO_NOW="2026-12-08T15:30:00Z")

    def raw(self, binary, *args):
        return subprocess.run([binary, "shopping", *args, "--json"], env=self.env, capture_output=True, text=True)

    def run(self, binary, *args):
        r = self.raw(binary, *args)
        assert r.returncode == 0, (args, r.stderr)
        return json.loads(r.stdout)

    def undo(self, change):
        return subprocess.run([new, "undo", str(change), "--json"], env=self.env, capture_output=True, text=True)

    def sql(self, q):
        with sqlite3.connect(self.dir + "/folio.db") as c:
            return c.execute(q).fetchall()


def seed(p):
    """A v2 planner covering every status with prices, notes, links and dates."""
    ids, changes = {}, {}
    for title, patch in {
        "open plain": {},
        "open full": {"estimate_cents": 1299, "note": "Line one\nline two, \"quoted\" and é", "link": "https://example.com/a?b=c", "date": "2026-12-10"},
        "waiting plain": {"status": "waiting"},
        "waiting full": {"status": "waiting", "estimate_cents": 5000, "actual_cents": 4750, "note": "Ships soon", "link": "https://example.com/w", "date": "2026-12-11"},
        "waiting free": {"status": "waiting", "estimate_cents": 0, "actual_cents": 0},
        "bought full": {"status": "bought", "estimate_cents": 2000, "actual_cents": 1850, "note": "Kept the receipt", "date": "2026-11-30"},
        "bought unpriced": {"status": "bought"},
    }.items():
        ids[title] = p.run(old, "add", title)["result"]["item"]["id"]
        if patch:
            changes[title] = p.run(old, "update", ids[title], json.dumps(patch))["result"]["change_id"]
    return ids, changes


with tempfile.TemporaryDirectory(prefix="folio-shopping-v3-") as d:
    p = Planner(d)
    ids, changes = seed(p)
    before = {i["id"]: i for i in p.run(old, "list")}
    totals = p.run(old, "totals")
    raw_before = p.sql("SELECT id, data FROM shopping ORDER BY id")
    check("current build wrote a v2 planner with Waiting items", p.sql("PRAGMA user_version") == [(2,)] and sum(i["status"] == "waiting" for i in before.values()) == 3)

    # Eight processes race to open it: exactly one upgrade may happen.
    racers = [subprocess.Popen([new, "shopping", "list", "--json"], env=p.env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True) for _ in range(8)]
    outs = [r.communicate() + (r.returncode,) for r in racers]
    check("eight simultaneous first opens all succeed and agree", all(o[2] == 0 for o in outs) and len({o[0] for o in outs}) == 1, outs)
    after = {i["id"]: i for i in p.run(new, "list")}
    check("schema is v3, foreign keys clean", p.sql("PRAGMA user_version") == [(3,)] and not p.sql("PRAGMA foreign_key_check"))
    check("every item id survives", set(after) == set(before))
    kept = all(after[k][f] == v for k, b in before.items() for f, v in b.items() if f != "status")
    check("titles, notes, links, estimates, amounts paid and dates are identical", kept)
    check("Waiting became To Buy; other statuses are untouched", all(after[k]["status"] == ("to-buy" if b["status"] == "waiting" else b["status"]) for k, b in before.items()))
    check("price totals are identical", p.run(new, "totals") == totals, (totals, p.run(new, "totals")))
    check("no purchase date is invented, no category is guessed", all(i["purchase_date"] is None and i["category_id"] is None for i in after.values()))
    check("the history records which items were Waiting, once each", len(p.sql("SELECT 1 FROM changes WHERE action='shopping.migrate'")) == 3)
    with sqlite3.connect(d + "/folio.before-v3.db") as c:
        check("an untouched pre-upgrade copy was kept", c.execute("SELECT id, data FROM shopping ORDER BY id").fetchall() == raw_before and c.execute("PRAGMA user_version").fetchone() == (2,))
    check("no partial copies left behind", sorted(f for f in os.listdir(d) if "before" in f) == ["folio.before-v3.db"])

    # Undo of entries logged by the current build.
    r = p.undo(changes["open full"])
    got = p.run(new, "get", ids["open full"])
    check("an edit logged before the upgrade can still be undone", r.returncode == 0 and got["estimate_cents"] is None and got["category_id"] is None, r.stderr)
    r = p.undo(changes["waiting full"])
    check("undoing a pre-upgrade Waiting edit lands in To Buy", r.returncode == 0 and p.run(new, "get", ids["waiting full"])["status"] == "to-buy", r.stderr)

    # Older Waiting commands.
    w = ids["open plain"]
    r = p.run(new, "status", w, "waiting")
    check("status <id> waiting means to-buy, and says so", r["result"]["item"]["status"] == "to-buy" and not r["result"]["changed"] and "To Buy" in r["note"])
    r = p.raw(new, "list", "--status", "waiting")
    check("list --status waiting lists To Buy, JSON intact, note on stderr", json.loads(r.stdout) == p.run(new, "list", "--status", "to-buy") and "To Buy" in r.stderr)

    # Categories.
    cats = p.run(new, "category", "list")
    check("category list", [(c["name"], c["color"]) for c in cats["categories"]] == [("Car", "amber"), ("Training", "teal"), ("Tech", "periwinkle")] and cats["uncategorized_open_count"] == 5, cats)
    r = p.run(new, "category", "create", "Garden", "--color", "moss", "--dry-run")
    check("create --dry-run reports but saves nothing", r["dry_run"] and r["result"]["item"]["name"] == "Garden" and len(p.run(new, "category", "list")["categories"]) == 3)
    made = p.run(new, "category", "create", "Garden", "--color", "moss")
    gid = made["result"]["item"]["id"]
    check("create returns a stable id and change id", gid.startswith("k-") and made["result"]["change_id"])
    for dry in (["category", "rename", gid, "Yard"], ["category", "recolor", gid, "plum"], ["category", "assign", w, gid], ["add", "x", "--category", gid]):
        state = (p.run(new, "category", "list"), p.run(new, "list"))
        assert p.run(new, *dry, "--dry-run")["dry_run"] is True
        check(f"{' '.join(dry[:2])} --dry-run saves nothing", state == (p.run(new, "category", "list"), p.run(new, "list")))
    check("assign by name", p.run(new, "category", "assign", w, "garden")["result"]["item"]["category_id"] == gid)
    p.run(new, "category", "rename", "Garden", "Yard")
    p.run(new, "category", "recolor", "Yard", "plum")
    c = next(c for c in p.run(new, "category", "list")["categories"] if c["id"] == gid)
    check("rename and recolor keep the id and the items", (c["name"], c["color"], c["open_count"]) == ("Yard", "plum", 1) and [i["id"] for i in p.run(new, "list", "--category", "yard")] == [w])
    check("add --category", p.run(new, "add", "Synthetic hose", "--category", "Yard")["result"]["item"]["category_id"] == gid)
    check("assign uncategorized", p.run(new, "category", "assign", w, "uncategorized")["result"]["item"]["category_id"] is None)
    for bad, code in ((["category", "create", "yard"], 4), (["category", "create", "None"], 2), (["category", "recolor", gid, "red"], 2), (["category", "assign", w, "nope"], 3), (["category", "rename", "nope", "x"], 3)):
        r = p.raw(new, *bad)
        check(f"{' '.join(bad)} fails with exit {code} and JSON error", r.returncode == code and json.loads(r.stderr)["ok"] is False, (r.returncode, r.stderr))

    # Purchase dates.
    r = p.run(new, "status", ids["waiting plain"], "bought")["result"]["item"]
    check("buying doesn't fill in a purchase date", r["purchase_date"] is None)
    r = p.run(new, "update", ids["waiting plain"], '{"purchase_date":"2026-12-05"}')["result"]["item"]
    check("a purchase date can be set by hand", r["purchase_date"] == "2026-12-05")

    # The current build keeps working on the upgraded planner, and nothing it writes is lost.
    p.run(old, "status", w, "waiting")
    legacy = p.run(old, "add", "From the old CLI")["result"]["item"]["id"]
    now = {i["id"]: i for i in p.run(new, "list")}
    check("rows written by the old CLI after the upgrade stay visible in To Buy", now[w]["status"] == "to-buy" and now[legacy]["status"] == "to-buy" and now[legacy]["category_id"] is None)
    check("the old CLI can't strip a category", p.run(old, "update", p.run(new, "list", "--category", "yard")[0]["id"], '{"note":"x"}')["result"]["item"]["category_id"] == gid)

with tempfile.TemporaryDirectory(prefix="folio-shopping-v3-bad-") as d:
    p = Planner(d)
    seed(p)
    with sqlite3.connect(d + "/folio.db") as c:
        c.execute("INSERT INTO shopping VALUES ('zz-broken', '{not json')")
    c.close()
    dump = p.sql("SELECT id, data FROM shopping ORDER BY id")
    r = p.raw(new, "totals")
    check("an unreadable row stops the upgrade cleanly; nothing is half-migrated", r.returncode != 0 and "zz-broken" in r.stderr and p.sql("PRAGMA user_version") == [(2,)] and p.sql("SELECT id, data FROM shopping ORDER BY id") == dump, r.stderr)

print(f"\n{passed} passed")
