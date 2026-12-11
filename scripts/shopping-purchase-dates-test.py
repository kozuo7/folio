"""Sample-data test of shopping-purchase-dates.py: <current-build folio> <new folio>."""
import json, os, pathlib, sqlite3, subprocess, sys, tempfile

old, new = (str(pathlib.Path(p).resolve()) for p in sys.argv[1:3])
tool = pathlib.Path(__file__).with_name("shopping-purchase-dates.py")
NOTE = "N5 sample note: front + rear \"kit\"\n  second line, kept exactly — é\n"

with tempfile.TemporaryDirectory(prefix="folio-purchase-dates-") as d:
    env = dict(os.environ, FOLIO_DATA_DIR=d, XDG_DATA_HOME=d + "/xdg", FOLIO_NOW="2026-12-08T15:30:00Z")

    def cli(b, *args):
        return json.loads(subprocess.run([b, *args, "--json"], env=env, check=True, capture_output=True, text=True).stdout)

    def run(*args, title="vantrue", expect=2):
        return subprocess.run([sys.executable, str(tool), "--data-dir", d, "--title", title, "--expect", str(expect), "--folio", new, *args], capture_output=True, text=True, env={k: v for k, v in env.items() if k != "FOLIO_DATA_DIR"})

    def state():
        return {i["id"]: i for i in cli(new, "shopping", "list")}

    def check(name, ok, detail=""):
        print(("PASS  " if ok else "FAIL  ") + name)
        if not ok:
            sys.exit(str(detail))

    def add(title, **patch):
        i = cli(old, "shopping", "add", title)["result"]["item"]["id"]
        cli(old, "shopping", "update", i, json.dumps(patch))
        return i

    v1 = add("Vantrue N5 sample", status="bought", date="2026-11-20", actual_cents=29999, estimate_cents=31000, note=NOTE)
    v2 = add("Vantrue sample mount", status="bought", date="2026-11-23", actual_cents=1999, link="https://example.com/m")
    add("Vantrue sample wishlist", status="waiting", date="2027-01-05")
    add("Unrelated bought", status="bought", date="2026-10-01", actual_cents=500, note="mentions Vantrue only here")
    add("Unrelated open", date="2027-02-02")
    add("Unrelated undated", status="bought")

    raw = pathlib.Path(d, "folio.db").read_bytes()
    r = run("--apply")
    with sqlite3.connect(d + "/folio.db") as c:
        version = c.execute("PRAGMA user_version").fetchone()[0]
    check("refuses a planner that hasn't been upgraded, and doesn't upgrade it", r.returncode and version == 2 and not pathlib.Path(d, "folio.before-v3.db").exists(), r)

    before, totals = state(), cli(new, "shopping", "totals")
    check("the upgrade alone still assumes no purchase dates", all(i["purchase_date"] is None for i in before.values()))
    r = run()
    check("preview lists both and changes nothing", r.returncode == 0 and "Preview only" in r.stdout and state() == before, r)
    for kw in ({"expect": 1}, {"expect": 3}, {"title": "unrelated", "expect": 2}):
        r = run("--apply", **kw)
        check(f"refuses when the planner doesn't match {kw}", r.returncode and "Nothing was changed" in r.stderr and state() == before, r)

    r = run("--apply")
    after = state()
    check("both dates become purchase dates", r.returncode == 0 and (after[v1]["purchase_date"], after[v2]["purchase_date"]) == ("2026-11-20", "2026-11-23"), r)
    check("the N5 note is identical, character for character", after[v1]["note"] == NOTE)
    check("on those two, nothing but the purchase date changed", all(dict(after[k], purchase_date=None) == before[k] for k in (v1, v2)))
    check("every other item is identical, dates included", all(after[k] == before[k] for k in before if k not in (v1, v2)))
    check("price totals are identical", cli(new, "shopping", "totals") == totals)
    r = run("--apply")
    check("running it twice is harmless", r.returncode == 0 and state() == after, r)
    for change in [c["id"] for c in cli(new, "changes", "--since", "2026-12-01")["changes"] if c["action"] == "shopping.save"][-2:]:
        cli(new, "undo", str(change))
    check("undo restores the planner exactly", state() == before)
print("\nall passed")
