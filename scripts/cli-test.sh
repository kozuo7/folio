#!/usr/bin/env bash
# CLI contract test for the Rook bridge. Runs on the host against the built binary with a
# throwaway data dir and a fixed clock (Wed 20 Jan 2027, 09:00 Central). Synthetic data only.
#   scripts/cli-test.sh            (uses target/release/folio)
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
F="${FOLIO:-$ROOT/target/release/folio}"
export FOLIO_DATA_DIR="$(mktemp -d "${TMPDIR:-/tmp}/folio-cli-test.XXXXXX")"
export FOLIO_NOW=2027-01-20T15:00:00Z
FX="$ROOT/fixtures"
P=0; FAILED=0
ok()   { P=$((P+1)); echo "PASS  $1"; }
bad()  { FAILED=$((FAILED+1)); echo "FAIL  $1"; }
# jsonq <json> <python-expr over d>  → prints result
jsonq() { python3 -c 'import json,sys; d=json.loads(sys.argv[1]); print(eval(sys.argv[2]))' "$1" "$2"; }
expect() { [ "$2" = "$3" ] && ok "$1" || bad "$1 (got: $2, want: $3)"; }

out=$("$F" where --json); expect "where points at the data dir" "$(jsonq "$out" 'd["db_path"]')" "$FOLIO_DATA_DIR/folio.db"

out=$("$F" import "$FX/canvas-spring-2027.ics" --semester spring-2027 --json)
expect "import without --yes only previews" "$(jsonq "$out" 'd["applied"]')" "False"
expect "preview wrote nothing" "$(jsonq "$("$F" assignments --semester spring-2027 --kind all --json)" 'd["count"]')" "0"
out=$("$F" import "$FX/canvas-spring-2027.ics" --semester spring-2027 --yes --json)
expect "import --yes applies 4 adds" "$(jsonq "$out" 'd["result"]["counts"]["add"]')" "4"
out=$("$F" import "$FX/canvas-spring-2027.ics" --semester spring-2027 --yes --json)
expect "reimport of the same export adds zero" "$(jsonq "$out" 'd["result"]["counts"]["add"]')" "0"

out=$("$F" assignments --semester spring-2027 --due-this-week --json)
expect "--due-this-week (Mon 18–Sun 24 Jan) returns 3" "$(jsonq "$out" 'd["count"]')" "3"
expect "range is Mon–Sun" "$(jsonq "$out" 'd["range"]["from"]+".."+d["range"]["to"]')" "2027-01-18..2027-01-24"
expect "UTC 05:59 shows as Jan 22 23:59 Central" "$(jsonq "$out" '[i["due_date"]+" "+str(i["due_time"]) for i in d["items"] if i["title"]=="Homework 1"][0]')" "2027-01-22 23:59"
expect "all-day stays on Jan 22" "$(jsonq "$out" '[i["due_date"]+" "+str(i["all_day"]) for i in d["items"] if i["title"].startswith("Reading 1")][0]')" "2027-01-22 True"

"$F" semester use spring-2027 --json >/dev/null
out=$("$F" assignments --overdue --json)
expect "--overdue (active term) finds the passed quiz" "$(jsonq "$out" '[i["title"] for i in d["items"]]')" "['Syllabus Quiz']"

out=$("$F" task create --title "Study for A+" --due 2027-01-22 --json)
TID=$(jsonq "$out" 'd["item"]["id"]')
expect "task create returns a stable t- id" "${TID:0:2}" "t-"
expect "task lands in the active term" "$(jsonq "$out" 'd["item"]["semester_id"]')" "spring-2027"

out=$("$F" complete "$TID" --dry-run --json)
expect "--dry-run reports the change" "$(jsonq "$out" 'd["dry_run"] and d["changed"]')" "True"
expect "--dry-run saved nothing" "$(jsonq "$("$F" show "$TID" --json)" 'd["item"]["status"]')" "open"

out=$("$F" complete "$TID" --json); CID=$(jsonq "$out" 'd["change_id"]')
expect "complete marks done" "$(jsonq "$out" 'd["item"]["status"]')" "done"
expect "complete says it is local only" "$(jsonq "$out" '"Canvas" in d["note"]')" "True"
expect "complete is idempotent" "$(jsonq "$("$F" complete "$TID" --json)" 'd["changed"]')" "False"
out=$("$F" undo "$CID" --json)
expect "undo restores open" "$(jsonq "$("$F" show "$TID" --json)" 'd["item"]["status"]')" "open"
"$F" undo "$CID" --json >/dev/null 2>&1; expect "undo twice is refused (exit 4)" "$?" "4"
"$F" complete "$TID" --json >/dev/null
expect "reopen" "$(jsonq "$("$F" reopen "$TID" --json)" 'd["item"]["status"]')" "open"

out=$("$F" changes --since 2027-01-01 --json)
expect "changes log lists actions in order" "$(jsonq "$out" '",".join(c["action"] for c in d["changes"])')" "import,import,task.create,complete,undo,complete,reopen"
CUR=$(jsonq "$out" 'd["cursor"]')
expect "changes --since <cursor> returns nothing new" "$(jsonq "$("$F" changes --since "$CUR" --json)" 'd["count"]')" "0"
expect "changes are attributed to the CLI" "$(jsonq "$out" 'set(c["actor"] for c in d["changes"])')" "{'cli'}"

err=$("$F" task create --title "  " --due 2027-01-22 --json 2>&1 >/dev/null); rc=$?
expect "empty title rejected (exit 2)" "$rc" "2"
expect "error is JSON with a code" "$(jsonq "$err" 'd["error"]["code"]')" "validation"
"$F" task create --title "x" --due 2027-02-30 --json >/dev/null 2>&1; expect "impossible date rejected (exit 2)" "$?" "2"
"$F" task create --title "x" --due 2027-01-22 --time 25:00 --json >/dev/null 2>&1; expect "bad time rejected (exit 2)" "$?" "2"
"$F" task create --title "x" --due 2027-01-22 --semester winter-1999 --json >/dev/null 2>&1; expect "unknown term rejected (exit 3)" "$?" "3"
"$F" complete a-nope00 --json >/dev/null 2>&1; expect "unknown id (exit 3)" "$?" "3"
"$F" changes --since yesterday --json >/dev/null 2>&1; expect "bad --since rejected (exit 2)" "$?" "2"
"$F" import "$FX/not-a-calendar.ics" --semester spring-2027 --json >/dev/null 2>&1; expect "non-calendar file rejected (exit 2)" "$?" "2"
out=$("$F" import "$FX/malformed.ics" --semester spring-2027 --json)
expect "malformed file: 6 skipped (no UID, bad date, no start, RRULE, unknown zone, duplicate), 1 importable" "$(jsonq "$out" 'str(d["plan"]["counts"]["skipped"])+"/"+str(d["plan"]["counts"]["add"])')" "6/1"

# Feed tokens in a filename never reach the database.
TOK="user_SyntheticTok3nAAAABBBBCCCCDDDD"
cp "$FX/edge-times.ics" "$FOLIO_DATA_DIR/$TOK.ics"
"$F" import "$FOLIO_DATA_DIR/$TOK.ics" --semester fall-2026 --yes --json >/dev/null
if grep -qa "SyntheticTok3n" "$FOLIO_DATA_DIR/folio.db" "$FOLIO_DATA_DIR"/folio.db-wal 2>/dev/null; then bad "feed token kept out of the database"; else ok "feed token kept out of the database"; fi
rm -f "$FOLIO_DATA_DIR/$TOK.ics"

# Concurrent writers (WAL + busy timeout): 20 parallel task creates all succeed.
for i in $(seq 1 20); do "$F" task create --title "Parallel $i" --due 2027-01-25 --json >/dev/null 2>&1 & done; wait
expect "20 concurrent CLI writes all landed" "$(jsonq "$("$F" assignments --search Parallel --json)" 'd["count"]')" "20"

# Edge times through the CLI.
out=$("$F" assignments --semester fall-2026 --search "EDGE" --kind all --json 2>/dev/null)
out=$("$F" assignments --semester fall-2026 --course "EDGE 100" --from 2026-01-01 --to 2027-12-31 --json)
expect "TZID America/New_York 09:00 → 08:00 Central" "$(jsonq "$out" '[i["due_time"] for i in d["items"] if i["title"].startswith("9 AM Eastern")][0]')" "08:00"

rm -rf "$FOLIO_DATA_DIR"
echo; echo "$P passed, $FAILED failed"
[ "$FAILED" -eq 0 ]
