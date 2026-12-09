#!/usr/bin/env bash
# Fresh-start GUI + CLI smoke test. Runs INSIDE the build container (scripts/in-container.sh):
#   scripts/in-container.sh scripts/smoke.sh
# Uses a throwaway data dir, a fixed clock (Tue 8 Dec 2026, 09:30 Central), Xvfb, tauri-driver
# and WebKitWebDriver. Synthetic fixtures only. Screenshots land in ./screenshots.
set -uo pipefail
cd /work
export PATH="/work/.cache/cargo/bin:$PATH"
if ! command -v tauri-driver >/dev/null; then
  cargo install tauri-driver --locked >/dev/null 2>&1 || { echo "could not install tauri-driver"; exit 3; }
fi
rm -rf /work/tmp/e2e-data && mkdir -p /work/tmp /work/screenshots
export FOLIO_DATA_DIR=/work/tmp/e2e-data
export FOLIO_NOW=2026-12-08T15:30:00Z
export WEBKIT_DISABLE_DMABUF_RENDERER=1 LIBGL_ALWAYS_SOFTWARE=1 NO_AT_BRIDGE=1 GTK_THEME=Adwaita:dark
Xvfb :99 -screen 0 1440x900x24 -nolisten tcp >/dev/null 2>&1 &
XPID=$!
export DISPLAY=:99
sleep 1

phase() {
  local size=$1 name=$2
  FOLIO_WINDOW_SIZE=$size tauri-driver --port 4444 >/work/tmp/tauri-driver-$name.log 2>&1 &
  local dpid=$!
  sleep 1.5
  PHASE=$name node scripts/e2e.mjs
  local rc=$?
  kill $dpid 2>/dev/null; wait $dpid 2>/dev/null
  pkill -x folio-desktop 2>/dev/null
  sleep 0.5
  return $rc
}

dbus-run-session -- bash -c "$(declare -f phase); phase 1280x800 main" ; R1=$?
echo
echo "── restart (same data dir), 1024x700 ──"
dbus-run-session -- bash -c "$(declare -f phase); phase 1024x700 narrow" ; R2=$?
kill $XPID 2>/dev/null
echo
echo "main phase exit=$R1  narrow phase exit=$R2"
[ $R1 -eq 0 ] && [ $R2 -eq 0 ]
