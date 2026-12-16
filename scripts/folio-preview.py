"""Disposable desktop preview. Run from the project root after building both binaries."""
import json, os, subprocess, tempfile
from pathlib import Path
from datetime import datetime, timedelta
from zoneinfo import ZoneInfo

BIN = Path(os.environ.get("FOLIO_BIN_DIR", "target/release")).resolve()
GROUPS = {
    "Car": {"Maintenance": ["Wiper blades", "Air filter", "Tire gauge"], "Cleaning": ["Wash mitt", "Glass cleaner"]},
    "Training": {"Mobility": ["Foam roller", "Stretch strap"], "Gym bag": ["Chalk bag", "Resistance bands", "Jump rope"]},
    "Tech": {"Desk": ["USB-C dock", "Monitor arm", "Webcam"], "Cables": ["HDMI cable", "Cable ties"]},
    "School EDC": {"Stationery": ["Notebook", "Pencils", "Highlighters"], "Carry": ["Pouch", "Water bottle"]},
    "Tea Setup": {
        "Equipment": ["Kettle", "Scale", "Infuser", "Tea tray", "Storage tins", "Tea scoop", "Timer", "Filter papers"],
        "Teas & Botanicals": ["Jasmine pearls", "Sencha", "Assam", "Hibiscus", "Chamomile", "Peppermint", "Rooibos", "Oolong", "Earl Grey", "Lemon balm", "Genmaicha", "Rose buds"],
        "Drinkware": ["Glass mug", "Travel tumbler", "Porcelain cups", "Serving pitcher", "Small teapot", "Gaiwan", "Coasters"],
        "Groceries": ["Honey", "Lemons", "Oat milk", "Fresh ginger", "Cinnamon", "Mint", "Brown sugar", "Cardamom"],
    },
}

def profile(folder):
    return dict(os.environ, FOLIO_DATA_DIR=folder, XDG_DATA_HOME=folder+"/data",
                XDG_CONFIG_HOME=folder+"/config", XDG_CACHE_HOME=folder+"/cache",
                FOLIO_NOW="2026-12-09T15:52:00Z", GTK_USE_PORTAL="0", NO_AT_BRIDGE="1")

def cli(env, *args):
    assert Path(env["FOLIO_DATA_DIR"]).name.startswith("folio-preview-")
    return json.loads(subprocess.check_output([BIN/"folio", *args, "--json"], env=env))

def seed(env):
    start = datetime.now(ZoneInfo("America/Chicago")) + timedelta(minutes=9)
    a = cli(env, "appointment", "create", "--title", "Studio visit", "--date", start.strftime("%Y-%m-%d"), "--time", start.strftime("%H:%M"), "--location", "Room A", "--notes", "Bring the form")["item"]
    for category, sections in GROUPS.items():
        if category in ("School EDC", "Tea Setup"):
            cli(env, "shopping", "category", "create", category)
        for section, titles in sections.items():
            for n, title in enumerate(titles):
                item = cli(env, "shopping", "add", title, "--category", category)["result"]["item"]
                patch = dict(section=section, estimate_cents=499+125*n)
                if title in ("Kettle", "Scale"):
                    kettle = title == "Kettle"
                    patch.update(estimate_cents=3500 if kettle else 1500,
                                 alternative=dict(title="Gooseneck kettle" if kettle else "Precision scale",
                                                  estimate_cents=8500 if kettle else 4200))
                if title == "USB-C dock":
                    patch["note"] = "Two display outputs and 90 W charging"
                cli(env, "shopping", "update", item["id"], json.dumps(patch))
    return a["id"]

if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="folio-preview-") as folder:
        env = profile(folder)
        del env["FOLIO_NOW"]
        appointment = seed(env)
        print("Try these in a second terminal while open:", flush=True)
        for action in ("check-in", "complete", "reopen"):
            print(f"FOLIO_DATA_DIR={folder} {BIN}/folio appointment {action} {appointment}", flush=True)
        subprocess.run([BIN/"folio-desktop"], env=env, check=True)
