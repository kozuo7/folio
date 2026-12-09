#!/usr/bin/env bash
# Run a command inside the Folio build container (rootless podman, image built from
# tools/build.Containerfile). Nothing is installed on the host; caches live in ./.cache.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
IMAGE="${FOLIO_BUILD_IMAGE:-localhost/folio-build}"
if ! podman image exists "$IMAGE"; then
  podman build -t "$IMAGE" -f "$ROOT/tools/build.Containerfile" "$ROOT/tools"
fi
mkdir -p "$ROOT/.cache/home"
TTY_FLAGS="-i"; [ -t 0 ] && TTY_FLAGS="-it"
exec podman run --rm $TTY_FLAGS --security-opt label=disable --userns=keep-id \
  -v "$ROOT:/work" -w /work \
  -e HOME=/work/.cache/home -e CARGO_HOME=/work/.cache/cargo -e npm_config_cache=/work/.cache/npm \
  -e CARGO_TARGET_DIR=/work/target \
  ${FOLIO_CONTAINER_ARGS:-} "$IMAGE" "$@"
