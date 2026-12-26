"""Isolated Projects demo. Only fictional data. Run from the checkout root."""
import json, os, subprocess, tempfile
from pathlib import Path

BIN = Path("target/release").resolve()

def seed(cli):
    p = cli("project","create","Harbor Atlas","--description","A field guide to public footpaths along the waterfront.","--color","teal")["item"]["id"]
    q = cli("project","create","Print workshop","--description","Prepare a small run of risograph postcards.","--color","periwinkle")["item"]["id"]
    cli("note","create",q,"Compare uncoated paper samples","--kind","research")
    cli("note","create",p,"Verify the north pier detour","--kind","next-step","--priority","high","--tags","fieldwork,access",
        "--body","Walk the signed route from the ferry stop.\nMark any missing curb cuts on the draft map.")
    n = cli("note","create",p,"Correct the scale on folded maps","--kind","fix","--priority","medium","--classification","maintenance",
        "--body","The half-size print still uses the full-size legend. Check both exports against the 200 m section.")["item"]["id"]
    cli("note","status",n,"in-progress")
    cli("note","create",p,"Add an evening walk","--kind","idea","--body","Try a shorter loop past the lighthouse and the old market.","--tags","routes")
    cli("note","create",p,"Check tidal access","--kind","research","--classification","research","--body","Compare seasonal opening hours for the lower path.")
    return p

if __name__=="__main__":
    with tempfile.TemporaryDirectory(prefix="folio-projects-") as d:
        env=dict(os.environ,FOLIO_DATA_DIR=d,XDG_DATA_HOME=d+"/data",XDG_CONFIG_HOME=d+"/config",XDG_CACHE_HOME=d+"/cache")
        def cli(*args):
            return json.loads(subprocess.check_output([BIN/"folio",*args,"--json"],env=env))
        pid=seed(cli)
        print(f"Preview only · Ctrl+7 · Harbor Atlas\nFOLIO_DATA_DIR={d} {BIN}/folio project next {pid} --json",flush=True)
        subprocess.run([BIN/"folio-desktop"],env=env,check=True)
