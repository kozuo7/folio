#!/bin/bash
# Open the Shopping build with sample data. Your real planner is never read or upgraded:
# everything lives in a temp directory that is deleted when you close the window.
set -eu
cd "$(dirname "$0")/.."
BIN="$PWD/target/release"
export FOLIO_DATA_DIR=$(mktemp -d /tmp/folio-shopping-preview-XXXXXX)
trap 'rm -rf "$FOLIO_DATA_DIR"' EXIT
export XDG_DATA_HOME="$FOLIO_DATA_DIR/xdg" XDG_CACHE_HOME="$FOLIO_DATA_DIR/cache"
add() { # title category cents [json]
  local id; id=$("$BIN/folio" shopping add "$1" --category "$2" --json | python3 -c 'import json,sys; print(json.load(sys.stdin)["result"]["item"]["id"])')
  "$BIN/folio" shopping update "$id" "${4:-{\"estimate_cents\":$3\}}" --json >/dev/null
}
add "Wiper blades" Car 2499
add "USB-C dock" Tech 12900 '{"estimate_cents":12900,"note":"Needs two display outputs and at least 90 W of charging, otherwise the laptop slowly drains while driving both monitors at full brightness all day."}'
add "Chalk bag" Training 1850 '{"estimate_cents":1850,"date":"2027-01-22"}'
add "Notebook paper" uncategorized 600
add "Cabin air filter" Car 1799
add "Resistance bands" Training 2200 '{"estimate_cents":2200,"note":"Light and medium"}'
add "Keyboard switches" Tech 5400 '{"estimate_cents":5400,"actual_cents":4200}'
add "Desk lamp bulb" uncategorized 899
add "Oil filter" Car 1250
add "Foam roller" Training 3100
add "Monitor arm" Tech 8900
add "Phone case" Tech 2000 '{"status":"bought","actual_cents":1899,"purchase_date":"2026-11-30"}'
echo "To try CLI updates while it's open, in another terminal:"
echo "  FOLIO_DATA_DIR=$FOLIO_DATA_DIR $BIN/folio shopping category create Garden"
"$BIN/folio-desktop"
